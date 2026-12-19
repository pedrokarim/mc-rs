//! What the save keeps of the player's health.

use super::*;

impl Connection {
    // ── Sauvegarde ─────────────────────────────────────────────────────────

    /// Données sauvegardées du joueur, santé et faim comprises. Un joueur mort est sauvegardé
    /// comme réapparu (santé et faim pleines, au point d'apparition) : mc-rs ne rejoue pas l'écran
    /// de mort à la reconnexion.
    pub fn save_data(&self) -> crate::player_data::PlayerSaveData {
        let food = self.attributes.must_get(ids::HUNGER).current_value;
        let (position, health, food) = if self.is_alive() {
            (self.position, self.player.health, food)
        } else {
            (self.spawn_position, self.max_health(), 20.0)
        };
        crate::player_data::PlayerSaveData::from_runtime(
            position,
            [self.yaw, self.pitch],
            self.gamemode,
            health,
            food,
            self.has_personal_spawn.then_some(self.spawn_position),
            self.current_dimension,
            &self.inventory,
        )
        .with_tags(&self.tags)
        .with_survival(self.saved_survival_state())
        .with_seen_credits(self.seen_credits)
        .with_unique_id(self.entity_unique_id)
        .with_spawn_point(self.spawn_dimension, self.spawn_anchor)
        .with_screen_options(
            self.screen_options.saved_inventory(),
            self.screen_options.saved_furnaces(),
        )
        .with_unlocked_recipes(self.recipe_unlocks.saved())
    }

    /// XP, nourriture, effets, feu et air, comme PMMP les sauvegarde (`Human::saveNBT`, `Living::saveNBT`).
    /// Un joueur mort repart sans effet ni feu, avec la nourriture d'un réapparu.
    fn saved_survival_state(&self) -> crate::player_data::SavedSurvivalState {
        let value = |id: &str| self.attributes.must_get(id).current_value;
        let alive = self.is_alive();
        crate::player_data::SavedSurvivalState {
            xp_level: value(ids::EXPERIENCE_LEVEL),
            xp_progress: value(ids::EXPERIENCE),
            saturation: if alive { value(ids::SATURATION) } else { 5.0 },
            exhaustion: if alive { value(ids::EXHAUSTION) } else { 0.0 },
            effects: if alive {
                self.player
                    .effects
                    .all()
                    .iter()
                    .map(|e| crate::player_data::SavedEffect {
                        id: e.kind.id(),
                        duration_ticks: if e.is_infinite() {
                            -1
                        } else {
                            e.duration_ticks
                        },
                        amplifier: e.amplifier,
                        visible: e.visible,
                        ambient: e.ambient,
                    })
                    .collect()
            } else {
                Vec::new()
            },
            fire_ticks: if alive { self.player.fire_ticks } else { 0 },
            air_ticks: if alive {
                self.player.air_ticks
            } else {
                MAX_AIR_TICKS
            },
            time_since_rest: if alive {
                self.player.time_since_rest
            } else {
                0
            },
        }
    }

    /// Relit l'XP, la nourriture, les effets, le feu et l'air d'une sauvegarde (`Human::initEntity`,
    /// `Living::initEntity`). Les effets partent au client à son apparition, comme le `PreSpawnPacketHandler` de
    /// PMMP les envoie avant l'inventaire.
    pub(in crate::connection) fn restore_saved_survival(
        &mut self,
        saved: &crate::player_data::PlayerSaveData,
    ) {
        let Some(state) = saved.survival.as_ref() else {
            return;
        };
        self.player.time_since_rest = state.time_since_rest;
        for (id, v) in [
            (ids::EXPERIENCE_LEVEL, state.xp_level),
            (ids::EXPERIENCE, state.xp_progress),
            (ids::SATURATION, state.saturation),
            (ids::EXHAUSTION, state.exhaustion),
        ] {
            self.attributes.must_get_mut(id).set_value(v, true);
        }
        // BDS 1.26.66.1 renvoie à la reconnexion le niveau relu comme valeur par défaut de l'attribut
        // (5 après `/xp 5L`, suite survie-sauvegarde) ; en jeu, elle reste 0.
        self.attributes
            .must_get_mut(ids::EXPERIENCE_LEVEL)
            .default_value = state.xp_level;
        for e in &state.effects {
            let Some(kind) = EffectKind::from_id(e.id) else {
                continue;
            };
            let mut effect = EffectInstance::new(kind, e.duration_ticks, e.amplifier);
            effect.visible = e.visible;
            effect.ambient = e.ambient;
            // BDS annonce les effets retrouvés à la reconnexion en MODIFY, pas en ADD (banc de parité,
            // `survie-sauvegarde/reconnexion`).
            if let Some(EffectAction::Added { effect, replaced }) = self.player.effects.add(effect)
            {
                self.announce_added_effect(&effect, replaced.as_ref(), MobEffect::EVENT_MODIFY);
            }
        }
        self.player.fire_ticks = state.fire_ticks.max(0);
        self.player.air_ticks = state.air_ticks.min(MAX_AIR_TICKS);
        self.player.breathing = self.player.air_ticks >= MAX_AIR_TICKS;
        self.player.metadata_dirty = true;
    }

    /// Santé et faim relues d'une sauvegarde.
    pub(in crate::connection) fn restore_saved_health(&mut self, health: f32, food: f32) {
        let max = self.max_health();
        self.player.health = if health > 0.0 { health.min(max) } else { max };
        let shown = self.player.health;
        self.attributes
            .must_get_mut(ids::HEALTH)
            .set_value(shown, true);
        self.attributes
            .must_get_mut(ids::HUNGER)
            .set_value(food, true);
    }
}
