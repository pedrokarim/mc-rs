//! Fil de déclenchement (`trip_wire`) et crochets (`tripwire_hook`), port d'Allay
//! (`BlockTripWireBaseComponentImpl`, `BlockTripwireHookBaseComponentImpl`) : deux crochets face à face, reliés
//! par 1 à 40 fils, s'attachent (`attached_bit`) ; une entité sur un fil l'alimente (`powered_bit`) et les
//! crochets émettent 15 (forte vers leur bloc d'appui). Le fil est vérifié toutes les 10 ticks tant qu'il est
//! enfoncé. Branches `minecraft:connection_*` du fil : fil ou crochet tourné vers lui de ce côté.

use super::MAX_POWER;
use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::{self, Facing};
use crate::block::families::adjacent_support;
use crate::block::state;
use crate::block::world::BlockWorld;

/// Distance maximale entre deux crochets (Allay `MAX_DISTANCE`, exclue).
const MAX_DISTANCE: i32 = 42;
/// Vérification d'un fil enfoncé.
const CHECK_INTERVAL: u64 = 10;

fn is_hook(id: u32) -> bool {
    state::short_name(id) == "tripwire_hook"
}

fn is_wire(id: u32) -> bool {
    state::short_name(id) == "trip_wire"
}

/// Face vers laquelle le crochet est tourné (le fil part de ce côté), `direction` codé SWNE.
fn hook_facing(id: u32) -> Option<Facing> {
    facing::from_swne_value(state::get_int(id, "direction")?)
}

fn bit(id: u32, key: &str) -> bool {
    state::get_bool(id, key).unwrap_or(false)
}

fn connection_key(face: Facing) -> &'static str {
    match face {
        Facing::North => "minecraft:connection_north",
        Facing::South => "minecraft:connection_south",
        Facing::West => "minecraft:connection_west",
        _ => "minecraft:connection_east",
    }
}

/// Branches du fil : fil voisin, ou crochet tourné vers lui.
fn with_connections(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
    let mut out = id;
    for face in Facing::HORIZONTAL {
        let other = w.get(face.side(pos));
        let connected =
            is_wire(other) || (is_hook(other) && hook_facing(other) == Some(face.opposite()));
        out = state::with_bool(out, connection_key(face), connected).unwrap_or(out);
    }
    out
}

// ------------------------------------------------------------------------------------------------- Crochet

pub struct TripwireHook;

impl TripwireHook {
    /// Allay `calculateState` : cherche le crochet d'en face, recalcule l'attache et la puissance des deux.
    pub fn calculate(w: &mut BlockWorld, pos: [i32; 3], id: u32, on_break: bool) {
        let Some(facing) = hook_facing(id) else {
            return;
        };
        let was_attached = bit(id, "attached_bit");
        let was_powered = bit(id, "powered_bit");
        let mut can_connect = !on_break;
        let mut powered = false;
        let mut distance = 0;
        let mut wires: Vec<[i32; 3]> = Vec::new();
        let mut scan = pos;
        for i in 1..MAX_DISTANCE {
            scan = facing.side(scan);
            let scanned = w.get(scan);
            if is_hook(scanned) {
                if hook_facing(scanned) == Some(facing.opposite()) {
                    distance = i;
                }
                break;
            }
            if is_wire(scanned) {
                powered |= !bit(scanned, "disarmed_bit") && bit(scanned, "powered_bit");
                wires.push(scan);
            } else {
                can_connect = false;
            }
        }
        can_connect = can_connect && distance > 1;
        powered = powered && can_connect;
        if distance > 0 {
            let other = [
                pos[0] + facing.offset()[0] * distance,
                pos[1],
                pos[2] + facing.offset()[2] * distance,
            ];
            let other_id = w.get(other);
            if is_hook(other_id) {
                Self::write(w, other, other_id, can_connect, powered);
            }
        }
        if !on_break {
            Self::write(w, pos, id, can_connect, powered);
        }
        if was_attached != can_connect {
            for wire in wires {
                let wire_id = w.get(wire);
                if let Some(new_id) = state::with_bool(wire_id, "attached_bit", can_connect) {
                    if new_id != wire_id {
                        w.set(wire, new_id);
                    }
                }
            }
        }
        let _ = was_powered;
    }

    fn write(w: &mut BlockWorld, pos: [i32; 3], id: u32, attached: bool, powered: bool) {
        let was_attached = bit(id, "attached_bit");
        let was_powered = bit(id, "powered_bit");
        if was_attached == attached && was_powered == powered {
            return;
        }
        let Some(new_id) = state::with_bool(id, "attached_bit", attached)
            .and_then(|i| state::with_bool(i, "powered_bit", powered))
        else {
            return;
        };
        w.set(pos, new_id);
        let center = crate::block::world::center(pos);
        if powered != was_powered {
            w.sound(if powered { "power.on" } else { "power.off" }, center);
        } else if attached && !was_attached {
            w.sound("attach", center);
        } else if !attached && was_attached {
            w.sound("detach", center);
        }
    }
}

impl Behavior for TripwireHook {
    /// Allay `place` : sur la face d'un bloc plein, tourné à l'opposé de son appui.
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !ctx.face.is_horizontal()
            || !adjacent_support(w, ctx.replace_pos, ctx.face.opposite()).is_full()
        {
            return false;
        }
        let Some(id) = facing::swne_value(ctx.face)
            .and_then(|value| state::with_int(ctx.block, "direction", value))
        else {
            return false;
        };
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Self::calculate(w, pos, id, false);
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        w.remove(pos);
        if bit(id, "attached_bit") || bit(id, "powered_bit") {
            Self::calculate(w, pos, id, true);
        }
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(facing) = hook_facing(id) {
            if !adjacent_support(w, pos, facing.opposite()).is_full() {
                w.break_naturally(pos);
            }
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        Self::calculate(w, pos, id, false);
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        if bit(id, "powered_bit") {
            MAX_POWER
        } else {
            0
        }
    }

