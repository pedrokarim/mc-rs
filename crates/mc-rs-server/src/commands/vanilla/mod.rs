//! Commandes vanilla : gestionnaires typés, réponses au format de BDS 1.26.66.1.
//!
//! Chaque gestionnaire reçoit la commande analysée d'après le catalogue de BDS, le contexte
//! d'exécution (origine, réponse) et l'environnement (`Env`) : le moteur, pour relancer une ligne
//! (`/execute … run`, `/function`), et le serveur. Les clés et paramètres des réponses sont ceux que
//! BDS renvoie, relevés par le banc de parité (`scripts/dev/bds_capture`).

use std::net::SocketAddr;

use mc_rs_command::{ParsedCommand, SelectorEntity, TargetArg};
use mc_rs_proto::io::ProtoWriter;
use mc_rs_proto::packets::player::MetadataValue;

use super::context::{CommandCx, ExecOrigin};
use super::{targets, ServerCommandRuntime, ServerCommandSystem};

mod blocks;
mod chat;
mod effect;
mod enchant;
mod entities;
mod execute;
mod functions;
mod give;
mod place;
mod player;
mod presentation;
mod replaceitem;
mod scoreboard;
mod server;
mod structure;
mod teleport;
mod tools;
pub(crate) use tools::Capture;
mod world;

/// Ce que voit un gestionnaire : le moteur et le serveur.
pub struct Env<'a> {
    pub system: &'a ServerCommandSystem,
    pub rt: &'a mut dyn ServerCommandRuntime,
}

impl Env<'_> {
    /// Exécute une ligne dans un contexte enfant (`/execute … run`, `/function`).
    pub fn run_line(&mut self, cx: &mut CommandCx, line: &str) {
        super::engine::run_line(self.system, &mut *self.rt, cx, line);
    }
}

