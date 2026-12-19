//! Usage des objets par le joueur, port de PMMP `Player::useHeldItem`, `consumeHeldItem`,
//! `releaseHeldItem`, `selectHotbarSlot` et `returnItemsFromAction`, avec les `Item::onClickAir`
//! des objets de `player/items.rs`. Les deux routes du client y arrivent : InventoryTransaction
//! (`inventory.rs`) et l'ItemInteractionData de PlayerAuthInput (`movement.rs`).

use rand::Rng;
use tracing::debug;

use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::combat;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};

use super::Connection;
use crate::attribute::ids;
use crate::combat_packets::{self, actor_event};
use crate::dimensions::DimensionId;
use crate::enchantments::EnchantmentKind;
use crate::inventory_manager::{has_binding_curse, InvKey};
use crate::item_extra_data::{enchantment_level, ItemExtraData};
use crate::player::items::{
    self, item_name, max_stack, plain_stack, stacks_with, Consumable, ItemUse, OnConsume,
    StartCondition,
};
use crate::player::WorldRequest;
use crate::projectile::{self, Pickup, Projectile, ProjectileKind};

const ARROW: &str = "minecraft:arrow";
const CROSSBOW: &str = "minecraft:crossbow";
/// Clé NBT de la flèche chargée dans une arbalète.
const CHARGED_ITEM: &str = "chargedItem";
/// Durée de l'attaque tournoyante d'Impulsion (BDS 1.26.70.3 : drapeau posé 20 ticks).
const RIPTIDE_SPIN_TICKS: u32 = 20;
/// Vitesse d'un trident lancé, en blocs par tick.
const TRIDENT_SPEED: f64 = 4.0;
const FIREWORK_ROCKET: &str = "minecraft:firework_rocket";
/// Usure d'une arbalète qui tire une fusée (BDS 1.26.70.3, `armes/arbalete-fusee` : 3 points).
const CROSSBOW_FIREWORK_WEAR: u32 = 3;

/// De quoi charger une arbalète.
enum CrossbowAmmo {
    /// Une flèche, prise à cet endroit (`None` : offerte en créatif).
    Arrow(Option<InvKey>),
    /// Une fusée d'artifice, prise dans la main secondaire.
    Firework,
}

/// `chargedItem` d'une fusée : nom, nombre, dommage et compound de l'objet, comme celui d'une flèche.
fn charged_firework(stack: &ItemStack) -> mc_rs_nbt::NbtTag {
    use mc_rs_nbt::{NbtCompound, NbtTag};
    let mut charged = NbtCompound::new();
    charged.insert("Count".into(), NbtTag::Byte(1));
    charged.insert("Damage".into(), NbtTag::Short(0));
    charged.insert("Name".into(), NbtTag::String(FIREWORK_ROCKET.into()));
    charged.insert("WasPickedUp".into(), NbtTag::Byte(0));
    if let Some(nbt) = crate::item_extra_data::nbt_of(stack) {
        charged.insert("tag".into(), NbtTag::Compound(nbt));
    }
    NbtTag::Compound(charged)
}

/// La fusée chargée dans une arbalète, reconstruite depuis son `chargedItem`.
fn charged_firework_item(crossbow: &ItemStack) -> Option<ItemStack> {
    use mc_rs_nbt::NbtTag;
    let nbt = crate::item_extra_data::nbt_of(crossbow)?;
    let Some(NbtTag::Compound(charged)) = nbt.get(CHARGED_ITEM) else {
        return None;
    };
    if !matches!(charged.get("Name"), Some(NbtTag::String(name)) if name == FIREWORK_ROCKET) {
        return None;
    }
    let mut stack = crate::block::world::item_stack(FIREWORK_ROCKET, 1)?;
    if let Some(NbtTag::Compound(tag)) = charged.get("tag") {
        let tag = tag.clone();
        crate::item_extra_data::edit_nbt(&mut stack, |nbt| *nbt = tag);
    }
    Some(stack)
}
/// Allay `ARROW_VELOCITY` et `ARROW_BASE_DAMAGE`.
/// Vitesse d'une flèche d'arbalète, en blocs par tick (BDS 1.26.70.3, `armes/arbalete-charge` : 3,15 dans l'axe).
const CROSSBOW_ARROW_SPEED: f64 = 3.15;
const CROSSBOW_ARROW_DAMAGE: f64 = 9.0;
/// Usure d'un trident lancé (`Trident::DAMAGE_ON_THROW`).
const TRIDENT_THROW_WEAR: u32 = 1;

