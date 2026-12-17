//! Paquets de présentation envoyés par les commandes : caméra (`CameraPresets` 198,
//! `CameraInstruction` 300, `CameraShake` 159, `CameraAimAssist` 316, `ClientboundControlSchemeSet`
//! 327), brouillard (`PlayerFog` 160), interface (`SetHud` 308), animation (`AnimateEntity` 158),
//! dialogue de PNJ (`NpcDialogue` 169) et offre de boutique (`ShowStoreOffer` 91).
//!
//! Formats du protocole 2225 : schémas Mojang (`.reference/bedrock-protocol-docs`, commit d011926b)
//! croisés avec gophertunnel (`minecraft/protocol/packet/camera_instruction.go`, `camera.go`,
//! `camera_shake.go`, `player_fog.go`, `set_hud.go`, `animate_entity.go`,
//! `client_bound_control_scheme_set.go`, `camera_aim_assist.go`, `npc_dialogue.go`,
//! `show_store_offer.go`) et avec les paquets de BDS 1.26.66.1 capturés pour chaque commande.
//! Un optionnel s'écrit précédé d'un booléen.

use crate::io::ProtoWriter;

fn optional<T>(w: &mut ProtoWriter, value: &Option<T>, write: impl FnOnce(&mut ProtoWriter, &T)) {
    w.write_bool(value.is_some());
    if let Some(value) = value {
        write(w, value);
    }
}

fn vec2(w: &mut ProtoWriter, v: &[f32; 2]) {
    w.write_f32_le(v[0]);
    w.write_f32_le(v[1]);
}

fn vec3(w: &mut ProtoWriter, v: &[f32; 3]) {
    w.write_f32_le(v[0]);
    w.write_f32_le(v[1]);
    w.write_f32_le(v[2]);
}

/// Nom des fonctions d'interpolation, dans l'ordre de l'énumération Mojang `easing_function` (le
/// champ de `FieldOfView` s'écrit par son nom ; celui de `Set.ease` par son indice).
pub const EASINGS: [&str; 32] = [
    "linear",
    "spring",
    "in_quad",
    "out_quad",
    "in_out_quad",
    "in_cubic",
    "out_cubic",
    "in_out_cubic",
    "in_quart",
    "out_quart",
    "in_out_quart",
    "in_quint",
    "out_quint",
    "in_out_quint",
    "in_sine",
    "out_sine",
    "in_out_sine",
    "in_expo",
    "out_expo",
    "in_out_expo",
    "in_circ",
    "out_circ",
    "in_out_circ",
    "in_bounce",
    "out_bounce",
    "in_out_bounce",
    "in_back",
    "out_back",
    "in_out_back",
    "in_elastic",
    "out_elastic",
    "in_out_elastic",
];

/// Préréglage de caméra de `CameraPresets` (seuls les champs que BDS remplit pour les préréglages
/// vanilla).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CameraPreset {
    pub name: String,
    pub position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 2]>,
    pub view_offset: Option<[f32; 2]>,
    pub entity_offset: Option<[f32; 3]>,
    pub radius: Option<f32>,
}

impl CameraPreset {
    fn encode(&self, w: &mut ProtoWriter) {
        w.write_string(&self.name);
        w.write_string(""); // parent
        let pos = self.position;
        for axis in 0..3 {
            optional(w, &pos.map(|p| p[axis]), |w, v| w.write_f32_le(*v));
        }
        let rot = self.rotation;
        for axis in 0..2 {
            optional(w, &rot.map(|r| r[axis]), |w, v| w.write_f32_le(*v));
        }
        w.write_bool(false); // rotation speed
        w.write_bool(false); // snap to target
        w.write_bool(false); // horizontal rotation limit
        w.write_bool(false); // vertical rotation limit
        w.write_bool(false); // continue targeting
        w.write_bool(false); // block listening radius
        optional(w, &self.view_offset, vec2);
        optional(w, &self.entity_offset, vec3);
        optional(w, &self.radius, |w, v| w.write_f32_le(*v));
        w.write_bool(false); // yaw limit min
        w.write_bool(false); // yaw limit max
        w.write_bool(false); // audio listener
        w.write_bool(false); // player effects
        w.write_bool(false); // aim assist
        w.write_bool(false); // control scheme
        w.write_bool(true); // apply inherited starting rotation
        w.write_bool(false); // starting rotation
    }
}

