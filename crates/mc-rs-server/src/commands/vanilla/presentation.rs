//! Commandes de présentation : `/camera`, `/camerashake`, `/fog`, `/hud`, `/playanimation`,
//! `/controlscheme`, `/aimassist`, `/dialogue`, `/music`, `/playsound`, `/stopsound`, `/particle`,
//! `/sendshowstoreoffer`. Réponses et paquets relevés sur BDS 1.26.66.1.

use std::net::SocketAddr;

use mc_rs_command::{ArgValue, ParsedCommand, SelectorEntity};
use mc_rs_proto::io::ProtoWriter;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::presentation::{
    self as wire, AnimateEntity, CameraFade, CameraFov, CameraInstruction, CameraSet, NpcDialogue,
    EASINGS,
};

use super::{addr_of, fmt2, name_of, names_of, players, position, targets, Env};
use crate::commands::context::CommandCx;
use crate::commands::names;

/// Préréglages de caméra, dans l'ordre de `CameraPresets` (indice envoyé dans l'instruction).
fn preset_index(name: &str) -> Option<u32> {
    let full = if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    };
    wire::vanilla_camera_presets()
        .iter()
        .position(|p| p.name == full)
        .map(|i| i as u32)
}

/// Adresses des joueurs visés (les entités qui ne sont pas des joueurs sont ignorées).
fn addrs(env: &Env<'_>, found: &[SelectorEntity]) -> Vec<SocketAddr> {
    found.iter().filter_map(|e| addr_of(env, e)).collect()
}

/// Joueurs d'une dimension.
fn dimension_addrs(env: &Env<'_>, dimension: i32) -> Vec<SocketAddr> {
    env.rt
        .selector_entities()
        .iter()
        .filter(|e| e.is_player && e.dimension == dimension)
        .filter_map(|e| addr_of(env, e))
        .collect()
}

fn send_all(env: &mut Env<'_>, addrs: &[SocketAddr], id: u32, payload: &[u8]) {
    for addr in addrs {
        env.rt.send_packet(*addr, id, payload);
    }
}

/// Angle `value` (relatif à la rotation de l'origine avec `~`).
fn angle(parsed: &ParsedCommand, name: &str, base: f32) -> Option<f32> {
    match parsed.get(name)? {
        ArgValue::Value { value, relative } => Some(if *relative { base + value } else { *value }),
        _ => parsed.float(name),
    }
}

fn to_f32(v: [f64; 3]) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

// --- /camera ---

/// Viser une entité et jouer une courbe demandent la caméra libre ; sinon BDS répond
/// `commands.generic.wrongTargetCamera`.
fn free_camera_or_error(env: &mut Env<'_>, cx: &mut CommandCx, found: &[SelectorEntity]) -> bool {
    let state = env.rt.command_state();
    let free = found.iter().all(|p| {
        state.active_cameras.get(&name_of(p)).map(String::as_str) == Some("minecraft:free")
    });
    if !free {
        cx.out
            .error("commands.generic.wrongTargetCamera", Vec::new());
    }
    free
}

