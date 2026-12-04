//! Port de PMMP `src/command/defaults/DamageCommand.php` — voir
//! .reference/PocketMine-MP/src/command/defaults/ pour la sémantique vanilla.

use mc_rs_command::{
    param, usage, CommandDefinition, CommandDispatchError, CommandInvocation, CommandOverload,
    ParamType, PermissionDefault, PermissionRegistry,
};

use crate::event::entity::DamageCause;

use super::{register_command, resolve_player_targets, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut damage = CommandDefinition::new("damage", "Damage an entity");
    damage.usage = "/damage <target> <amount> [cause]".into();
    damage.permissions = vec!["server.command.damage".into()];
    damage.overloads.push(CommandOverload {
        parameters: vec![
            param("target", ParamType::Target, false),
            param("amount", ParamType::Float, false),
            param("cause", ParamType::String, true),
        ],
    });
    register_command(
        permissions,
        map,
        damage,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            if invocation.args.len() < 2 {
                return usage("Usage: /damage <target> <amount> [cause]");
            }
            let targets = resolve_player_targets(runtime, invocation.arg(0), true)?;
            if targets.is_empty() {
                return Err(CommandDispatchError::Message("No matching player.".into()));
            }
            let amount: f32 = invocation
                .arg(1)
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| CommandDispatchError::Message("Amount must be a number.".into()))?;
            if amount < 0.0 {
                return Err(CommandDispatchError::Message("Amount must be ≥ 0.".into()));
            }
            let cause = match invocation.arg(2) {
                Some(name) => damage_cause(name).ok_or_else(|| {
                    CommandDispatchError::Message(format!("Unknown damage cause: {name}"))
                })?,
                None => DamageCause::Custom,
            };
            let mut died_count = 0;
            for addr in &targets {
                if runtime.damage_player(*addr, amount, cause).unwrap_or(false) {
                    died_count += 1;
                }
            }
            runtime.send_feedback(&format!(
                "Damaged {} player(s) for {} HP{}.",
                targets.len(),
                amount,
                if died_count > 0 {
                    format!(" ({died_count} died)")
                } else {
                    String::new()
                }
            ));
            Ok(())
        },
    );
}

/// Causes de `/damage` (noms de `ActorDamageCause` de Bedrock) que mc-rs sait appliquer ; les
/// autres causes vanilla n'ont pas d'équivalent ici.
fn damage_cause(name: &str) -> Option<DamageCause> {
    Some(match name {
        "none" | "override" => DamageCause::Custom,
        "contact" => DamageCause::Contact,
        "entity_attack" => DamageCause::EntityAttack,
        "projectile" => DamageCause::Projectile,
        "suffocation" => DamageCause::Suffocation,
        "fall" => DamageCause::Fall,
        "fire" | "campfire" | "soul_campfire" | "magma" => DamageCause::Fire,
        "fire_tick" => DamageCause::FireTick,
        "lava" => DamageCause::Lava,
        "drowning" => DamageCause::Drowning,
        "block_explosion" => DamageCause::BlockExplosion,
        "entity_explosion" => DamageCause::EntityExplosion,
        "void" => DamageCause::Void,
        "suicide" => DamageCause::Suicide,
        "magic" => DamageCause::Magic,
        "starve" => DamageCause::Starvation,
        "falling_block" | "anvil" => DamageCause::FallingBlock,
        "freezing" => DamageCause::Freezing,
        _ => return None,
    })
}
