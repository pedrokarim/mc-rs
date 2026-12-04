//! `/locate structure` et `/locate biome`. PMMP n'a pas cette commande ; noms de structures et
//! position rendue (centre du chunk) comme BDS, placement de `world::worldgen::structures`.

use mc_rs_command::{
    param, usage, CommandDefinition, CommandDispatchError, CommandInvocation, CommandOverload,
    ParamType, PermissionDefault, PermissionRegistry,
};

use super::{register_command, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut locate = CommandDefinition::new("locate", "Locate the nearest structure or biome");
    locate.usage = "/locate <biome|structure> <name>".into();
    locate.permissions = vec!["server.command.locate".into()];
    // `/locate biome <name>` ou `/locate structure <name>`.
    locate.overloads.push(CommandOverload {
        parameters: vec![
            param("biome|structure", ParamType::String, false),
            param("name", ParamType::String, true),
        ],
    });
    // Rétro-compat : `/locate <structure>`.
    locate.overloads.push(CommandOverload {
        parameters: vec![param("structure", ParamType::String, false)],
    });
    register_command(
        permissions,
        map,
        locate,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            let Some(a0) = invocation.arg(0) else {
                return usage("Usage: /locate <biome|structure> <name>");
            };
            if !runtime.sender_is_player() {
                return Err(CommandDispatchError::Message(
                    "Console must be in a player context for /locate.".into(),
                ));
            }
            let origin = runtime.sender_position();
            match a0 {
                "biome" => {
                    let Some(name) = invocation.arg(1) else {
                        return usage("Usage: /locate biome <biome>");
                    };
                    locate_biome(runtime, origin, name)
                }
                // `/locate structure <name>` ou rétro-compat `/locate <name>`.
                "structure" => {
                    let Some(name) = invocation.arg(1) else {
                        return usage("Usage: /locate structure <structure>");
                    };
                    locate_structure(runtime, origin, name)
                }
                name => locate_structure(runtime, origin, name),
            }
        },
    );
}

fn locate_structure(
    runtime: &mut dyn ServerCommandRuntime,
    origin: [f32; 3],
    name: &str,
) -> Result<(), CommandDispatchError> {
    use crate::world::worldgen::structures::{
        locate, mineshaft, placement::GridStructure, stronghold,
    };
    let (ox, oz) = (origin[0] as i32, origin[2] as i32);
    if name == "mineshaft" {
        let found = mineshaft::locate(runtime.world_seed(), ox, oz);
        return report_structure(runtime, (ox, oz), name, found);
    }
    if name == "stronghold" {
        let found = stronghold::locate(runtime.world_seed(), ox, oz);
        return report_structure(runtime, (ox, oz), name, found);
    }
    let Some(kind) = GridStructure::from_locate_name(name) else {
        let mut known: Vec<&str> = GridStructure::ALL.iter().map(|s| s.locate_name()).collect();
        known.extend(["mineshaft", "stronghold"]);
        return Err(CommandDispatchError::Message(format!(
            "Unknown or not yet generated structure: {name} (known: {})",
            known.join(", ")
        )));
    };
    let found = locate(runtime.world_seed(), kind, ox, oz);
    report_structure(runtime, (ox, oz), kind.locate_name(), found)
}

fn report_structure(
    runtime: &mut dyn ServerCommandRuntime,
    (ox, oz): (i32, i32),
    name: &str,
    found: Option<(i32, i32)>,
) -> Result<(), CommandDispatchError> {
    match found {
        Some((x, z)) => {
            let (dx, dz) = ((x - ox) as f32, (z - oz) as f32);
            runtime.send_feedback(&format!(
                "The nearest {} is at block {}, (y?), {} ({} blocks away)",
                name,
                x,
                z,
                (dx * dx + dz * dz).sqrt() as i32,
            ));
            Ok(())
        }
        None => Err(CommandDispatchError::Message(format!(
            "Could not find a structure of type {name} within a reasonable distance"
        ))),
    }
}

fn locate_biome(
    runtime: &mut dyn ServerCommandRuntime,
    origin: [f32; 3],
    name: &str,
) -> Result<(), CommandDispatchError> {
    let (ox, oy, oz) = (origin[0] as i32, origin[1] as i32, origin[2] as i32);
    let seed = runtime.world_seed();
    match crate::world::worldgen::noise_chunk::locate_biome(seed, ox, oz, oy, name) {
        Some((x, z)) => {
            let (dx, dz) = ((x - ox) as f32, (z - oz) as f32);
            let dist = (dx * dx + dz * dz).sqrt() as i32;
            runtime.send_feedback(&format!(
                "Nearest minecraft:{} at ({}, ~{}, {}) — {} blocks away.",
                name.strip_prefix("minecraft:").unwrap_or(name),
                x,
                oy,
                z,
                dist,
            ));
            Ok(())
        }
        None => Err(CommandDispatchError::Message(format!(
            "Could not find biome '{name}' within 6400 blocks (unknown biome name?)."
        ))),
    }
}
