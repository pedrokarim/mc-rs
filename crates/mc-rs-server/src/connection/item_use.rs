//! Usage des objets par le joueur, port de PMMP `Player::useHeldItem`, `consumeHeldItem`,
//! `releaseHeldItem`, `selectHotbarSlot` et `returnItemsFromAction`, avec les `Item::onClickAir`
//! des objets de `player/items.rs`. Les deux routes du client y arrivent : InventoryTransaction
//! (`inventory.rs`) et l'ItemInteractionData de PlayerAuthInput (`movement.rs`).

use rand::Rng;
use tracing::debug;

use mc_rs_proto::packets::combat;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};

use super::Connection;
use crate::attribute::ids;
use crate::combat_packets::{self, actor_event};
use crate::dimensions::DimensionId;
use crate::inventory_manager::InvKey;
use crate::player::items::{self, Consumable, ItemUse, OnConsume, StartCondition};
use crate::player::WorldRequest;

/// `UseItemTransactionData::ACTION_CLICK_BLOCK` et `ACTION_CLICK_AIR`.
pub(super) const ACTION_CLICK_BLOCK: u32 = 0;
pub(super) const ACTION_CLICK_AIR: u32 = 1;
/// `ReleaseItemTransactionData::ACTION_RELEASE`.
pub(super) const ACTION_RELEASE: u32 = 0;

/// Sons de la corne de chèvre par type (`GoatHornSound`, méta = `GoatHornTypeIds`).
const HORN_CALLS: [&str; 8] = [
    "horn_call0",
    "horn_call1",
    "horn_call2",
    "horn_call3",
    "horn_call4",
    "horn_call5",
    "horn_call6",
    "horn_call7",
];

/// Résultat de `Item::onClickAir` et `onReleaseUsing` (`ItemUseResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UseResult {
    None,
    Fail,
    Success,
}

/// `Item::equalsExact` : même objet, même méta, même nombre, mêmes données.
fn same_stack(a: &ItemStack, b: &ItemStack) -> bool {
    if a.is_air() || b.is_air() {
        return a.is_air() && b.is_air();
    }
    a.id == b.id
        && a.meta == b.meta
        && a.count == b.count
        && a.block_runtime_id == b.block_runtime_id
        && a.extra_data == b.extra_data
}

/// `Item::canStackWith` : identiques au nombre près.
fn stacks_with(a: &ItemStack, b: &ItemStack) -> bool {
    a.id == b.id
        && a.meta == b.meta
        && a.block_runtime_id == b.block_runtime_id
        && a.extra_data == b.extra_data
}

/// `Item::pop` : retire un exemplaire, l'air quand il n'en reste plus.
fn popped(item: &ItemStack) -> ItemStack {
    if item.count <= 1 {
        return ItemStack::AIR;
    }
    let mut out = item.clone();
    out.count -= 1;
    out
}

fn item_name(item: &ItemStack) -> Option<&'static str> {
    if item.is_air() {
        return None;
    }
    crate::item_registry::item_name_by_id(item.id)
}

/// `Item::getMaxStackSize`.
fn max_stack(item: &ItemStack) -> u16 {
    let Some(name) = item_name(item) else {
        return 64;
    };
    crate::items_vanilla::max_stack_size(name)
        .map(|n| n as u16)
        .unwrap_or_else(|| crate::stack_sizes::max_stack_size(name))
        .max(1)
}

/// Une pile d'un exemplaire de l'objet `name`.
fn single(name: &str) -> Option<ItemStack> {
    Some(ItemStack {
        id: crate::item_registry::network_id(name)?,
        count: 1,
        meta: 0,
        block_runtime_id: 0,
        extra_data: Vec::new(),
    })
}

/// `Item::getCooldownTag` et `getCooldownTicks` : catégorie envoyée au client et durée.
fn cooldown_of(name: &str) -> Option<(&'static str, u64)> {
    match items::item_use(name) {
        ItemUse::Consume(c) => c.cooldown,
        ItemUse::GoatHorn => Some((items::cooldown_tag::GOAT_HORN, items::GOAT_HORN_COOLDOWN)),
        _ => None,
    }
}

impl Connection {
    fn is_spectator(&self) -> bool {
        self.gamemode == 3
    }

    fn is_creative(&self) -> bool {
        self.gamemode == 1
    }

    fn held_item(&self) -> ItemStack {
        self.inventory.slots[self.inventory.held_slot as usize]
            .item
            .clone()
    }

