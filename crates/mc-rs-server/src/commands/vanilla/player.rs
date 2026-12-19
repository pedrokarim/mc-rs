//! Joueurs : mode de jeu, expérience, effets, enchantements, inventaire, mort et dégâts, point de
//! réapparition, recettes, permissions d'entrée, expulsion, opérateurs.

use mc_rs_command::{ArgValue, ParsedCommand, SelectorEntity};
use mc_rs_proto::io::ProtoWriter;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;

use super::{addr_of, name_of, names_of, notify, players, targets, targets_or_self, Env};
use crate::commands::context::CommandCx;
use crate::commands::names;
use crate::commands::state::input_lock_bit;
use crate::inventory_manager::InvKey;

// --- /gamemode ---

/// Mode de jeu d'un argument : (mode interne de mc-rs, clé du nom, type réseau de BDS).
fn game_mode(value: &str, default_mode: i32) -> Option<(i32, &'static str, i32)> {
    Some(match value {
        "survival" | "s" | "0" => (0, "survival", 0),
        "creative" | "c" | "1" => (1, "creative", 1),
        "adventure" | "a" | "2" => (2, "adventure", 2),
        // BDS 1.26.70.3 takes spectator by name only: `/gamemode 6` is invalid (suite commandes-gamemode).
        "spectator" => (3, "spectator", 6),
        "default" | "d" | "5" => (default_mode, "serverDefault", 5),
        _ => return None,
    })
}

/// `/gamemode <mode> [joueur]`.
pub fn gamemode(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let raw = match parsed.get("gameMode") {
        Some(ArgValue::Int(n)) => n.to_string(),
        _ => parsed
            .text("gameMode")
            .unwrap_or_default()
            .to_ascii_lowercase(),
    };
    let default_mode = env.rt.current_default_gamemode();
    let Some((mode, key, network)) = game_mode(&raw, default_mode) else {
        cx.out.error("commands.gamemode.fail.invalid", vec![raw]);
        return;
    };
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    let mode_key = format!("%createWorldScreen.gameMode.{key}");
    for target in &targets {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        notify(
            env,
            addr,
            "gameMode.changed",
            std::slice::from_ref(&mode_key),
        );
        // BDS sends the mode when it changes, and `default` each time (its type 5 is never the current one).
        if env.rt.player_gamemode(addr) != Some(mode) || network == 5 {
            env.rt.set_player_gamemode(addr, mode);
            // UpdatePlayerGameType: type, unique ID and the target's input tick, as BDS 1.26.70.3; a server
            // tick ahead of the client's inputs keeps the real client in its former mode.
            let mut w = ProtoWriter::new();
            w.write_var_i32(network);
            w.write_var_i64(target.unique_id);
            w.write_var_u64(env.rt.player_input_tick(addr).unwrap_or(0));
            env.rt
                .broadcast_packet(packet_id::UPDATE_PLAYER_GAME_TYPE, &w.into_bytes());
        }
        if Some(target.id) == cx.origin.executor {
            cx.out
                .success("commands.gamemode.success.self", vec![mode_key.clone()]);
        } else {
            cx.out.success(
                "commands.gamemode.success.other",
                vec![mode_key.clone(), name_of(target)],
            );
        }
    }
    cx.out.count(targets.len() as u32);
}

// --- /xp ---

/// `/xp <points> [joueur]`, `/xp <niveaux>L [joueur]`.
pub fn xp(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let (amount, levels) = match parsed.get("amount") {
        Some(ArgValue::Postfix(n, _)) => (*n, true),
        Some(ArgValue::Int(n)) => (*n, false),
        _ => return,
    };
    if !levels && amount < 0 {
        cx.out.error("commands.xp.failure.widthdrawXp", Vec::new());
        return;
    }
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    for target in &targets {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        let name = name_of(target);
        if levels {
            let _ = env.rt.add_player_levels(addr, amount);
            if amount < 0 {
                cx.out.success(
                    "commands.xp.success.negative.levels",
                    vec![(-amount).to_string(), name],
                );
            } else {
                cx.out
                    .success("commands.xp.success.levels", vec![amount.to_string(), name]);
            }
        } else {
            let _ = env.rt.add_player_xp(addr, amount);
            cx.out
                .success("commands.xp.success", vec![amount.to_string(), name]);
        }
    }
    cx.out.count(targets.len() as u32);
}

// --- /effect ---

/// Porteur d'effets visé par `/effect` : un joueur (`Connection::add_effect`) ou un mob (`mob_effects`).
#[derive(Clone, Copy)]
enum EffectHolder {
    Player(std::net::SocketAddr),
    Mob(u64),
}

impl EffectHolder {
    fn of(env: &Env<'_>, target: &SelectorEntity) -> Option<Self> {
        match addr_of(env, target) {
            Some(addr) => Some(Self::Player(addr)),
            None if crate::mob_entities::MobKind::parse(&target.entity_type).is_some() => {
                Some(Self::Mob(target.id))
            }
            None => None,
        }
    }

    fn effects(self, env: &Env<'_>) -> Vec<crate::effects::EffectInstance> {
        match self {
            Self::Player(addr) => env.rt.player_effects(addr),
            Self::Mob(id) => env.rt.mob_effects(id),
        }
    }

