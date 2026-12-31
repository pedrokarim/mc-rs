//! Exécution d'une ligne de commande : recherche de la commande, contrôle de permission, analyse
//! d'après le catalogue vanilla, appel du gestionnaire, réponse au format de BDS.
//!
//! Les commandes vanilla passent par l'analyseur typé (`mc_rs_command::parse`). Les commandes propres
//! à mc-rs et celles des plugins gardent leurs arguments en texte libre (`legacy.rs`) ; un plugin qui
//! déclare une commande portant le nom d'une commande vanilla la remplace, comme dans PocketMine-MP.

use mc_rs_command::{parse_command, ParseValidator, ParsedCommand};

use super::catalog;
use super::context::{CommandCx, MAX_COMMAND_DEPTH};
use super::vanilla::{self, Env};
use super::{ServerCommandRuntime, ServerCommandSystem};

/// Drapeau `NotCheat` des commandes du catalogue de BDS (`AvailableCommands`) : commande permise sans triche.
const COMMAND_FLAG_NOT_CHEAT: u16 = 0x80;

/// Types d'entités connus, pour `type=` des sélecteurs : ceux de l'énumération `EntityType` du
/// catalogue (entités invocables), plus toute entité de la liste envoyée au client
/// (AvailableActorIdentifiers). BDS accepte ainsi `type=player` et `type=item`, que `/summon`
/// refuse.
///
/// `system`: commands of mc-rs and of the plugins, which `/execute … run` takes too.
struct Names<'a> {
    system: Option<&'a ServerCommandSystem>,
}

/// Identifiants de `data/entity_identifiers.nbt` (NBT réseau, liste `idlist` de composés `id`).
static ACTOR_IDENTIFIERS: std::sync::LazyLock<std::collections::HashSet<String>> =
    std::sync::LazyLock::new(|| {
        let mut bytes: &[u8] = include_bytes!("../../data/entity_identifiers.nbt");
        let root = mc_rs_nbt::read_nbt_network(&mut bytes).expect("entity_identifiers.nbt valide");
        root.compound
            .get("idlist")
            .and_then(|list| list.as_list())
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry.as_compound()?.get("id")?.as_string())
            .map(str::to_owned)
            .collect()
    });

/// Propriétés des entités vanilla (`description.properties` des entités de bedrock-samples
/// v1.26.60.5) : `has_property` refuse les autres noms, comme BDS.
// shortcut: propriétés des entités des packs de comportement non lues, à ajouter quand mc-rs chargera les entités des packs.
const VANILLA_ENTITY_PROPERTIES: &[&str] = &[
    "minecraft:chest_interaction",
    "minecraft:climate_variant",
    "minecraft:has_flower",
    "minecraft:has_increased_max_health",
    "minecraft:has_rider_mounted",
    "minecraft:is_armorable",
    "minecraft:is_becoming_statue",
    "minecraft:is_playing_idle_ground_sound",
    "minecraft:is_waxed",
    "minecraft:oxidation_level",
    "minecraft:sound_variant",
    "minecraft:sulfur_cube_archetype",
    "minecraft:was_upgraded_to_1_21_100",
];

impl ParseValidator for Names<'_> {
    fn uses_catalog(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        let handled = catalog::vanilla()
            .command(&name)
            .is_some_and(|command| vanilla::handler(&command.name).is_some());
        self.system.is_none_or(|system| {
            system.map.command_owner(&name).is_none()
                && (handled || system.map.definition(&name).is_none())
        })
    }

    fn is_command(&self, name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        catalog::vanilla().command(&name).is_some()
            || vanilla::is_help(&name)
            || self.system.is_none_or(|system| {
                system.map.command_owner(&name).is_some() || system.map.definition(&name).is_some()
            })
    }

    fn is_entity_property(&self, name: &str) -> bool {
        VANILLA_ENTITY_PROPERTIES.contains(&name)
    }

    fn is_entity_type(&self, name: &str) -> bool {
        if ACTOR_IDENTIFIERS.contains(name) {
            return true;
        }
        let catalog = catalog::vanilla();
        catalog
            .enum_index("EntityType")
            .is_none_or(|index| catalog.match_enum(index, name).is_some())
    }
}

/// Analyse une ligne vanilla (sans `/`).
pub fn parse_vanilla(line: &str) -> Result<ParsedCommand, mc_rs_command::ParseError> {
    parse_command(catalog::vanilla(), line, &Names { system: None })
}