    /// `PlayerInventory::setItemInHand`.
    pub(super) fn set_held_item(&mut self, item: ItemStack) {
        let slot = self.inventory.held_slot as usize;
        self.inventory_manager
            .set_slot(&mut self.inventory, InvKey::Main, slot, item);
        self.player.held_item_dirty = true;
        // L'écouteur d'inventaire de `Player::initEntity` : l'objet en main a changé.
        self.set_using_item(false);
    }

    /// `Player::setUsingItem`, avec l'objet tenu au début de l'usage : l'écouteur d'inventaire
    /// de PMMP arrête l'usage dès que l'emplacement tenu change (`tick_item_use`).
    pub(super) fn set_using_item(&mut self, using: bool) {
        self.player.set_using_item(using);
        self.player.using_item_stack = using.then(|| (self.inventory.held_slot, self.held_item()));
    }

    /// `Player::selectHotbarSlot` pour l'emplacement d'une transaction.
    pub(super) fn select_hotbar_slot(&mut self, slot: i32) -> bool {
        if !(0..9).contains(&slot) {
            return false;
        }
        if slot as u8 == self.inventory.held_slot {
            return true;
        }
        self.inventory.held_slot = slot as u8;
        self.player.held_item_dirty = true;
        self.set_using_item(false);
        true
    }

    /// `Player::canEat` : faim, mode créatif ou difficulté paisible.
    fn can_eat(&self) -> bool {
        let hunger = self.attributes.must_get(ids::HUNGER);
        self.is_creative()
            || hunger.current_value < hunger.max_value
            || self.current_difficulty == 0
    }

    fn can_start_consuming(&self, c: &Consumable, meta: u32) -> bool {
        match c.start {
            StartCondition::Hunger => !c.requires_hunger || self.can_eat(),
            StartCondition::Always => true,
            StartCondition::HasCuredEffect => items::medicine_cured_effect(meta)
                .is_some_and(|kind| self.player.effects.get(kind).is_some()),
        }
    }

    /// `Player::hasItemCooldown`.
    fn has_item_cooldown(&self, item: &ItemStack) -> bool {
        item_name(item)
            .and_then(cooldown_of)
            .is_some_and(|(category, _)| self.player.has_cooldown(category))
    }

    /// `Player::resetItemCooldown` : la recharge commence et le client l'affiche.
    fn reset_item_cooldown(&mut self, item: &ItemStack) {
        let Some((category, ticks)) = item_name(item).and_then(cooldown_of) else {
            return;
        };
        self.player
            .item_cooldowns
            .insert(category.to_string(), self.player.game_tick + ticks);
        let payload = combat::player_start_item_cooldown(category, ticks as i32);
        self.player
            .out
            .to_self
            .push((packet_id::PLAYER_START_ITEM_COOLDOWN, payload));
    }

    // ── Routes du client ───────────────────────────────────────────────────

    /// `InGamePacketHandler::handleUseItemTransaction`, cas `ACTION_CLICK_AIR`.
    pub(super) fn handle_click_air(&mut self, hotbar_slot: i32, responses: &mut Vec<Vec<u8>>) {
        self.select_hotbar_slot(hotbar_slot);
        if self.player.is_using_item() {
            if !self.consume_held_item(responses) {
                // La faim prédite par le client est fausse : la renvoyer.
                self.attributes.must_get_mut(ids::HUNGER).desynchronized = true;
            }
            // PMMP : contournement des cornes de chèvre restées « en usage ».
            self.set_using_item(false);
            return;
        }
        self.use_held_item();
    }

    /// `InGamePacketHandler::handleReleaseItemTransaction`.
    pub(super) fn handle_release_item(&mut self, hotbar_slot: i32, action_type: u32) {
        self.select_hotbar_slot(hotbar_slot);
        if action_type == ACTION_RELEASE {
            self.release_held_item();
        }
    }

    // ── Player ─────────────────────────────────────────────────────────────

    /// `Player::useHeldItem`.
    pub fn use_held_item(&mut self) -> bool {
        let old = self.held_item();
        if self.has_item_cooldown(&old) || self.is_spectator() {
            return false;
        }
        let name = item_name(&old);
        let usage = name.map_or(ItemUse::None, items::item_use);
        let mut item = old.clone();
        let mut returned = Vec::new();
        let result = self.on_click_air(usage, &mut item, &mut returned);
        if result == UseResult::Fail {
            return false;
        }
        debug!(
            "[{}] useHeldItem {:?} → {:?}",
            self.addr,
            name.unwrap_or("air"),
            result
        );
        self.reset_item_cooldown(&old);
        self.return_items_from_action(&old, item, returned);
        let releasable = match usage {
            ItemUse::Consume(c) => self.can_start_consuming(&c, old.meta),
            ItemUse::GoatHorn | ItemUse::Spyglass => true,
            ItemUse::Wear(_) | ItemUse::None => false,
        };
        self.set_using_item(releasable);
        true
    }

