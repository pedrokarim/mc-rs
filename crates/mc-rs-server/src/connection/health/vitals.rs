//! Health, absorption and the first methods of the player's health.

use super::*;

impl Connection {
    /// Position des pieds (`Entity::$location`) ; `self.position` est celle des yeux.
    pub fn feet_position(&self) -> [f32; 3] {
        [
            self.position[0],
            self.position[1] - EYE_HEIGHT,
            self.position[2],
        ]
    }

    pub fn health(&self) -> f32 {
        self.player.health
    }

    pub fn max_health(&self) -> f32 {
        self.attributes.must_get(ids::HEALTH).max_value
    }

    /// `Entity::isAlive`.
    pub fn is_alive(&self) -> bool {
        self.player.health > 0.0
    }

    /// `Player::hasFiniteResources` : survie et aventure.
    pub fn has_finite_resources(&self) -> bool {
        matches!(self.gamemode, 0 | 2)
    }

    /// Au ramassage, l'orbe peut réparer l'un des objets usés que le joueur porte ou tient.
    pub fn pick_up_experience_orb(&mut self, mut experience: u32) {
        if experience == 0 {
            return;
        }
        let slots = [
            (InvKey::Main, usize::from(self.inventory.held_slot)),
            (InvKey::Offhand, 0),
        ]
        .into_iter()
        .chain((0..self.inventory.armor.len()).map(|slot| (InvKey::Armor, slot)));
        let target = slots
            .filter_map(|(key, slot)| {
                let item = &self.inventory.slot_ref(key, slot)?.item;
                crate::durability::max_durability(item)?;
                let damage = crate::durability::damage_of(item);
                (damage > 0 && enchantment_level(item, EnchantmentKind::Mending) > 0)
                    .then_some((key, slot, item, damage))
            })
            .choose(&mut rand::thread_rng());
        if let Some((key, slot, item, damage)) = target {
            let mut item = item.clone();
            experience = crate::durability::repair_with_experience(&mut item, damage, experience);
            self.inventory_manager
                .set_slot(&mut self.inventory, key, slot, item);
        }
        crate::attribute::ExperienceManager::add_xp(&mut self.attributes, experience as i32);
    }

    /// Ce joueur vu comme l'auteur d'un coup (`EntityDamageByEntityEvent::$damager`).
    pub fn as_attacker(&self) -> Attacker {
        Attacker {
            runtime_id: self.entity_runtime_id,
            position: self.feet_position(),
            kind: AttackerKind::Player {
                name: self.display_name.clone().unwrap_or_default(),
            },
        }
    }

    /// Hit from a block entity: primed TNT (PMMP `Explosion::explodeB`, damage then motion
    /// added according to the impact) or falling block (`FallingBlock::onHitGround`).
    pub fn take_block_entity_hit(&mut self, hit: &crate::block::entities::Hit) {
        if !self.is_in_game() || self.current_dimension != hit.dimension {
            return;
        }
        let feet = self.feet_position();
        if let Some(damage) = hit.damage.amount_at(hit.source_position, feet) {
            self.apply_block_entity_hit(hit, damage);
        }
    }

    /// [`Self::take_block_entity_hit`] with the damage `damage` already computed.
    pub fn apply_block_entity_hit(&mut self, hit: &crate::block::entities::Hit, damage: f32) {
        use crate::block::entities::Damage;
        let feet = self.feet_position();
        let mut source = match hit.damage {
            // PMMP `Explosion::explodeB`: an exploding block gives no attacker.
            Damage::Explosion { by_block: true, .. } => {
                DamageSource::new(DamageCause::BlockExplosion, damage)
            }
            _ => {
                let (cause, actor_type) = match hit.damage {
                    Damage::Explosion { .. } => (DamageCause::EntityExplosion, "minecraft:tnt"),
                    Damage::FallingBlock { .. } => {
                        (DamageCause::FallingBlock, "minecraft:falling_block")
                    }
                };
                let attacker = Attacker {
                    runtime_id: hit.source_id,
                    position: hit.source_position,
                    kind: AttackerKind::Object {
                        actor_type: actor_type.to_string(),
                    },
                };
                DamageSource::by_entity(attacker, cause, damage, 0, 0)
            }
        };
        self.attack(&mut source);
        if let Damage::Explosion { center, size, .. } = hit.damage {
            let d = [
                feet[0] - center[0],
                feet[1] - center[1],
                feet[2] - center[2],
            ];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            // shortcut: exposure taken as 1 as for the damage (`Damage::amount_at`), revisit when
            // the explosion computes the exposure (PMMP `Explosion::getExposure`)
            let impact = 1.0 - len / size;
            if len > 0.0 && impact > 0.0 {
                let k = impact / len;
                // `setMotion(getMotion() + …)`: added to the knockback of the hit.
                self.add_motion([d[0] * k, d[1] * k, d[2] * k]);
            }
        }
    }

