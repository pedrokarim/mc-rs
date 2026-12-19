//! Status effects.

use super::*;

impl Connection {
    // ── Effets ─────────────────────────────────────────────────────────────

    /// `Living::addEffect` (`EffectManager::add`): true if the effect the client sees changed.
    pub fn add_effect(&mut self, effect: EffectInstance) -> bool {
        let action = self.player.effects.add(effect);
        let changed = action.changed();
        self.apply_effect_action(action);
        changed
    }

    pub fn remove_effect(&mut self, kind: EffectKind) {
        if let Some(action) = self.player.effects.remove(kind) {
            self.apply_effect_action(action);
        }
    }

    /// Bad omen turned into trial omen by a trial spawner (Java `TrialSpawnerData.transformBadOmenIntoTrialOmen`):
    /// BDS 1.26.70.3 sends the trial omen first, then removes the bad omen.
    pub fn receive_trial_omen(&mut self, duration: i32) {
        if !self.is_in_game() || !self.player.effects.has(EffectKind::BadOmen) {
            return;
        }
        self.add_effect(EffectInstance::new(EffectKind::TrialOmen, duration, 0));
        self.remove_effect(EffectKind::BadOmen);
    }

    /// `apply_effect.trial_omen`, sent by BDS 1.26.70.3 the tick after the effect is added (by `/effect` or by a
    /// trial spawner that turns bad omen into trial omen), 0.2 below the eyes (`raid/raids.rs` watches the effect).
    pub fn play_trial_omen_sound(&mut self) {
        let position = [self.position[0], self.position[1] - 0.2, self.position[2]];
        self.broadcast_sound_all(LevelSoundEvent::actor_sound(
            "apply_effect.trial_omen",
            position,
            "minecraft:player",
            self.entity_unique_id,
            false,
        ));
    }

    pub fn clear_effects(&mut self) {
        for action in self.player.effects.clear() {
            self.apply_effect_action(action);
        }
    }

    /// Effets instantanés d'une potion (`Effect::applyEffect` avec une puissance, PMMP
    /// `SplashPotion::onHit` et `Living::addEffect` d'un effet instantané). `splash` : point d'impact d'une
    /// potion jetée, d'où part le recul des dégâts instantanés (BDS 1.26.70.3, `mobs-restes/sorciere-angle-*` :
    /// potion de dégâts d'une sorcière, SetActorMotion de 0,4 vers l'arrière et 0,4 vers le haut). Without it, the
    /// effect comes from a lingering cloud and its damage knocks straight up ([`DamageSource::knockback_up`]).
    pub fn apply_instant_effect(
        &mut self,
        effect: &EffectInstance,
        potency: f32,
        splash: Option<[f32; 3]>,
    ) {
        let mut actions = Vec::new();
        crate::effects::apply_effect(
            effect,
            self.player.health,
            self.max_health(),
            potency,
            &mut actions,
        );
        for action in actions {
            match (action, splash) {
                (EffectAction::Damage { amount, .. }, splash) => {
                    let mut source = DamageSource::new(DamageCause::Magic, amount);
                    source.knockback_from = splash;
                    source.knockback_up = splash.is_none();
                    self.attack(&mut source);
                }
                (action, _) => self.apply_effect_action(action),
            }
        }
    }

    /// Effet ajouté : effets de bord (l'ancien retiré, le nouveau appliqué) puis MobEffect pour le joueur.
    pub(super) fn announce_added_effect(
        &mut self,
        effect: &EffectInstance,
        replaced: Option<&EffectInstance>,
        event_id: u8,
    ) {
        if let Some(old) = replaced {
            self.effect_side_effects(old, false);
        }
        self.effect_side_effects(effect, true);
        self.send_effect(effect, event_id);
    }

    /// The MobEffect of a player's effect, to the player.
    fn send_effect(&mut self, effect: &EffectInstance, event_id: u8) {
        let tick = super::super::input_tick::effect_tick(effect.kind, self.tick);
        let pkt = effect.packet(self.entity_runtime_id, event_id, tick);
        self.player
            .out
            .to_self
            .push((packet_id::MOB_EFFECT, pkt.encode()));
        self.player.metadata_dirty = true;
    }

    pub(super) fn apply_effect_action(&mut self, action: EffectAction) {
        use crate::event::entity::RegainReason;
        match action {
            EffectAction::Heal(amount) => self.heal(amount, RegainReason::Magic),
            EffectAction::Damage { amount, .. } => {
                let mut source = DamageSource::new(DamageCause::Magic, amount);
                self.attack(&mut source);
            }
            EffectAction::Exhaust(amount) => {
                self.hunger.exhaust(&mut self.attributes, amount);
            }
            EffectAction::Feed(food) => self.hunger.add_food(&mut self.attributes, food),
            EffectAction::Added { effect, replaced } => {
                let event_id = if replaced.is_some() {
                    MobEffect::EVENT_MODIFY
                } else {
                    MobEffect::EVENT_ADD
                };
                self.announce_added_effect(&effect, replaced.as_ref(), event_id);
            }
            EffectAction::Removed(effect) => {
                self.effect_side_effects(&effect, false);
                self.send_effect(&effect, MobEffect::EVENT_REMOVE);
            }
            EffectAction::Refreshed(effect) => self.send_effect(&effect, MobEffect::EVENT_MODIFY),
        }
    }

    /// `Effect::add` / `Effect::remove` des effets qui modifient l'entité.
    fn effect_side_effects(&mut self, effect: &EffectInstance, added: bool) {
        let level = effect.effect_level() as f32;
        match effect.kind {
            EffectKind::Absorption => {
                let new = if added { 4.0 * level } else { 0.0 };
                if !added || new > self.absorption() {
                    self.set_absorption(new);
                }
            }
            EffectKind::HealthBoost => {
                let attr = self.attributes.must_get_mut(ids::HEALTH);
                let max = if added {
                    attr.max_value + 4.0 * level
                } else {
                    attr.max_value - 4.0 * level
                };
                attr.max_value = max;
                attr.desynchronized = true;
                if self.player.health > max {
                    self.set_health(max);
                }
            }
            EffectKind::Speed | EffectKind::Slowness => {
                let factor = if effect.kind == EffectKind::Speed {
                    1.0 + 0.2 * level
                } else {
                    1.0 - 0.15 * level
                };
                let attr = self.attributes.must_get_mut(ids::MOVEMENT_SPEED);
                let value = if added {
                    attr.current_value * factor
                } else {
                    attr.current_value / factor
                };
                attr.set_value(value, true);
            }
            EffectKind::Invisibility | EffectKind::Levitation => {
                self.player.metadata_dirty = true;
            }
            _ => {}
        }
    }
}