    /// `Item::onClickAir` des objets qui en ont un.
    fn on_click_air(
        &mut self,
        usage: ItemUse,
        item: &mut ItemStack,
        returned: &mut Vec<ItemStack>,
    ) -> UseResult {
        match usage {
            ItemUse::Wear(slot) => {
                // `Armor::onClickAir` : la pièce portée revient en main.
                let existing = self.inventory.armor[slot].item.clone();
                let mut worn = item.clone();
                worn.count = 1;
                let rest = popped(item);
                let sound = items::armor_equip_sound(item_name(item).unwrap_or_default());
                self.inventory_manager
                    .set_slot(&mut self.inventory, InvKey::Armor, slot, worn);
                self.player.armor_dirty = true;
                self.set_held_item(existing);
                self.broadcast_sound_all(LevelSoundEvent::non_actor(sound, self.feet_position()));
                if !rest.is_air() {
                    returned.push(rest);
                }
                UseResult::Success
            }
            ItemUse::GoatHorn => {
                let sound = HORN_CALLS[(item.meta as usize).min(HORN_CALLS.len() - 1)];
                self.broadcast_sound_all(LevelSoundEvent::non_actor(sound, self.feet_position()));
                UseResult::Success
            }
            ItemUse::Consume(_) | ItemUse::Spyglass | ItemUse::None => UseResult::None,
        }
    }

    /// `Player::consumeHeldItem`.
    pub fn consume_held_item(&mut self, responses: &mut Vec<Vec<u8>>) -> bool {
        let old = self.held_item();
        let Some(name) = item_name(&old) else {
            return false;
        };
        let Some(consumable) = items::consumable(name) else {
            return false;
        };
        if self.has_item_cooldown(&old) {
            return false;
        }
        if !self.consume_object(name, old.meta, &consumable, responses) {
            return false;
        }
        debug!("[{}] consumeHeldItem {}", self.addr, name);
        self.set_using_item(false);
        self.reset_item_cooldown(&old);
        let residue = consumable.residue.and_then(single).into_iter().collect();
        self.return_items_from_action(&old, popped(&old), residue);
        true
    }

    /// `Human::consumeObject` puis `applyConsumptionResults` (Human, puis Living).
    fn consume_object(
        &mut self,
        name: &str,
        meta: u32,
        consumable: &Consumable,
        responses: &mut Vec<Vec<u8>>,
    ) -> bool {
        if consumable.food.is_some() && consumable.requires_hunger && !self.can_eat() {
            return false;
        }
        if let Some((food, saturation)) = consumable.food {
            self.hunger.add_food(&mut self.attributes, food as f32);
            self.hunger.add_saturation(&mut self.attributes, saturation);
        }
        for effect in items::consumption_effects(name, meta, &mut rand::thread_rng()) {
            self.add_effect(effect);
        }
        if consumable.food.is_some() {
            self.broadcast_sound_all(LevelSoundEvent::non_actor(
                LevelSoundEvent::BURP,
                self.feet_position(),
            ));
        }
        match consumable.on_consume {
            OnConsume::None => {}
            OnConsume::ChorusTeleport => self.chorus_teleport(responses),
            OnConsume::ClearEffects => self.clear_effects(),
            OnConsume::RemovePoison => {
                self.remove_effect(crate::effects::EffectKind::Poison);
            }
            OnConsume::BottleEmptySound => {
                self.broadcast_sound_all(LevelSoundEvent::non_actor(
                    LevelSoundEvent::BOTTLE_EMPTY,
                    self.feet_position(),
                ));
            }
            OnConsume::Cure => {
                if let Some(kind) = items::medicine_cured_effect(meta) {
                    self.remove_effect(kind);
                }
            }
        }
        true
    }

