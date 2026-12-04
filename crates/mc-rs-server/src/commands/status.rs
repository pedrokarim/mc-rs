//! Port de PMMP `src/command/defaults/StatusCommand.php` — voir
//! .reference/PocketMine-MP/src/command/defaults/ pour la sémantique vanilla.

use mc_rs_command::{CommandDefinition, PermissionDefault, PermissionRegistry};

use super::{register_command, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut status = CommandDefinition::new("status", "Show basic server status");
    status.usage = "/status".into();
    status.permissions = vec!["server.command.status".into()];
    register_command(
        permissions,
        map,
        status,
        PermissionDefault::True,
        |runtime: &mut dyn ServerCommandRuntime, _| {
            // Durée de fonctionnement, TPS actuel et moyen avec la charge (`crate::timings`).
            let lines = crate::timings::get().status_lines();
            for line in lines {
                runtime.send_feedback(&line);
            }
            runtime.send_feedback(&format!(
                "{} | players={}/{} | difficulty={} | defaultGamemode={} | autoSave={}",
                runtime.server_motd(),
                runtime.online_players(),
                runtime.max_players(),
                runtime.current_difficulty(),
                runtime.current_default_gamemode(),
                runtime.auto_save_enabled()
            ));
            if let Some((chunks, entities)) = runtime.world_load() {
                runtime.send_feedback(&format!(
                    "§6Monde « {} » : §c{chunks}§6 chunks, §c{entities}§6 entités",
                    runtime.world_name()
                ));
            }
            Ok(())
        },
    );
}
