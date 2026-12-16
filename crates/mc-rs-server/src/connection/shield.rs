//! Bouclier : levé quand le joueur se baisse, il pare les coups venus de devant. PMMP n'a pas de
//! bouclier ; port d'Allay (`EntityPlayerBaseComponentImpl::updateBlockingFlag`,
//! `EntityPlayerLivingComponentImpl::processShieldBlocking`, `ItemShieldBaseComponentImpl`).

use mc_rs_proto::packets::combat;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::LevelSoundEvent;

use super::Connection;
use crate::inventory_manager::InvKey;
use crate::player::damage::{AttackerKind, DamageSource};
use crate::player::items::item_name;
use crate::player::WorldRequest;

const SHIELD: &str = "minecraft:shield";
/// `ItemShieldBaseComponent::SHIELD_COOLDOWN_CATEGORY`.
const COOLDOWN_CATEGORY: &str = "shield";
/// `ItemShieldBaseComponent::SHIELD_DISABLE_COOLDOWN` : 5 secondes.
const DISABLE_COOLDOWN: u64 = 100;
/// Recul de l'attaquant dont le coup est paré (`applyShieldKnockback`).
const ATTACKER_KNOCKBACK: f32 = 0.5;
const ATTACKER_KNOCKBACK_VERTICAL: f32 = 0.4;

fn is_shield(item: &ItemStack) -> bool {
    !item.is_air() && item_name(item) == Some(SHIELD)
}

/// `ItemShieldBaseComponentImpl::tryBlockDamage`, partie géométrique : le coup vient de devant si
/// le produit scalaire, dans le plan horizontal, entre la direction de l'attaquant et celle du
/// regard est strictement positif.
pub(crate) fn blocks_direction(to_attacker: [f32; 2], yaw_degrees: f32) -> bool {
    let len = (to_attacker[0] * to_attacker[0] + to_attacker[1] * to_attacker[1]).sqrt();
    if len == 0.0 || !len.is_finite() {
        return false;
    }
    let yaw = yaw_degrees.to_radians();
    // `MathUtils::getDirectionVector`, composante verticale retirée puis normalisée.
    let view = [-yaw.sin(), yaw.cos()];
    let dot = to_attacker[0] / len * view[0] + to_attacker[1] / len * view[1];
    dot > 0.0
}

impl Connection {
    /// Main principale d'abord, puis main secondaire (`findActiveShield`).
    fn shield_slot(&self) -> Option<InvKey> {
        if is_shield(&self.inventory.held_item().item) {
            Some(InvKey::Main)
        } else if is_shield(&self.inventory.offhand.item) {
            Some(InvKey::Offhand)
        } else {
            None
        }
    }

    /// `updateBlockingFlag` : bouclier levé si le joueur se baisse, tient un bouclier, n'est pas
    /// en recharge et ne se sert pas d'un objet.
    pub(super) fn update_blocking_flag(&mut self) {
        let should_block = !self.player.has_cooldown(COOLDOWN_CATEGORY)
            && self.is_sneaking
            && !self.player.is_using_item()
            && self.shield_slot().is_some();
        if should_block != self.player.blocking {
            self.player.blocking = should_block;
            self.player.metadata_dirty = true;
        }
    }