/// `/camera <joueurs> set|clear|fade|attach_to_entity|detach_from_entity|target_entity|remove_target|
/// fov_set|fov_clear|play_spline …`.
pub fn camera(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "players") else {
        return;
    };
    let mut instruction = CameraInstruction::default();
    if parsed.has("set") {
        let Some(set) = camera_set(env, cx, parsed) else {
            return;
        };
        instruction.set = Some(set);
    } else if parsed.has("clear") {
        instruction.clear = Some(true);
    } else if parsed.has("fade") {
        let mut fade = CameraFade::default();
        if parsed.has("time") {
            let times = ["fadeInSeconds", "holdSeconds", "fadeOutSeconds"]
                .map(|n| parsed.float(n).unwrap_or(0.0));
            if times.iter().any(|t| !(0.0..=10.0).contains(t)) {
                cx.out.error("commands.camera.invalid.time", Vec::new());
                return;
            }
            fade.time = Some(times);
        }
        if parsed.has("color") {
            let rgb = ["red", "green", "blue"].map(|n| parsed.int(n).unwrap_or(0));
            if rgb.iter().any(|c| !(0..=255).contains(c)) {
                cx.out.error("commands.camera.invalid.color", Vec::new());
                return;
            }
            fade.color = Some(rgb.map(|c| c as u8));
        }
        instruction.fade = Some(fade);
    } else if parsed.has("attach_to_entity") || parsed.has("targetEntity") {
        let Some(target) = parsed.target("entity") else {
            return;
        };
        let Some(entities) = targets(env, cx, target) else {
            return;
        };
        let Some(entity) = entities.first() else {
            cx.out.error("commands.generic.noTargetMatch", Vec::new());
            return;
        };
        if parsed.has("attach_to_entity") {
            instruction.attach_to_entity = Some(entity.unique_id);
        } else {
            let offset = parsed.has("targetCenterOffset").then(|| {
                [
                    "xTargetCenterOffset",
                    "yTargetCenterOffset",
                    "zTargetCenterOffset",
                ]
                .map(|n| parsed.float(n).unwrap_or(0.0))
            });
            if !free_camera_or_error(env, cx, &found) {
                return;
            }
            instruction.target = Some((offset, entity.unique_id));
        }
    } else if parsed.has("detach_from_entity") {
        instruction.detach_from_entity = Some(true);
    } else if parsed.has("removeTarget") {
        instruction.remove_target = Some(true);
    } else if parsed.has("fov_set") || parsed.has("fov_clear") {
        let ease_type = parsed
            .enum_value("fovEaseType")
            .filter(|e| EASINGS.contains(e))
            .unwrap_or("linear")
            .to_string();
        instruction.field_of_view = Some(CameraFov {
            field_of_view: parsed.float("fov_value").unwrap_or(0.0),
            ease_time: parsed.float("fovEaseTime").unwrap_or(0.0),
            ease_type,
            clear: parsed.has("fov_clear"),
        });
    } else if parsed.has("play_spline") {
        if !free_camera_or_error(env, cx, &found) {
            return;
        }
        // shortcut: mc-rs ne charge pas les courbes de caméra des packs et la réponse de BDS à une courbe inconnue, caméra libre posée, n'est pas relevée, à faire avec le chargement des courbes (`camera/splines`).
        cx.out.error("commands.camera.invalid", Vec::new());
        return;
    } else {
        cx.out.error("commands.camera.invalid", Vec::new());
        return;
    }
    // Caméra active de chaque joueur (`target_entity` n'agit que sur la caméra libre).
    {
        let state = env.rt.command_state();
        for player in &found {
            if let Some(set) = &instruction.set {
                let preset = wire::vanilla_camera_presets()[set.preset as usize]
                    .name
                    .clone();
                state.active_cameras.insert(name_of(player), preset);
            } else if instruction.clear.is_some() {
                state.active_cameras.remove(&name_of(player));
            }
        }
    }
    let payload = instruction.encode();
    let to = addrs(env, &found);
    send_all(env, &to, packet_id::CAMERA_INSTRUCTION, &payload);
    cx.out
        .success("commands.camera.success", vec![names_of(&found)]);
    cx.out.count(found.len() as u32);
}