    fn add(self, env: &mut Env<'_>, effect: crate::effects::EffectInstance) {
        match self {
            Self::Player(addr) => {
                env.rt.add_player_effect(addr, effect);
            }
            Self::Mob(id) => {
                env.rt.add_mob_effect(id, effect);
            }
        }
    }

    fn remove(self, env: &mut Env<'_>, kind: crate::effects::EffectKind) -> bool {
        match self {
            Self::Player(addr) => env.rt.remove_player_effect(addr, kind),
            Self::Mob(id) => env.rt.remove_mob_effect(id, kind),
        }
    }
}

/// `/effect <cible> clear [effet]`, `/effect <cible> <effet> [secondes] [amplificateur]
/// [masquer les particules]`, `/effect <cible> <effet> infinite …`. Les effets passent par ceux du
/// joueur (`Connection::add_effect`) ou du mob (`mob_effects`) : paquets MobEffect, attributs et
/// décompte au tick.
pub fn effect(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    use crate::effects::{EffectInstance, EffectKind};
    let Some(targets) = targets_or_self(env, cx, parsed, "player") else {
        return;
    };
    let clear = parsed.enum_value("Mode") == Some("clear");
    let infinite = parsed.enum_value("Mode") == Some("infinite");
    let effect_name = parsed.text("effect").map(str::to_string);
    let info = effect_name.as_deref().and_then(names::effect);
    let kind = info.and_then(|i| u8::try_from(i.id).ok().and_then(EffectKind::from_id));
    let key = info.map(|i| format!("%{}", i.key)).unwrap_or_default();
    let mut done = 0;
    for target in &targets {
        let name = name_of(target);
        let Some(holder) = EffectHolder::of(env, target) else {
            cx.out.error("commands.effect.failure.notAMob", vec![name]);
            continue;
        };
        if clear {
            let removed = match kind {
                Some(kind) => holder.remove(env, kind),
                None if info.is_some() => false,
                None => {
                    let active = holder.effects(env);
                    for effect in &active {
                        holder.remove(env, effect.kind);
                    }
                    !active.is_empty()
                }
            };
            match (removed, info.is_some()) {
                (false, true) => cx
                    .out
                    .error("commands.effect.failure.notActive", vec![key.clone(), name]),
                (false, false) => cx
                    .out
                    .error("commands.effect.failure.notActive.all", vec![name]),
                (true, true) => cx
                    .out
                    .success("commands.effect.success.removed", vec![key.clone(), name]),
                (true, false) => cx
                    .out
                    .success("commands.effect.success.removed.all", vec![name]),
            }
            if removed {
                done += 1;
            }
            continue;
        }
        let Some(kind) = kind else {
            continue;
        };
        let amplifier = parsed.int("amplifier").unwrap_or(0).clamp(0, 255);
        let seconds = parsed.int("seconds").unwrap_or(30);
        let hide = parsed.bool_enum("hideParticles").unwrap_or(false);
        if !infinite && seconds <= 0 {
            // Durée nulle : retire l'effet, comme le jeu.
            if holder.remove(env, kind) {
                cx.out
                    .success("commands.effect.success.removed", vec![key.clone(), name]);
                done += 1;
            } else {
                cx.out
                    .error("commands.effect.failure.notActive", vec![key.clone(), name]);
            }
            continue;
        }
        // Effet instantané : un seul tick, annoncé comme 0 s (BDS 1.26.66.1, `/effect @s
        // instant_health 1 4` dans survie-combat : MobEffect de durée 1, sortie « 0 »).
        let duration = if infinite {
            -1
        } else if kind.is_instant() {
            1
        } else {
            seconds.saturating_mul(20).min(1_000_000 * 20)
        };
        let mut effect = EffectInstance::new(kind, duration, amplifier as u8);
        effect.visible &= !hide;
        // PMMP `EffectCommand` : la réponse ne dépend pas de l'acceptation (un effet plus fort
        // déjà actif reste en place).
        holder.add(env, effect);
        if infinite {
            cx.out.success(
                "commands.effect.success.infinite",
                vec![key.clone(), amplifier.to_string(), name],
            );
        } else {
            cx.out.success(
                "commands.effect.success",
                vec![
                    key.clone(),
                    amplifier.to_string(),
                    name,
                    (duration / 20).to_string(),
                ],
            );
        }
        done += 1;
    }
    cx.out.count(done);
}

// --- /enchant ---

