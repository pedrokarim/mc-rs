//! Crafteur. Aucun serveur de référence ne l'implémente (PMMP, dragonfly, Allay, Nukkit) : le fonctionnement suit le
//! jeu vanilla (`CrafterBlock`, `CrafterBlockEntity`) et se vérifie sur BDS.
//!
//! Au front montant de la puissance (`triggered_bit`), 4 ticks plus tard, la grille 3 × 3 est comparée aux recettes
//! d'établi. Si une recette convient, le résultat sort par la face avant (dans le conteneur d'en face, sinon lancé),
//! chaque case perd une pièce, les contenants vides (seau, fiole) sortent aussi, et le bloc montre l'animation de
//! fabrication (`crafting`) pendant 6 ticks. Sinon, son d'échec. Les cases désactivées par le joueur
//! (`PlayerToggleCrafterSlotRequest`) restent vides ; un entonnoir remplit les cases de façon égale
//! (`CrafterBlockEntity::canPlaceItem`). Un comparateur lit le nombre de cases pleines ou désactivées.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{item_name, nbt_int, stack, BlockData};
use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction, UiRequest};
use crate::block::container::{self, max_stack, same_item};
use crate::block::facing::{horizontal_facing_from_yaw, Facing};
use crate::block::redstone::is_powered;
use crate::block::state;
use crate::block::world::{center, BlockWorld, EntityRequest};

pub const SLOTS: usize = 9;
/// Délai entre le front montant et la fabrication (vanilla `CrafterBlock::scheduleTick`, 4 ticks).
const CRAFT_DELAY: u64 = 4;
/// Durée de l'animation de fabrication (vanilla `CrafterBlockEntity::setCraftingTicksRemaining(6)`).
const CRAFTING_TICKS: i32 = 6;

pub struct Crafter;

pub static CRAFTER: Crafter = Crafter;

fn triggered(id: u32) -> bool {
    state::get_bool(id, "triggered_bit").unwrap_or(false)
}

/// Face avant, lue dans `orientation` (`<avant>_<haut>`, ex. `north_up`).
pub fn front(id: u32) -> Facing {
    state::get_str(id, "orientation")
        .and_then(|o| o.split('_').next())
        .and_then(|f| match f {
            "up" => Some(Facing::Up),
            "down" => Some(Facing::Down),
            other => Facing::from_cardinal_name(other),
        })
        .unwrap_or(Facing::North)
}

fn face_name(f: Facing) -> &'static str {
    match f {
        Facing::Up => "up",
        Facing::Down => "down",
        other => other.cardinal_name().unwrap_or("north"),
    }
}

/// Case désactivée par le joueur.
pub fn is_disabled(data: &BlockData, slot: usize) -> bool {
    data.disabled_slots & (1 << slot) != 0
}

/// Vanilla `CrafterBlockEntity::canPlaceItem` : case active, pas pleine, et aucune case active suivante vide ou
/// moins remplie du même objet.
pub fn can_place(slots: &[ItemStack], data: &BlockData, slot: usize, item: &ItemStack) -> bool {
    if is_disabled(data, slot) {
        return false;
    }
    let current = &slots[slot];
    if current.is_air() {
        return true;
    }
    if !same_item(current, item) || current.count >= max_stack(current) {
        return false;
    }
    !(slot + 1..SLOTS).any(|i| {
        !is_disabled(data, i)
            && (slots[i].is_air()
                || (slots[i].count < current.count && same_item(&slots[i], current)))
    })
}

/// Un entonnoir ou un dropper verse une pièce dans le crafteur (vanilla `HopperBlockEntity::addItem` : première
/// case qui l'accepte).
pub fn give(w: &mut BlockWorld, pos: [i32; 3], item: ItemStack) -> bool {
    let data = w
        .block_entity(pos)
        .map(|be| be.data.clone())
        .unwrap_or_default();
    let Some(slots) = container::inventory_mut(w, pos) else {
        return false;
    };
    let Some(slot) = (0..SLOTS).find(|&i| can_place(slots, &data, i, &item)) else {
        return false;
    };
    if slots[slot].is_air() {
        slots[slot] = ItemStack { count: 1, ..item };
    } else {
        slots[slot].count += 1;
    }
    w.update_around(pos);
    true
}