/// Partie `set` : préréglage, interpolation, position, rotation, visée, décalages.
fn camera_set(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) -> Option<CameraSet> {
    let preset_name = parsed.text("preset").unwrap_or_default().to_string();
    let Some(preset) = preset_index(&preset_name) else {
        cx.out.error("commands.camera.unknown.preset", Vec::new());
        return None;
    };
    let mut set = CameraSet {
        preset,
        ..CameraSet::default()
    };
    let preset_full = wire::vanilla_camera_presets()[preset as usize].name.clone();
    if parsed.has("ease") {
        // Seule la caméra libre (immobile) accepte une interpolation.
        if preset_full != "minecraft:free" {
            cx.out.error("commands.camera.invalid.easing", Vec::new());
            return None;
        }
        let kind = parsed
            .enum_value("easeType")
            .and_then(|e| EASINGS.iter().position(|x| *x == e))
            .unwrap_or(0) as u8;
        set.ease = Some((kind, parsed.float("easeTime").unwrap_or(0.0)));
    }
    if parsed.has("pos") {
        set.position = Some(to_f32(position(cx, parsed, "position")?));
    }
    if parsed.has("rot") {
        let pitch = angle(parsed, "xRot", cx.origin.rotation[1]).unwrap_or(0.0);
        let yaw = angle(parsed, "yRot", cx.origin.rotation[0]).unwrap_or(0.0);
        if !(-90.0..=90.0).contains(&pitch) {
            cx.out.error("commands.camera.invalid.pitch", Vec::new());
            return None;
        }
        set.rotation = Some([pitch, yaw]);
    }
    if parsed.has("facing") {
        if let Some(target) = parsed.target("lookAtEntity") {
            let found = targets(env, cx, target)?;
            let Some(entity) = found.first() else {
                cx.out.error("commands.generic.noTargetMatch", Vec::new());
                return None;
            };
            // shortcut: point visé = pieds de l'entité, la hauteur retenue par BDS n'est pas relevée, à vérifier avec une capture de `/camera … facing @e`.
            set.facing = Some(entity.position);
        } else {
            set.facing = Some(to_f32(position(cx, parsed, "lookAtPosition")?));
        }
    }
    let offsets = parsed.has("view_offset") || parsed.has("entity_offset");
    if offsets && preset_full != "minecraft:follow_orbit" {
        cx.out
            .error("commands.camera.invalid.offset.camera", Vec::new());
        return None;
    }
    if parsed.has("view_offset") {
        let v = ["xViewOffset", "yViewOffset"].map(|n| parsed.float(n).unwrap_or(0.0));
        if v.iter().any(|c| !(-64.0..=64.0).contains(c)) {
            cx.out
                .error("commands.camera.invalid.view.offset", Vec::new());
            return None;
        }
        set.view_offset = Some(v);
    }
    if parsed.has("entity_offset") {
        let v = ["xEntityOffset", "yEntityOffset", "zEntityOffset"]
            .map(|n| parsed.float(n).unwrap_or(0.0));
        if v.iter().any(|c| !(-64.0..=64.0).contains(c)) {
            cx.out
                .error("commands.camera.invalid.entity.offset", Vec::new());
            return None;
        }
        set.entity_offset = Some(v);
    }
    if parsed.has("default") {
        set.default = Some(true);
    }
    Some(set)
}

/// `/camerashake add <joueur> [intensité] [secondes] [type]` et `/camerashake stop [joueur]`.
pub fn camerashake(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let to = addrs(env, &found);
    if parsed.enum_value("action") == Some("stop") {
        let payload = wire::encode_camera_shake(0.0, 0.0, 0, 1);
        send_all(env, &to, packet_id::CAMERA_SHAKE, &payload);
        cx.out
            .success("commands.screenshake.successStop", vec![names_of(&found)]);
    } else {
        let intensity = parsed.float("intensity").unwrap_or(0.5).clamp(0.0, 4.0);
        let seconds = parsed.float("seconds").unwrap_or(1.0);
        let kind = u8::from(parsed.enum_value("shakeType") == Some("rotational"));
        let payload = wire::encode_camera_shake(intensity, seconds, kind, 0);
        send_all(env, &to, packet_id::CAMERA_SHAKE, &payload);
        cx.out
            .success("commands.screenshake.success", vec![names_of(&found)]);
    }
    cx.out.count(found.len() as u32);
}

// --- /fog ---