/// `/enchant <joueur> <enchantement|identifiant> [niveau]`.
pub fn enchant(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = targets_or_self(env, cx, parsed, "player") else {
        return;
    };
    let found = match parsed.int("enchantmentId") {
        Some(id) => match names::enchant_by_id(id) {
            Some(found) => found,
            None => {
                cx.out
                    .error("commands.enchant.notFound", vec![id.to_string()]);
                return;
            }
        },
        None => match parsed.text("enchantmentName").and_then(names::enchant) {
            Some(found) => found,
            None => return,
        },
    };
    let (enchant_name, info) = found;
    let level = parsed.int("level").unwrap_or(1);
    let key = format!("%{}", info.key);
    if level > info.max {
        cx.out.error(
            "commands.generic.num.tooBig",
            vec![level.to_string(), info.max.to_string()],
        );
        cx.out.error(
            "commands.enchant.invalidLevel",
            vec![key, level.to_string()],
        );
        return;
    }
    if level < 1 {
        cx.out.error(
            "commands.generic.num.tooSmall",
            vec![level.to_string(), "1".to_string()],
        );
        cx.out.error(
            "commands.enchant.invalidLevel",
            vec![key, level.to_string()],
        );
        return;
    }
    let mut done = 0;
    for target in &targets {
        let name = name_of(target);
        let Some(addr) = addr_of(env, target) else {
            cx.out.error("commands.enchant.noItem", vec![name]);
            continue;
        };
        let Some(mut held) = env.rt.held_item(addr).filter(|i| !i.is_air()) else {
            cx.out.error("commands.enchant.noItem", vec![name]);
            continue;
        };
        let identifier = crate::item_registry::item_name_by_id(held.id).unwrap_or_default();
        let category = names::enchant_category(identifier);
        if !category.is_some_and(|c| info.items.iter().any(|i| i == c)) {
            cx.out.error("commands.enchant.cantEnchant", vec![name]);
            continue;
        }
        let mut extra =
            crate::item_extra_data::ItemExtraData::parse(&held.extra_data).unwrap_or_default();
        let existing = extra.enchantments();
        // BDS répond `cantEnchant` à un enchantement incompatible avec un autre déjà posé, et au même
        // enchantement déjà posé à un niveau égal ou supérieur (relevés du 4 décembre) ; un niveau
        // plus haut remplace l'ancien.
        let refused = existing.iter().any(|(id, current)| {
            if i32::from(*id) == info.id {
                return i32::from(*current) >= level;
            }
            names::enchant_by_id(i32::from(*id)).is_some_and(|(other, _)| {
                other != enchant_name && info.conflicts.iter().any(|c| c == other)
            })
        });
        if refused {
            cx.out.error("commands.enchant.cantEnchant", vec![name]);
            continue;
        }
        extra.set_enchantment(info.id as i16, level as i16);
        held.extra_data = extra.encode(crate::item_extra_data::is_shield(held.id));
        env.rt.set_held_item(addr, held);
        cx.out.success("commands.enchant.success", vec![name]);
        done += 1;
    }
    cx.out.count(done);
}

// --- /give, /clear ---

/// Identifiant complet d'un argument d'item (`diamond` → `minecraft:diamond`).
pub fn item_identifier(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    if lower.contains(':') {
        lower
    } else {
        format!("minecraft:{lower}")
    }
}

/// Pile d'un item par identifiant (bloc associé compris) et valeur de données, comme BDS (relevé,
/// suite probe3) : pour un objet durable, la valeur est l'usure (NBT `Damage`, sans borne :
/// `wooden_sword 1 100` garde 100) ; pour un objet aplati, elle choisit la variante de l'ancien
/// identifiant (`white_wool 1 3` donne de la laine bleu clair, `dye 1 4` du lapis-lazuli) ; sinon
/// elle reste la meta (`potion 1 5`).
// shortcut: seuls l'ancien identifiant et sa variante de meta 0 sont repris (white_wool, pas orange_wool), à relever sur BDS si une autre variante sert avec une donnée.
pub fn item_stack(identifier: &str, count: u16, data: i32) -> Option<ItemStack> {
    let data = data.max(0);
    let durable = crate::durability::max_durability_by_name(identifier).is_some();
    let (identifier, meta) = match crate::item_upgrade::legacy_variant_family(identifier) {
        Some(legacy) if data > 0 && !durable => {
            match crate::item_upgrade::upgrade_since(&legacy, data, 0) {
                (variant, meta) if variant != legacy => (variant, meta),
                _ => (identifier.to_string(), data),
            }
        }
        _ => (identifier.to_string(), if durable { 0 } else { data }),
    };
    let id = crate::item_registry::network_id(&identifier)?;
    // Objets-blocs au sens de BDS : ni le lit ni les portes ne portent de bloc (`inventory::is_block_item`).
    let block_runtime_id = crate::inventory::item_to_block(id).map_or(0, |b| b as i32);
    let mut stack = ItemStack::new(id, count, block_runtime_id);
    stack.meta = meta.max(0) as u32;
    if durable {
        // BDS 1.26.66.1 écrit `Damage` même à 0 sur un objet usable donné par /give (harnais `survie-combat/armure`
        // de dev-docs/38-PARITE-BDS.md).
        crate::item_extra_data::edit_nbt(&mut stack, |nbt| {
            nbt.insert("Damage".to_string(), mc_rs_nbt::NbtTag::Int(data));
        });
    }
    // Fusée et étoile de feu d'artifice données par /give (BDS 1.26.70.3, suite `objets`, `pile-13`) : la fusée vole
    // une fois sans explosion, l'étoile est noire (couleur 0, `customColor` 0xFF1D1D21).
    // shortcut: relevé avec la donnée 0 seulement ; la couleur de l'étoile pour une autre donnée reste à mesurer.
    if identifier == "minecraft:firework_rocket" {
        crate::item_extra_data::edit_nbt(&mut stack, |nbt| {
            let mut fireworks = mc_rs_nbt::NbtCompound::new();
            fireworks.insert(
                "Explosions".to_string(),
                mc_rs_nbt::NbtTag::List(Vec::new()),
            );
            fireworks.insert("Flight".to_string(), mc_rs_nbt::NbtTag::Byte(1));
            nbt.insert(
                "Fireworks".to_string(),
                mc_rs_nbt::NbtTag::Compound(fireworks),
            );
        });
    }
    if identifier == "minecraft:firework_star" {
        crate::item_extra_data::edit_nbt(&mut stack, |nbt| {
            let mut star = mc_rs_nbt::NbtCompound::new();
            star.insert(
                "FireworkColor".to_string(),
                mc_rs_nbt::NbtTag::ByteArray(vec![0]),
            );
            star.insert(
                "FireworkFade".to_string(),
                mc_rs_nbt::NbtTag::ByteArray(Vec::new()),
            );
            star.insert("FireworkFlicker".to_string(), mc_rs_nbt::NbtTag::Byte(0));
            star.insert("FireworkTrail".to_string(), mc_rs_nbt::NbtTag::Byte(0));
            star.insert("FireworkType".to_string(), mc_rs_nbt::NbtTag::Byte(0));
            nbt.insert(
                "FireworksItem".to_string(),
                mc_rs_nbt::NbtTag::Compound(star),
            );
            nbt.insert(
                "customColor".to_string(),
                mc_rs_nbt::NbtTag::Int(0xFF1D1D21_u32 as i32),
            );
        });
    }
    if identifier == "minecraft:banner" {
        // BDS 1.26.70.3 donne la bannière avec `Type` 0 (suite `objets`, `pile-02`).
        crate::item_extra_data::edit_nbt(&mut stack, |nbt| {
            nbt.insert("Type".to_string(), mc_rs_nbt::NbtTag::Int(0));
        });
    }
    Some(stack)
}