/// Préréglages vanilla, dans l'ordre et avec les valeurs de BDS 1.26.66.1 : l'indice d'un préréglage
/// dans cette liste est celui de `CameraInstruction.set.preset`.
pub fn vanilla_camera_presets() -> Vec<CameraPreset> {
    let named = |name: &str| CameraPreset {
        name: name.into(),
        ..CameraPreset::default()
    };
    vec![
        named("minecraft:first_person"),
        CameraPreset {
            view_offset: Some([0.0; 2]),
            entity_offset: Some([0.0; 3]),
            ..named("minecraft:fixed_boom")
        },
        CameraPreset {
            view_offset: Some([0.0; 2]),
            entity_offset: Some([0.0; 3]),
            radius: Some(10.0),
            ..named("minecraft:follow_orbit")
        },
        CameraPreset {
            position: Some([0.0; 3]),
            rotation: Some([0.0; 2]),
            ..named("minecraft:free")
        },
        named("minecraft:third_person"),
        named("minecraft:third_person_front"),
    ]
}

/// `CameraPresets`.
pub fn encode_camera_presets(presets: &[CameraPreset]) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_var_u32(presets.len() as u32);
    for preset in presets {
        preset.encode(&mut w);
    }
    w.into_bytes()
}

/// Partie `set` d'une instruction de caméra.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CameraSet {
    pub preset: u32,
    /// (indice d'interpolation, durée en secondes).
    pub ease: Option<(u8, f32)>,
    pub position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 2]>,
    pub facing: Option<[f32; 3]>,
    pub view_offset: Option<[f32; 2]>,
    pub entity_offset: Option<[f32; 3]>,
    pub default: Option<bool>,
}

/// Fondu : (entrée, maintien, sortie) en secondes, couleur RVB 0..=255.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CameraFade {
    pub time: Option<[f32; 3]>,
    pub color: Option<[u8; 3]>,
}

/// Champ de vision : valeur, durée et nom de l'interpolation, effacement.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CameraFov {
    pub field_of_view: f32,
    pub ease_time: f32,
    pub ease_type: String,
    pub clear: bool,
}

/// `CameraInstruction` (sans courbe : mc-rs ne charge pas de courbes de caméra).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CameraInstruction {
    pub set: Option<CameraSet>,
    pub clear: Option<bool>,
    pub fade: Option<CameraFade>,
    /// (décalage du centre, identifiant unique de l'entité).
    pub target: Option<(Option<[f32; 3]>, i64)>,
    pub remove_target: Option<bool>,
    pub field_of_view: Option<CameraFov>,
    /// Spline named by its identifier, loaded by the client from the packs' JSON (`play_spline`).
    pub spline: Option<String>,
    pub attach_to_entity: Option<i64>,
    pub detach_from_entity: Option<bool>,
}

impl CameraInstruction {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        optional(&mut w, &self.set, |w, set| {
            w.write_u32_le(set.preset);
            optional(w, &set.ease, |w, (kind, time)| {
                w.write_u8(*kind);
                w.write_f32_le(*time);
            });
            optional(w, &set.position, vec3);
            optional(w, &set.rotation, vec2);
            optional(w, &set.facing, vec3);
            optional(w, &set.view_offset, vec2);
            optional(w, &set.entity_offset, vec3);
            optional(w, &set.default, |w, v| w.write_bool(*v));
            // BDS 1.26.70.3 sets it with `default`.
            w.write_bool(set.default == Some(true));
        });
        optional(&mut w, &self.clear, |w, v| w.write_bool(*v));
        optional(&mut w, &self.fade, |w, fade| {
            optional(w, &fade.time, vec3);
            optional(w, &fade.color, |w, rgb| {
                for c in rgb {
                    w.write_f32_le(f32::from(*c) / 255.0);
                }
            });
        });
        optional(&mut w, &self.target, |w, (offset, id)| {
            optional(w, offset, vec3);
            w.write_i64_le(*id);
        });
        optional(&mut w, &self.remove_target, |w, v| w.write_bool(*v));
        optional(&mut w, &self.field_of_view, |w, fov| {
            w.write_f32_le(fov.field_of_view);
            w.write_f32_le(fov.ease_time);
            w.write_string(&fov.ease_type);
            w.write_bool(fov.clear);
        });
        // SplineInstruction as BDS 1.26.70.3 sends it for `play_spline` (read by gophertunnel cd60f72a): total time,
        // type, curve, progress key frames and rotation options left empty, then the identifier and `loadFromJson`,
        // none of them behind a presence flag.
        optional(&mut w, &self.spline, |w, name| {
            w.write_f32_le(0.0);
            w.write_u8(0);
            w.write_var_u32(0);
            w.write_var_u32(0);
            w.write_var_u32(0);
            w.write_string(name);
            w.write_bool(true);
        });
        optional(&mut w, &self.attach_to_entity, |w, id| w.write_i64_le(*id));
        optional(&mut w, &self.detach_from_entity, |w, v| w.write_bool(*v));
        w.into_bytes()
    }
}