    /// `ChorusFruit::onConsume` : 16 essais dans un cube de 16 blocs autour des pieds, sur un
    /// bloc solide avec deux blocs libres au-dessus, son de l'enderman au départ et à l'arrivée.
    fn chorus_teleport(&mut self, responses: &mut Vec<Vec<u8>>) {
        let dimension =
            DimensionId::from_id(self.current_dimension).unwrap_or(DimensionId::Overworld);
        let (world_min_y, world_max_y) = (dimension.min_y(), dimension.max_y() - 1);
        let origin = self.feet_position();
        let min_x = origin[0].floor() as i32 - 8;
        let min_y = (origin[1].floor() as i32).min(world_max_y) - 8;
        let min_z = origin[2].floor() as i32 - 8;
        let mut rng = rand::thread_rng();
        for _ in 0..16 {
            let x = rng.gen_range(min_x..=min_x + 16);
            let mut y = rng.gen_range(min_y..=min_y + 16);
            let z = rng.gen_range(min_z..=min_z + 16);
            let Ok(mut cache) = self.chunk_cache.lock() else {
                return;
            };
            while y >= world_min_y && !crate::block_liquid::is_solid(cache.get_block(x, y, z)) {
                y -= 1;
            }
            if y < world_min_y {
                continue;
            }
            let blocked =
                |id: u32| crate::block_liquid::is_solid(id) || crate::player::blocks::is_liquid(id);
            if blocked(cache.get_block(x, y + 1, z)) || blocked(cache.get_block(x, y + 2, z)) {
                continue;
            }
            drop(cache);
            let target = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
            self.enderman_teleport_sound(origin);
            let eye = [target[0], target[1] + crate::player::EYE_HEIGHT, target[2]];
            let packets = self.teleport_to(eye);
            responses.extend(packets);
            self.enderman_teleport_sound(target);
            return;
        }
    }

    /// `EndermanTeleportSound` (LevelEvent).
    fn enderman_teleport_sound(&mut self, position: [f32; 3]) {
        let payload = LevelEvent {
            event_id: LevelEvent::SOUND_ENDERMAN_TELEPORT,
            position,
            event_data: 0,
        }
        .encode();
        self.player.out.to_all(packet_id::LEVEL_EVENT, payload);
    }

    /// `Player::releaseHeldItem`.
    pub fn release_held_item(&mut self) -> bool {
        let old = self.held_item();
        let mut released = false;
        if self.player.is_using_item() && !self.has_item_cooldown(&old) {
            let usage = item_name(&old).map_or(ItemUse::None, items::item_use);
            let mut item = old.clone();
            let mut returned = Vec::new();
            if self.on_release_using(usage, &mut item, &mut returned) == UseResult::Success {
                self.reset_item_cooldown(&old);
                self.return_items_from_action(&old, item, returned);
                released = true;
            }
        }
        self.set_using_item(false);
        released
    }

    /// `Item::onReleaseUsing` des objets qui en ont un (`NONE` par défaut).
    fn on_release_using(
        &mut self,
        usage: ItemUse,
        _item: &mut ItemStack,
        _returned: &mut Vec<ItemStack>,
    ) -> UseResult {
        match usage {
            ItemUse::Consume(_)
            | ItemUse::Wear(_)
            | ItemUse::GoatHorn
            | ItemUse::Spyglass
            | ItemUse::None => UseResult::None,
        }
    }

    /// `Player::returnItemsFromAction` : l'objet en main modifié par l'action, puis les objets
    /// rendus (résidu, surplus) dans l'inventaire, lâchés s'il est plein.
    fn return_items_from_action(
        &mut self,
        old: &ItemStack,
        mut new: ItemStack,
        extra: Vec<ItemStack>,
    ) {
        let mut held_changed = false;
        if !same_stack(&new, old) && same_stack(old, &self.held_item()) {
            // Changement réel, ou seulement usé ou décompté ?
            let mut replica = old.clone();
            replica.count = new.count;
            if crate::durability::max_durability(old).is_some()
                && crate::durability::max_durability(&new).is_some()
            {
                let damage = crate::durability::damage_of(&new);
                if damage <= crate::durability::max_durability(&replica).unwrap_or(0) {
                    crate::durability::set_damage(&mut replica, damage);
                }
            }
            let damaged_or_deducted = same_stack(&replica, &new);
            if !damaged_or_deducted || self.has_finite_resources() {
                if crate::durability::max_durability(&new).is_some()
                    && crate::durability::is_broken(&new)
                {
                    self.broadcast_sound_all(LevelSoundEvent::non_actor(
                        LevelSoundEvent::BREAK,
                        self.feet_position(),
                    ));
                    new = ItemStack::AIR;
                }
                self.set_held_item(new.clone());
                held_changed = true;
            }
        }
        if !held_changed {
            new = old.clone();
        }
        let mut extra = extra
            .into_iter()
            .filter(|i| !i.is_air())
            .collect::<Vec<_>>();
        if held_changed && !extra.is_empty() && new.is_air() {
            let first = extra.remove(0);
            self.set_held_item(first);
        }
        for item in extra {
            if let Some(rest) = self.add_to_inventory(item) {
                if !self.is_spectator() {
                    self.drop_item(rest);
                }
            }
        }
    }