/// Gestionnaire d'une commande vanilla.
pub type VanillaHandler = fn(&mut Env<'_>, &mut CommandCx, &ParsedCommand);

/// Gestionnaire d'une commande du catalogue (nom de la commande, pas d'un alias).
pub fn handler(name: &str) -> Option<VanillaHandler> {
    let handler: VanillaHandler = match name {
        // Discussion et affichage
        "say" => chat::say,
        "me" => chat::me,
        "tell" => chat::tell,
        "tellraw" => chat::tellraw,
        "title" => chat::title,
        "titleraw" => chat::titleraw,
        "list" => chat::list,
        // Joueurs et entités
        "gamemode" => player::gamemode,
        "xp" => player::xp,
        "effect" => effect::effect,
        "enchant" => enchant::enchant,
        "give" => give::give,
        "clear" => give::clear,
        "kill" => player::kill,
        "damage" => player::damage,
        "spawnpoint" => player::spawnpoint,
        "clearspawnpoint" => player::clearspawnpoint,
        "replaceitem" => replaceitem::replaceitem,
        "recipe" => player::recipe,
        "inputpermission" => player::inputpermission,
        "kick" => player::kick,
        "op" => player::op,
        "deop" => player::deop,
        "ride" => entities::ride,
        "summon" => entities::summon,
        "event" => entities::event,
        "loot" => entities::loot,
        "tag" => scoreboard::tag,
        "testfor" => scoreboard::testfor,
        "scoreboard" => scoreboard::scoreboard,
        "teleport" => teleport::teleport,
        "spreadplayers" => teleport::spreadplayers,
        // Monde
        "time" => world::time,
        "weather" => world::weather,
        "toggledownfall" => world::toggledownfall,
        "daylock" => world::daylock,
        "difficulty" => world::difficulty,
        "gamerule" => world::gamerule,
        "setworldspawn" => world::setworldspawn,
        "locate" => world::locate,
        "mobevent" => world::mobevent,
        "setblock" => blocks::setblock,
        "fill" => blocks::fill,
        "clone" => blocks::clone,
        "testforblock" => blocks::testforblock,
        "testforblocks" => blocks::testforblocks,
        "structure" => structure::structure,
        // Exécution
        "execute" => execute::execute,
        "function" => functions::function,
        "schedule" => functions::schedule,
        "tickingarea" => functions::tickingarea,
        "scriptevent" => functions::scriptevent,
        // Présentation
        "camera" => presentation::camera,
        "camerashake" => presentation::camerashake,
        "fog" => presentation::fog,
        "hud" => presentation::hud,
        "playanimation" => presentation::playanimation,
        "controlscheme" => presentation::controlscheme,
        "aimassist" => presentation::aimassist,
        "dialogue" => presentation::dialogue,
        "music" => presentation::music,
        "playsound" => presentation::playsound,
        "stopsound" => presentation::stopsound,
        "particle" => presentation::particle,
        "sendshowstoreoffer" => presentation::sendshowstoreoffer,
        // Serveur
        "editor-allowlist" => tools::editor_allowlist,
        "serveridentity" => tools::identity,
        "script" => tools::script,
        "reloadpacketlimitconfig" => tools::limits,
        "place" => place::place,
        "gametest" => tools::game_test,
        "stop" => server::stop,
        "save" => server::save,
        "reload" => server::reload,
        "reloadconfig" => server::reloadconfig,
        "setmaxplayers" => server::setmaxplayers,
        "allowlist" => server::allowlist,
        "permission" => server::permission,
        "transfer" => server::transfer,
        "changesetting" => server::changesetting,
        "wsserver" => server::wsserver,
        "packstack" => server::packstack,
        _ => return None,
    };
    Some(handler)
}

/// Tick de jeu : fonctions de `tick.json` puis programmations de `/schedule` arrivées à échéance,
/// exécutées depuis le point d'apparition du monde.
pub fn run_tick_functions(system: &ServerCommandSystem, rt: &mut dyn ServerCommandRuntime) {
    let spawn = super::context::spawn_feet(rt.world_spawn());
    let mut env = Env { system, rt };
    let tick_functions = env.rt.command_state().tick_functions.clone();
    for name in tick_functions {
        let origin = ExecOrigin::console(super::OriginKind::Console, spawn);
        let mut cx = CommandCx::new(origin);
        if functions::run_function(&mut env, &mut cx, &name).is_none() {
            tracing::warn!("tick.json : fonction {name} introuvable");
        }
    }
    functions::run_due(&mut env, spawn);
}

/// `/help` et `/?` : absents du catalogue que BDS envoie, traités à part comme chez BDS.
pub fn is_help(label: &str) -> bool {
    matches!(label, "help" | "?")
}

pub use chat::help;

// --- Cibles ---

/// Cibles d'un argument ; en cas d'échec, l'erreur rejoint la réponse et `None` est renvoyé.
pub fn targets(
    env: &Env<'_>,
    cx: &mut CommandCx,
    target: &TargetArg,
) -> Option<Vec<SelectorEntity>> {
    match targets::resolve_targets(&*env.rt, &cx.origin, target) {
        Ok(found) => Some(found),
        Err(error) => {
            cx.out.error(error.key, error.params);
            None
        }
    }
}

/// Cibles d'un argument nommé ; absent, l'exécutant (`@s`).
pub fn targets_or_self(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    name: &str,
) -> Option<Vec<SelectorEntity>> {
    match parsed.target(name) {
        Some(target) => targets(env, cx, target),
        None => match self_entity(env, cx) {
            Some(entity) => Some(vec![entity]),
            None => {
                cx.out.error("commands.generic.noTargetMatch", Vec::new());
                None
            }
        },
    }
}

/// Le sélecteur ne peut viser aucun joueur : `type=` d'une autre entité, ou `type=!player`.
pub fn excludes_players(target: &TargetArg) -> bool {
    let TargetArg::Selector(selector) = target else {
        return false;
    };
    selector.types.iter().any(|t| {
        let is_player = mc_rs_command::normalize_type(&t.value) == "minecraft:player";
        is_player == t.negated
    })
}

/// Joueurs visés : une entité qui n'est pas un joueur donne `commands.generic.targetNotPlayer`,
/// et aussi, avant toute recherche, un sélecteur qui exclut les joueurs (`@e[type=wolf]` sans loup,
/// relevé sur BDS).
pub fn players(
    env: &Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    name: &str,
) -> Option<Vec<SelectorEntity>> {
    if parsed.target(name).is_some_and(excludes_players) {
        cx.out.error("commands.generic.targetNotPlayer", Vec::new());
        return None;
    }
    let found = targets_or_self(env, cx, parsed, name)?;
    if found.iter().any(|e| !e.is_player) {
        cx.out.error("commands.generic.targetNotPlayer", Vec::new());
        return None;
    }
    Some(found)
}

/// L'exécutant, s'il est une entité.
pub fn self_entity(env: &Env<'_>, cx: &CommandCx) -> Option<SelectorEntity> {
    let id = cx.origin.executor?;
    env.rt.selector_entities().into_iter().find(|e| e.id == id)
}

/// Adresse réseau d'un joueur visé.
pub fn addr_of(env: &Env<'_>, entity: &SelectorEntity) -> Option<SocketAddr> {
    if !entity.is_player {
        return None;
    }
    env.rt.player_addr_by_entity(entity.id)
}

pub fn name_of(entity: &SelectorEntity) -> String {
    targets::display_name(entity)
}

pub fn names_of(entities: &[SelectorEntity]) -> String {
    targets::join_names(entities)
}

/// Origine d'exécution d'une entité (`/execute as`, `/execute at`).
pub fn origin_of(env: &Env<'_>, base: &ExecOrigin, entity: &SelectorEntity) -> ExecOrigin {
    let addr = addr_of(env, entity);
    ExecOrigin {
        kind: base.kind,
        executor: Some(entity.id),
        executor_addr: addr,
        executor_is_player: entity.is_player,
        name: name_of(entity),
        position: [
            entity.position[0] as f64,
            entity.position[1] as f64,
            entity.position[2] as f64,
        ],
        rotation: entity.rotation,
        dimension: entity.dimension,
        anchor_eyes: base.anchor_eyes,
        eyes_anchor: if entity.is_player {
            crate::commands::context::PLAYER_EYES_ANCHOR
        } else {
            mob_eye_height(entity)
        },
        initiator: base.initiator,
        is_op: base.is_op,
        permission_level: base.permission_level,
    }
}

/// Eye height of an entity that is not a player: 0.9 of its height (BDS 1.26.70.3: 1.78 for an armor stand, suite
/// `commandes-execute`).
// shortcut: only the armor stand is measured; measure another mob when a command aims at the eyes of one.
pub fn mob_eye_height(entity: &SelectorEntity) -> f64 {
    f64::from(entity.size[1]) * 0.9
}

// --- Messages ---

/// Nombre à deux décimales, comme les réponses de BDS (`1.50`).
pub fn fmt2(value: f64) -> String {
    format!("{value:.2}")
}

/// `{"rawtext":[{"translate":key,"with":{"rawtext":[{"text":…}]}}]}` suivi d'un saut de ligne, comme
/// les messages de BDS aux joueurs visés.
pub fn rawtext_translate(key: &str, params: &[String]) -> String {
    let value = serde_json::json!({"rawtext": [translation(key, params)]});
    format!("{value}\n")
}

pub(super) fn translation(key: &str, params: &[String]) -> serde_json::Value {
    // Sans paramètre, BDS écrit `"with":{"rawtext":null}` (relevé sur `/daylock`).
    let with = if params.is_empty() {
        serde_json::json!({ "rawtext": null })
    } else {
        serde_json::json!({
            "rawtext": params.iter().map(|p| serde_json::json!({"text": p})).collect::<Vec<_>>()
        })
    };
    serde_json::json!({"translate": key, "with": with})
}

/// Paquet Text (gophertunnel `packet/text.go`) : catégorie déduite du type.
pub fn encode_text(text_type: u8, source: &str, message: &str, xuid: &str) -> Vec<u8> {
    let mut w = ProtoWriter::with_capacity(message.len() + 32);
    w.write_bool(false);
    let category = match text_type {
        1 | 7 | 8 => 1,
        0 | 5 | 6 | 9..=11 => 0,
        _ => 2,
    };
    w.write_u8(category);
    w.write_u8(text_type);
    if category == 1 {
        w.write_string(source);
    }
    w.write_string(message);
    if category == 2 {
        // Paramètres (aucun), puis « Queue? » ajouté en 2259 (schéma `MessageAndParams.json`).
        w.write_var_u32(0);
        w.write_bool(false);
    }
    w.write_string(xuid);
    w.write_string("");
    w.write_bool(false);
    w.into_bytes()
}

pub mod text_type {
    pub const RAW: u8 = 0;
    pub const CHAT: u8 = 1;
    pub const WHISPER: u8 = 7;
    pub const ANNOUNCEMENT: u8 = 8;
    pub const OBJECT_WHISPER: u8 = 9;
    pub const OBJECT: u8 = 10;
}

/// Message traduit envoyé à un joueur (type `Object`, comme `commands.tp.successVictim`).
pub fn notify(env: &mut Env<'_>, addr: SocketAddr, key: &str, params: &[String]) {
    let payload = encode_text(text_type::OBJECT, "", &rawtext_translate(key, params), "");
    env.rt
        .send_packet(addr, mc_rs_proto::packets::packet_id::TEXT, &payload);
}

// --- Divers ---

/// Cause de dégâts de `/damage` → cause du serveur.
pub fn damage_cause(cause: &str) -> crate::event::entity::DamageCause {
    use crate::event::entity::DamageCause as C;
    match cause {
        "contact" => C::Contact,
        "entity_attack" | "entity_explosion_attack" | "ram_attack" => C::EntityAttack,
        "mace_smash" => C::MaceSmash,
        "projectile" => C::Projectile,
        "suffocation" => C::Suffocation,
        "fall" | "fly_into_wall" | "stalactite" | "stalagmite" => C::Fall,
        "fire" => C::Fire,
        "fire_tick" | "soul_campfire" | "campfire" => C::FireTick,
        "lava" | "magma" => C::Lava,
        "drowning" => C::Drowning,
        "block_explosion" => C::BlockExplosion,
        "entity_explosion" => C::EntityExplosion,
        "void" => C::Void,
        "suicide" | "self_destruct" => C::Suicide,
        "magic" | "wither" | "sonic_boom" => C::Magic,
        "lightning" => C::Lightning,
        "starve" => C::Starvation,
        _ => C::Custom,
    }
}

/// Pose le nom affiché d'une entité (métadonnée 4, `NAMETAG`).
pub fn set_name_tag(metadata: &mut Vec<(u32, u32, MetadataValue)>, name: &str) {
    metadata.retain(|(key, _, _)| *key != 4);
    metadata.push((4, 4, MetadataValue::String(name.to_string())));
}

/// Coordonnées d'un argument résolues depuis l'origine (`~` depuis l'ancrage, `^` locales).
pub fn position(cx: &CommandCx, parsed: &ParsedCommand, name: &str) -> Option<[f64; 3]> {
    parsed
        .coords(name)
        .map(|c| c.resolve(cx.origin.anchor_position(), cx.origin.rotation))
}

/// Like [`position`], an absolute integer x or z aiming at the middle of the block (`12` → `12.5`), the rule of
/// floating point positions in commands (`/tp`, `/summon`, `/camera`).
pub fn centered_position(cx: &CommandCx, parsed: &ParsedCommand, name: &str) -> Option<[f64; 3]> {
    parsed
        .coords(name)
        .map(|c| c.resolve_centered(cx.origin.anchor_position(), cx.origin.rotation))
}

/// Bloc visé par un argument (coordonnées entières).
pub fn block_position(cx: &CommandCx, parsed: &ParsedCommand, name: &str) -> Option<[i32; 3]> {
    parsed
        .coords(name)
        .map(|c| c.resolve_block(cx.origin.anchor_position(), cx.origin.rotation))
}
