//! `/timings` : temps de chaque phase de la boucle principale (`crate::timings`), équivalent léger de PMMP
//! `TimingsCommand` (`/timings on|off|reset|report`), sans envoi vers un site de rapport.

use mc_rs_command::{
    hard_enum_param, usage, CommandDefinition, CommandInvocation, CommandOverload,
    PermissionDefault, PermissionRegistry,
};

use super::{register_command, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut timings = CommandDefinition::new(
        "timings",
        "Show the time spent in each phase of the server tick",
    );
    timings.usage = "/timings [report|reset]".into();
    timings.permissions = vec!["server.command.timings".into()];
    timings.overloads.push(CommandOverload {
        parameters: vec![hard_enum_param(
            "action",
            "timings_action",
            &["report", "reset"],
            true,
        )],
    });
    register_command(
        permissions,
        map,
        timings,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            match invocation.arg(0).map(str::to_ascii_lowercase).as_deref() {
                None | Some("report") => {
                    let lines = crate::timings::get().report();
                    for line in lines {
                        runtime.send_feedback(&line);
                    }
                }
                Some("reset") => {
                    crate::timings::get().reset_phases();
                    runtime.send_feedback("Timings reset.");
                }
                _ => return usage("Usage: /timings [report|reset]"),
            }
            Ok(())
        },
    );
}