    /// Niveaux de Force et de Faiblesse, lus par `EntityDamageByEntityEvent::addAttackerModifiers`.
    pub fn attacker_effect_levels(&self) -> (u32, u32) {
        (
            self.player.effects.level(EffectKind::Strength),
            self.player.effects.level(EffectKind::Weakness),
        )
    }

    /// Paquet pour le joueur et pour ceux qui le voient.
    pub(in crate::connection) fn broadcast(&mut self, id: u32, payload: Vec<u8>) {
        self.player.out.to_all(id, payload);
    }

    pub(in crate::connection) fn broadcast_sound_all(&mut self, sound: LevelSoundEvent) {
        self.broadcast(packet_id::LEVEL_SOUND_EVENT, sound.encode());
    }

    pub(in crate::connection) fn broadcast_actor_event(&mut self, event: u32, data: i32) {
        let payload = combat_packets::encode_actor_event(self.entity_runtime_id, event, data);
        self.broadcast(packet_id::ACTOR_EVENT, payload);
    }

    // ── Santé ──────────────────────────────────────────────────────────────

    /// `Entity::setHealth` puis `Living::setHealth` : à zéro le joueur meurt, et revenir à la vie joue
    /// l'animation de réapparition. L'attribut reçoit la santé exacte, comme chez BDS 1.26.66.1 (14,112 après
    /// des dégâts réduits par l'armure, `survie-sauvegarde`) ; PMMP en envoie l'arrondi supérieur.
    pub fn set_health(&mut self, amount: f32) {
        if amount == self.player.health {
            return;
        }
        let was_alive = self.is_alive();
        if amount <= 0.0 {
            if was_alive {
                self.kill();
            }
        } else if amount <= self.max_health() || amount < self.player.health {
            self.player.health = amount;
        } else {
            self.player.health = self.max_health();
        }
        let shown = self.player.health;
        self.attributes
            .must_get_mut(ids::HEALTH)
            .set_value(shown, true);
        if self.is_alive() && !was_alive {
            self.broadcast_actor_event(actor_event::RESPAWN, 0);
        }
    }

    /// `Entity::heal` : `EntityRegainHealthEvent` puis `setHealth`.
    pub fn heal(&mut self, amount: f32, reason: crate::event::entity::RegainReason) {
        if !self.is_alive() || amount <= 0.0 {
            return;
        }
        let mut ev = crate::event::entity::EntityRegainHealthEvent {
            entity_id: self.entity_runtime_id,
            amount,
            reason,
            cancelled: false,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }
        if ev.cancelled {
            return;
        }
        self.set_health(self.player.health + ev.amount);
    }

    /// `Entity::kill`.
    pub fn kill(&mut self) {
        if !self.is_alive() {
            return;
        }
        self.player.health = 0.0;
        self.attributes
            .must_get_mut(ids::HEALTH)
            .set_value(0.0, true);
        self.on_death();
    }

    pub(super) fn absorption(&self) -> f32 {
        self.attributes.must_get(ids::ABSORPTION).current_value
    }

    pub(super) fn set_absorption(&mut self, value: f32) {
        self.attributes
            .must_get_mut(ids::ABSORPTION)
            .set_value(value, true);
    }
}
