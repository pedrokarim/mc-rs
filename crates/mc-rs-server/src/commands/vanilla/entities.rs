//! Entités : `/summon`, `/ride`, `/event`, `/loot`.

use mc_rs_command::{ParsedCommand, SelectorEntity};
use mc_rs_proto::packets::player::ItemStack;

use super::teleport::look_at;
use super::{addr_of, name_of, names_of, targets, Env};
use crate::commands::context::CommandCx;
use crate::commands::names;

/// Limite verticale au-delà de laquelle BDS refuse d'invoquer (`commands.summon.outOfWorld`).
const WORLD_LIMIT: f64 = 30_000_000.0;

fn full_type(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    }
}

/// Invoque une entité ; `None` si le serveur ne sait pas la créer.
fn spawn(
    env: &mut Env<'_>,
    entity_type: &str,
    feet: [f64; 3],
    rotation: [f32; 2],
    dimension: i32,
    name: Option<&str>,
    event: Option<&str>,
) -> Option<u64> {
    env.rt
        .summon_entity(entity_type, feet, rotation, dimension, name, event)
        .ok()
}

/// `/summon <type> [position] [lacet] [tangage] [événement] [nom]`, `/summon <type> <nom> [position]`,
/// `/summon <type> [position] facing <position|entité> [événement] [nom]`.
pub fn summon(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let entity_type = full_type(parsed.text("entityType").unwrap_or_default());
    // Une coordonnée absolue entière de x ou de z vise le centre du bloc : `/summon xp_orb 4 200 4` pose
    // l'orbe en (4,5 ; 200 ; 4,5) chez BDS 1.26.66.1 (harnais `evenements/summon-orbe`).
    let feet = parsed
        .coords("spawnPos")
        .map(|c| c.resolve_centered(cx.origin.anchor_position(), cx.origin.rotation))
        .unwrap_or(cx.origin.position);
    if feet[0].abs() > WORLD_LIMIT || feet[2].abs() > WORLD_LIMIT {
        cx.out.error("commands.summon.outOfWorld", Vec::new());
        return;
    }
    let look_target = if let Some(position) = super::position(cx, parsed, "lookAtPosition") {
        Some(position)
    } else if let Some(target) = parsed.target("lookAtEntity") {
        let Some(found) = targets(env, cx, target) else {
            return;
        };
        found.first().map(|e| e.position.map(f64::from))
    } else {
        None
    };
    let rotation = match look_target {
        Some(target) => look_at(feet, target),
        None => [
            parsed.float("yRot").unwrap_or(0.0),
            parsed.float("xRot").unwrap_or(0.0),
        ],
    };
    let event = parsed.text("spawnEvent");
    if let Some(event) = event {
        // `villager` désigne `villager_v2` chez BDS : les événements sont ceux du type invoqué.
        let summoned = crate::mob_entities::MobKind::parse(&entity_type)
            .map_or(entity_type.clone(), |kind| kind.actor_type().to_string());
        if names::entity_events(&summoned).is_some_and(|e| !e.iter().any(|n| n == event)) {
            cx.out.error(
                "commands.event.error.failed",
                vec![event.to_string(), entity_type.clone()],
            );
            return;
        }
    }
    let name = parsed.text("nameTag").map(str::to_string);
    match spawn(
        env,
        &entity_type,
        feet,
        rotation,
        cx.origin.dimension,
        name.as_deref(),
        event,
    ) {
        Some(_) => {
            cx.out.success("commands.summon.success", Vec::new());
            cx.out.count(1);
        }
        None => cx.out.error("commands.summon.failed", Vec::new()),
    }
}

/// `/event entity <cibles> <événement>` : l'événement doit exister dans la définition de l'entité.
pub fn event(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = parsed.target("target").and_then(|t| targets(env, cx, t)) else {
        return;
    };
    let event = parsed.text("eventName").unwrap_or_default().to_string();
    if event.is_empty() {
        cx.out.error("commands.event.error.empty", Vec::new());
        return;
    }
    let mut done = 0;
    for target in &found {
        let known =
            names::entity_events(&target.entity_type).is_some_and(|events| events.contains(&event));
        if known {
            // shortcut: l'événement est reconnu mais ses groupes de composants ne sont pas appliqués, à faire quand les mobs liront leurs définitions de comportement.
            cx.out.success(
                "commands.event.success",
                vec![event.clone(), target.entity_type.clone()],
            );
            done += 1;
        } else {
            cx.out.error(
                "commands.event.error.failed",
                vec![event.clone(), target.entity_type.clone()],
            );
        }
    }
    cx.out.count(done);
}