/// `/fog <joueurs> push <brouillard> <id>`, `/fog <joueurs> pop|remove <id>`.
pub fn fog(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "victim") else {
        return;
    };
    let mode = parsed.enum_value("mode").unwrap_or_default().to_string();
    let user_id = parsed
        .text("userProvidedId")
        .unwrap_or_default()
        .to_string();
    if mode == "push" {
        let fog_id = parsed.text("fogId").unwrap_or_default().to_string();
        if !names::fog_exists(&fog_id) {
            cx.out.error("commands.fog.invalidFogId", vec![fog_id]);
            return;
        }
    }
    let mut succeeded = 0;
    for player in &found {
        let name = name_of(player);
        let stack = {
            let stacks = &mut env.rt.command_state().fog_stacks;
            let stack = stacks.entry(name.clone()).or_default();
            let changed = match mode.as_str() {
                "push" => {
                    let fog_id = parsed.text("fogId").unwrap_or_default().to_string();
                    stack.push((fog_id, user_id.clone()));
                    true
                }
                "pop" => match stack.iter().rposition(|(_, id)| *id == user_id) {
                    Some(i) => {
                        stack.remove(i);
                        true
                    }
                    None => false,
                },
                _ => {
                    let before = stack.len();
                    stack.retain(|(_, id)| *id != user_id);
                    stack.len() != before
                }
            };
            if !changed {
                cx.out
                    .error("commands.fog.invalidUserId", vec![name, user_id.clone()]);
                continue;
            }
            stack.iter().map(|(fog, _)| fog.clone()).collect::<Vec<_>>()
        };
        if let Some(addr) = addr_of(env, player) {
            env.rt.send_packet(
                addr,
                packet_id::PLAYER_FOG,
                &wire::encode_player_fog(&stack),
            );
        }
        cx.out.success(
            format!("commands.fog.success.{mode}"),
            vec![name, user_id.clone()],
        );
        succeeded += 1;
    }
    cx.out.count(succeeded);
}

// --- /hud ---

/// `HudElement` de la commande → indice réseau (énumération Mojang `HudElement`). `all` envoie la
/// liste dans l'ordre de BDS.
fn hud_elements(element: Option<&str>) -> Vec<i32> {
    match element {
        None | Some("all") => vec![1, 4, 5, 0, 2, 3, 6, 7, 8, 9, 10, 11, 12],
        Some(name) => {
            let index = match name {
                "paperdoll" => 0,
                "armor" => 1,
                "tooltips" => 2,
                "touch_controls" => 3,
                "crosshair" => 4,
                "hotbar" => 5,
                "health" => 6,
                "progress_bar" => 7,
                "hunger" => 8,
                "air_bubbles" => 9,
                "horse_health" => 10,
                "status_effects" => 11,
                "item_text" => 12,
                _ => return Vec::new(),
            };
            vec![index]
        }
    }
}

/// `/hud <joueurs> hide|reset [élément]`.
pub fn hud(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "target") else {
        return;
    };
    let visibility = i32::from(parsed.enum_value("visible") == Some("reset"));
    let payload = wire::encode_set_hud(&hud_elements(parsed.enum_value("hud_element")), visibility);
    let to = addrs(env, &found);
    send_all(env, &to, packet_id::SET_HUD, &payload);
    cx.out.success("commands.hud.success", Vec::new());
    cx.out.count(found.len() as u32);
}

// --- /playanimation ---

/// `/playanimation <entités> <animation> [état suivant] [fondu] [expression d'arrêt] [contrôleur]`,
/// avec les valeurs par défaut de BDS.
pub fn playanimation(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(target) = parsed.target("entity") else {
        return;
    };
    let Some(found) = targets(env, cx, target) else {
        return;
    };
    let packet = AnimateEntity {
        animation: parsed.text("animation").unwrap_or_default().to_string(),
        next_state: parsed.text("next_state").unwrap_or("default").to_string(),
        stop_expression: parsed
            .text("stop_expression")
            .unwrap_or("query.any_animation_finished")
            .to_string(),
        stop_expression_version: 1,
        controller: parsed
            .text("controller")
            .unwrap_or("__runtime_controller")
            .to_string(),
        blend_out_time: parsed.float("blend_out_time").unwrap_or(0.0),
        runtime_ids: found.iter().map(|e| e.id).collect(),
    };
    let to = dimension_addrs(env, cx.origin.dimension);
    send_all(env, &to, packet_id::ANIMATE_ENTITY, &packet.encode());
    cx.out.success("commands.playanimation.success", Vec::new());
    cx.out.count(1);
}

