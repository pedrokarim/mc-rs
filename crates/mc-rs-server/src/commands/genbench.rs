//! `/genbench` : mesure de la génération des chunks pendant que le joueur explore (`crate::gen_bench`).
//! Commande propre à mc-rs, sans équivalent dans BDS ni dans PMMP.

use std::time::Duration;

use mc_rs_command::{
    hard_enum_param, param, usage, CommandDefinition, CommandDispatchError, CommandInvocation,
    CommandOverload, ParamType, PermissionDefault, PermissionRegistry,
};

use super::{register_command, ServerCommandMap, ServerCommandRuntime};
use crate::gen_bench::{self, StartOptions, MAX_FLY_SPEED};

const USAGE: &str = "Usage: /genbench start [seconds] [fly_speed] | stop | status | list";

/// Rapports affichés par `/genbench list`.
const LISTED_REPORTS: usize = 10;

/// Durée maximale d'une mesure, en secondes.
const MAX_SECONDS: i64 = 3600;

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut genbench =
        CommandDefinition::new("genbench", "Measure chunk generation while you explore");
    genbench.usage = USAGE.into();
    genbench.permissions = vec!["server.command.genbench".into()];
    genbench.overloads.push(CommandOverload {
        parameters: vec![
            hard_enum_param("action", "genbench_start", &["start"], false),
            param("seconds", ParamType::Int, true),
            param("fly_speed", ParamType::Float, true),
        ],
    });
    genbench.overloads.push(CommandOverload {
        parameters: vec![hard_enum_param(
            "action",
            "genbench_action",
            &["stop", "status", "list"],
            false,
        )],
    });
    register_command(
        permissions,
        map,
        genbench,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| match invocation
            .arg(0)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("start") => start(runtime, invocation),
            Some("stop") => {
                let message = gen_bench::stop().map_err(CommandDispatchError::Message)?;
                runtime.send_feedback(&message);
                Ok(())
            }
            Some("status") => {
                let message =
                    gen_bench::status().unwrap_or_else(|| "No benchmark is running.".into());
                runtime.send_feedback(&message);
                Ok(())
            }
            Some("list") => {
                let lines = gen_bench::list_reports(LISTED_REPORTS);
                if lines.is_empty() {
                    runtime.send_feedback("No benchmark report yet (genbench/ is empty).");
                }
                for line in lines {
                    runtime.send_feedback(&line);
                }
                Ok(())
            }
            _ => usage(USAGE),
        },
    );
}

fn start(
    runtime: &mut dyn ServerCommandRuntime,
    invocation: &CommandInvocation,
) -> Result<(), CommandDispatchError> {
    let Some(addr) = runtime.sender_addr() else {
        return Err(CommandDispatchError::Message(
            "/genbench start must be run by a player: the benchmark follows them.".into(),
        ));
    };
    let duration = match invocation.arg(1) {
        None => None,
        Some(raw) => match raw.parse::<i64>() {
            Ok(seconds) if (1..=MAX_SECONDS).contains(&seconds) => {
                Some(Duration::from_secs(seconds as u64))
            }
            _ => {
                return Err(CommandDispatchError::Message(format!(
                    "Duration must be a whole number of seconds between 1 and {MAX_SECONDS}."
                )))
            }
        },
    };
    let fly_speed = match invocation.arg(2) {
        None => 1.0,
        Some(raw) => match raw.parse::<f32>() {
            Ok(speed) if speed > 0.0 && speed <= MAX_FLY_SPEED => speed,
            _ => {
                return Err(CommandDispatchError::Message(format!(
                    "Fly speed must be above 0 and at most {MAX_FLY_SPEED} (1 = normal speed)."
                )))
            }
        },
    };
    let player = runtime
        .player_name(addr)
        .unwrap_or_else(|| addr.to_string());
    gen_bench::start(StartOptions {
        addr,
        player,
        duration,
        fly_speed,
        world: runtime.world_name().to_owned(),
    })
    .map_err(CommandDispatchError::Message)?;
    let length = duration.map_or_else(
        || "until /genbench stop".to_owned(),
        |d| format!("for {} s", d.as_secs()),
    );
    runtime.send_feedback(&format!(
        "Benchmark starts in 3 s, {length}. Fly speed x{fly_speed}."
    ));
    Ok(())
}