/// Signal lu par un comparateur (vanilla `CrafterBlockEntity::getRedstoneSignal`).
pub fn comparator_level(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    let Some(be) = w.block_entity(pos) else {
        return 0;
    };
    (0..SLOTS)
        .filter(|&i| is_disabled(&be.data, i) || be.items.get(i).is_some_and(|s| !s.is_air()))
        .count() as u8
}

/// Le joueur active ou désactive une case (une case désactivée doit être vide).
pub fn toggle_slot(w: &mut BlockWorld, pos: [i32; 3], slot: u8, disabled: bool) -> bool {
    let slot = usize::from(slot);
    if slot >= SLOTS || state::short_name(w.get(pos)) != "crafter" {
        return false;
    }
    container::inventory_mut(w, pos);
    let Some(be) = w.block_entity_mut(pos) else {
        return false;
    };
    if disabled && !be.items[slot].is_air() {
        return false;
    }
    if disabled {
        be.data.disabled_slots |= 1 << slot;
    } else {
        be.data.disabled_slots &= !(1 << slot);
    }
    w.world_sound("crafter.disable_slot", center(pos));
    w.send_block_entity(pos);
    w.update_around(pos);
    true
}

/// Contenant rendu par un ingrédient (seaux, fioles).
fn remainder(item: &ItemStack) -> Option<ItemStack> {
    let name = match item_name(item)? {
        "minecraft:water_bucket"
        | "minecraft:lava_bucket"
        | "minecraft:milk_bucket"
        | "minecraft:powder_snow_bucket" => "minecraft:bucket",
        "minecraft:honey_bottle" | "minecraft:dragon_breath" => "minecraft:glass_bottle",
        _ => return None,
    };
    stack(name, 1)
}

/// Sortie d'un objet par la face avant : dans le conteneur d'en face, sinon lancé (vanilla
/// `CrafterBlock::dispenseItem`).
fn eject(w: &mut BlockWorld, pos: [i32; 3], face: Facing, mut item: ItemStack) {
    let target = face.side(pos);
    while item.count > 0 && container::kind_of(w.get(target)).is_some() {
        let one = ItemStack {
            count: 1,
            ..item.clone()
        };
        if !container::give(w, target, face == Facing::Down, one) {
            break;
        }
        item.count -= 1;
    }
    if item.count == 0 {
        return;
    }
    let c = center(pos);
    let o = face.offset();
    let position = [
        c[0] + o[0] as f32 * 0.7,
        c[1] + o[1] as f32 * 0.7 - if face.is_horizontal() { 0.15625 } else { 0.125 },
        c[2] + o[2] as f32 * 0.7,
    ];
    let motion = [o[0] as f32 * 0.2, o[1] as f32 * 0.2, o[2] as f32 * 0.2];
    w.spawn(EntityRequest::ThrowItem {
        position,
        item,
        motion,
    });
}

/// Vanilla `CrafterBlock::dispenseFrom`.
fn craft(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let Some(slots) = container::inventory(w, pos).map(<[ItemStack]>::to_vec) else {
        return;
    };
    let output = crate::crafting::RECIPE_DB
        .get()
        .and_then(|db| db.match_crafting(&slots, 3))
        .and_then(|out| out.first().cloned())
        .filter(|out| !out.is_air());
    let Some(output) = output else {
        w.world_sound("crafter.fail", center(pos));
        return;
    };
    if let Some(be) = w.block_entity_mut(pos) {
        be.data.crafting_ticks = CRAFTING_TICKS;
    }
    if let Some(next) = state::with_bool(id, "crafting", true) {
        w.set(pos, next);
    }
    w.schedule(pos, 1);
    let face = front(id);
    eject(w, pos, face, output);
    let mut rest = Vec::new();
    if let Some(slots) = container::inventory_mut(w, pos) {
        for slot in slots.iter_mut().filter(|s| !s.is_air()) {
            if let Some(r) = remainder(slot) {
                rest.push(r);
            }
            slot.count -= 1;
            if slot.count == 0 {
                *slot = ItemStack::AIR;
            }
        }
    }
    for r in rest {
        eject(w, pos, face, r);
    }
    w.world_sound("crafter.craft", center(pos));
    w.update_around(pos);
}