// --- /controlscheme, /aimassist ---

/// `/controlscheme <joueurs> set <schéma>` et `/controlscheme <joueurs> clear`.
pub fn controlscheme(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "players") else {
        return;
    };
    let scheme = if parsed.has("clear") {
        Some(0)
    } else {
        // Indice dans l'énumération Mojang `Control_Scheme`.
        let index = match parsed.text("control scheme") {
            Some("locked_player_relative_strafe") => 0,
            Some("camera_relative") => 1,
            Some("camera_relative_strafe") => 2,
            Some("player_relative") => 3,
            _ => 4,
        };
        // Relevés BDS (suite probe2) : `locked_player_relative_strafe` est toujours accepté ; les
        // autres schémas demandent la caméra libre (`camera_relative` refusé sans préréglage, en
        // `first_person` et en `third_person`, accepté en `minecraft:free`).
        // shortcut: follow_orbit, fixed_boom et control_scheme_camera restent acceptés comme avant, sans relevé (ni player_relative* sous caméra libre) ; à mesurer s'ils servent.
        let state = env.rt.command_state();
        let allowed = found.iter().all(|p| {
            !matches!(
                state.active_cameras.get(&name_of(p)).map(String::as_str),
                None | Some("minecraft:first_person") | Some("minecraft:third_person")
            )
        });
        (index == 0 || allowed).then_some(index)
    };
    let Some(scheme) = scheme else {
        cx.out
            .error("commands.controlscheme.failed", vec![names_of(&found)]);
        return;
    };
    let to = addrs(env, &found);
    send_all(
        env,
        &to,
        packet_id::CLIENTBOUND_CONTROL_SCHEME_SET,
        &wire::encode_control_scheme(scheme),
    );
    cx.out
        .success("commands.controlscheme.success", vec![names_of(&found)]);
    cx.out.count(found.len() as u32);
}

/// Préréglages d'aide à la visée de BDS (paquet `CameraAimAssistPresets`).
const AIM_ASSIST_PRESETS: [&str; 1] = ["minecraft:aim_assist_default"];

/// `/aimassist <joueurs> set [angle x] [angle y] [distance] [mode] [préréglage]` et `clear`. Valeurs
/// par défaut relevées dans le paquet de BDS (30°, 45°, 5,7 blocs, angle).
pub fn aimassist(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "players") else {
        return;
    };
    let x = parsed.float("x angle").unwrap_or(30.0);
    let y = parsed.float("y angle").unwrap_or(45.0);
    let distance = parsed.float("max distance").unwrap_or(5.7);
    let clear = parsed.has("clear");
    let mut preset = String::new();
    if !clear {
        if !(10.0..=90.0).contains(&x) {
            cx.out.error("commands.aimassist.invalidxangle", Vec::new());
            return;
        }
        if !(10.0..=90.0).contains(&y) {
            cx.out.error("commands.aimassist.invalidyangle", Vec::new());
            return;
        }
        if !(1.0..=16.0).contains(&distance) {
            cx.out
                .error("commands.aimassist.invaliddistance", Vec::new());
            return;
        }
        if let Some(id) = parsed.text("preset id") {
            if id.matches(':').count() > 1 || id.starts_with(':') || id.ends_with(':') {
                cx.out
                    .error("commands.aimassist.error.invalidNamespace", Vec::new());
                return;
            }
            let full = if id.contains(':') {
                id.to_string()
            } else {
                format!("minecraft:{id}")
            };
            if !AIM_ASSIST_PRESETS.contains(&full.as_str()) {
                cx.out
                    .error("commands.aimassist.error.unknownPreset", Vec::new());
                return;
            }
            preset = full;
        }
    }
    let target_mode = u8::from(parsed.enum_value("target mode") == Some("distance"));
    let payload =
        wire::encode_camera_aim_assist(&preset, [x, y], distance, target_mode, u8::from(clear));
    let to = addrs(env, &found);
    send_all(env, &to, packet_id::CAMERA_AIM_ASSIST, &payload);
    cx.out
        .success("commands.aimassist.success", vec![names_of(&found)]);
    cx.out.count(found.len() as u32);
}

