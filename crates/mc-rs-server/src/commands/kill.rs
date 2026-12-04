//! Port de PMMP `src/command/defaults/KillCommand.php` — voir
//! .reference/PocketMine-MP/src/command/defaults/ pour la sémantique vanilla.

use mc_rs_command::{
    message, param, CommandDefinition, CommandDispatchError, CommandInvocation, CommandOverload,
    ParamType, PermissionDefault, PermissionRegistry,
};

use super::{register_command, resolve_entity_targets, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut kill = CommandDefinition::new("kill", "Kill players or remove entities");
    kill.usage = "/kill [target]".into();
    kill.permissions = vec!["server.command.kill".into()];
    kill.overloads.push(CommandOverload {
        parameters: vec![param("target", ParamType::Target, true)],
    });
    register_command(
        permissions,
        map,
        kill,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            let Some(token) = invocation.arg(0) else {
                if !runtime.sender_is_player() {
                    return message("Console must specify a target. Usage: /kill <target>");
                }
                let sender = runtime.sender_addr().ok_or_else(|| {
                    CommandDispatchError::Message(
                        "This command requires an in-game sender.".to_string(),
                    )
                })?;
                let name = runtime.player_name(sender).unwrap_or_default();
                runtime.kill_player(sender);
                runtime.send_output("commands.kill.successful", vec![name]);
                return Ok(());
            };
            // Noms pour la réponse de BDS (`commands.kill.successful`, « Pig ») : nom du joueur, nom anglais
            // du type pour un mob ou un item.
            let names: std::collections::HashMap<u64, String> = runtime
                .selector_entities()
                .into_iter()
                .map(|e| {
                    let name = if e.entity_type == "player" {
                        e.name.unwrap_or_default()
                    } else {
                        crate::command_output::entity_name(&e.entity_type)
                    };
                    (e.id, name)
                })
                .collect();
            let targets = resolve_entity_targets(runtime, token)?;
            let mut killed = Vec::with_capacity(targets.len());
            for (entity_id, player_addr) in targets {
                if let Some(addr) = player_addr {
                    runtime.kill_player(addr);
                } else {
                    runtime
                        .remove_entity(entity_id)
                        .map_err(CommandDispatchError::Message)?;
                }
                killed.push(names.get(&entity_id).cloned().unwrap_or_default());
            }
            // shortcut: un seul nom relevé sur BDS (un cochon) ; pour plusieurs cibles les noms sont joints
            // par des virgules, à vérifier sur BDS avec un /kill qui touche plusieurs entités.
            runtime.send_output("commands.kill.successful", vec![killed.join(", ")]);
            Ok(())
        },
    );
}
