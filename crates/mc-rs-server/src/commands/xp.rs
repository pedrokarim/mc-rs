//! Port de PMMP `src/command/defaults/XpCommand.php` : `/xp <points> [joueur]` et `/xp <niveaux>L [joueur]`,
//! réponses `commands.xp.success`, `commands.xp.success.levels`, `commands.xp.success.negative.levels` et
//! `commands.xp.failure.widthdrawXp` (les mêmes que BDS 1.26.66.1).

use mc_rs_command::{
    param, translated, usage, CommandDefinition, CommandDispatchError, CommandInvocation,
    CommandOverload, ParamType, PermissionDefault, PermissionRegistry,
};

use super::{register_command, resolve_player_targets, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut xp = CommandDefinition::new("xp", "Adds or removes player experience.");
    xp.usage = "/xp <amount> [player] OR /xp <amount>L [player]".into();
    xp.permissions = vec!["server.command.xp".into()];
    xp.overloads.push(CommandOverload {
        parameters: vec![
            param("amount", ParamType::Int, false),
            param("player", ParamType::Target, true),
        ],
    });
    // Niveaux : « 3L ». shortcut: annoncé en chaîne faute de paramètre à suffixe (vanilla `<amount: int>L`),
    // à reprendre quand mc-rs-command saura décrire un suffixe dans AvailableCommands.
    xp.overloads.push(CommandOverload {
        parameters: vec![
            param("levels", ParamType::String, false),
            param("player", ParamType::Target, true),
        ],
    });
    register_command(
        permissions,
        map,
        xp,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            let Some(amount) = invocation.arg(0) else {
                return usage("Usage: /xp <amount> [player] OR /xp <amount>L [player]");
            };
            let target = resolve_player_targets(runtime, invocation.arg(1), false)?[0];
            let name = runtime.player_name(target).unwrap_or_default();

            if let Some(levels) = amount
                .strip_suffix('L')
                .or_else(|| amount.strip_suffix('l'))
            {
                let levels: i32 = levels.parse().map_err(|_| {
                    CommandDispatchError::Message(format!("Invalid amount: {amount}"))
                })?;
                runtime
                    .add_player_xp_levels(target, levels)
                    .map_err(CommandDispatchError::Message)?;
                if levels >= 0 {
                    runtime
                        .send_output("commands.xp.success.levels", vec![levels.to_string(), name]);
                } else {
                    runtime.send_output(
                        "commands.xp.success.negative.levels",
                        vec![levels.unsigned_abs().to_string(), name],
                    );
                }
                return Ok(());
            }

            let points: i32 = amount
                .parse()
                .map_err(|_| CommandDispatchError::Message(format!("Invalid amount: {amount}")))?;
            if points < 0 {
                return translated("commands.xp.failure.widthdrawXp", Vec::new());
            }
            runtime
                .add_player_xp(target, points)
                .map_err(CommandDispatchError::Message)?;
            runtime.send_output("commands.xp.success", vec![points.to_string(), name]);
            Ok(())
        },
    );
}