// --- /ride ---

/// `/ride <cavaliers> start_riding|stop_riding|summon_ride …`, `/ride <montures> evict_riders|summon_rider …`.
pub fn ride(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let mode = parsed.text("mode").unwrap_or_default().to_string();
    let subjects = parsed
        .target("riders")
        .or_else(|| parsed.target("rides"))
        .and_then(|t| targets(env, cx, t));
    let Some(subjects) = subjects else {
        return;
    };
    match mode.as_str() {
        "start_riding" => {
            let Some(rides) = parsed.target("ride").and_then(|t| targets(env, cx, t)) else {
                return;
            };
            if rides.len() > 1 {
                cx.out
                    .error("commands.ride.startRiding.tooManyRides", Vec::new());
                return;
            }
            let Some(ride) = rides.first() else {
                return;
            };
            let (mounted, refused): (Vec<SelectorEntity>, Vec<SelectorEntity>) = subjects
                .iter()
                .cloned()
                .partition(|rider| rider.id != ride.id && env.rt.start_riding(rider.id, ride.id));
            if !mounted.is_empty() {
                cx.out.success(
                    "commands.ride.startRiding.success",
                    vec![names_of(&mounted)],
                );
            }
            if !refused.is_empty() {
                cx.out.error(
                    "commands.ride.startRiding.failure",
                    vec![names_of(&refused)],
                );
            }
            cx.out.count(mounted.len() as u32);
        }
        "stop_riding" => {
            let stopped: Vec<SelectorEntity> = subjects
                .iter()
                .filter(|rider| env.rt.stop_riding(rider.id))
                .cloned()
                .collect();
            if !stopped.is_empty() {
                cx.out
                    .success("commands.ride.stopRiding.success", vec![names_of(&stopped)]);
            }
            cx.out.count(stopped.len() as u32);
        }
        "evict_riders" => {
            let evicted: Vec<SelectorEntity> = subjects
                .iter()
                .filter(|ride| env.rt.evict_riders(ride.id))
                .cloned()
                .collect();
            if !evicted.is_empty() {
                cx.out.success(
                    "commands.ride.evictRiders.success",
                    vec![names_of(&evicted)],
                );
            }
            cx.out.count(evicted.len() as u32);
        }
        "summon_rider" => {
            let entity_type = full_type(parsed.text("entityType").unwrap_or_default());
            let name = parsed.text("nameTag").map(str::to_string);
            let mut seated = Vec::new();
            let mut failed = Vec::new();
            for ride in &subjects {
                let feet = ride.position.map(f64::from);
                // Comme BDS, le cavalier reste invoqué même s'il ne peut pas monter.
                let rider = spawn(
                    env,
                    &entity_type,
                    feet,
                    ride.rotation,
                    ride.dimension,
                    name.as_deref(),
                    parsed.text("spawnEvent"),
                );
                match rider {
                    Some(rider) if env.rt.start_riding(rider, ride.id) => seated.push(ride.clone()),
                    _ => failed.push(ride.clone()),
                }
            }
            if !seated.is_empty() {
                cx.out
                    .success("commands.ride.summonRider.success", vec![names_of(&seated)]);
            }
            if !failed.is_empty() {
                cx.out
                    .error("commands.ride.summonRider.failed", vec![names_of(&failed)]);
            }
            cx.out.count(seated.len() as u32);
        }
        "summon_ride" => {
            let entity_type = full_type(parsed.text("entityType").unwrap_or_default());
            let name = parsed.text("nameTag").map(str::to_string);
            let mut seated = Vec::new();
            let mut failed = Vec::new();
            for rider in &subjects {
                let feet = rider.position.map(f64::from);
                let ride = spawn(
                    env,
                    &entity_type,
                    feet,
                    rider.rotation,
                    rider.dimension,
                    name.as_deref(),
                    parsed.text("spawnEvent"),
                );
                match ride {
                    Some(ride) if env.rt.start_riding(rider.id, ride) => seated.push(rider.clone()),
                    _ => failed.push(rider.clone()),
                }
            }
            if !seated.is_empty() {
                cx.out
                    .success("commands.ride.summonRide.success", vec![names_of(&seated)]);
            }
            if !failed.is_empty() {
                cx.out
                    .error("commands.ride.summonRide.failed", vec![names_of(&failed)]);
            }
            cx.out.count(seated.len() as u32);
        }
        _ => {}
    }
}

