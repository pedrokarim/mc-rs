//! Port de PMMP `src/command/defaults/ClearCommand.php` — voir
//! .reference/PocketMine-MP/src/command/defaults/ pour la sémantique vanilla.

use mc_rs_command::{
    message, param, CommandDefinition, CommandInvocation, CommandOverload, ParamType,
    PermissionDefault, PermissionRegistry,
};

use super::{register_command, resolve_player_targets, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut clear = CommandDefinition::new("clear", "Clear player inventories");
    clear.usage = "/clear [target]".into();
    clear.permissions = vec!["server.command.clear".into()];
    clear.overloads.push(CommandOverload {
        parameters: vec![param("target", ParamType::Target, true)],
    });
    register_command(
        permissions,
        map,
        clear,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            if invocation.arg(0).is_none() && !runtime.sender_is_player() {
                return message("Console must specify a player target. Usage: /clear <target>");
            }
            let targets = resolve_player_targets(runtime, invocation.arg(0), true)?;
            // Réponses de BDS : `commands.clear.success` (joueur, items retirés), ou
            // `commands.clear.failure.no.items` pour un inventaire déjà vide.
            for target in targets {
                let removed = runtime.clear_inventory(target);
                let name = runtime.player_name(target).unwrap_or_default();
                if removed == 0 {
                    return mc_rs_command::translated(
                        "commands.clear.failure.no.items",
                        vec![name],
                    );
                }
                runtime.send_output("commands.clear.success", vec![name, removed.to_string()]);
            }
            Ok(())
        },
    );
}