fn to_f64(v: [f32; 3]) -> [f64; 3] {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}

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
pub(super) enum UseResult {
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

/// `Item::pop` : retire un exemplaire, l'air quand il n'en reste plus.
pub(super) fn popped(item: &ItemStack) -> ItemStack {
    if item.count <= 1 {
        return ItemStack::AIR;
    }
    let mut out = item.clone();
    out.count -= 1;
    out
}

/// `Item::getCooldownTag` et `getCooldownTicks` : catégorie envoyée au client et durée.
fn cooldown_of(name: &str) -> Option<(&'static str, u64)> {
    match items::item_use(name) {
        ItemUse::Consume(c) => c.cooldown,
        ItemUse::GoatHorn => Some((items::cooldown_tag::GOAT_HORN, items::GOAT_HORN_COOLDOWN)),
        ItemUse::Throw(throw) if throw.kind == ProjectileKind::EnderPearl => Some((
            items::cooldown_tag::ENDER_PEARL,
            items::ENDER_PEARL_COOLDOWN,
        )),
        ItemUse::Throw(throw) if throw.kind == ProjectileKind::Charge(items::WIND_CHARGE) => {
            Some((
                items::cooldown_tag::WIND_CHARGE,
                items::WIND_CHARGE_COOLDOWN,
            ))
        }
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

    pub(super) fn held_item(&self) -> ItemStack {
        self.inventory.slots[self.inventory.held_slot as usize]
            .item
            .clone()
    }

    /// L'hameçon `hook_id` a disparu : la canne qui le portait perd son `FishingHookId` (BDS 1.26.70.3,
    /// `objets/dans-le-vide-fishing_rod`).
    pub fn release_fishing_rod(&mut self, hook_id: i64) {
        let held = |item: &ItemStack| {
            crate::item_extra_data::nbt_of(item).is_some_and(
                |nbt| matches!(nbt.get("FishingHookId"), Some(NbtTag::Long(id)) if *id == hook_id),
            )
        };
        let Some(slot) = self.inventory.slots.iter().position(|s| held(&s.item)) else {
            return;
        };
        let mut rod = self.inventory.slots[slot].item.clone();
        crate::item_extra_data::edit_nbt(&mut rod, |nbt| {
            nbt.remove("FishingHookId");
        });
        self.inventory_manager
            .set_slot(&mut self.inventory, InvKey::Main, slot, rod);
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
        if self.player.is_using_item() && item_name(&self.held_item()) == Some(CROSSBOW) {
            self.charge_crossbow();
            self.set_using_item(false);
            return;
        }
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

    /// dragonfly `Firework::UseOnBlock`, Allay `useItemOnBlock` : fusée libre au point cliqué, lacet au hasard,
    /// tournée vers le haut, objet consommé hors créatif.
    pub(super) fn launch_firework_on_block(
        &mut self,
        interaction: &mc_rs_proto::packets::player::ItemInteractionData,
    ) {
        let item = self.held_item();
        let (block, click) = (interaction.block_position, interaction.click_position);
        let position: [f64; 3] = std::array::from_fn(|i| f64::from(block[i]) + f64::from(click[i]));
        let yaw = rand::thread_rng().gen::<f64>() * 360.0;
        let firework = projectile::firework::Firework::new(
            &item,
            position,
            yaw,
            90.0,
            self.current_dimension,
            None,
        );
        self.player.fireworks.push(firework);
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            LevelSoundEvent::LAUNCH,
            position.map(|c| c as f32),
        ));
        if self.has_finite_resources() {
            self.set_held_item(popped(&item));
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
        if let Some(
            stick @ ("minecraft:carrot_on_a_stick" | "minecraft:warped_fungus_on_a_stick"),
        ) = name
        {
            if self.entity_link.vehicle.is_some() {
                self.entity_link
                    .requests
                    .push(crate::entity_interact::PlayerRequest::BoostMount { stick });
                return true;
            }
        }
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
            // `Bow::canStartUsingItem` : une flèche à tirer, sauf en créatif.
            ItemUse::Bow => !self.has_finite_resources() || self.arrow_source().is_some(),
            // `Trident::canStartUsingItem` : assez de solidité pour le lancer.
            ItemUse::Trident => crate::durability::max_durability(&old)
                .is_none_or(|max| crate::durability::damage_of(&old) + TRIDENT_THROW_WEAR < max),
            // Arbalète vide avec de quoi la charger (`CanCharge`) ; chargée, elle vient de tirer.
            ItemUse::Crossbow => !Self::crossbow_loaded(&old) && self.crossbow_ammo().is_some(),
            ItemUse::Wear(_)
            | ItemUse::Throw(_)
            | ItemUse::Firework
            | ItemUse::FishingRod
            | ItemUse::EnderEye
            | ItemUse::EmptyMap
            | ItemUse::Bundle
            | ItemUse::None => false,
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
                if self.has_finite_resources() && has_binding_curse(&existing) {
                    return UseResult::Fail;
                }
                let mut worn = item.clone();
                worn.count = 1;
                let rest = popped(item);
                // Son de pose et équipement pour les autres : `announce_armor_changes` en fin de tick.
                self.inventory_manager
                    .set_slot(&mut self.inventory, InvKey::Armor, slot, worn);
                self.set_held_item(existing);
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
            ItemUse::Throw(throw) => {
                // `ProjectileItem::onClickAir` ; sons portés par le projectile, comme chez BDS.
                let mut projectile = Projectile::thrown_by_hand(
                    throw.kind,
                    throw.linger,
                    to_f64(self.position),
                    projectile::direction(self.yaw, throw.aim_pitch(self.pitch))
                        .map(|c| c * throw.force),
                    self.yaw,
                    self.pitch,
                    self.entity_runtime_id,
                    self.current_dimension,
                );
                projectile.potion = item.meta as u16;
                projectile.linger = throw.linger;
                self.player.launched.push(projectile);
                *item = popped(item);
                UseResult::Success
            }
            ItemUse::Crossbow if Self::crossbow_loaded(item) => {
                self.fire_crossbow(item);
                UseResult::Success
            }
            ItemUse::Firework if self.player.gliding => {
                // dragonfly `Firework::Use`, Allay `rightClickItemInAir` : fusée accrochée au joueur.
                let feet = self.feet_position();
                let firework = projectile::firework::Firework::new(
                    item,
                    to_f64(feet),
                    f64::from(self.yaw),
                    f64::from(self.pitch),
                    self.current_dimension,
                    Some(self.entity_runtime_id),
                );
                self.player.fireworks.push(firework);
                self.broadcast_sound_all(LevelSoundEvent::non_actor(LevelSoundEvent::LAUNCH, feet));
                *item = popped(item);
                UseResult::Success
            }
            ItemUse::FishingRod => {
                // Allay `ItemFishingRodBaseComponentImpl::rightClickItemInAir`.
                if self.player.fishing_hook.is_some() {
                    self.player.reel_request = true;
                } else {
                    let hook = projectile::fishing::FishingHook::new(
                        item,
                        to_f64(self.position),
                        projectile::direction(self.yaw, self.pitch),
                        self.current_dimension,
                        self.entity_runtime_id,
                    );
                    // BDS 1.26.70.3 n'use pas la canne au lancer ; elle garde l'identifiant de son hameçon tant qu'il
                    // est dehors (`objets/dans-le-vide-fishing_rod`). Les sons partent avec l'hameçon.
                    let hook_id = hook.unique_id();
                    crate::item_extra_data::edit_nbt(item, |nbt| {
                        nbt.entry("Damage".into()).or_insert(NbtTag::Int(0));
                        nbt.insert("FishingHookId".into(), NbtTag::Long(hook_id));
                    });
                    self.player.fishing_hook = Some(hook_id);
                    self.player.cast_hook = Some(hook);
                }
                let swing =
                    combat::animate(combat::animate_action::SWING_ARM, self.entity_runtime_id);
                self.player.out.to_viewers.push((packet_id::ANIMATE, swing));
                UseResult::Success
            }
            ItemUse::EnderEye => self.throw_ender_eye(item),
            ItemUse::EmptyMap => self.use_empty_map(item, returned),
            ItemUse::Bundle => self.empty_bundle_slot(item),
            ItemUse::Consume(_)
            | ItemUse::Spyglass
            | ItemUse::Bow
            | ItemUse::Trident
            | ItemUse::Crossbow
            | ItemUse::Firework
            | ItemUse::None => UseResult::None,
        }
    }

    /// Bundle used in the air, as BDS 1.26.70.3 (suite `sacs`, harnesses `vider*`): the stack of its highest
    /// occupied slot is thrown like a dropped item, with the sound `bundle.drop_contents` at the middle of the
    /// player's height and the emptied slot sent again; an empty bundle sends the whole inventory again.
    fn empty_bundle_slot(&mut self, item: &ItemStack) -> UseResult {
        let Some(id) = crate::bundle::id_of(item) else {
            return UseResult::None;
        };
        let Some(slot) = crate::bundle::last_occupied(id) else {
            self.inventory_manager.request_sync_all();
            return UseResult::None;
        };
        let mut slots = crate::bundle::contents(id);
        let thrown = std::mem::replace(&mut slots[slot], ItemStack::AIR);
        crate::bundle::set_contents(id, slots);
        self.throw_item(thrown);
        let feet = self.feet_position();
        self.broadcast_sound_all(LevelSoundEvent::actor_sound(
            "bundle.drop_contents",
            [feet[0], feet[1] + 0.9, feet[2]],
            "minecraft:player",
            self.entity_unique_id,
            false,
        ));
        let (id_out, payload) = self.inventory_manager.bundle_slot_sync(id, slot, item);
        self.player.out.to_self.push((id_out, payload));
        UseResult::Success
    }

    /// BDS `EnderEyeItem::use` dans le vide : sans fort trouvé (hors de l'Overworld), rien ne se passe ; sinon le
    /// bras se balance (ActorEvent 4), l'œil part et le son `throw` vient du point de lâcher du joueur, 0,3 sous
    /// les yeux et 0,15 devant (`getAttachPos(DropAttachPoint)`, relevé avec un regard vers +z).
    fn throw_ender_eye(&mut self, item: &mut ItemStack) -> UseResult {
        if self.current_dimension != 0 {
            return UseResult::None;
        }
        let seed = match self.chunk_cache.lock() {
            Ok(cache) => cache.seed(),
            Err(_) => return UseResult::None,
        };
        let eyes = self.position;
        let origin = (eyes[0].floor() as i32, eyes[2].floor() as i32);
        let Some(stronghold) =
            crate::world::worldgen::structures::stronghold::locate(seed, origin.0, origin.1)
        else {
            return UseResult::None;
        };
        self.broadcast_actor_event(crate::combat_packets::actor_event::ARM_SWING, 0);
        let mut thrown = item.clone();
        thrown.count = 1;
        let survives = rand::thread_rng().gen_range(0..5) > 0;
        self.player
            .ender_eyes
            .push(projectile::eye_of_ender::EnderEye::new(
                thrown,
                eyes,
                stronghold,
                self.current_dimension,
                survives,
            ));
        let yaw = self.yaw.to_radians();
        let drop_point = [
            eyes[0] - 0.15 * yaw.sin(),
            eyes[1] - 0.3,
            eyes[2] + 0.15 * yaw.cos(),
        ];
        self.broadcast_sound_all(LevelSoundEvent::actor_sound(
            LevelSoundEvent::THROW,
            drop_point,
            "minecraft:player",
            self.entity_unique_id,
            false,
        ));
        *item = popped(item);
        UseResult::Success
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
        let residue = consumable
            .residue
            .and_then(plain_stack)
            .into_iter()
            .collect();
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
            OnConsume::OminousBottle => {
                self.broadcast_sound_all(LevelSoundEvent::actor_sound(
                    "apply_effect.bad_omen",
                    self.feet_position(),
                    "minecraft:player",
                    self.entity_unique_id,
                    false,
                ));
                self.broadcast_sound_all(LevelSoundEvent::world_sound(
                    "ominous_bottle.end_use",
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
        item: &mut ItemStack,
        _returned: &mut Vec<ItemStack>,
    ) -> UseResult {
        match usage {
            ItemUse::Bow => self.release_bow(item),
            ItemUse::Trident => self.release_trident(item),
            ItemUse::Consume(_)
            | ItemUse::Wear(_)
            | ItemUse::GoatHorn
            | ItemUse::Spyglass
            | ItemUse::Throw(_)
            | ItemUse::Crossbow
            | ItemUse::Firework
            | ItemUse::FishingRod
            | ItemUse::EnderEye
            | ItemUse::EmptyMap
            | ItemUse::Bundle
            | ItemUse::None => UseResult::None,
        }
    }

    /// Où prendre la flèche à tirer : main secondaire d'abord, puis l'inventaire
    /// (`Bow::onReleaseUsing`, `Inventory::contains`).
    fn arrow_source(&self) -> Option<InvKey> {
        if items::is_plain(&self.inventory.offhand.item, ARROW) {
            return Some(InvKey::Offhand);
        }
        self.inventory
            .slots
            .iter()
            .any(|s| items::is_plain(&s.item, ARROW))
            .then_some(InvKey::Main)
    }

    /// Force d'un tir après `ticks` de tension (`Bow`, `Trident` : `min((p² + 2p) / 3, 1)`).
    fn draw_force(ticks: i64) -> f64 {
        let p = ticks as f64 / 20.0;
        ((p * p + p * 2.0) / 3.0).min(1.0)
    }

    /// Lacet et tangage d'une flèche ou d'un trident au départ (`Bow::onReleaseUsing`).
    fn launch_rotation(&self) -> (f32, f32) {
        let yaw = if self.yaw > 180.0 { 360.0 } else { 0.0 } - self.yaw;
        (yaw, -self.pitch)
    }

    /// `Bow::onReleaseUsing`.
    fn release_bow(&mut self, item: &mut ItemStack) -> UseResult {
        let source = self.arrow_source();
        let finite = self.has_finite_resources();
        if finite && source.is_none() {
            return UseResult::Fail;
        }
        let diff = self.player.item_use_duration();
        let base_force = Self::draw_force(diff);
        if base_force < 0.1 || diff < 5 || self.is_spectator() {
            return UseResult::Fail;
        }
        let (yaw, pitch) = self.launch_rotation();
        let direction = projectile::direction(self.yaw, self.pitch);
        let mut arrow = Projectile::new(
            ProjectileKind::Arrow,
            self.launch_origin(),
            direction.map(|c| c * base_force * 3.0),
            yaw,
            pitch,
            self.entity_runtime_id,
            self.current_dimension,
        );
        arrow.critical = base_force >= 1.0;
        arrow.bow_shot = true;
        let infinity = enchantment_level(item, EnchantmentKind::Infinity) > 0;
        if infinity {
            arrow.pickup = Pickup::Creative;
        }
        arrow.apply_bow(item);
        self.player.launched.push(arrow);
        // BDS 1.26.66.1 (`fleches/tir-arc`) : `bow` sans type à 0,9 bloc au-dessus des pieds, puis
        // `disappeared` au type de la flèche un bloc au-dessus de son départ. PMMP jouait `bow` aux pieds.
        let feet = self.feet_position();
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            LevelSoundEvent::BOW,
            [feet[0], feet[1] + 0.9, feet[2]],
        ));
        let eyes = self.position;
        self.broadcast(
            packet_id::LEVEL_SOUND_EVENT,
            projectile::arrow_sound(
                LevelSoundEvent::DISAPPEARED,
                [eyes[0], eyes[1] + 0.9, eyes[2]],
            ),
        );
        if finite {
            // shortcut: PMMP consomme la flèche même avec Infinité pour les flèches à effet, qu'il ne gère pas ;
            // pareil ici tant que les flèches à effet ne sont pas portées.
            if !infinity {
                if let Some(source) = source {
                    self.remove_one_arrow(source);
                }
            }
            crate::durability::apply_damage_with_unbreaking(item, 1, &mut rand::thread_rng());
        }
        UseResult::Success
    }

    /// Départ des projectiles tirés par le joueur (flèche d'arc ou d'arbalète, trident) : 0,1 bloc sous les yeux
    /// (BDS 1.26.70.3, `capteurs/cible-centre`, `armes/arbalete-charge`, `armes/trident-lancer`).
    fn launch_origin(&self) -> [f64; 3] {
        let feet = self.feet_position();
        [
            f64::from(feet[0]),
            f64::from(feet[1]) + f64::from(crate::player::EYE_HEIGHT) - 0.1,
            f64::from(feet[2]),
        ]
    }

    /// Retire une flèche de la main secondaire ou du premier emplacement qui en a.
    fn remove_one_arrow(&mut self, source: InvKey) {
        let (key, slot, current) = match source {
            InvKey::Offhand => (InvKey::Offhand, 0, self.inventory.offhand.item.clone()),
            _ => {
                let Some(slot) = self
                    .inventory
                    .slots
                    .iter()
                    .position(|s| items::is_plain(&s.item, ARROW))
                else {
                    return;
                };
                (InvKey::Main, slot, self.inventory.slots[slot].item.clone())
            }
        };
        self.inventory_manager
            .set_slot(&mut self.inventory, key, slot, popped(&current));
    }

    /// `Trident::onReleaseUsing` : lancé après 14 ticks de tension, usé d'un point.
    fn release_trident(&mut self, item: &mut ItemStack) -> UseResult {
        let diff = self.player.item_use_duration();
        // Impulsion : Allay `useItemInAir` (5 ticks et une force de 0,1 au moins), PMMP lancerait
        // le trident.
        let riptide = enchantment_level(item, EnchantmentKind::Riptide);
        if riptide > 0 {
            if diff < 5 || Self::draw_force(diff) < 0.1 {
                return UseResult::Fail;
            }
            return self.riptide(item, riptide);
        }
        if diff < 14 {
            return UseResult::Fail;
        }
        let mut thrown = item.clone();
        thrown.count = 1;
        *item = popped(item);
        // Cassé par ce lancer : `isNull()`, échec.
        if self.has_finite_resources()
            && crate::durability::apply_damage_with_unbreaking(
                &mut thrown,
                TRIDENT_THROW_WEAR,
                &mut rand::thread_rng(),
            )
        {
            return UseResult::Fail;
        }
        let (yaw, pitch) = self.launch_rotation();
        // BDS 1.26.70.3 (`armes/trident-lancer`) : départ 0,1 bloc sous les yeux, à 4 blocs par tick (`power` du
        // projectile `thrown_trident` du pack vanilla), quelle que soit la tension.
        let start = self.launch_origin();
        let mut trident = Projectile::new(
            ProjectileKind::Trident,
            start,
            projectile::direction(self.yaw, self.pitch).map(|c| c * TRIDENT_SPEED),
            yaw,
            pitch,
            self.entity_runtime_id,
            self.current_dimension,
        );
        trident.reappears = true;
        trident.item = thrown;
        // `Trident::onFirstUpdate`.
        trident.spawned_in_creative = self.is_creative();
        // Loyauté (Allay `throwTrident`) : rendu à l'emplacement d'où il part.
        trident.loyalty = enchantment_level(&trident.item, EnchantmentKind::Loyalty);
        if trident.loyalty > 0 {
            trident.favored_slot = Some(self.inventory.held_slot);
        }
        self.player.launched.push(trident);
        // `throw` à 0,9 bloc au-dessus des pieds, puis `disappeared` au type du trident un bloc au-dessus de son
        // départ ; `reappeared` suit deux ticks plus tard (`projectile`).
        let feet = self.feet_position();
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            LevelSoundEvent::ITEM_TRIDENT_THROW,
            [feet[0], feet[1] + 0.9, feet[2]],
        ));
        self.broadcast(
            packet_id::LEVEL_SOUND_EVENT,
            LevelSoundEvent::actor_sound(
                LevelSoundEvent::DISAPPEARED,
                [start[0] as f32, start[1] as f32 + 1.0, start[2] as f32],
                ProjectileKind::Trident.actor_type(),
                -1,
                false,
            )
            .encode(),
        );
        UseResult::Success
    }

