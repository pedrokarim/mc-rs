//! Commandes du serveur (niveaux 2 à 4, réservées à la console et aux opérateurs) : `/stop`, `/save`,
//! `/reload`, `/reloadconfig`, `/setmaxplayers`, `/allowlist`, `/permission`, `/transfer`,
//! `/changesetting`, `/wsserver`, et `/packstack` (ouverte à tous).
//!
//! BDS refuse ces commandes au joueur (`commands.generic.error.permissions`) : leurs réponses n'ont pas
//! pu être relevées depuis un client. Les clés employées sont celles des textes de BDS pour chaque cas.

use mc_rs_command::ParsedCommand;

use super::world::difficulty_level;
use super::Env;
use crate::commands::context::CommandCx;

/// `/stop`.
pub fn stop(env: &mut Env<'_>, cx: &mut CommandCx, _parsed: &ParsedCommand) {
    cx.out.success("commands.stop.start", Vec::new());
    cx.out.count(1);
    env.rt.stop_server();
}

/// `/save hold|query|resume` : `hold` écrit le monde et suspend les sauvegardes automatiques,
/// `resume` les relance.
pub fn save(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    match parsed.enum_value("mode").unwrap_or_default() {
        "hold" => {
            if !env.rt.auto_save_enabled() {
                cx.out.error("commands.save-off.alreadyOff", Vec::new());
                return;
            }
            if let Err(error) = env.rt.save_world() {
                cx.out.error("commands.save.failed", vec![error]);
                return;
            }
            env.rt.set_auto_save(false);
            cx.out.success("commands.save.start", Vec::new());
        }
        "query" => {
            if env.rt.auto_save_enabled() {
                cx.out.error("commands.save-on.notDone", Vec::new());
                return;
            }
            cx.out.success("commands.save-all.success", Vec::new());
            // shortcut: BDS liste ensuite les fichiers du monde et leur taille, non relevé (réponse de console), à faire avec une capture de la console de BDS.
        }
        _ => {
            if env.rt.auto_save_enabled() {
                cx.out.error("commands.save-on.alreadyOn", Vec::new());
                return;
            }
            env.rt.set_auto_save(true);
            cx.out.success("commands.save-on.success", Vec::new());
        }
    }
    cx.out.count(1);
}

/// `/reload` : relit fonctions et structures des packs ; `/reload all` relit aussi `server.toml`.
pub fn reload(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let functions = env.rt.command_state().reload_packs();
    tracing::info!("/reload : {functions} fonctions chargées");
    if parsed.has("all") {
        if let Err(error) = env.rt.reload_config() {
            tracing::warn!("/reload all : server.toml non relu : {error}");
            cx.out.error("commands.reload.error", Vec::new());
            return;
        }
    }
    cx.out.success("commands.reload.success", Vec::new());
    cx.out.count(1);
}

/// `/reloadconfig` : relit opérateurs, liste blanche et bannissements (`server-state.json`).
pub fn reloadconfig(env: &mut Env<'_>, cx: &mut CommandCx, _parsed: &ParsedCommand) {
    match env.rt.reload_server_state() {
        Ok(()) => {
            cx.out.success(
                "commands.reloadconfig.success",
                vec![crate::server_state::STATE_FILE.to_string()],
            );
            cx.out.count(1);
        }
        Err(error) => {
            tracing::warn!("/reloadconfig : {error}");
            cx.out.error("commands.reload.error", Vec::new());
        }
    }
}

/// Connexions maximales acceptées par `/setmaxplayers`.
// shortcut: borne haute de BDS non relevée (réponse de console), 1000 en attendant une capture de la console de BDS.
const MAX_CONNECTIONS: i32 = 1000;