// --- /loot ---

/// Nom interne d'une table de butin écrite comme dans un pack (`entities/pig`,
/// `loot_tables/chests/simple_dungeon.json`).
fn loot_table_key(name: &str) -> Option<String> {
    let trimmed = name
        .trim_start_matches("loot_tables/")
        .trim_end_matches(".json");
    let short = trimmed.rsplit('/').next().unwrap_or(trimmed);
    [format!("minecraft:{trimmed}"), format!("minecraft:{short}")]
        .into_iter()
        .find(|key| crate::loot_table::table_exists(key))
}

fn stacks_of(drops: Vec<(String, u32)>) -> Vec<ItemStack> {
    drops
        .into_iter()
        .filter_map(|(name, count)| {
            super::player::item_stack(&name, count.min(u32::from(u16::MAX)) as u16, 0)
        })
        .collect()
}

/// Outil de `/loot … [outil|mainhand|offhand]`.
fn loot_tool(
    env: &Env<'_>,
    cx: &CommandCx,
    parsed: &ParsedCommand,
) -> crate::block_break::HeldTool {
    let stack = match parsed.text("<tool>|mainhand|offhand") {
        Some("mainhand") => cx.origin.executor_addr.and_then(|a| env.rt.held_item(a)),
        Some("offhand") => cx.origin.executor_addr.and_then(|a| {
            env.rt
                .player_slot_item(a, crate::inventory_manager::InvKey::Offhand, 0)
        }),
        Some(tool) => super::player::item_stack(&super::player::item_identifier(tool), 1, 0),
        None => None,
    };
    stack
        .map(|s| crate::block_break::HeldTool::from_stack(&s))
        .unwrap_or_else(crate::block_break::HeldTool::hand)
}

/// `/loot spawn|give|insert|replace … loot|kill|mine …`.
pub fn loot(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    // Source : table nommée, butin d'une entité, ou drops d'un bloc.
    let source = parsed.text("source").unwrap_or_default().to_string();
    let stacks = match source.as_str() {
        "loot" => {
            let table = parsed.text("loot_table").unwrap_or_default().to_string();
            let Some(key) = loot_table_key(&table) else {
                cx.out
                    .error("commands.loot.failure.invalidLootTable", vec![table]);
                return;
            };
            stacks_of(crate::loot_table::roll_any(&key))
        }
        "kill" => {
            // `entity` désigne la cible du butin ; pour `replace entity`, c'est le second argument.
            let index = usize::from(parsed.text("target") == Some("replace"));
            let target = match parsed.get_nth("entity", index) {
                Some(mc_rs_command::ArgValue::Target(t)) => t.clone(),
                _ => return,
            };
            let Some(found) = targets(env, cx, &target) else {
                return;
            };
            let Some(victim) = found.first() else {
                return;
            };
            if !crate::loot_table::has_loot_table(&victim.entity_type) {
                cx.out.error(
                    "commands.loot.failure.entityNoLootTable",
                    vec![victim.entity_type.clone()],
                );
                return;
            }
            let tool = loot_tool(env, cx, parsed);
            let ctx = crate::loot_table::LootContext {
                killed_by_player: true,
                looting_level: u32::from(tool.fortune),
                ..Default::default()
            };
            stacks_of(crate::loot_table::roll_entity_loot(
                &victim.entity_type,
                ctx,
            ))
        }
        "mine" => {
            let Some(pos) = super::block_position(cx, parsed, "TargetBlockPosition") else {
                return;
            };
            let block = env.rt.world_block_at(pos[0], pos[1], pos[2]);
            let tool = loot_tool(env, cx, parsed);
            crate::block_break::drop_stacks(block, &tool, &mut rand::thread_rng())
        }
        _ => return,
    };
    let dropped = stacks.len().to_string();
    match parsed.text("target").unwrap_or_default() {
        "spawn" => {
            let pos = super::position(cx, parsed, "position").unwrap_or(cx.origin.position);
            env.rt.drop_items(pos, cx.origin.dimension, stacks);
            cx.out.success("commands.loot.success", vec![dropped]);
            cx.out.count(1);
        }
        "give" => {
            if parsed
                .target("players")
                .is_some_and(super::excludes_players)
            {
                cx.out.error("commands.generic.targetNotPlayer", Vec::new());
                return;
            }
            let Some(found) = parsed.target("players").and_then(|t| targets(env, cx, t)) else {
                return;
            };
            if found.iter().any(|e| !e.is_player) {
                cx.out.error("commands.generic.targetNotPlayer", Vec::new());
                return;
            }
            for player in &found {
                let Some(addr) = addr_of(env, player) else {
                    continue;
                };
                for stack in &stacks {
                    let mut one = stack.clone();
                    let count = u32::from(one.count);
                    one.count = 1;
                    let _ = env.rt.give_items(addr, one, count);
                }
            }
            cx.out.success("commands.loot.success", vec![dropped]);
            cx.out.count(found.len() as u32);
        }
        "insert" => {
            let pos = super::block_position(cx, parsed, "position").unwrap_or_default();
            // shortcut: les conteneurs de blocs ne sont pas encore accessibles aux commandes, à brancher avec leur stockage.
            cx.out.error(
                "commands.loot.failure.noContainer",
                vec![format!("Pos({},{},{})", pos[0], pos[1], pos[2])],
            );
        }
        "replace" => loot_replace(env, cx, parsed, stacks),
        _ => {}
    }
}

