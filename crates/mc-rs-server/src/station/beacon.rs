//! Balise. PMMP n'en a qu'un bloc lumineux (`block\Beacon` : « TODO ») et sa block entity (`primary`,
//! `secondary`) ; le reste est porté de dragonfly : pyramide recomptée toutes les 80 ticks
//! (`Beacon::recalculateLevel`, couches de fer, d'or, de diamant, d'émeraude ou de netherite), effets donnés aux
//! joueurs à portée si le faisceau n'est pas masqué (`broadcastBeaconEffects`), paiement validé par niveau
//! (`handler_beacon.go`).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{nbt_int, short_name, BlockData, Craft, CraftContext};
use crate::block::physics;
use crate::block::state;
use crate::block::world::{BlockWorld, EntityRequest};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::effects::{EffectInstance, EffectKind};
use crate::world::chunk_cache::ChunkCache;

/// dragonfly `Beacon::Tick` : tous les 80 ticks.
const PULSE_TICKS: u64 = 80;

/// Blocs de la pyramide (dragonfly `BeaconSource`).
fn powers_beacon(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "iron_block" | "gold_block" | "diamond_block" | "emerald_block" | "netherite_block"
    )
}

/// Objets acceptés en paiement (dragonfly `item.BeaconPayment`).
fn is_payment(item: &ItemStack) -> bool {
    matches!(
        short_name(item),
        "iron_ingot" | "gold_ingot" | "diamond" | "emerald" | "netherite_ingot"
    )
}

/// dragonfly `validBeaconEffect` : effets proposés selon le niveau de la pyramide.
pub fn valid_effect(id: i32, level: u8) -> bool {
    match id {
        0 => true,
        1 | 3 => level >= 1,
        8 | 11 => level >= 2,
        5 => level >= 3,
        10 => level >= 4,
        _ => false,
    }
}

/// `BeaconPayment` : l'objet de la case de paiement part, les effets choisis sont gardés par la balise.
pub fn pay(
    slots: &[ItemStack],
    primary: i32,
    secondary: i32,
    ctx: &mut CraftContext,
) -> Result<Craft, String> {
    let payment = slots.first().ok_or("no beacon slot")?;
    if !is_payment(payment) {
        return Err(format!("{} cannot pay a beacon", short_name(payment)));
    }
    let level = ctx.beacon_level;
    if !valid_effect(primary, level) {
        return Err(format!(
            "primary effect {primary} not allowed at level {level}"
        ));
    }
    if !valid_effect(secondary, level) || (level < 4 && secondary != 0) {
        return Err(format!(
            "secondary effect {secondary} not allowed at level {level}"
        ));
    }
    ctx.effects.beacon = Some((primary, secondary));
    Ok(Craft {
        output: ItemStack::AIR,
        consume: vec![(0, payment.count)],
    })
}

/// dragonfly `recalculateLevel` : couches complètes sous la balise, quatre au plus.
pub fn pyramid_level(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    let mut level = 0;
    for layer in 1..=4 {
        let y = pos[1] - layer;
        for x in pos[0] - layer..=pos[0] + layer {
            for z in pos[2] - layer..=pos[2] + layer {
                if !powers_beacon(w.get([x, y, z])) {
                    return level;
                }
            }
        }
        level += 1;
    }
    level
}

/// dragonfly `obstructed` : faisceau masqué par un bloc opaque au-dessus de la balise.
fn obstructed(w: &BlockWorld, pos: [i32; 3]) -> bool {
    let top = pos[1] + 320;
    (pos[1] + 1..top).any(|y| {
        let id = w.get([pos[0], y, pos[2]]);
        physics::light_dampening(id) >= 15 && state::short_name(id) != "bedrock"
    })
}

/// Balises des chunks actifs : toutes les 80 ticks, niveau recompté et effets envoyés aux joueurs à portée.
pub fn tick(cache: &mut ChunkCache, chunks: &[(i32, i32)]) {
    if !cache.block_updates.tick.is_multiple_of(PULSE_TICKS) {
        return;
    }
    for pos in cache.block_entity_positions(chunks, &[BlockEntityKind::Beacon]) {
        let mut w = BlockWorld::new(cache);
        pulse(&mut w, pos);
    }
}

fn pulse(w: &mut BlockWorld, pos: [i32; 3]) {
    let level = pyramid_level(w, pos);
    let Some(be) = w.block_entity_mut(pos) else {
        return;
    };
    be.data.beacon_levels = i32::from(level);
    let (primary, secondary) = (be.data.beacon_primary, be.data.beacon_secondary);
    if level == 0 || obstructed(w, pos) {
        return;
    }
    let effects = pulse_effects(level, primary, secondary);
    if effects.is_empty() {
        return;
    }
    w.spawn(EntityRequest::BeaconEffects {
        position: pos,
        radius: 10 + i32::from(level) * 10,
        effects,
    });
}