/// `/setmaxplayers <nombre>` : borné entre le nombre de joueurs connectés et `MAX_CONNECTIONS`.
pub fn setmaxplayers(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let wanted = parsed.int("maxPlayers").unwrap_or(0);
    let online = env.rt.online_players() as i32;
    let value = wanted.clamp(online.max(1), MAX_CONNECTIONS);
    env.rt.set_max_players(value as u32);
    cx.out
        .success("commands.setmaxplayers.success", vec![value.to_string()]);
    if wanted < value {
        cx.out
            .success("commands.setmaxplayers.success.lowerbound", Vec::new());
    } else if wanted > value {
        cx.out
            .success("commands.setmaxplayers.success.upperbound", Vec::new());
    }
    cx.out.count(1);
}

/// `/allowlist add|remove|on|off|list|reload [nom]`.
pub fn allowlist(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let name = parsed.text("name").unwrap_or_default().to_string();
    // La liste garde les noms sans casse (`normalize_name`) : `Steve` et `steve` sont le même joueur.
    let listed = env
        .rt
        .whitelist_entries()
        .contains(&crate::server_state::normalize_name(&name));
    match parsed.enum_value("action").unwrap_or_default() {
        "add" => {
            if name.is_empty() || listed {
                cx.out.error("commands.allowlist.add.failed", vec![name]);
                return;
            }
            env.rt.whitelist_add(&name);
            cx.out.success("commands.allowlist.add.success", vec![name]);
        }
        "remove" => {
            if !listed {
                cx.out.error("commands.allowlist.remove.failed", vec![name]);
                return;
            }
            env.rt.whitelist_remove(&name);
            cx.out
                .success("commands.allowlist.remove.success", vec![name]);
        }
        "on" => {
            // Sans authentification Xbox, BDS 1.26.70.3 refuse d'activer la liste, par ce message à sa console
            // (harnais `administration/allowlist-activee`).
            if !env.rt.online_mode() {
                cx.out.error(
                    "Using an allowlist without online authentication can be dangerous and is not allowed.",
                    Vec::new(),
                );
                return;
            }
            env.rt.set_whitelist_enabled(true);
            cx.out.success("commands.allowlist.enabled", Vec::new());
        }
        "off" => {
            env.rt.set_whitelist_enabled(false);
            cx.out.success("commands.allowlist.disabled", Vec::new());
        }
        "reload" => {
            if let Err(error) = env.rt.reload_server_state() {
                tracing::warn!("/allowlist reload : {error}");
                cx.out.error("commands.reload.error", Vec::new());
                return;
            }
            cx.out.success("commands.allowlist.reloaded", Vec::new());
        }
        _ => {
            let entries = env.rt.whitelist_entries();
            cx.out.success(
                "commands.allowlist.list",
                vec![entries.len().to_string(), entries.len().to_string()],
            );
            cx.out.success(entries.join(", "), Vec::new());
        }
    }
    cx.out.count(1);
}

/// `/permission list|reload` et `/permission set <joueur> visitor|member|operator`.
pub fn permission(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    match parsed.enum_value("action").unwrap_or_default() {
        "reload" => {
            if let Err(error) = env.rt.reload_server_state() {
                tracing::warn!("/permission reload : {error}");
                cx.out.error("commands.reload.error", Vec::new());
                return;
            }
            cx.out.success("commands.permissions.reloaded", Vec::new());
        }
        "set" => {
            let Some(found) = super::players(env, cx, parsed, "player") else {
                return;
            };
            let level = parsed
                .enum_value("permission")
                .unwrap_or("member")
                .to_string();
            for player in &found {
                let name = super::name_of(player);
                // shortcut: `visitor` et `member` retirent tous deux les droits d'opérateur (mc-rs ne distingue pas encore le visiteur), à faire avec les niveaux de permission des joueurs.
                if level == "operator" {
                    env.rt.op(&name);
                } else {
                    env.rt.deop(&name);
                }
                cx.out.success(
                    "commands.permissions.set.success",
                    vec![level.clone(), name],
                );
            }
            env.rt.sync_available_commands_for_all();
        }
        _ => {
            // shortcut: BDS affiche la liste des permissions sous un format de console non relevé, ici les opérateurs séparés par des virgules ; à refaire avec une capture de la console de BDS.
            cx.out.success(env.rt.list_ops().join(", "), Vec::new());
        }
    }
    cx.out.count(1);
}