    /// `processShieldBlocking` : vrai si le coup est paré, l'appelant ne retire alors aucune
    /// santé et ne fait pas reculer le joueur.
    pub(super) fn block_with_shield(&mut self, source: &DamageSource) -> bool {
        if !self.is_sneaking || self.player.has_cooldown(COOLDOWN_CATEGORY) {
            return false;
        }
        let Some(slot) = self.shield_slot() else {
            return false;
        };
        if !source.can_be_reduced_by_armor() {
            return false;
        }
        // Allay prend la position de l'auteur du coup ; pour un projectile, l'auteur est le
        // projectile lui-même, qui arrive à l'opposé de son mouvement.
        let feet = self.feet_position();
        let to_attacker = match (&source.child, &source.attacker) {
            (Some(child), _) => [-child.motion[0], -child.motion[2]],
            (None, Some(attacker)) => [
                attacker.position[0] - feet[0],
                attacker.position[2] - feet[2],
            ],
            (None, None) => return false,
        };
        if !blocks_direction(to_attacker, self.yaw) {
            return false;
        }

        // `applyBlockDurability` : à partir de 3 points de dégâts, (int) dégâts + 1.
        let blocked = source.base_damage();
        if blocked >= 3.0 {
            self.damage_shield(slot, blocked as u32 + 1);
        }

        // BDS 1.26.70.3 (`bouclier/pare-zombie`, `hache`) : son du bouclier aux yeux, sans type d'entité.
        self.broadcast_sound_all(LevelSoundEvent::non_actor(
            LevelSoundEvent::ITEM_SHIELD_BLOCK,
            self.position,
        ));
        let warden = matches!(
            source.attacker.as_ref().map(|a| &a.kind),
            Some(AttackerKind::Mob { actor_type }) if actor_type == "minecraft:warden"
        );
        if warden || source.disables_shield {
            self.player.item_cooldowns.insert(
                COOLDOWN_CATEGORY.to_string(),
                self.player.game_tick + DISABLE_COOLDOWN,
            );
            let payload =
                combat::player_start_item_cooldown(COOLDOWN_CATEGORY, DISABLE_COOLDOWN as i32);
            self.player
                .out
                .to_self
                .push((packet_id::PLAYER_START_ITEM_COOLDOWN, payload));
            self.update_blocking_flag();
            // Bouclier désactivé : `break` au type du joueur, 0,745 bloc au-dessus des pieds (BDS 1.26.70.3,
            // `bouclier/hache`).
            self.broadcast_sound_all(LevelSoundEvent::player_sound(
                LevelSoundEvent::BREAK,
                [feet[0], feet[1] + 0.745, feet[2]],
            ));
        }

        // Le porteur du coup recule, s'il l'a donné lui-même.
        // shortcut: le projectile paré disparaît au lieu de rebondir, à reprendre avec la
        // déviation des projectiles (Allay le fait reculer comme une entité).
        if source.child.is_none() {
            if let Some(attacker) = &source.attacker {
                if attacker.is_living() {
                    self.player.out.requests.push(WorldRequest::KnockBack {
                        runtime_id: attacker.runtime_id,
                        from: feet,
                        force: ATTACKER_KNOCKBACK,
                        vertical_limit: ATTACKER_KNOCKBACK_VERTICAL,
                    });
                }
            }
        }

        true
    }

    /// Usure du bouclier qui a paré, avec Solidité et son de bris.
    fn damage_shield(&mut self, slot: InvKey, amount: u32) {
        if !self.has_finite_resources() {
            return;
        }
        if slot == InvKey::Main {
            self.damage_held_item(amount);
            return;
        }
        let mut item = self.inventory.offhand.item.clone();
        let before = crate::durability::damage_of(&item);
        let broken = crate::durability::apply_damage_with_unbreaking(
            &mut item,
            amount,
            &mut rand::thread_rng(),
        );
        if broken {
            self.broadcast_sound_all(LevelSoundEvent::non_actor(
                LevelSoundEvent::BREAK,
                self.feet_position(),
            ));
            item = ItemStack::AIR;
        }
        if broken || crate::durability::damage_of(&item) != before {
            self.inventory_manager
                .set_slot(&mut self.inventory, InvKey::Offhand, 0, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::blocks_direction;

    #[test]
    fn shield_blocks_only_hits_from_the_front() {
        // Lacet 0 : regard vers +Z.
        assert!(blocks_direction([0.0, 3.0], 0.0));
        assert!(blocks_direction([1.0, 1.0], 0.0));
        assert!(!blocks_direction([0.0, -3.0], 0.0));
        assert!(!blocks_direction([2.0, -0.5], 0.0));
        // Lacet 90 : regard vers -X.
        assert!(blocks_direction([-2.0, 0.0], 90.0));
        assert!(!blocks_direction([2.0, 0.0], 90.0));
        // Attaquant à la verticale du joueur : pas de direction, pas de parade.
        assert!(!blocks_direction([0.0, 0.0], 0.0));
    }
}