    /// `BaseInventory::addItem` sur l'inventaire principal : d'abord sur les piles du même
    /// objet, puis dans les emplacements vides. Renvoie ce qui ne rentre pas.
    pub(super) fn add_to_inventory(&mut self, mut item: ItemStack) -> Option<ItemStack> {
        let max = max_stack(&item);
        let mut empty = Vec::new();
        for slot in 0..self.inventory.slots.len() {
            let current = &self.inventory.slots[slot].item;
            if current.is_air() {
                empty.push(slot);
                continue;
            }
            if stacks_with(current, &item) && current.count < max {
                let moved = item.count.min(max - current.count);
                let mut merged = current.clone();
                merged.count += moved;
                item.count -= moved;
                self.inventory_manager
                    .set_slot(&mut self.inventory, InvKey::Main, slot, merged);
                if item.count == 0 {
                    return None;
                }
            }
        }
        for slot in empty {
            let moved = item.count.min(max);
            let mut placed = item.clone();
            placed.count = moved;
            item.count -= moved;
            self.inventory_manager
                .set_slot(&mut self.inventory, InvKey::Main, slot, placed);
            if item.count == 0 {
                return None;
            }
        }
        Some(item)
    }

    /// `Player::dropItem` : lancé depuis 1,3 bloc au-dessus des pieds, vers le regard.
    fn drop_item(&mut self, stack: ItemStack) {
        let feet = self.feet_position();
        self.player.out.requests.push(WorldRequest::ThrowItem {
            stack,
            position: [feet[0], feet[1] + 1.3, feet[2]],
            direction: crate::player::world::direction_vector(self.yaw, self.pitch),
        });
    }

    /// `Player::onUpdate` : l'animation de consommation tous les 4 ticks d'usage, et l'arrêt
    /// de l'usage quand l'emplacement tenu a changé (écouteur d'inventaire de PMMP).
    pub(super) fn tick_item_use(&mut self) {
        if !self.player.is_using_item() {
            return;
        }
        let held = self.held_item();
        let unchanged = self
            .player
            .using_item_stack
            .as_ref()
            .is_some_and(|(slot, stack)| {
                *slot == self.inventory.held_slot && same_stack(stack, &held)
            });
        if !unchanged {
            self.set_using_item(false);
            return;
        }
        let consumable = item_name(&held).is_some_and(|n| items::consumable(n).is_some());
        if consumable && self.player.item_use_duration() % 4 == 0 {
            // `ConsumingItemAnimation` : identifiant réseau en haut, méta en bas.
            let data = (held.id << 16) | (held.meta as i32 & 0xffff);
            let payload = combat_packets::encode_actor_event(
                self.entity_runtime_id,
                actor_event::EATING_ITEM,
                data,
            );
            self.player.out.to_all(packet_id::ACTOR_EVENT, payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, count: u16) -> ItemStack {
        let mut s = single(name).unwrap();
        s.count = count;
        s
    }

    #[test]
    fn pop_leaves_air_after_the_last_item() {
        assert!(popped(&stack("minecraft:bread", 1)).is_air());
        assert_eq!(popped(&stack("minecraft:bread", 5)).count, 4);
    }

    #[test]
    fn exact_equality_compares_the_count() {
        let a = stack("minecraft:bread", 2);
        assert!(same_stack(&a, &a.clone()));
        assert!(!same_stack(&a, &stack("minecraft:bread", 1)));
        assert!(stacks_with(&a, &stack("minecraft:bread", 1)));
        assert!(same_stack(
            &ItemStack::AIR,
            &popped(&stack("minecraft:bread", 1))
        ));
    }

    #[test]
    fn cooldowns_use_the_vanilla_categories() {
        assert_eq!(
            cooldown_of("minecraft:chorus_fruit"),
            Some(("chorusfruit", 20))
        );
        assert_eq!(cooldown_of("minecraft:goat_horn"), Some(("goat_horn", 140)));
        assert_eq!(cooldown_of("minecraft:bread"), None);
    }
}