    fn strong_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if bit(id, "powered_bit") && hook_facing(id).map(Facing::opposite) == Some(face) {
            MAX_POWER
        } else {
            0
        }
    }
}

// ----------------------------------------------------------------------------------------------------- Fil

pub struct Tripwire;

/// Allay `updateAdjacentHooks` : les crochets tournés vers ce fil, au bout d'une ligne de fils, se recalculent au
/// tick suivant.
fn update_hooks(w: &mut BlockWorld, pos: [i32; 3]) {
    for face in Facing::HORIZONTAL {
        let mut scan = pos;
        for _ in 1..MAX_DISTANCE {
            scan = face.side(scan);
            let id = w.get(scan);
            if is_hook(id) {
                if hook_facing(id) == Some(face.opposite()) {
                    w.schedule(scan, 1);
                }
                break;
            }
            if !is_wire(id) {
                break;
            }
        }
    }
}

fn entity_on(w: &BlockWorld, pos: [i32; 3]) -> bool {
    let min = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
    let max = [
        pos[0] as f32 + 1.0,
        pos[1] as f32 + 0.15625,
        pos[2] as f32 + 1.0,
    ];
    !super::sources::entities_in(w, min, max).is_empty()
}

/// Une entité est sur le fil en `pos`.
pub fn on_entity_inside(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if bit(id, "powered_bit") || !entity_on(w, pos) {
        return;
    }
    if let Some(new_id) = state::with_bool(id, "powered_bit", true) {
        w.set(pos, new_id);
        update_hooks(w, pos);
        w.schedule(pos, CHECK_INTERVAL);
    }
}

impl Behavior for Tripwire {
    /// Fil posé par le joueur sur la pierre : BDS 1.26.70.3 le rend suspendu (`suspended_bit` 1, dès la réponse au
    /// clic, `objets/pose-de-bloc-string`), comme le fil posé en l'air par commande (`support::command_trip_wire`).
    // shortcut: relevé sur la pierre seulement ; le fil posé par le joueur sur un autre appui (dalle, fil voisin)
    // reste à mesurer.
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let id = with_connections(w, ctx.replace_pos, ctx.block);
        tx.add(
            ctx.replace_pos,
            state::with_bool(id, "suspended_bit", true).unwrap_or(id),
        );
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        update_hooks(w, pos);
    }

    /// Allay `onBreak` : casser le fil (sans cisailles) le déclenche une dernière fois.
    // shortcut: les cisailles ne désarment pas le fil (le crochet `on_break` ne connaît pas l'outil), à faire quand Behavior::on_break recevra l'item
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(new_id) = state::with_bool(id, "powered_bit", true) {
            w.set(pos, new_id);
            update_hooks(w, pos);
        }
        w.remove(pos);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let shaped = with_connections(w, pos, id);
        if shaped != id {
            w.set_without_update(pos, shaped);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !bit(id, "powered_bit") {
            return;
        }
        if entity_on(w, pos) {
            w.schedule(pos, CHECK_INTERVAL);
        } else if let Some(new_id) = state::with_bool(id, "powered_bit", false) {
            w.set(pos, new_id);
            update_hooks(w, pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::redstone::sources::{EntityBox, EntityKind};
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn hooks_attach_and_power_when_an_entity_crosses() {
        let mut cache = flat_cache("tripwire");
        let y = ground(&mut cache);
        cache.set_block(-1, y, 0, BLOCKS.stone);
        cache.set_block(5, y, 0, BLOCKS.stone);
        // Crochet ouest tourné vers l'est, crochet est tourné vers l'ouest, trois fils entre les deux.
        let hook = BLOCKS.get("minecraft:tripwire_hook");
        let east =
            state::with_int(hook, "direction", facing::swne_value(Facing::East).unwrap()).unwrap();
        let west =
            state::with_int(hook, "direction", facing::swne_value(Facing::West).unwrap()).unwrap();
        for x in 1..=3 {
            cache.set_block(x, y, 0, BLOCKS.get("minecraft:trip_wire"));
        }
        cache.set_block(0, y, 0, east);
        cache.set_block(4, y, 0, west);
        {
            let mut w = BlockWorld::new(&mut cache);
            TripwireHook::calculate(&mut w, [0, y, 0], east, false);
        }
        run(&mut cache, 1);
        assert!(bit(block(&cache, [0, y, 0]), "attached_bit"));
        assert!(bit(block(&cache, [4, y, 0]), "attached_bit"));
        assert!(bit(block(&cache, [2, y, 0]), "attached_bit"));
        // Une entité sur le fil du milieu.
        cache.block_updates.redstone.entities = vec![EntityBox::at_feet(
            EntityKind::Player,
            [2.5, y as f32, 0.5],
            0.6,
            1.8,
        )];
        run(&mut cache, 3);
        assert!(bit(block(&cache, [0, y, 0]), "powered_bit"));
        assert!(bit(block(&cache, [4, y, 0]), "powered_bit"));
        cache.block_updates.redstone.entities.clear();
        run(&mut cache, 12);
        assert!(!bit(block(&cache, [0, y, 0]), "powered_bit"));
    }
}
