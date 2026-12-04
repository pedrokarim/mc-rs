//! Port de PMMP `src/command/defaults/EffectCommand.php` — voir
//! .reference/PocketMine-MP/src/command/defaults/ pour la sémantique vanilla.

use mc_rs_command::{
    param, usage, CommandDefinition, CommandDispatchError, CommandInvocation, CommandOverload,
    CommandParameter, ParamType, PermissionDefault, PermissionRegistry,
};

use super::{register_command, ServerCommandMap, ServerCommandRuntime};

pub(super) fn register(permissions: &mut PermissionRegistry, map: &mut ServerCommandMap) {
    let mut effect = CommandDefinition::new("effect", "Apply a potion effect");
    effect.usage = "/effect <target> <effect> [duration] [amplifier]".into();
    effect.permissions = vec!["server.command.effect".into()];
    effect.overloads.push(CommandOverload {
        parameters: vec![
            param("target", ParamType::Target, false),
            CommandParameter {
                name: "effect".into(),
                param_type: ParamType::SoftEnum {
                    name: "Effect".into(),
                },
                optional: false,
            },
            param("duration", ParamType::Int, true),
            param("amplifier", ParamType::Int, true),
        ],
    });
    register_command(
        permissions,
        map,
        effect,
        PermissionDefault::Op,
        |runtime: &mut dyn ServerCommandRuntime, invocation: &CommandInvocation| {
            let Some(target_name) = invocation.arg(0) else {
                return usage("Usage: /effect <target> <effect_name|id> [duration] [amplifier]");
            };
            let Some(effect_tok) = invocation.arg(1) else {
                return usage("Usage: /effect <target> <effect_name|id> [duration] [amplifier]");
            };
            // PMMP `EffectCommand` : `clear` retire tous les effets de la cible.
            if effect_tok.eq_ignore_ascii_case("clear") {
                let targets = super::resolve_player_targets(runtime, Some(target_name), true)?;
                for addr in targets {
                    runtime
                        .clear_player_effects(addr)
                        .map_err(CommandDispatchError::Message)?;
                    let name = runtime.player_name(addr).unwrap_or_default();
                    runtime.send_output("commands.effect.success.removed.all", vec![name]);
                }
                return Ok(());
            }
            // Accepte "minecraft:speed", "speed" ou un id numérique.
            let kind =
                crate::effects::EffectKind::from_name_or_id(effect_tok).ok_or_else(|| {
                    CommandDispatchError::Message(format!("Unknown effect: {effect_tok}"))
                })?;
            let effect_id: i32 = kind.id() as i32;
            let duration: i32 = invocation.arg(2).and_then(|s| s.parse().ok()).unwrap_or(30); // secondes (vanilla)
            let amplifier: u8 = invocation.arg(3).and_then(|s| s.parse().ok()).unwrap_or(0);

            // Sélecteurs (`@s`, `@a`…) et noms, comme les autres commandes.
            let targets = super::resolve_player_targets(runtime, Some(target_name), true)?;
            for addr in targets {
                runtime
                    .apply_player_effect(addr, effect_id, duration * 20, amplifier)
                    .map_err(CommandDispatchError::Message)?;
                // BDS : `commands.effect.success` (effet, amplificateur, joueur, secondes).
                let name = runtime.player_name(addr).unwrap_or_default();
                runtime.send_output(
                    "commands.effect.success",
                    vec![
                        format!("%{}", kind.translation_key()),
                        amplifier.to_string(),
                        name,
                        duration.to_string(),
                    ],
                );
            }
            Ok(())
        },
    );
}