/// Composants `minecraft:can_place_on` et `minecraft:can_destroy` (seuls lus par mc-rs).
fn apply_components(stack: &mut ItemStack, json: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return;
    };
    let blocks = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(|v| v.get("blocks"))
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|b| b.as_str())
                    .map(item_identifier)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut extra =
        crate::item_extra_data::ItemExtraData::parse(&stack.extra_data).unwrap_or_default();
    extra.can_place_on = blocks("minecraft:can_place_on");
    extra.can_destroy = blocks("minecraft:can_destroy");
    // shortcut: item_lock et keep_on_death ne sont pas écrits, à faire quand l'inventaire les lit.
    stack.extra_data = extra.encode(crate::item_extra_data::is_shield(stack.id));
}

/// `/give <joueur> <item> [quantité] [données] [composants]`.
pub fn give(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    let identifier = item_identifier(parsed.text("itemName").unwrap_or_default());
    let amount = parsed.int("amount").unwrap_or(1);
    if !(1..=32767).contains(&amount) {
        let key = if amount < 1 {
            "commands.generic.num.tooSmall"
        } else {
            "commands.generic.num.tooBig"
        };
        let bound = if amount < 1 { 1 } else { 32767 };
        cx.out
            .error(key, vec![amount.to_string(), bound.to_string()]);
        return;
    }
    let data = parsed.int("data").unwrap_or(0);
    let Some(mut stack) = item_stack(&identifier, 1, data) else {
        cx.out
            .error("commands.give.item.notFound", vec![identifier]);
        return;
    };
    if let Some(json) = parsed.text("components") {
        apply_components(&mut stack, json);
    }
    // Nom de l'objet donné, variante comprise (`white_wool 1 3` : « Light Blue Wool »).
    // shortcut: le nom d'une potion ne suit pas sa meta (BDS : « Potion of Night Vision » pour 5), à reprendre avec la table des types de potions.
    let registered = crate::item_registry::item_name_by_id(stack.id);
    // Carte d'exploration (`filled_map 1 5`) : son nom propre, « Treasure Map » chez BDS 1.26.70.3 (suite `cartes`).
    let exploration = (registered == Some(crate::map::FILLED_MAP))
        .then(|| crate::map::exploration::name_of(stack.meta))
        .flatten();
    let item_name = match exploration {
        Some(name) => name.to_string(),
        None => registered
            .map(names::item_name)
            .unwrap_or_else(|| names::item_name(&identifier)),
    };
    // BDS ne donne pas plus que 36 piles pleines : 32767 diamants en donnent 2304, 100 épées 36.
    // La réponse garde le nombre demandé, le message au joueur le nombre donné.
    let max_stack = crate::item_registry::item_name_by_id(stack.id)
        .map(crate::stack_sizes::max_stack_size)
        .unwrap_or(64)
        .max(1) as i32;
    let given = amount.min(36 * max_stack);
    for target in &targets {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        if env
            .rt
            .give_items(addr, stack.clone(), given as u32)
            .is_err()
        {
            continue;
        }
        notify(
            env,
            addr,
            "commands.give.successRecipient",
            &[item_name.clone(), given.to_string()],
        );
        cx.out.success(
            "commands.give.success",
            vec![item_name.clone(), amount.to_string(), name_of(target)],
        );
    }
    cx.out.count(targets.len() as u32);
}

/// `/clear [joueur] [item] [données] [nombre max]`.
pub fn clear(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = players(env, cx, parsed, "player") else {
        return;
    };
    let filter = match parsed.text("itemName") {
        Some(name) => {
            let identifier = item_identifier(name);
            let Some(id) = crate::item_registry::network_id(&identifier) else {
                cx.out
                    .error("commands.give.item.notFound", vec![identifier]);
                return;
            };
            Some((id, parsed.int("data").filter(|d| *d >= 0)))
        }
        None => None,
    };
    let max = parsed.int("maxCount").filter(|m| *m >= 0);
    let mut done = 0;
    for target in &targets {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        let name = name_of(target);
        let removed = env.rt.clear_items(addr, filter, max);
        if removed == 0 {
            cx.out.error("commands.clear.failure.no.items", vec![name]);
            continue;
        }
        if max == Some(0) {
            cx.out
                .success("commands.clear.testing", vec![name, removed.to_string()]);
        } else {
            cx.out
                .success("commands.clear.success", vec![name, removed.to_string()]);
        }
        done += 1;
    }
    cx.out.count(done);
}

