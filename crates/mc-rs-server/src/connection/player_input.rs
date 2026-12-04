//! États du joueur pilotés par le client : sprint, accroupi, nage, vol plané, vol, saut et coup
//! dans le vide. Port de PMMP `InGamePacketHandler::handlePlayerAuthInput` (drapeaux d'entrée,
//! `resolveOnOffInputFlags`) et de `Player::toggleSprint`, `toggleSneak`, `toggleSwim`,
//! `toggleGlide`, `toggleFlight`, `jump`, `missSwing`.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::LevelSoundEvent;

use super::Connection;
use crate::attribute::ids;

/// Bits de `PlayerAuthInputFlags` (PMMP, identiques dans gophertunnel v1.62.0 pour le protocole 2193).
mod input {
    pub const START_SPRINTING: u32 = 25;
    pub const STOP_SPRINTING: u32 = 26;
    pub const START_SNEAKING: u32 = 27;
    pub const STOP_SNEAKING: u32 = 28;
    pub const START_SWIMMING: u32 = 29;
    pub const STOP_SWIMMING: u32 = 30;
    pub const START_JUMPING: u32 = 31;
    pub const START_GLIDING: u32 = 32;
    pub const STOP_GLIDING: u32 = 33;
    pub const MISSED_SWING: u32 = 39;
    pub const START_FLYING: u32 = 42;
    pub const STOP_FLYING: u32 = 43;
}

fn bit(flags: u128, n: u32) -> bool {
    (flags >> n) & 1 == 1
}

/// `resolveOnOffInputFlags` : `Some(vrai)` sur « début », `Some(faux)` sur « fin », `None` si
/// aucun des deux ou les deux.
fn on_off(flags: u128, start: u32, stop: u32) -> Option<bool> {
    let (on, off) = (bit(flags, start), bit(flags, stop));
    (on != off).then_some(on)
}

impl Connection {
    /// Drapeaux d'entrée d'un PlayerAuthInput, traités seulement quand ils changent.
    pub(super) fn handle_input_flags(&mut self, flags: u128) {
        if self.player.last_input_flags == Some(flags) {
            return;
        }
        self.player.last_input_flags = Some(flags);

        if let Some(sneak) = on_off(flags, input::START_SNEAKING, input::STOP_SNEAKING) {
            if sneak != self.is_sneaking {
                self.is_sneaking = sneak;
                self.player.metadata_dirty = true;
                // Allay `setSneaking` : le bouclier se lève ou se baisse avec le joueur.
                self.update_blocking_flag();
            }
        }
        if let Some(sprint) = on_off(flags, input::START_SPRINTING, input::STOP_SPRINTING) {
            self.set_sprinting(sprint);
        }
        if let Some(swim) = on_off(flags, input::START_SWIMMING, input::STOP_SWIMMING) {
            if swim != self.is_swimming {
                self.is_swimming = swim;
                self.player.metadata_dirty = true;
            }
        }
        if let Some(glide) = on_off(flags, input::START_GLIDING, input::STOP_GLIDING) {
            self.set_gliding(glide);
        }
        if let Some(fly) = on_off(flags, input::START_FLYING, input::STOP_FLYING) {
            // `toggleFlight` refuse sans `allowFlight` (créatif et spectateur).
            if matches!(self.gamemode, 1 | 3) {
                self.player.flying = fly;
            }
        }
        if bit(flags, input::START_JUMPING) {
            self.jump();
        }
        if bit(flags, input::MISSED_SWING) {
            self.miss_swing();
        }
    }

    /// `Living::setSprinting` : la vitesse de déplacement suit (× 1.3), et l'attribut est renvoyé.
    pub(crate) fn set_sprinting(&mut self, sprint: bool) {
        if sprint == self.is_sprinting {
            return;
        }
        self.is_sprinting = sprint;
        self.player.metadata_dirty = true;
        let speed = self.attributes.must_get_mut(ids::MOVEMENT_SPEED);
        let value = if sprint {
            speed.current_value * 1.3
        } else {
            speed.current_value / 1.3
        };
        speed.set_value(value, true);
        speed.desynchronized = true;
    }

    /// `Entity::setGliding` ; le vol plané exige des élytres portées et intactes (vanilla).
    pub(crate) fn set_gliding(&mut self, glide: bool) {
        if glide == self.player.gliding {
            return;
        }
        if glide && !self.wears_usable_elytra() {
            // Refus : le client est resynchronisé par les métadonnées.
            self.player.metadata_dirty = true;
            return;
        }
        self.player.gliding = glide;
        if !glide {
            self.player.glide_ticks = 0;
        }
        self.player.metadata_dirty = true;
    }

    /// dragonfly `Player::Tick` : en vol plané, les élytres s'usent d'un point toutes les 20 ticks (Solidité
    /// comprise, pas en créatif), et le vol s'arrête quand il ne leur reste qu'un point.
    // shortcut: pas de dégâts quand le joueur percute un mur en vol plané (dragonfly `GlideDamageSource`), à
    // faire quand le serveur connaîtra les collisions horizontales du joueur
    pub(super) fn tick_gliding(&mut self) {
        let chest = &self.inventory.armor[crate::armor::SLOT_CHEST].item;
        if !self.player.gliding
            || chest.is_air()
            || crate::item_registry::item_name_by_id(chest.id) != Some("minecraft:elytra")
        {
            return;
        }
        self.player.glide_ticks += 1;
        if !self.player.glide_ticks.is_multiple_of(20) {
            return;
        }
        if self.has_finite_resources() {
            self.damage_armor_slot(crate::armor::SLOT_CHEST, 1);
        }
        if !self.wears_usable_elytra() {
            self.set_gliding(false);
        }
    }

    /// Élytres au torse, non cassées (`Elytra` de dragonfly : durabilité restante > 1).
    pub(crate) fn wears_usable_elytra(&self) -> bool {
        let chest = &self.inventory.armor[crate::armor::SLOT_CHEST].item;
        if chest.is_air()
            || crate::item_registry::item_name_by_id(chest.id) != Some("minecraft:elytra")
        {
            return false;
        }
        match crate::durability::max_durability(chest) {
            Some(max) => crate::durability::damage_of(chest) + 1 < max,
            None => true,
        }
    }

    /// `Human::jump` : épuisement 0.2 en sprint, 0.05 sinon.
    fn jump(&mut self) {
        let amount = if self.is_sprinting { 0.2 } else { 0.05 };
        self.hunger.exhaust(&mut self.attributes, amount);
    }

    /// `Player::missSwing` : son de coup dans le vide, bras levé pour les autres.
    fn miss_swing(&mut self) {
        let sound = LevelSoundEvent::player_sound(LevelSoundEvent::ATTACK_NODAMAGE, self.position);
        self.player
            .out
            .to_all(packet_id::LEVEL_SOUND_EVENT, sound.encode());
        let swing = mc_rs_proto::packets::combat::animate(
            mc_rs_proto::packets::combat::animate_action::SWING_ARM,
            self.entity_runtime_id,
        );
        self.player.out.to_viewers.push((packet_id::ANIMATE, swing));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_off_needs_exactly_one_flag() {
        let start = 1u128 << input::START_SPRINTING;
        let stop = 1u128 << input::STOP_SPRINTING;
        let f = |flags| on_off(flags, input::START_SPRINTING, input::STOP_SPRINTING);
        assert_eq!(f(start), Some(true));
        assert_eq!(f(stop), Some(false));
        assert_eq!(f(start | stop), None);
        assert_eq!(f(0), None);
    }
}