// --- /dialogue ---

/// `/dialogue open <PNJ> <joueur> [scène]` et `/dialogue change <PNJ> <scène> [joueurs]`.
pub fn dialogue(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(npc_target) = parsed.target("npc") else {
        return;
    };
    let npcs = match super::targets::resolve_targets(&*env.rt, &cx.origin, npc_target) {
        Ok(found) => found,
        Err(error) => {
            // BDS ajoute `npcNotFound` à l'erreur du sélecteur.
            cx.out.error(error.key, error.params);
            cx.out.error("commands.dialogue.npcNotFound", Vec::new());
            return;
        }
    };
    if npcs.len() > 1 {
        cx.out.error("commands.dialogue.tooManyNPCs", Vec::new());
        return;
    }
    let Some(npc) = npcs.first() else {
        cx.out.error("commands.dialogue.npcNotFound", Vec::new());
        return;
    };
    if npc.entity_type != "minecraft:npc" {
        cx.out.error("commands.dialogue.noNpcComponent", Vec::new());
        return;
    }
    // shortcut: mc-rs ne lit pas les scènes de dialogue des packs (`dialogue/*.json`) : une scène nommée est inconnue, et le dialogue propre du PNJ part vide, à faire avec le chargement des scènes et des données de PNJ.
    if parsed.text("sceneName").is_some() {
        cx.out.error("commands.dialogue.invalidScene", Vec::new());
        return;
    }
    if parsed.has("change") {
        cx.out.error("commands.dialogue.changeFailed", Vec::new());
        return;
    }
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let packet = NpcDialogue {
        npc_unique_id: npc.unique_id as u64,
        action: 0,
        dialogue: String::new(),
        scene_name: String::new(),
        npc_name: name_of(npc),
        action_json: "[]".into(),
    };
    for player in &found {
        if let Some(addr) = addr_of(env, player) {
            env.rt
                .send_packet(addr, packet_id::NPC_DIALOGUE, &packet.encode());
        }
        cx.out
            .success("commands.dialogue.success", vec![name_of(player)]);
    }
    cx.out.count(found.len() as u32);
}

// --- Sons et musique ---

/// Corps d'un `LevelEventGeneric` : composé NBT réseau sans en-tête, clés dans l'ordre alphabétique
/// comme BDS.
enum NbtValue<'a> {
    Byte(u8),
    Float(f32),
    String(&'a str),
}

fn headless_compound(entries: &[(&str, NbtValue<'_>)]) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    for (name, value) in entries {
        let tag = match value {
            NbtValue::Byte(_) => 1,
            NbtValue::Float(_) => 5,
            NbtValue::String(_) => 8,
        };
        w.write_u8(tag);
        w.write_string(name);
        match value {
            NbtValue::Byte(v) => w.write_u8(*v),
            NbtValue::Float(v) => w.write_f32_le(*v),
            NbtValue::String(v) => w.write_string(v),
        }
    }
    w.write_u8(0);
    w.into_bytes()
}

fn level_event_generic(event: i32, data: &[u8]) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_var_i32(event);
    w.write_raw(data);
    w.into_bytes()
}