// --- /kill, /damage ---

/// `/kill [cible]`.
pub fn kill(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = targets_or_self(env, cx, parsed, "target") else {
        return;
    };
    let mut killed = Vec::new();
    for target in &found {
        if target.is_player && target.gamemode == Some(1) {
            cx.out
                .error("commands.kill.attemptKillPlayerCreative", Vec::new());
            continue;
        }
        if env.rt.kill_entity(target.id) {
            killed.push(target.clone());
        }
    }
    if !killed.is_empty() {
        cx.out
            .success("commands.kill.successful", vec![names_of(&killed)]);
    }
    cx.out.count(killed.len() as u32);
}

/// `/damage <cible> <dégâts> [cause] [entity <source>]`.
pub fn damage(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = parsed.target("target").and_then(|t| targets(env, cx, t)) else {
        return;
    };
    let amount = parsed.int("amount").unwrap_or(0);
    if amount < 0 {
        cx.out.error("commands.damage.specify.damage", Vec::new());
        return;
    }
    let cause = parsed.enum_value("cause").unwrap_or("none").to_string();
    let damager = match parsed.target("damager") {
        Some(target) => {
            let Some(sources) = targets(env, cx, target) else {
                return;
            };
            if sources.len() > 1 {
                cx.out.error("commands.damage.tooManySources", Vec::new());
                return;
            }
            sources.first().map(|s| s.id)
        }
        None => None,
    };
    let mut done = 0;
    for target in &found {
        if env
            .rt
            .damage_entity(target.id, amount as f32, &cause, damager)
        {
            cx.out
                .success("commands.damage.success", vec![name_of(target)]);
            done += 1;
        } else {
            cx.out
                .error("commands.damage.failed", vec![name_of(target)]);
        }
    }
    cx.out.count(done);
}

// --- Point de réapparition ---

/// `/spawnpoint [joueur] [position]`.
pub fn spawnpoint(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let position = super::position(cx, parsed, "spawnPos").unwrap_or(cx.origin.position);
    let block = [
        position[0].floor() as i32,
        position[1].floor() as i32,
        position[2].floor() as i32,
    ];
    for target in &found {
        if let Some(addr) = addr_of(env, target) {
            let eyes = [
                block[0] as f32 + 0.5,
                block[1] as f32 + crate::commands::context::PLAYER_EYE_HEIGHT as f32,
                block[2] as f32 + 0.5,
            ];
            let _ = env.rt.set_player_spawn(addr, eyes);
        }
    }
    let coords = block.map(|c| c.to_string());
    if found.len() == 1 {
        cx.out.success(
            "commands.spawnpoint.success.single",
            vec![
                name_of(&found[0]),
                coords[0].clone(),
                coords[1].clone(),
                coords[2].clone(),
            ],
        );
    } else {
        cx.out.success(
            "commands.spawnpoint.success.multiple.specific",
            vec![
                names_of(&found),
                coords[0].clone(),
                coords[1].clone(),
                coords[2].clone(),
            ],
        );
    }
    cx.out.count(found.len() as u32);
}

/// `/clearspawnpoint [joueur]` : retour au point d'apparition du monde.
pub fn clearspawnpoint(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    for target in &found {
        if let Some(addr) = addr_of(env, target) {
            let _ = env.rt.clear_player_spawn(addr);
        }
    }
    if found.len() == 1 {
        cx.out.success(
            "commands.clearspawnpoint.success.single",
            vec![name_of(&found[0])],
        );
    } else {
        cx.out.success(
            "commands.clearspawnpoint.success.multiple",
            vec![names_of(&found)],
        );
    }
    cx.out.count(found.len() as u32);
}

// --- /replaceitem ---

/// Case d'inventaire d'un emplacement de `/replaceitem entity` : (inventaire, case, nombre de cases).
pub fn equipment_slot(slot_type: &str, slot: i32, held: usize) -> Option<(InvKey, usize, i32)> {
    let index = usize::try_from(slot).ok();
    Some(match slot_type {
        "slot.weapon.mainhand" => (InvKey::Main, held, 1),
        "slot.weapon.offhand" => (InvKey::Offhand, 0, 1),
        "slot.armor.head" => (InvKey::Armor, 0, 1),
        "slot.armor.chest" => (InvKey::Armor, 1, 1),
        "slot.armor.legs" => (InvKey::Armor, 2, 1),
        "slot.armor.feet" => (InvKey::Armor, 3, 1),
        "slot.hotbar" => (InvKey::Main, index?, 9),
        "slot.inventory" => (InvKey::Main, index? + 9, 27),
        _ => return None,
    })
}

