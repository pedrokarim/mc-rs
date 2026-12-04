//! Port de PMMP `src/command/defaults/TimeCommand.php` — voir
//! .reference/PocketMine-MP/src/command/defaults/ pour la sémantique vanilla.

use mc_rs_command::{
    hard_enum_param, param, translated, usage, CommandDefinition, CommandInvocation,
    CommandOverload, ParamType, PermissionDefault, PermissionRegistry,
};

use crate::world_clock::OVERWORLD_CLOCK;

use super::{parse_time_value, register_command, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut time = CommandDefinition::new("time", "Control world time");
    time.usage = "/time <set|add|query> [value]".into();
    time.permissions = vec!["server.command.time".into()];
    // Hard enum (restrictif) : set+keyword affiche un dropdown (day/noon/…).
    time.overloads.push(CommandOverload {
        parameters: vec![
            hard_enum_param("action", "time_set_action", &["set"], false),
            hard_enum_param(
                "value",
                "time_value",
                &[
                    "day", "noon", "midday", "sunset", "dusk", "night", "midnight", "sunrise",
                ],
                false,
            ),
        ],
    });
    // Overload générique : set/add/query avec une valeur numérique optionnelle.
    time.overloads.push(CommandOverload {
        parameters: vec![
            hard_enum_param("action", "time_action", &["set", "add", "query"], false),
            param("ticks", ParamType::Int, true),
        ],
    });
    register_command(
        permissions,
        map,
        time,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            let Some(action) = invocation.arg(0) else {
                return usage("Usage: /time <set|add|query> [value]");
            };
            match action.to_ascii_lowercase().as_str() {
                "set" => {
                    let Some(value_token) = invocation.arg(1) else {
                        return usage("Usage: /time set <value>");
                    };
                    let Some(value) = parse_time_value(value_token) else {
                        return translated(
                            "commands.time.clock.timemarker.failed",
                            vec![value_token.to_string(), OVERWORLD_CLOCK.to_string()],
                        );
                    };
                    runtime.set_time(value);
                    runtime.send_output(
                        "commands.time.clock.set",
                        vec![OVERWORLD_CLOCK.to_string(), value.to_string()],
                    );
                }
                "add" => {
                    let Some(value_token) = invocation.arg(1) else {
                        return usage("Usage: /time add <ticks>");
                    };
                    let Ok(delta) = value_token.parse::<i32>() else {
                        return translated(
                            "commands.time.clock.timemarker.failed",
                            vec![value_token.to_string(), OVERWORLD_CLOCK.to_string()],
                        );
                    };
                    let new_time = runtime.current_time().saturating_add(delta);
                    runtime.set_time(new_time);
                    runtime.send_output(
                        "commands.time.clock.added",
                        vec![
                            delta.to_string(),
                            OVERWORLD_CLOCK.to_string(),
                            new_time.to_string(),
                        ],
                    );
                }
                "query" => {
                    // BDS : `daytime` (heure du jour), `gametime` (ticks depuis la création), `day`.
                    let time = runtime.current_time().max(0);
                    let (key, value) =
                        match invocation.arg(1).map(str::to_ascii_lowercase).as_deref() {
                            Some("gametime") => ("commands.time.query.gametime", time),
                            Some("day") => ("commands.time.query.day", time / 24_000),
                            _ => ("commands.time.query.daytime", time % 24_000),
                        };
                    runtime.send_output(key, vec![value.to_string()]);
                }
                _ => return usage("Usage: /time <set|add|query> [value]"),
            }
            Ok(())
        },
    );
}