/// `/music play|queue <piste> [volume] [fondu] [répétition]`, `/music stop [fondu]`,
/// `/music volume <volume>` : `LevelEventGeneric` 1900 (file), 1901 (jouer), 1902 (arrêt), 1903
/// (volume), envoyés à tous les joueurs.
pub fn music(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let action = parsed.enum_value("action").unwrap_or_default().to_string();
    let fade = parsed.float("fadeSeconds").unwrap_or(0.0).clamp(0.0, 10.0);
    let volume = parsed.float("volume").unwrap_or(1.0).clamp(0.01, 1.0);
    let (event, data, key, params) = match action.as_str() {
        "play" | "queue" => {
            let track = parsed.text("trackName").unwrap_or_default().to_string();
            if track.is_empty() {
                cx.out
                    .error("commands.music.failure.emptyTrackName", Vec::new());
                return;
            }
            let repeat = u8::from(parsed.enum_value("repeatMode") == Some("loop"));
            let data = headless_compound(&[
                ("fadeSeconds", NbtValue::Float(fade)),
                ("repeatMode", NbtValue::Byte(repeat)),
                ("trackName", NbtValue::String(&track)),
                ("volume", NbtValue::Float(volume)),
            ]);
            if action == "play" {
                (1901, data, "commands.music.success.playAction", vec![track])
            } else {
                (
                    1900,
                    data,
                    "commands.music.success.queueAction",
                    vec![track],
                )
            }
        }
        "stop" => (
            1902,
            headless_compound(&[("fadeSeconds", NbtValue::Float(fade))]),
            "commands.music.success.stopAction",
            Vec::new(),
        ),
        _ => (
            1903,
            headless_compound(&[("volume", NbtValue::Float(volume))]),
            "commands.music.success.volumeAction",
            vec![fmt2(f64::from(volume))],
        ),
    };
    env.rt.broadcast_packet(
        packet_id::LEVEL_EVENT_GENERIC,
        &level_event_generic(event, &data),
    );
    cx.out.success(key, params);
    cx.out.count(1);
}

/// `/playsound <son> [joueur] [position] [volume] [hauteur] [volume minimal]`. Sans position, le son
/// part des yeux de chaque joueur, comme BDS.
pub fn playsound(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let sound = parsed.text("sound").unwrap_or_default().to_string();
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let at = position(cx, parsed, "position");
    let volume = parsed.float("volume").unwrap_or(1.0);
    let pitch = parsed.float("pitch").unwrap_or(1.0);
    let minimum = parsed.float("minimumVolume").unwrap_or(0.0);
    // shortcut: portée d'écoute reprise de Java (16 blocs, ×volume au-delà de 1, volume minimal rapproché du joueur), celle de BDS n'est pas relevée, à vérifier avec une capture de `/playsound` lointain.
    let range = 16.0 * f64::from(volume.max(1.0));
    let mut heard = Vec::new();
    for player in &found {
        let eyes = [
            f64::from(player.position[0]),
            f64::from(player.position[1]) + crate::commands::context::PLAYER_EYE_HEIGHT,
            f64::from(player.position[2]),
        ];
        let mut source = at.unwrap_or(eyes);
        let mut sound_volume = volume;
        let delta = [
            source[0] - eyes[0],
            source[1] - eyes[1],
            source[2] - eyes[2],
        ];
        let distance = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if distance > range {
            if minimum <= 0.0 {
                cx.out
                    .error("commands.playsound.playerTooFar", vec![name_of(player)]);
                continue;
            }
            source = [
                eyes[0] + delta[0] / distance * 2.0,
                eyes[1] + delta[1] / distance * 2.0,
                eyes[2] + delta[2] / distance * 2.0,
            ];
            sound_volume = minimum;
        }
        let packet = mc_rs_proto::packets::world::PlaySound {
            sound_name: sound.clone(),
            position: to_f32(source),
            volume: sound_volume,
            pitch,
        };
        if let Some(addr) = addr_of(env, player) {
            env.rt
                .send_packet(addr, packet_id::PLAY_SOUND, &packet.encode());
        }
        heard.push(player.clone());
    }
    match heard.len() {
        0 => {
            if found.is_empty() {
                cx.out.error("commands.playsound.failed", Vec::new());
            }
        }
        1 => {
            cx.out.success(
                "commands.playsound.success.single",
                vec![sound, name_of(&heard[0])],
            );
            cx.out.count(1);
        }
        n => {
            cx.out.success(
                "commands.playsound.success.multiple",
                vec![sound, n.to_string()],
            );
            cx.out.count(n as u32);
        }
    }
}