/// `/replaceitem entity <cible> <emplacement> <case> [destroy|keep] <item> [quantité] [données]
/// [composants]`, `/replaceitem block <position> slot.container …`.
/// `/replaceitem block <position> slot.container <case> <item> [nombre]` : une case d'un coffre,
/// d'un tonneau, d'un entonnoir… Réponses relevées sur BDS (suite `blocknames`, harnais
/// `container`) : `success`, `noContainer`, `badSlotNumber`, et `failed` avec le type d'emplacement
/// `none` quand `keep` trouve la case occupée.
fn replace_container_item(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    parsed: &ParsedCommand,
    pos: [i32; 3],
    identifier: &str,
    amount: i32,
    keep: bool,
) {
    let slot_type = parsed
        .text("slotType")
        .unwrap_or("slot.container")
        .to_string();
    let slot_id = parsed.int("slotId").unwrap_or(0);
    let Some(slots) = env.rt.container_slots(pos) else {
        cx.out.error(
            "commands.replaceitem.noContainer",
            vec![format!("Pos({},{},{})", pos[0], pos[1], pos[2])],
        );
        return;
    };
    let item_name = names::item_name(identifier);
    if slot_id < 0 || slot_id as usize >= slots.len() {
        cx.out.error(
            "commands.replaceitem.badSlotNumber",
            vec![
                slot_id.to_string(),
                "0".into(),
                (slots.len().saturating_sub(1)).to_string(),
            ],
        );
        return;
    }
    let Some(stack) = replacement_stack(identifier, amount, parsed) else {
        cx.out
            .error("commands.give.item.notFound", vec![identifier.to_string()]);
        return;
    };
    let failed = vec![
        slot_type.clone(),
        slot_id.to_string(),
        amount.to_string(),
        item_name.clone(),
    ];
    if keep && !slots[slot_id as usize].is_air() {
        let mut params = failed;
        params[0] = "none".to_string();
        cx.out.error("commands.replaceitem.failed", params);
        return;
    }
    if env
        .rt
        .set_container_slot(pos, slot_id as usize, stack)
        .is_err()
    {
        cx.out.error("commands.replaceitem.failed", failed);
        return;
    }
    cx.out.success("commands.replaceitem.success", failed);
    cx.out.count(1);
}

/// L'objet posé par `/replaceitem`, composants compris. `air` vide la case, comme chez BDS 1.26.66.1
/// (harnais `survie-combat/armure-pose`) : le registre de mc-rs connaît `minecraft:air` comme
/// objet-bloc, qui partirait sinon en objet d'identifiant -158.
fn replacement_stack(identifier: &str, amount: i32, parsed: &ParsedCommand) -> Option<ItemStack> {
    if identifier == "minecraft:air" {
        return Some(ItemStack::AIR);
    }
    let mut stack = item_stack(identifier, amount as u16, parsed.int("data").unwrap_or(0))?;
    if let Some(json) = parsed.text("components") {
        apply_components(&mut stack, json);
    }
    Some(stack)
}

/// `/replaceitem entity` sur un mob, relevé sur BDS 1.26.66.1 (harnais `equipement-des-mobs`) : tout
/// mob a les deux mains, les quatre pièces d'armure et le corps (une vache prend un casque, un zombie une
/// armure de cheval) ; le numéro de case est ignoré (`slot.armor.head 3` réussit) ; `keep` sur une case
/// occupée donne `failed`, comme pour un joueur ; `slot.hotbar` et `slot.inventory` donnent
/// `commands.generic.exception`, sauf `slot.inventory` sur l'allay, sa réserve d'une case (BDS 1.26.70.3, relevé
/// `volants_allay2`).
// shortcut: les autres emplacements (selle, coffre, `slot.equippable`) et les entités qui ne sont pas des mobs
// suivis (porte-armure, wagonnet) répondent `failed`, à relever sur BDS avant de les brancher.
/// `failed` : paramètres de `commands.replaceitem.failed` (emplacement, case, nombre, nom de l'objet).
fn replace_mob_item(
    env: &mut Env<'_>,
    cx: &mut CommandCx,
    target: &SelectorEntity,
    failed: &[String],
    keep: bool,
    stack: &ItemStack,
) -> bool {
    let slot_type = failed[0].as_str();
    if matches!(slot_type, "slot.hotbar" | "slot.inventory")
        && env.rt.mob_slot_item(target.id, slot_type).is_none()
    {
        cx.out.error("commands.generic.exception", Vec::new());
        return false;
    }
    let replaced = match env.rt.mob_slot_item(target.id, slot_type) {
        Some(current) if !(keep && current.is_some()) => {
            env.rt.replace_mob_slot(target.id, slot_type, stack.clone())
        }
        _ => false,
    };
    if !replaced {
        cx.out.error("commands.replaceitem.failed", failed.to_vec());
        return false;
    }
    cx.out.success(
        "commands.replaceitem.success.entity",
        vec![
            failed[0].clone(),
            failed[1].clone(),
            name_of(target),
            failed[2].clone(),
            failed[3].clone(),
        ],
    );
    true
}