    /// Allay `handleRiptide` : le joueur est propulsé dans son regard à `1,5 + niveau`, le trident
    /// reste en main. BDS 1.26.70.3 (`armes/trident-impulsion`) : le trident ne s'use pas, le son part à 0,9
    /// bloc au-dessus des pieds, et le joueur tournoie 20 ticks (drapeau SPIN_ATTACK, boîte de 0,6 bloc).
    fn riptide(&mut self, item: &mut ItemStack, level: u8) -> UseResult {
        // shortcut: la pluie (temps non clair et ciel visible) devrait aussi permettre l'impulsion ; la
        // connexion ne connaît pas la météo, à brancher quand l'état du monde lui sera accessible.
        if !self.touches_water() {
            return UseResult::Fail;
        }
        let finite = self.has_finite_resources();
        if finite
            && crate::durability::max_durability(item)
                .is_some_and(|max| max - crate::durability::damage_of(item) <= 1)
        {
            return UseResult::Fail;
        }
        let speed = 1.5 + f64::from(level);
        let motion = projectile::direction(self.yaw, self.pitch).map(|c| (c * speed) as f32);
        let payload = combat_packets::encode_set_actor_motion(self.entity_runtime_id, motion, 0);
        self.player
            .out
            .to_self
            .push((packet_id::SET_ACTOR_MOTION, payload));
        self.player.fall_distance = 0.0;
        let sound = match level {
            1 => LevelSoundEvent::ITEM_TRIDENT_RIPTIDE_1,
            2 => LevelSoundEvent::ITEM_TRIDENT_RIPTIDE_2,
            _ => LevelSoundEvent::ITEM_TRIDENT_RIPTIDE_3,
        };
        let feet = self.feet_position();
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            sound,
            [feet[0], feet[1] + 0.9, feet[2]],
        ));
        self.player.spin_attack_ticks = RIPTIDE_SPIN_TICKS;
        self.player.metadata_dirty = true;
        // shortcut: l'attaque tournoyante ne blesse pas les entités touchées, à mesurer avec un harnais qui
        // propulse le joueur sur un mob
        UseResult::Success
    }

    /// Allay `isTouchingWater`, réduit à la colonne du joueur : de l'eau dans un bloc que
    /// traverse sa boîte (pieds à pieds + 1,8). Sert aussi au contexte « joueur dans l’eau » du livre de
    /// recettes (bateaux).
    pub(crate) fn touches_water(&self) -> bool {
        let feet = self.feet_position();
        let (x, z) = (feet[0].floor() as i32, feet[2].floor() as i32);
        let Ok(mut cache) = self.chunk_cache.lock() else {
            return false;
        };
        (feet[1].floor() as i32..=(feet[1] + 1.8).floor() as i32)
            .any(|y| crate::liquids::water_height_percent(cache.get_block(x, y, z)).is_some())
    }

    // ── Arbalète (dragonfly `item/crossbow.go`, Allay `ItemCrossbowBaseComponentImpl`) ──

    /// Ticks de chargement : 20, moins 4 par niveau de Charge rapide. BDS 1.26.70.3 charge en 20 ticks sans
    /// l'enchantement (`armes/arbalete-charge`), 16 au niveau I (`arbalete-charge-rapide-1`) et 8 au niveau III
    /// (`arbalete-charge-rapide`) ; Allay donne 25 et 10.
    fn crossbow_charge_ticks(item: &ItemStack) -> i64 {
        let quick = i64::from(enchantment_level(item, EnchantmentKind::QuickCharge));
        (20 - 4 * quick).max(0)
    }

    /// La flèche chargée (`chargedItem`), `None` si l'arbalète est vide.
    fn crossbow_loaded(item: &ItemStack) -> bool {
        ItemExtraData::parse(&item.extra_data).is_some_and(|d| {
            d.nbt
                .as_ref()
                .is_some_and(|nbt| nbt.contains_key(CHARGED_ITEM))
        })
    }

    /// Où prendre de quoi charger (`findProjectile`) : une fusée d'artifice en main secondaire, sinon une flèche
    /// (main secondaire, puis inventaire), et une flèche offerte en créatif.
    fn crossbow_ammo(&self) -> Option<CrossbowAmmo> {
        if item_name(&self.inventory.offhand.item) == Some(FIREWORK_ROCKET) {
            return Some(CrossbowAmmo::Firework);
        }
        match self.arrow_source() {
            Some(source) => Some(CrossbowAmmo::Arrow(Some(source))),
            None if !self.has_finite_resources() => Some(CrossbowAmmo::Arrow(None)),
            None => None,
        }
    }

    /// Fin du chargement (deuxième clic dans le vide, dragonfly `Charge`) : assez de ticks, une
    /// flèche prise, `chargedItem` écrit, `ActorEvent` « chargé » au joueur.
    fn charge_crossbow(&mut self) {
        let mut item = self.held_item();
        if item_name(&item) != Some(CROSSBOW) || Self::crossbow_loaded(&item) {
            return;
        }
        if self.player.item_use_duration() < Self::crossbow_charge_ticks(&item) {
            return;
        }
        let Some(ammo) = self.crossbow_ammo() else {
            return;
        };
        let charged = match ammo {
            CrossbowAmmo::Arrow(source) => {
                if self.has_finite_resources() {
                    if let Some(source) = source {
                        self.remove_one_arrow(source);
                    }
                }
                crate::mob_crossbow::charged_arrow()
            }
            CrossbowAmmo::Firework => {
                // BDS récrit la pile de fusées avec son compound `Fireworks` complet (`armes/arbalete-fusee`).
                let stack =
                    projectile::firework::with_default_fireworks(&self.inventory.offhand.item);
                let charged = charged_firework(&stack);
                if self.has_finite_resources() {
                    let rest = popped(&stack);
                    self.inventory_manager
                        .set_slot(&mut self.inventory, InvKey::Offhand, 0, rest);
                }
                charged
            }
        };
        crate::item_extra_data::edit_nbt(&mut item, |nbt| {
            nbt.insert(CHARGED_ITEM.into(), charged);
        });
        self.set_held_item(item);
        let payload = combat_packets::encode_actor_event(
            self.entity_runtime_id,
            actor_event::CHARGED_ITEM,
            0,
        );
        self.player
            .out
            .to_self
            .push((packet_id::ACTOR_EVENT, payload));
    }

    /// Tir d'une arbalète chargée (Allay `shoot`) : une flèche, trois avec Tir multiple (les deux
    /// de côté, à ±10°, ne se ramassent pas), usure d'un point hors créatif. BDS 1.26.70.3
    /// (`armes/arbalete-charge`, `arbalete-tir-multiple`) : flèches lancées de gauche à droite, un son
    /// `disappeared` par flèche un bloc au-dessus de son départ, puis `crossbow.shoot` à 0,9 bloc au-dessus des
    /// pieds ; chaque flèche rejoue `reappeared` deux ticks plus tard (`projectile`).
    // shortcut: pas de dispersion aléatoire du tir (BDS écarte la flèche de quelques centièmes de bloc par tick),
    // à reprendre si un harnais compare l'élan à moins de 0,1 près
    fn fire_crossbow(&mut self, item: &mut ItemStack) {
        if let Some(firework) = charged_firework_item(item) {
            self.fire_crossbow_firework(item, &firework);
            return;
        }
        let multishot = enchantment_level(item, EnchantmentKind::Multishot) > 0;
        let piercing = enchantment_level(item, EnchantmentKind::Piercing);
        let creative = !self.has_finite_resources();
        let feet = self.feet_position();
        let origin = self.launch_origin();
        let offsets: &[f32] = if multishot {
            &[10.0, 0.0, -10.0]
        } else {
            &[0.0]
        };
        for &offset in offsets {
            let yaw = self.yaw + offset;
            let mut arrow = Projectile::new(
                ProjectileKind::Arrow,
                origin,
                projectile::direction(yaw, self.pitch).map(|c| c * CROSSBOW_ARROW_SPEED),
                -yaw,
                -self.pitch,
                self.entity_runtime_id,
                self.current_dimension,
            );
            arrow.crossbow = true;
            arrow.piercing_level = piercing;
            arrow.critical = true;
            arrow.damage = CROSSBOW_ARROW_DAMAGE;
            if offset != 0.0 {
                arrow.pickup = Pickup::None;
            } else if creative {
                arrow.pickup = Pickup::Creative;
            }
            self.player.launched.push(arrow);
        }
        if !creative {
            // Tir multiple : trois points d'usure (BDS 1.26.70.3, `armes/arbalete-tir-multiple`).
            let wear = if multishot { 3 } else { 1 };
            crate::durability::apply_damage_with_unbreaking(item, wear, &mut rand::thread_rng());
        }
        crate::item_extra_data::edit_nbt(item, |nbt| {
            nbt.remove(CHARGED_ITEM);
        });
        for _ in offsets {
            self.broadcast(
                packet_id::LEVEL_SOUND_EVENT,
                projectile::arrow_sound(
                    LevelSoundEvent::DISAPPEARED,
                    [origin[0] as f32, origin[1] as f32 + 1.0, origin[2] as f32],
                ),
            );
        }
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            LevelSoundEvent::CROSSBOW_SHOOT,
            [feet[0], feet[1] + 0.9, feet[2]],
        ));
    }

    /// Tir d'une fusée chargée : la fusée part des yeux, `crossbow.shoot` à 0,9 bloc au-dessus des pieds, trois
    /// points d'usure hors créatif (BDS 1.26.70.3, `armes/arbalete-fusee`).
    fn fire_crossbow_firework(&mut self, item: &mut ItemStack, firework: &ItemStack) {
        let feet = self.feet_position();
        let eyes = to_f64(self.position);
        let (yaw, pitch) = self.launch_rotation();
        self.player
            .fireworks
            .push(projectile::firework::Firework::from_crossbow(
                firework,
                eyes,
                projectile::direction(self.yaw, self.pitch),
                f64::from(yaw),
                f64::from(pitch),
                self.current_dimension,
            ));
        if self.has_finite_resources() {
            crate::durability::apply_damage_with_unbreaking(
                item,
                CROSSBOW_FIREWORK_WEAR,
                &mut rand::thread_rng(),
            );
        }
        crate::item_extra_data::edit_nbt(item, |nbt| {
            nbt.remove(CHARGED_ITEM);
        });
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            LevelSoundEvent::CROSSBOW_SHOOT,
            [feet[0], feet[1] + 0.9, feet[2]],
        ));
    }

    /// Sons du chargement, relevés sur BDS 1.26.70.3 (`armes/arbalete-charge`, `arbalete-charge-rapide`,
    /// `arbalete-charge-rapide-1`) : début au premier tick d'usage, milieu une demi-charge plus tard, fin une charge
    /// entière après le début (20, 16 et 8 ticks), à 0,9 bloc au-dessus des pieds ; les sons `quick_charge` dès le
    /// niveau I de Charge rapide.
    fn crossbow_loading_sounds(&mut self, held: &ItemStack) {
        if Self::crossbow_loaded(held) || self.crossbow_ammo().is_none() {
            return;
        }
        let used = self.player.item_use_duration();
        let quick = enchantment_level(held, EnchantmentKind::QuickCharge);
        let charge = Self::crossbow_charge_ticks(held);
        let (start, middle, end) = if quick > 0 {
            (
                LevelSoundEvent::CROSSBOW_QUICK_CHARGE_START,
                LevelSoundEvent::CROSSBOW_QUICK_CHARGE_MIDDLE,
                LevelSoundEvent::CROSSBOW_QUICK_CHARGE_END,
            )
        } else {
            (
                LevelSoundEvent::CROSSBOW_LOADING_START,
                LevelSoundEvent::CROSSBOW_LOADING_MIDDLE,
                LevelSoundEvent::CROSSBOW_LOADING_END,
            )
        };
        let sound = if used == 1 {
            Some(start)
        } else if used == charge + 1 {
            Some(end)
        } else if used == charge / 2 + 1 {
            Some(middle)
        } else {
            None
        };
        if let Some(sound) = sound {
            let feet = self.feet_position();
            self.broadcast_sound_all(LevelSoundEvent::non_actor(
                sound,
                [feet[0], feet[1] + 0.9, feet[2]],
            ));
        }
    }

    /// `BaseInventory::canAddItem` sur l'inventaire principal.
    pub(crate) fn can_add_item(&self, item: &ItemStack) -> bool {
        let max = max_stack(item);
        let mut room: u32 = 0;
        for slot in &self.inventory.slots {
            let current = &slot.item;
            if current.is_air() {
                room += u32::from(max);
            } else if stacks_with(current, item) && current.count < max {
                room += u32::from(max - current.count);
            }
            if room >= u32::from(item.count) {
                return true;
            }
        }
        false
    }

    /// `BaseInventory::addItem` : ce qui ne rentre pas est perdu (appelé après `can_add_item`).
    pub(crate) fn add_item(&mut self, item: ItemStack) {
        let _ = self.add_to_inventory(item);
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

    /// Throws `stack` like `Player::dropItem`, from `THROW_HEIGHT` above the feet, along the look.
    fn drop_item(&mut self, stack: ItemStack) {
        let feet = self.feet_position();
        self.player.out.requests.push(WorldRequest::ThrowItem {
            stack,
            position: [
                feet[0],
                feet[1] + crate::item_entities::THROW_HEIGHT,
                feet[2],
            ],
            direction: crate::player::world::direction_vector(self.yaw, self.pitch),
            owner: self.entity_unique_id,
        });
    }

    /// Fin d'usage décidée par le serveur : CompletedUsingItem, puis la consommation
    /// (`consume_held_item`). Un objet qui ne se consomme plus (faim pleine entre-temps) arrête
    /// l'usage sans rien envoyer, et la faim prédite par le client est renvoyée.
    fn complete_using_item(&mut self, held: &ItemStack, method: i32, out: &mut Vec<Vec<u8>>) {
        let payload = combat::completed_using_item(held.id as i16, method);
        let completed = self.encode_compressed_packet(packet_id::COMPLETED_USING_ITEM, &payload);
        let mut responses = Vec::new();
        if self.consume_held_item(&mut responses) {
            out.push(completed);
        } else {
            self.attributes.must_get_mut(ids::HUNGER).desynchronized = true;
        }
        out.extend(responses);
        self.set_using_item(false);
    }

    /// `Player::onUpdate` : l'animation de consommation tous les 4 ticks d'usage, et l'arrêt
    /// de l'usage quand l'emplacement tenu a changé (écouteur d'inventaire de PMMP). Au bout de la
    /// durée d'usage d'un consommable, le serveur le consomme lui-même et l'annonce au client par
    /// CompletedUsingItem, comme BDS ; PMMP attend un second clic dans le vide, qui reste accepté
    /// (`handle_click_air`).
    pub(super) fn tick_item_use(&mut self, out: &mut Vec<Vec<u8>>) {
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
        if item_name(&held) == Some(CROSSBOW) {
            self.crossbow_loading_sounds(&held);
            if self.player.item_use_duration() > Self::crossbow_charge_ticks(&held) {
                // BDS annonce `chargedItem` au terme de la tension, avant le relâchement.
                self.charge_crossbow();
                self.set_using_item(false);
            }
            return;
        }
        let consumable = item_name(&held).and_then(items::consumable);
        if let Some(c) = consumable {
            if self.player.item_use_duration() >= c.use_ticks as i64 {
                self.complete_using_item(&held, c.use_method, out);
                return;
            }
        }
        if consumable.is_some() && self.player.item_use_duration() % 4 == 0 {
            // `ConsumingItemAnimation` : identifiant réseau en haut, méta en bas. PMMP l'envoie aussi au joueur ;
            // BDS 1.26.66.1 ne le lui envoie pas (`survie-vie/faim-et-repas`).
            let data = (held.id << 16) | (held.meta as i32 & 0xffff);
            let payload = combat_packets::encode_actor_event(
                self.entity_runtime_id,
                actor_event::EATING_ITEM,
                data,
            );
            self.player
                .out
                .to_viewers
                .push((packet_id::ACTOR_EVENT, payload));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, count: u16) -> ItemStack {
        let mut s = plain_stack(name).unwrap();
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
