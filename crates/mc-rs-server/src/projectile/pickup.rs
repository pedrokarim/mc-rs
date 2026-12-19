//! Arrows and tridents picked up by a player, and the motion a projectile gives them.

use super::*;

/// Inventaire d'un joueur vu par les projectiles (ramassage).
impl Connection {
    /// `Arrow::onCollideWithPlayer` : la main secondaire si elle tient déjà des flèches, sinon
    /// l'inventaire. Vrai si la flèche disparaît.
    pub(super) fn pick_up_arrow(&mut self, pickup: Pickup) -> bool {
        let Some(arrow) = crate::player::items::plain_stack("minecraft:arrow") else {
            return false;
        };
        let finite = self.gamemode != 1;
        if pickup == Pickup::None || (pickup == Pickup::Creative && finite) {
            return false;
        }
        if !finite {
            return true;
        }
        let offhand = &self.inventory.offhand.item;
        if crate::player::items::stacks_with(offhand, &arrow)
            && offhand.count < crate::player::items::max_stack(offhand)
        {
            let mut merged = offhand.clone();
            merged.count += 1;
            self.inventory_manager
                .set_slot(&mut self.inventory, InvKey::Offhand, 0, merged);
            return true;
        }
        if !self.can_add_item(&arrow) {
            return false;
        }
        self.add_item(arrow);
        true
    }

    /// `Trident::onCollideWithPlayer` : rendu à qui a de la place ; lancé en créatif, il disparaît
    /// sans être rendu.
    pub(super) fn pick_up_trident(&mut self, item: &ItemStack, spawned_in_creative: bool) -> bool {
        if spawned_in_creative {
            return true;
        }
        let finite = self.gamemode != 1;
        if finite && !self.can_add_item(item) {
            return false;
        }
        self.add_item(item.clone());
        true
    }

    /// Allay `giveTridentToPlayer` : l'emplacement d'où il est parti s'il est vide (rien s'il
    /// tient déjà un trident), sinon l'inventaire. Renvoie ce qui n'a pas trouvé de place.
    pub(super) fn return_trident(
        &mut self,
        item: ItemStack,
        favored_slot: Option<u8>,
    ) -> Option<ItemStack> {
        if let Some(slot) = favored_slot.map(usize::from) {
            if let Some(current) = self.inventory.slots.get(slot).map(|s| s.item.clone()) {
                if current.is_air() {
                    self.inventory_manager
                        .set_slot(&mut self.inventory, InvKey::Main, slot, item);
                    return None;
                }
                if crate::player::items::item_name(&current) == Some("minecraft:trident") {
                    return None;
                }
            }
        }
        if self.can_add_item(&item) {
            self.add_item(item);
            None
        } else {
            Some(item)
        }
    }

    /// Mouvement ajouté au joueur (`Entity::setMotion($this->getMotion()->add(...))`), le recul
    /// du même tick compris.
    pub(crate) fn add_motion(&mut self, delta: [f32; 3]) {
        let base = match self.player.tick_motion {
            Some((tick, motion)) if tick == self.player.game_tick => motion,
            _ => [0.0; 3],
        };
        self.set_motion([base[0] + delta[0], base[1] + delta[1], base[2] + delta[2]]);
    }

    /// Mouvement imposé au joueur (`Entity::setMotion`), envoyé à lui et à ceux qui le voient.
    pub(crate) fn set_motion(&mut self, motion: [f32; 3]) {
        self.player.tick_motion = Some((self.player.game_tick, motion));
        let payload = combat_packets::encode_set_actor_motion(self.entity_runtime_id, motion, 0);
        self.player.out.to_all(packet_id::SET_ACTOR_MOTION, payload);
        self.follow_knockback(motion);
    }
}