pub fn replaceitem(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let slot_type = parsed.text("slotType").unwrap_or_default().to_string();
    let slot_id = parsed.int("slotId").unwrap_or(0);
    let identifier = item_identifier(parsed.text("itemName").unwrap_or_default());
    let amount = parsed.int("amount").unwrap_or(1).clamp(1, 64);
    let keep = parsed.enum_value("oldItemHandling") == Some("keep");
    let item_name = names::item_name(&identifier);
    if parsed.has("block") {
        let pos = super::block_position(cx, parsed, "position").unwrap_or_default();
        replace_container_item(env, cx, parsed, pos, &identifier, amount, keep);
        return;
    }
    let Some(found) = parsed.target("target").and_then(|t| targets(env, cx, t)) else {
        return;
    };
    // Un item du catalogue de BDS absent du registre de mc-rs : même réponse que `/give`, jamais
    // de l'air posé en silence.
    let Some(stack) = replacement_stack(&identifier, amount, parsed) else {
        cx.out
            .error("commands.give.item.notFound", vec![identifier]);
        return;
    };
    let mut done = 0;
    for target in &found {
        if !target.is_player {
            let failed = [
                slot_type.clone(),
                slot_id.to_string(),
                amount.to_string(),
                item_name.clone(),
            ];
            if replace_mob_item(env, cx, target, &failed, keep, &stack) {
                done += 1;
            }
            continue;
        }
        let Some(addr) = addr_of(env, target) else {
            cx.out.error(
                "commands.replaceitem.failed",
                vec![
                    slot_type.clone(),
                    slot_id.to_string(),
                    amount.to_string(),
                    item_name.clone(),
                ],
            );
            continue;
        };
        let held = env.rt.player_held_slot(addr);
        let Some((key, index, slots)) = equipment_slot(&slot_type, slot_id, held) else {
            cx.out.error(
                "commands.replaceitem.failed",
                vec![
                    slot_type.clone(),
                    slot_id.to_string(),
                    amount.to_string(),
                    item_name.clone(),
                ],
            );
            continue;
        };
        if slot_id < 0 || slot_id >= slots {
            cx.out.error(
                "commands.replaceitem.badSlotNumber",
                vec![slot_id.to_string(), "0".into(), (slots - 1).to_string()],
            );
            continue;
        }
        if keep
            && env
                .rt
                .player_slot_item(addr, key, index)
                .is_some_and(|i| !i.is_air())
        {
            cx.out.error(
                "commands.replaceitem.failed",
                vec![
                    slot_type.clone(),
                    slot_id.to_string(),
                    amount.to_string(),
                    item_name.clone(),
                ],
            );
            continue;
        }
        if env
            .rt
            .replace_player_slot(addr, key, index, stack.clone())
            .is_ok()
        {
            cx.out.success(
                "commands.replaceitem.success.entity",
                vec![
                    slot_type.clone(),
                    slot_id.to_string(),
                    name_of(target),
                    amount.to_string(),
                    item_name.clone(),
                ],
            );
            done += 1;
        }
    }
    cx.out.count(done);
}

// --- /recipe ---

/// UnlockedRecipes (gophertunnel `unlocked_recipes.go`) : type (u32 LE), liste d'identifiants.
fn unlocked_recipes(kind: u32, recipes: &[String]) -> Vec<u8> {
    let mut w = ProtoWriter::new();
    w.write_u32_le(kind);
    w.write_var_u32(recipes.len() as u32);
    for recipe in recipes {
        w.write_string(recipe);
    }
    w.into_bytes()
}

/// `/recipe give|take <joueur> <recette|*>`.
pub fn recipe(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let give = parsed.has("give");
    let recipe = parsed.text("recipe").unwrap_or_default().to_string();
    let all = recipe == "*";
    let recipes = if all {
        crate::commands::catalog::soft_enum_values("UnlockableRecipeValues")
    } else {
        vec![recipe.clone()]
    };
    for target in &found {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        // Types : 2 nouvellement débloquées, 3 retirées, 4 toutes retirées.
        let kind = match (give, all) {
            (true, _) => 2,
            (false, true) => 4,
            (false, false) => 3,
        };
        env.rt.send_packet(
            addr,
            packet_id::UNLOCKED_RECIPES,
            &unlocked_recipes(kind, if kind == 4 { &[] } else { &recipes }),
        );
        let name = name_of(target);
        match (give, all) {
            (true, true) => cx
                .out
                .success("commands.recipes.unlockedAllRecipes", vec![name]),
            (true, false) => cx.out.success(
                "commands.recipes.unlockedRecipe",
                vec![name, recipe.clone()],
            ),
            (false, true) => cx
                .out
                .success("commands.recipes.removedAllRecipes", vec![name]),
            (false, false) => cx
                .out
                .success("commands.recipes.removedRecipe", vec![name, recipe.clone()]),
        }
    }
    cx.out.count(found.len() as u32);
}

// --- /inputpermission ---

fn permission_label(permission: &str) -> String {
    crate::commands::lang::lookup(&format!("commands.inputpermission.{permission}"))
        .unwrap_or(permission)
        .to_string()
}