/// [`parse_vanilla`], the command after `run` looked up in the catalogue and in the command map.
fn parse_known(
    system: &ServerCommandSystem,
    line: &str,
) -> Result<ParsedCommand, mc_rs_command::ParseError> {
    let names = Names {
        system: Some(system),
    };
    parse_command(catalog::vanilla(), line, &names)
}

/// Exécute une ligne dans le contexte donné ; la réponse s'ajoute à `cx.out`.
pub fn run_line(
    system: &ServerCommandSystem,
    runtime: &mut dyn ServerCommandRuntime,
    cx: &mut CommandCx,
    line: &str,
) {
    let line = line.trim();
    let line = line.strip_prefix('/').unwrap_or(line).trim_start();
    if line.is_empty() {
        return;
    }
    if cx.depth > MAX_COMMAND_DEPTH {
        cx.out.error("commands.generic.exception", Vec::new());
        return;
    }
    let label = line
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();

    // A block has no console or plugin authority, including through an alias.
    if cx.origin.kind == super::OriginKind::Block
        && (system.map.command_owner(&label).is_some()
            || !matches!(
                label.as_str(),
                "setblock"
                    | "fill"
                    | "clone"
                    | "testforblock"
                    | "testforblocks"
                    | "testfor"
                    | "say"
                    | "tellraw"
                    | "title"
                    | "titleraw"
                    | "playsound"
                    | "particle"
                    | "give"
                    | "effect"
                    | "scoreboard"
                    | "time"
                    | "weather"
                    | "summon"
                    | "tp"
                    | "teleport"
            ))
    {
        cx.out
            .error("commands.generic.error.permissions", vec![label]);
        return;
    }
    if vanilla::is_help(&label) && system.map.command_owner(&label).is_none() {
        let mut env = Env {
            system,
            rt: runtime,
        };
        vanilla::help(&mut env, cx, line);
        return;
    }

    let catalog = catalog::vanilla();
    let vanilla_command = catalog.command(&label);
    let plugin_override = system.map.command_owner(&label).is_some();
    let legacy_known = system.map.definition(&label).is_some();
    let handler = vanilla_command.and_then(|c| vanilla::handler(&c.name));

    if plugin_override
        || (legacy_known && handler.is_none())
        || (vanilla_command.is_none() && legacy_known)
    {
        run_legacy(system, runtime, cx, line);
        return;
    }

    let Some(command) = vanilla_command else {
        // Commande inconnue : erreur de syntaxe sur le nom, comme BDS.
        if let Err(error) = parse_vanilla(line) {
            let (key, params) = error.key_params();
            cx.out.error(key, params);
        }
        return;
    };

    if command.permission_level > cx.origin.permission_level {
        // Permission refusée, au membre comme à l'opérateur (BDS 1.26.70.3 : membre face à `/time`, harnais
        // `administration/commande-sans-droit` ; opérateur face à `/setmaxplayers`).
        cx.out.error(
            "commands.generic.error.permissions",
            vec![command.name.clone()],
        );
        return;
    }

    // Triches interdites (`allow_cheats = false`) : un joueur n'a que les commandes que le catalogue de BDS
    // marque `NotCheat` ; les autres répondent `commands.generic.disabled`, comme BDS 1.26.70.3 face à `/give`
    // (harnais `sans-triche/commande-de-triche`). La console garde toutes les commandes.
    if !cx.origin.is_console()
        && !runtime.cheats_allowed()
        && command.flags & COMMAND_FLAG_NOT_CHEAT == 0
    {
        cx.out.error("commands.generic.disabled", Vec::new());
        return;
    }

    let parsed = match parse_known(system, line) {
        Ok(parsed) => parsed,
        Err(error) => {
            let (key, params) = error.key_params();
            cx.out.error(key, params);
            return;
        }
    };

    cx.command_name.get_or_insert_with(|| command.name.clone());
    match handler {
        Some(handler) => {
            let mut env = Env {
                system,
                rt: runtime,
            };
            handler(&mut env, cx, &parsed);
        }
        None => cx.out.error("commands.generic.notimplemented", Vec::new()),
    }
}

/// Commande à arguments libres : elle répond elle-même à l'expéditeur ; une erreur rejoint la réponse.
fn run_legacy(
    system: &ServerCommandSystem,
    runtime: &mut dyn ServerCommandRuntime,
    cx: &mut CommandCx,
    line: &str,
) {
    let label = line.split_whitespace().next().unwrap_or_default();
    cx.command_name
        .get_or_insert_with(|| label.to_ascii_lowercase());
    match system.map.dispatch(runtime, line) {
        Ok(()) => cx.out.count(1),
        Err(error) => cx.out.error(error.to_string(), Vec::new()),
    }
}
