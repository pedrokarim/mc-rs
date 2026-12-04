//! Outils communs aux commandes.

use super::*;

pub(super) fn parse_gamemode(token: &str) -> Option<i32> {
    match token.to_ascii_lowercase().as_str() {
        "0" | "survival" | "s" => Some(0),
        "1" | "creative" | "c" => Some(1),
        "2" | "adventure" | "a" => Some(2),
        "3" | "spectator" | "sp" => Some(3),
        _ => None,
    }
}

pub(super) fn parse_difficulty(token: &str) -> Option<i32> {
    match token.to_ascii_lowercase().as_str() {
        "0" | "peaceful" | "p" => Some(0),
        "1" | "easy" | "e" => Some(1),
        "2" | "normal" | "n" => Some(2),
        "3" | "hard" | "h" => Some(3),
        _ => None,
    }
}

pub(super) fn parse_time_value(token: &str) -> Option<i32> {
    match token.to_ascii_lowercase().as_str() {
        "day" | "sunrise" => Some(0),
        "noon" | "midday" => Some(6000),
        "sunset" | "dusk" => Some(12000),
        "night" | "midnight" => Some(18000),
        _ => token.parse::<i32>().ok(),
    }
}

/// Résout un mot (sélecteur ou nom de joueur) depuis l'origine de l'expéditeur.
pub(super) fn resolve_token(
    runtime: &dyn ServerCommandRuntime,
    token: &str,
) -> Result<Vec<SelectorEntity>, CommandDispatchError> {
    let target = match mc_rs_command::parse_selector(token) {
        Ok(Some(selector)) => mc_rs_command::TargetArg::Selector(Box::new(selector)),
        Ok(None) => mc_rs_command::TargetArg::Name(token.to_string()),
        Err(_) => {
            return Err(CommandDispatchError::Message(format!(
                "Invalid selector: {token}"
            )))
        }
    };
    let origin = runtime.exec_origin();
    super::targets::resolve_targets(runtime, &origin, &target).map_err(|error| {
        CommandDispatchError::Message(super::lang::render(error.key, &error.params))
    })
}

pub(super) fn resolve_player_targets(
    runtime: &mut dyn ServerCommandRuntime,
    token: Option<&str>,
    allow_multiple: bool,
) -> Result<Vec<SocketAddr>, CommandDispatchError> {
    let Some(token) = token else {
        return runtime.sender_addr().map(|addr| vec![addr]).ok_or_else(|| {
            CommandDispatchError::Message("This command requires an in-game sender.".to_string())
        });
    };

    let resolved = resolve_token(runtime, token)?;

    let players = resolved
        .into_iter()
        .filter_map(|entity| runtime.player_addr_by_entity(entity.id))
        .collect::<Vec<_>>();

    if players.is_empty() {
        return Err(CommandDispatchError::Message(
            "No player targets matched.".to_string(),
        ));
    }
    if !allow_multiple && players.len() != 1 {
        return Err(CommandDispatchError::Message(
            "This command requires exactly one player target.".to_string(),
        ));
    }
    Ok(players)
}

pub(super) fn resolve_entity_targets(
    runtime: &mut dyn ServerCommandRuntime,
    token: &str,
) -> Result<Vec<(u64, Option<SocketAddr>)>, CommandDispatchError> {
    let resolved = resolve_token(runtime, token)?;

    Ok(resolved
        .into_iter()
        .map(|entity| {
            let player_addr = runtime.player_addr_by_entity(entity.id);
            (entity.id, player_addr)
        })
        .collect())
}

pub(super) fn parse_item_stack(token: &str, count: u16) -> Result<ItemStack, CommandDispatchError> {
    if let Ok(item_id) = token.parse::<i32>() {
        let normalized_id = crate::item_registry::network_id_from_legacy(item_id)
            .or_else(|| crate::item_registry::is_known_network_id(item_id).then_some(item_id))
            .unwrap_or(item_id);
        let block_runtime_id = inventory::item_to_block(normalized_id)
            .map(|runtime_id| runtime_id as i32)
            .unwrap_or(0);
        return Ok(ItemStack::new(normalized_id, count, block_runtime_id));
    }

    let normalized = token.replace(' ', "_").to_ascii_lowercase();
    let item_name = if normalized.contains(':') {
        normalized
    } else {
        format!("minecraft:{normalized}")
    };
    let Some(item_id) = crate::item_registry::network_id(&item_name) else {
        return Err(CommandDispatchError::Message(format!(
            "Unknown item: {token}"
        )));
    };

    let runtime_id = BLOCKS.get(&item_name);
    let block_runtime_id = if runtime_id != BLOCKS.air {
        runtime_id as i32
    } else {
        0
    };

    Ok(ItemStack::new(item_id, count, block_runtime_id))
}

pub(super) fn send_title_to_targets(
    runtime: &mut dyn ServerCommandRuntime,
    targets: &[SocketAddr],
    action: TitlePacketAction,
) {
    for target in targets {
        runtime.send_title(*target, action.clone());
    }
}

/// Shortcut spécifique mc-rs : SoftEnum sur `online_players` qui est résolu
/// dynamiquement via `SoftEnumSource::soft_enum_values`.
pub(super) fn soft_player_param(name: &str, optional: bool) -> CommandParameter {
    mc_rs_command::soft_enum_param(name, "online_players", optional)
}