/// `/inputpermission set <joueurs> <permission> enabled|disabled`,
/// `/inputpermission query <joueurs> <permission> [état]`.
///
/// BDS renvoie ici des messages déjà formatés en anglais, avec des paramètres qui ne correspondent
/// pas au gabarit (`Jump input disabled for Steve  ` et `['1']`) : ils sont reproduits tels quels.
pub fn inputpermission(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "targets") else {
        return;
    };
    let permission = parsed.text("permission").unwrap_or_default().to_string();
    let Some(bit) = input_lock_bit(&permission) else {
        cx.out
            .error("commands.inputpermission.set.missingpermission", Vec::new());
        return;
    };
    let label = permission_label(&permission);
    let state = parsed.enum_value("state");
    if parsed.has("option") && parsed.text("option") == Some("set") {
        let enabled = state == Some("enabled");
        for target in &found {
            let Some(addr) = addr_of(env, target) else {
                continue;
            };
            let name = target.name.clone().unwrap_or_default();
            let locks = {
                let entry = env.rt.command_state().input_locks.entry(name).or_default();
                if enabled {
                    entry.0 &= !bit;
                } else {
                    entry.0 |= bit;
                }
                entry.0
            };
            let mut w = ProtoWriter::new();
            w.write_var_u32(locks);
            env.rt
                .send_packet(addr, packet_id::UPDATE_CLIENT_INPUT_LOCKS, &w.into_bytes());
        }
        let state_text = if enabled { "enabled" } else { "disabled" };
        if found.len() == 1 {
            cx.out.success(
                format!("{label} input {state_text} for {}  ", name_of(&found[0])),
                vec!["1".to_string()],
            );
        } else {
            cx.out.success(
                format!("{label} input {state_text} for {} players", found.len()),
                vec![found.len().to_string()],
            );
        }
        cx.out.count(1);
        return;
    }
    let mut enabled_names = Vec::new();
    let mut disabled_names = Vec::new();
    for target in &found {
        let name = target.name.clone().unwrap_or_default();
        let locked = env.rt.command_state().input_locks(&name).0 & bit != 0;
        if locked {
            disabled_names.push(name);
        } else {
            enabled_names.push(name);
        }
    }
    match state {
        Some(state) => {
            let names = if state == "enabled" {
                &enabled_names
            } else {
                &disabled_names
            };
            cx.out.success(
                format!("<{label}>: {} {state}", names.len()),
                vec![names.join(", ")],
            );
        }
        None => cx.out.success(
            format!(
                "<{label}>: {} enabled | {} disabled",
                enabled_names.len(),
                disabled_names.len()
            ),
            vec![enabled_names.join(", ")],
        ),
    }
    cx.out.count(1);
}

// --- /kick, /op, /deop ---

/// `/kick <joueur> <raison>`. Comme BDS 1.26.70.3 (suite `administration`), le joueur peut s'expulser
/// lui-même, et un nom qui ne désigne personne ajoute `commands.kick.not.found` au `noTargetMatch`.
pub fn kick(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(found) = players(env, cx, parsed, "name") else {
        if let Some(mc_rs_command::TargetArg::Name(name)) = parsed.target("name") {
            cx.out.error(
                "commands.kick.not.found",
                vec![name.trim_matches('"').to_string()],
            );
        }
        return;
    };
    let reason = parsed.text("reason").unwrap_or_default().trim().to_string();
    let mut done = 0;
    for target in &found {
        let Some(addr) = addr_of(env, target) else {
            continue;
        };
        let name = name_of(target);
        env.rt.kick(addr, &reason);
        if reason.is_empty() {
            cx.out.success("commands.kick.success", vec![name]);
        } else {
            cx.out
                .success("commands.kick.success.reason", vec![name, reason.clone()]);
        }
        done += 1;
    }
    cx.out.count(done);
}

fn op_common(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand, op: bool) {
    if cx.origin.is_console() {
        if let Some(mc_rs_command::TargetArg::Name(name)) = parsed.target("player") {
            let online = env.rt.selector_entities().iter().any(|e| {
                e.is_player
                    && e.name
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
            });
            if !online {
                op_offline(env, cx, name.trim_matches('"'), op);
                return;
            }
        }
    }
    let Some(found) = players(env, cx, parsed, "player") else {
        return;
    };
    let mut changed = Vec::new();
    for target in &found {
        let Some(name) = target.name.clone() else {
            continue;
        };
        let is_op = env
            .rt
            .list_ops()
            .iter()
            .any(|o| o.eq_ignore_ascii_case(&name));
        if is_op == op {
            let key = if op {
                "commands.op.failed"
            } else {
                "commands.deop.failed"
            };
            cx.out.error(key, vec![name]);
            continue;
        }
        if op {
            env.rt.op(&name);
        } else {
            env.rt.deop(&name);
        }
        if let Some(addr) = addr_of(env, target) {
            let message = if op {
                "commands.op.message"
            } else {
                "commands.deop.message"
            };
            notify(env, addr, message, &[]);
        }
        changed.push(name);
    }
    if !changed.is_empty() {
        let key = if op {
            "commands.op.success"
        } else {
            "commands.deop.success"
        };
        cx.out.success(key, vec![changed.join(", ")]);
    }
    cx.out.count(changed.len() as u32);
}

/// Console : un nom de joueur absent passe quand même dans la liste des opérateurs, comme chez PMMP
/// (`OpCommand` : `addOp` sans joueur connecté). Le banc de parité s'en sert avant la connexion du bot.
fn op_offline(env: &mut Env<'_>, cx: &mut CommandCx, name: &str, op: bool) {
    let is_op = env
        .rt
        .list_ops()
        .iter()
        .any(|o| o.eq_ignore_ascii_case(name));
    let (failed, success) = if op {
        ("commands.op.failed", "commands.op.success")
    } else {
        ("commands.deop.failed", "commands.deop.success")
    };
    if is_op == op {
        cx.out.error(failed, vec![name.to_string()]);
        return;
    }
    if op {
        env.rt.op(name);
    } else {
        env.rt.deop(name);
    }
    cx.out.success(success, vec![name.to_string()]);
    cx.out.count(1);
}

/// `/op <joueur>`.
pub fn op(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    op_common(env, cx, parsed, true);
}

/// `/deop <joueur>`.
pub fn deop(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    op_common(env, cx, parsed, false);
}