/// dragonfly `broadcastBeaconEffects` : durée 9 + 2 × niveau secondes (une de moins au niveau 4), effet primaire
/// filtré par niveau, secondaire au niveau 4 seulement (niveau II du primaire s'il est le même).
pub fn pulse_effects(level: u8, primary: i32, secondary: i32) -> Vec<EffectInstance> {
    let mut seconds = 9 + i32::from(level) * 2;
    if level == 4 {
        seconds -= 1;
    }
    let ticks = seconds * 20;
    let mut primary = EffectKind::from_id(primary as u8).filter(|_| primary > 0);
    let mut secondary_kind = None;
    match level {
        0 => primary = None,
        1 => {
            if matches!(
                primary,
                Some(EffectKind::Resistance | EffectKind::JumpBoost | EffectKind::Strength)
            ) {
                primary = None;
            }
        }
        2 => {
            if primary == Some(EffectKind::Strength) {
                primary = None;
            }
        }
        3 => {}
        _ => secondary_kind = EffectKind::from_id(secondary as u8).filter(|_| secondary > 0),
    }
    let ambient = |kind, amplifier| {
        let mut e = EffectInstance::new(kind, ticks, amplifier);
        e.ambient = true;
        e
    };
    let mut out = Vec::new();
    if let Some(p) = primary {
        match secondary_kind {
            Some(s) if s == p => out.push(ambient(p, 1)),
            Some(s) => {
                out.push(ambient(p, 0));
                out.push(ambient(s, 0));
            }
            None => out.push(ambient(p, 0)),
        }
    }
    out
}

/// Niveau actuel de la pyramide de la balise en `pos` (fenêtre ouverte).
pub fn level_at(cache: &mut ChunkCache, pos: [i32; 3]) -> u8 {
    pyramid_level(&BlockWorld::new(cache), pos)
}

/// Les effets payés sont gardés par la balise (block entity créée au besoin).
pub fn set_effects(cache: &mut ChunkCache, pos: [i32; 3], primary: i32, secondary: i32) {
    let mut w = BlockWorld::new(cache);
    if state::short_name(w.get(pos)) != "beacon" {
        return;
    }
    if !w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::Beacon)
    {
        w.set_block_entity(BlockEntity::new(BlockEntityKind::Beacon, pos));
    }
    if let Some(be) = w.block_entity_mut(pos) {
        be.data.beacon_primary = primary;
        be.data.beacon_secondary = secondary;
    }
    w.send_block_entity(pos);
}

/// `primary`, `secondary` (PMMP `tile\Beacon::writeSaveData`, Int).
pub fn write_nbt(data: &BlockData, c: &mut NbtCompound) {
    c.insert("primary".into(), NbtTag::Int(data.beacon_primary));
    c.insert("secondary".into(), NbtTag::Int(data.beacon_secondary));
}

pub fn read_nbt(data: &mut BlockData, c: &NbtCompound) {
    data.beacon_primary = nbt_int(c, "primary").unwrap_or(0);
    data.beacon_secondary = nbt_int(c, "secondary").unwrap_or(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{flat_cache, ground};

    #[test]
    fn effects_follow_the_level() {
        assert!(pulse_effects(1, 5, 0).is_empty(), "force au niveau 1");
        let one = pulse_effects(1, 1, 0);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].duration_ticks, 11 * 20);
        let full = pulse_effects(4, 1, 1);
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].amplifier, 1);
        assert_eq!(full[0].duration_ticks, 16 * 20);
        assert_eq!(pulse_effects(4, 3, 10).len(), 2);
        assert!(valid_effect(10, 4) && !valid_effect(10, 3) && !valid_effect(2, 4));
    }

    #[test]
    fn pyramid_of_iron_counts_layers() {
        let mut cache = flat_cache("beacon");
        let y = ground(&mut cache) + 2;
        let iron = state::default_state("minecraft:iron_block").unwrap();
        for x in -1..=1 {
            for z in -1..=1 {
                cache.set_block(x, y, z, iron);
            }
        }
        let w = BlockWorld::new(&mut cache);
        assert_eq!(pyramid_level(&w, [0, y + 1, 0]), 1);
        assert_eq!(pyramid_level(&w, [5, y + 1, 5]), 0);
    }

    #[test]
    fn payment_needs_a_valid_item_and_level() {
        let iron = crate::block::world::item_stack("minecraft:iron_ingot", 1).unwrap();
        let mut ctx = CraftContext {
            beacon_level: 2,
            ..Default::default()
        };
        let craft = pay(std::slice::from_ref(&iron), 11, 0, &mut ctx).unwrap();
        assert_eq!(craft.consume, vec![(0, 1)]);
        assert_eq!(ctx.effects.beacon, Some((11, 0)));
        assert!(pay(std::slice::from_ref(&iron), 5, 0, &mut ctx).is_err());
        assert!(pay(std::slice::from_ref(&iron), 1, 10, &mut ctx).is_err());
        let dirt = crate::block::world::item_stack("minecraft:dirt", 1).unwrap();
        assert!(pay(&[dirt], 1, 0, &mut ctx).is_err());
    }
}