/// `/loot replace entity <cibles> <emplacement> <case> [nombre] …`.
fn loot_replace(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    stacks: Vec<ItemStack>,
) {
    if parsed.text("block") == Some("block") {
        let pos = super::block_position(cx, parsed, "position").unwrap_or_default();
        // shortcut: les conteneurs de blocs ne sont pas encore accessibles aux commandes, à brancher avec leur stockage.
        cx.out.error(
            "commands.loot.failure.noContainer",
            vec![format!("Pos({},{},{})", pos[0], pos[1], pos[2])],
        );
        return;
    }
    let Some(mc_rs_command::ArgValue::Target(target)) = parsed.get_nth("entity", 1) else {
        return;
    };
    let target = target.clone();
    let Some(found) = targets(env, cx, &target) else {
        return;
    };
    let slot_type = parsed.text("slotType").unwrap_or_default().to_string();
    let slot_id = parsed.int("slotId").unwrap_or(0);
    let count = parsed.int("count");
    if count.is_some_and(|c| c < 0) {
        cx.out
            .error("commands.loot.failure.negativeCount", Vec::new());
        return;
    }
    let mut done = 0;
    for entity in &found {
        let Some(addr) = addr_of(env, entity) else {
            cx.out.error(
                "commands.loot.failure.invalidSlotTypeForEntity",
                vec![name_of(entity), slot_type.clone()],
            );
            continue;
        };
        let held = env.rt.player_held_slot(addr);
        let Some((key, base, slots)) = super::player::equipment_slot(&slot_type, slot_id, held)
        else {
            cx.out.error(
                "commands.loot.failure.invalidSlotTypeForEntity",
                vec![name_of(entity), slot_type.clone()],
            );
            continue;
        };
        let wanted = count.unwrap_or(stacks.len() as i32).max(0);
        if slot_id < 0 || slot_id + wanted.max(1) > slots {
            cx.out.error(
                "commands.loot.failure.invalidSlotIdForSlotType",
                vec![
                    slot_id.to_string(),
                    "0".to_string(),
                    (slots - 1).to_string(),
                    slot_type.clone(),
                ],
            );
            continue;
        }
        let mut filled = 0;
        for i in 0..wanted as usize {
            let stack = stacks.get(i).cloned().unwrap_or(ItemStack::AIR);
            if !stack.is_air() {
                filled += u32::from(stack.count);
            }
            let _ = env.rt.replace_player_slot(addr, key, base + i, stack);
        }
        cx.out.success(
            "commands.loot.replaceSuccess",
            vec![
                slot_type.clone(),
                slot_id.to_string(),
                name_of(entity),
                filled.to_string(),
                wanted.to_string(),
            ],
        );
        done += 1;
    }
    cx.out.count(done);
}