/// `/transfer <joueur> <serveur> [port]`.
pub fn transfer(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let player = parsed.text("pfidOrMSA").unwrap_or_default().to_string();
    let host = parsed.text("server").unwrap_or_default().to_string();
    let port = parsed.int("port").unwrap_or(19132);
    let Ok(port) = u16::try_from(port) else {
        cx.out
            .error("commands.transferserver.invalid.port", Vec::new());
        return;
    };
    let addr = env
        .rt
        .selector_entities()
        .into_iter()
        .filter(|e| e.is_player)
        .find(|e| {
            e.name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(&player))
        })
        .and_then(|e| env.rt.player_addr_by_entity(e.id));
    let Some(addr) = addr else {
        cx.out.error("commands.generic.noTargetMatch", Vec::new());
        return;
    };
    env.rt.transfer(addr, &host, port);
    cx.out
        .success("commands.transferserver.successful", Vec::new());
    cx.out.count(1);
}

/// `/changesetting allow-cheats <bool>` et `/changesetting difficulty <niveau>`.
pub fn changesetting(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    match parsed.enum_value("setting").unwrap_or_default() {
        "difficulty" => {
            let level = difficulty_level(parsed, "value");
            if !(0..=3).contains(&level) {
                cx.out.error("commands.difficulty.usage", Vec::new());
                return;
            }
            env.rt.set_difficulty(level);
        }
        _ => {
            // shortcut: mc-rs n'a pas de réglage « allow-cheats » (les commandes suivent les niveaux de permission), la valeur est acceptée sans effet ; à brancher si le serveur gère un jour ce réglage.
            tracing::info!(
                "/changesetting allow-cheats {} : sans effet sur mc-rs",
                parsed.text("value").unwrap_or_default()
            );
        }
    }
    cx.out.count(1);
}

/// `/wsserver <adresse>` : mc-rs n'ouvre pas de connexion WebSocket sortante.
pub fn wsserver(_env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let uri = parsed.text("serverUri").unwrap_or_default().to_string();
    let valid = (uri.starts_with("ws://") || uri.starts_with("wss://")) && uri.len() > 6;
    if !valid {
        cx.out.error("commands.wsserver.invalid.url", Vec::new());
        return;
    }
    cx.out
        .error("commands.wsserver.request.failed.disabled", Vec::new());
}

/// `/packstack server|client [verbose] [exclude-vanilla]` : packs de comportement (pile du serveur)
/// ou de ressources (pile du client), en texte brut comme BDS, une réussite par pack.
pub fn packstack(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let client = parsed.enum_value("stackType") == Some("client");
    let verbose = parsed.has("verbose");
    let state = env.rt.command_state();
    // mc-rs ne charge pas de pack vanilla : `exclude-vanilla` ne retire rien.
    let packs = if client {
        state.resource_packs.clone()
    } else {
        state.behavior_packs()
    };
    if packs.is_empty() {
        cx.out.success("No packs found", Vec::new());
        cx.out.count(1);
        return;
    }
    // shortcut: libellé du type des packs de ressources non relevé (BDS n'en avait pas), « Resources » d'après le type de module du manifeste, à vérifier avec un pack de ressources sur BDS.
    let kind = if client { "Resources" } else { "Behavior" };
    for pack in &packs {
        let line = if verbose {
            format!(
                "Pack Name: {}\n  UUID: {}\n  Type: {kind}\n  Version: {}\n\n",
                pack.name, pack.uuid, pack.version
            )
        } else {
            format!("{} ({})\n", pack.name, pack.version)
        };
        cx.out.success(line, Vec::new());
    }
    cx.out.count(packs.len() as u32);
}