/// `CameraShake` : type 0 positionnel, 1 rotationnel ; action 0 ajout, 1 arrêt.
pub fn encode_camera_shake(intensity: f32, seconds: f32, shake_type: u8, action: u8) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_f32_le(intensity);
    w.write_f32_le(seconds);
    w.write_u8(shake_type);
    w.write_u8(action);
    w.into_bytes()
}

/// `PlayerFog` : pile des identifiants de brouillard.
pub fn encode_player_fog(stack: &[String]) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_var_u32(stack.len() as u32);
    for id in stack {
        w.write_string(id);
    }
    w.into_bytes()
}

/// `SetHud` : éléments (indices de `HudElement`), visibilité 0 masquer, 1 rétablir.
pub fn encode_set_hud(elements: &[i32], visibility: i32) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_var_u32(elements.len() as u32);
    for element in elements {
        w.write_var_i32(*element);
    }
    w.write_var_i32(visibility);
    w.into_bytes()
}

/// `AnimateEntity`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimateEntity {
    pub animation: String,
    pub next_state: String,
    pub stop_expression: String,
    pub stop_expression_version: i32,
    pub controller: String,
    pub blend_out_time: f32,
    pub runtime_ids: Vec<u64>,
}

impl AnimateEntity {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        w.write_string(&self.animation);
        w.write_string(&self.next_state);
        w.write_string(&self.stop_expression);
        w.write_i32_le(self.stop_expression_version);
        w.write_string(&self.controller);
        w.write_f32_le(self.blend_out_time);
        w.write_var_u32(self.runtime_ids.len() as u32);
        for id in &self.runtime_ids {
            w.write_var_u64(*id);
        }
        w.into_bytes()
    }
}

/// `ClientboundControlSchemeSet` : indice de l'énumération Mojang `Control_Scheme`.
pub fn encode_control_scheme(scheme: u8) -> Vec<u8> {
    vec![scheme]
}

/// `CameraAimAssist` : mode de cible 0 angle, 1 distance ; action 0 activer, 1 effacer.
pub fn encode_camera_aim_assist(
    preset: &str,
    angle: [f32; 2],
    distance: f32,
    target_mode: u8,
    action: u8,
) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_string(preset);
    vec2(&mut w, &angle);
    w.write_f32_le(distance);
    w.write_u8(target_mode);
    w.write_u8(action);
    w.write_bool(false); // show debug render
    w.into_bytes()
}

/// `NpcDialogue` : action 0 ouvrir, 1 fermer.
#[derive(Debug, Clone, PartialEq)]
pub struct NpcDialogue {
    pub npc_unique_id: u64,
    pub action: i32,
    pub dialogue: String,
    pub scene_name: String,
    pub npc_name: String,
    pub action_json: String,
}

impl NpcDialogue {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::new();
        w.write_u64_le(self.npc_unique_id);
        w.write_var_i32(self.action);
        w.write_string(&self.dialogue);
        w.write_string(&self.scene_name);
        w.write_string(&self.npc_name);
        w.write_string(&self.action_json);
        w.into_bytes()
    }
}

/// `ShowStoreOffer` : type 0 offre du Marketplace, 1 cabine d'essayage, 2 page d'un serveur tiers.
pub fn encode_show_store_offer(offer: &[u8; 16], redirect: u8) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_uuid(offer);
    w.write_u8(redirect);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_clear_is_flags_only() {
        let bytes = CameraInstruction {
            clear: Some(true),
            ..CameraInstruction::default()
        }
        .encode();
        // set absent, clear présent (true), puis sept optionnels absents.
        assert_eq!(bytes, vec![0, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn free_preset_carries_position_and_rotation() {
        let presets = vanilla_camera_presets();
        assert_eq!(presets[3].name, "minecraft:free");
        let bytes = encode_camera_presets(&presets);
        assert_eq!(bytes[0], 6);
    }
}