/// `/stopsound <joueur> [son]`.
pub fn stopsound(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let sound = parsed.text("sound").map(str::to_string);
    let packet = mc_rs_proto::packets::world::StopSound {
        sound_name: sound.clone().unwrap_or_default(),
        stop_all: sound.is_none(),
        stop_legacy_music: false,
    };
    let to = addrs(env, &found);
    send_all(env, &to, packet_id::STOP_SOUND, &packet.encode());
    match sound {
        Some(sound) => cx.out.success("commands.stopsound.success", vec![sound]),
        None => cx.out.success("commands.stopsound.success.all", Vec::new()),
    }
    cx.out.count(found.len() as u32);
}

/// `/particle <effet> [position]` : `SpawnParticleEffect` aux joueurs de la dimension, avec
/// l'identifiant unique de l'exécutant (-1 depuis la console).
pub fn particle(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let effect = parsed.text("effect").unwrap_or_default().to_string();
    let at = position(cx, parsed, "position").unwrap_or(cx.origin.position);
    let unique_id = super::self_entity(env, cx).map_or(-1, |e| e.unique_id);
    let packet = crate::visuals::SpawnParticleEffect {
        dimension_id: cx.origin.dimension.clamp(0, 2) as u8,
        actor_unique_id: unique_id,
        position: to_f32(at),
        particle_name: effect.clone(),
        molang_variables_json: None,
    };
    let to = dimension_addrs(env, cx.origin.dimension);
    send_all(env, &to, packet_id::SPAWN_PARTICLE_EFFECT, &packet.encode());
    cx.out
        .success("commands.spawnParticleEmitter.success", vec![effect]);
    cx.out.count(1);
}

/// UUID écrit `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
fn parse_uuid(text: &str) -> Option<[u8; 16]> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || text.len() != 36 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// `/sendshowstoreoffer <joueur> marketplace|character <offre>` et `… server`.
pub fn sendshowstoreoffer(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let redirect = match parsed.enum_value("redirectType") {
        Some("marketplace") => 0,
        Some("character") => 1,
        _ => 2,
    };
    let offer = match parsed.text("offerId") {
        Some(text) => match parse_uuid(text) {
            Some(uuid) => uuid,
            None => {
                cx.out
                    .error("commands.generic.parameter.invalid", vec![text.to_string()]);
                return;
            }
        },
        None => [0; 16],
    };
    let payload = wire::encode_show_store_offer(&offer, redirect);
    let to = addrs(env, &found);
    send_all(env, &to, packet_id::SHOW_STORE_OFFER, &payload);
    // shortcut: réponse de BDS non relevée (commande de niveau 4, refusée au joueur), à relever depuis la console de BDS.
    cx.out.count(found.len() as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_data_matches_bds_bytes() {
        // `/music play record.cat` sur BDS 1.26.66.1.
        let data = headless_compound(&[
            ("fadeSeconds", NbtValue::Float(0.0)),
            ("repeatMode", NbtValue::Byte(0)),
            ("trackName", NbtValue::String("record.cat")),
            ("volume", NbtValue::Float(1.0)),
        ]);
        let bds = b"\x05\x0bfadeSeconds\x00\x00\x00\x00\x01\nrepeatMode\x00\x08\ttrackName\nrecord.cat\x05\x06volume\x00\x00\x80?\x00";
        assert_eq!(data, bds.to_vec());
    }

    #[test]
    fn presets_resolve_short_names() {
        assert_eq!(preset_index("minecraft:free"), Some(3));
        assert_eq!(preset_index("first_person"), Some(0));
        assert_eq!(preset_index("nope"), None);
    }

    #[test]
    fn hud_all_follows_bds_order() {
        assert_eq!(hud_elements(Some("hotbar")), vec![5]);
        assert_eq!(hud_elements(None).len(), 13);
    }
}