impl Behavior for Crafter {
    /// Vanilla `CrafterBlock::getStateForPlacement` : face avant vers le joueur ; regardé de dessus ou de dessous,
    /// le haut suit la direction du joueur.
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        let mut id = ctx.block;
        if let Some(player) = ctx.player {
            let horizontal = horizontal_facing_from_yaw(player.yaw);
            let front = if player.pitch > 45.0 {
                Facing::Up
            } else if player.pitch < -45.0 {
                Facing::Down
            } else {
                horizontal.opposite()
            };
            let top = match front {
                Facing::Up => horizontal,
                Facing::Down => horizontal.opposite(),
                _ => Facing::Up,
            };
            let orientation = format!("{}_{}", face_name(front), face_name(top));
            id = state::with_str(id, "orientation", &orientation).unwrap_or(id);
        }
        tx.add(ctx.replace_pos, id);
        true
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        container::inventory_mut(w, pos);
        self.on_nearby_block_change(w, pos, id);
    }

    fn on_interact(
        &self,
        _w: &mut BlockWorld,
        _pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        ctx.ui = Some(UiRequest::Container);
        true
    }

    /// Vanilla `CrafterBlock::neighborChanged`.
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let powered = is_powered(w, pos);
        if powered && !triggered(id) {
            if let Some(next) = state::with_bool(id, "triggered_bit", true) {
                w.set(pos, next);
            }
            w.schedule(pos, CRAFT_DELAY);
        } else if !powered && triggered(id) {
            let next = state::with_bool(id, "triggered_bit", false)
                .and_then(|n| state::with_bool(n, "crafting", false));
            if let Some(next) = next {
                w.set(pos, next);
            }
        }
    }

    /// Fabrication au front montant, puis fin de l'animation (`CrafterBlockEntity::serverTick`).
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let ticks = w.block_entity(pos).map_or(0, |be| be.data.crafting_ticks);
        if ticks > 0 {
            let left = ticks - 1;
            if let Some(be) = w.block_entity_mut(pos) {
                be.data.crafting_ticks = left;
            }
            if left == 0 {
                if let Some(next) = state::with_bool(id, "crafting", false) {
                    w.set(pos, next);
                }
            } else {
                w.schedule(pos, 1);
            }
            if triggered(id) || left > 0 {
                return;
            }
        }
        if triggered(id) {
            craft(w, pos, id);
        }
    }
}

/// NBT du crafteur : clés relevées dans `bedrock_server.exe` (`disabled_slots`, `crafting_ticks_remaining`).
// shortcut: types (Short, Int) pas encore observés sur BDS, à vérifier par un scénario de crafteur avant de rendre le chantier
pub fn write_nbt(data: &BlockData, c: &mut NbtCompound) {
    c.insert(
        "crafting_ticks_remaining".into(),
        NbtTag::Int(data.crafting_ticks),
    );
    c.insert(
        "disabled_slots".into(),
        NbtTag::Short(data.disabled_slots as i16),
    );
}

pub fn read_nbt(data: &mut BlockData, c: &NbtCompound) {
    data.crafting_ticks = nbt_int(c, "crafting_ticks_remaining").unwrap_or(0).max(0);
    data.disabled_slots = nbt_int(c, "disabled_slots").unwrap_or(0) as u16 & 0x1ff;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(disabled: u16) -> BlockData {
        BlockData {
            disabled_slots: disabled,
            ..Default::default()
        }
    }

    #[test]
    fn hopper_fills_slots_evenly_and_skips_disabled() {
        let planks = stack("minecraft:oak_planks", 1).unwrap();
        let mut slots = vec![ItemStack::AIR; SLOTS];
        let d = data(0b10);
        // Case 0 vide : acceptée. Case 1 désactivée : refusée.
        assert!(can_place(&slots, &d, 0, &planks));
        assert!(!can_place(&slots, &d, 1, &planks));
        slots[0] = planks.clone();
        // Case 0 occupée alors qu'une case active suivante est vide : refusée.
        assert!(!can_place(&slots, &d, 0, &planks));
        assert!(can_place(&slots, &d, 2, &planks));
    }
}
