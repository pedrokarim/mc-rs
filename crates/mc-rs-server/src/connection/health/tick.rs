//! Health tick: air, fire, freezing, falls and the blocks the player is in.

use super::*;

impl Connection {
    // ── Tick ───────────────────────────────────────────────────────────────

    /// Un tick de jeu (20 par seconde) de la santé : `Entity`, `Living` puis `Human::entityBaseTick`,
    /// gel (Allay), objets portés. Les paquets partent par la boîte d'envoi du joueur.
    pub(in crate::connection) fn tick_health(&mut self) {
        self.player.game_tick += 1;
        self.tick_time_since_rest();
        if !self.is_alive() {
            // Living::onDeathUpdate : le corps disparaît de la vue des autres.
            if self.player.dead_ticks < MAX_DEAD_TICKS {
                self.player.dead_ticks += 1;
                // Le RemoveActor part aux autres au prochain tick de jeu (`player/presence.rs`).
                if self.player.dead_ticks >= MAX_DEAD_TICKS {
                    self.player.despawned_for_viewers = true;
                }
            }
            return;
        }

        // Entity::entityBaseTick
        self.check_block_intersections();
        let min_y = if self.current_dimension == 0 {
            -64.0
        } else {
            0.0
        };
        if self.feet_position()[1] <= min_y - 16.0 && self.is_alive() {
            self.attack(&mut DamageSource::new(DamageCause::Void, 10.0));
        }
        if self.player.fire_ticks > 0 {
            self.do_on_fire_tick();
        }
        if self.player.no_damage_ticks > 0 {
            self.player.no_damage_ticks -= 1;
        }

        // Living::entityBaseTick
        if self.is_alive() {
            let actions = self
                .player
                .effects
                .tick(self.player.health, self.max_health());
            for action in actions {
                self.apply_effect_action(action);
            }
            if self.is_inside_of_solid() {
                self.attack(&mut DamageSource::new(DamageCause::Suffocation, 1.0));
            }
            self.do_air_supply_tick();
            self.tick_worn_items();
            self.tick_soul_speed();
        }
        if self.player.attack_time > 0 {
            self.player.attack_time -= 1;
        }

        // Gel dans la neige poudreuse (Allay `tickFreeze`).
        self.tick_freeze();

        // Fin de l'attaque tournoyante (Impulsion).
        if self.player.spin_attack_ticks > 0 {
            self.player.spin_attack_ticks -= 1;
            if self.player.spin_attack_ticks == 0 {
                self.player.metadata_dirty = true;
            }
        }

        // Human::entityBaseTick : faim.
        self.hunger.enabled = self.has_finite_resources();
        let tick = self.hunger.tick(
            &mut self.attributes,
            self.player.health,
            self.current_difficulty,
            self.game_rules.bool("naturalRegeneration"),
        );
        if tick.heal > 0.0 {
            let before = self.player.health;
            self.heal(tick.heal, crate::event::entity::RegainReason::Saturation);
            if self.player.health > before && tick.exhaust_after_heal > 0.0 {
                self.hunger
                    .exhaust(&mut self.attributes, tick.exhaust_after_heal);
            }
        }
        if tick.starve {
            self.attack(&mut DamageSource::new(DamageCause::Starvation, 1.0));
        }
        if tick.stop_sprint && self.is_sprinting {
            self.is_sprinting = false;
            self.player.metadata_dirty = true;
        }
    }

    /// `Entity::doOnFireTick` : 1 dégât toutes les 20 ticks.
    fn do_on_fire_tick(&mut self) {
        self.player.fire_ticks -= 1;
        if self.player.fire_ticks % 20 == 0 {
            self.attack(&mut DamageSource::new(DamageCause::FireTick, 1.0));
        }
        if self.player.fire_ticks <= 0 {
            self.extinguish();
        }
    }

    /// `Entity::setOnFire`.
    pub fn set_on_fire(&mut self, seconds: i32) {
        let ticks = seconds * 20;
        if ticks > self.player.fire_ticks {
            self.player.fire_ticks = ticks;
        }
        self.player.metadata_dirty = true;
    }

    /// `Entity::extinguish`.
    pub fn extinguish(&mut self) {
        self.player.fire_ticks = 0;
        self.player.metadata_dirty = true;
    }

    fn block_at(&self, x: f32, y: f32, z: f32) -> u32 {
        // De l'air si le chunk n'est pas chargé, comme `World::getBlockAt` de PMMP : le joueur peut devancer
        // ses chunks (`handle_player_auth_input`), et les générer ici bloquerait la boucle principale.
        let air = crate::world::block_registry::BLOCKS.air;
        match self.chunk_cache.lock() {
            Ok(cache) => cache
                .peek_block(x.floor() as i32, y.floor() as i32, z.floor() as i32)
                .unwrap_or(air),
            Err(_) => air,
        }
    }

    /// A block other than air or a liquid right under the player's feet.
    pub(in crate::connection) fn standing_on_block(&self) -> bool {
        let blocks = &crate::world::block_registry::BLOCKS;
        let feet_y = self.position[1] - super::super::PLAYER_EYE_HEIGHT;
        let below = self.block_at(self.position[0], feet_y - 0.01, self.position[2]);
        below != blocks.air && below != blocks.water && below != blocks.lava
    }

    /// `Entity::isInsideOfSolid`.
    fn is_inside_of_solid(&self) -> bool {
        let eye = self.position;
        blocks::suffocates(self.block_at(eye[0], eye[1], eye[2]))
    }

    /// `Living::doAirSupplyTick` et `canBreathe` (Respiration sur le casque).
    fn do_air_supply_tick(&mut self) {
        let old = self.player.air_ticks;
        let can_breathe = self.player.effects.has(EffectKind::WaterBreathing)
            || self.player.effects.has(EffectKind::ConduitPower)
            || !self.is_underwater();
        if !can_breathe {
            if self.player.breathing {
                self.player.breathing = false;
                self.player.metadata_dirty = true;
            }
            let respiration = enchantment_level(
                &self.inventory.armor[crate::armor::SLOT_HEAD].item,
                EnchantmentKind::Respiration,
            );
            let roll: f32 = rand::thread_rng().gen();
            if respiration == 0 || roll <= 1.0 / (f32::from(respiration) + 1.0) {
                self.player.air_ticks -= 1;
                if self.player.air_ticks <= -20 {
                    self.player.air_ticks = 0;
                    self.attack(&mut DamageSource::new(DamageCause::Drowning, 2.0));
                }
            }
        } else if !self.player.breathing {
            if self.player.air_ticks < MAX_AIR_TICKS {
                self.player.air_ticks += 5;
            }
            if self.player.air_ticks >= MAX_AIR_TICKS {
                self.player.air_ticks = MAX_AIR_TICKS;
                self.player.breathing = true;
            }
        }
        if self.player.air_ticks != old {
            self.player.metadata_dirty = true;
        }
    }

    /// Vitesse des âmes (Java `LivingEntity::tryAddSoulSpeed`) : sur du sable ou de la terre des âmes, les bottes
    /// enchantées ajoutent 0,03 × (1 + 0,35 × niveau) à la vitesse, par un modificateur d'addition que BDS
    /// 1.26.70.3 envoie avec l'attribut (`effets/vitesse-des-ames`) ; il part dès que le bloc sous les pieds change.
    // shortcut: valeur ajoutée puis retirée sur la valeur courante, juste si le sprint et les effets de vitesse ne changent pas sur le sable des âmes, et usure des bottes de Java (4 % par ajout) non portée ; à reprendre quand la vitesse du joueur passera par des modificateurs comme chez BDS.
    fn tick_soul_speed(&mut self) {
        let level = enchantment_level(
            &self.inventory.armor[crate::armor::SLOT_FEET].item,
            EnchantmentKind::SoulSpeed,
        );
        let feet = self.feet_position();
        let below = self.block_at(feet[0], feet[1] - SOUL_SPEED_PROBE, feet[2]);
        let amount = (level > 0
            && matches!(
                crate::block::state::short_name(below),
                "soul_sand" | "soul_soil"
            ))
        .then(|| 0.03 * (1.0 + 0.35 * f32::from(level)));
        let attr = self.attributes.must_get_mut(ids::MOVEMENT_SPEED);
        let present = attr
            .modifiers
            .iter()
            .position(|m| m.id == SOUL_SPEED_MODIFIER_ID);
        let value = match (present, amount) {
            (None, Some(amount)) => {
                attr.modifiers.push(AttributeModifier {
                    id: SOUL_SPEED_MODIFIER_ID.to_string(),
                    name: SOUL_SPEED_MODIFIER_NAME.to_string(),
                    amount,
                    operation: 0,
                    operand: 2,
                    serializable: false,
                });
                attr.current_value + amount
            }
            (Some(index), None) => attr.current_value - attr.modifiers.remove(index).amount,
            _ => return,
        };
        attr.set_value(value, true);
        attr.desynchronized = true;
    }

    /// `Item::onTickWorn` des pièces portées : la carapace de tortue donne Apnée hors de l'eau
    /// (PMMP `TurtleHelmet::onTickWorn`).
    fn tick_worn_items(&mut self) {
        let helmet = &self.inventory.armor[crate::armor::SLOT_HEAD].item;
        if !helmet.is_air()
            && crate::item_registry::item_name_by_id(helmet.id) == Some("minecraft:turtle_helmet")
            && !self.is_underwater()
        {
            let mut effect = EffectInstance::new(EffectKind::WaterBreathing, 200, 0);
            effect.visible = false;
            self.add_effect(effect);
        }
    }

    /// Blocs traversés par la boîte du joueur (`Entity::checkBlockIntersections`, appelée à
    /// chaque mouvement et à chaque tick) : lave, feu, cactus, baies, eau, neige poudreuse.
    pub(in crate::connection) fn check_block_intersections(&mut self) {
        let feet = self.feet_position();
        let half = PLAYER_WIDTH / 2.0;
        let height = if self.is_sneaking { 1.5 } else { PLAYER_HEIGHT };
        const INSET: f32 = 0.001;
        let min = [
            feet[0] - half + INSET,
            feet[1] + INSET,
            feet[2] - half + INSET,
        ];
        let max = [
            feet[0] + half - INSET,
            feet[1] + height - INSET,
            feet[2] + half - INSET,
        ];
        let mut found: Vec<(u32, &'static str)> = Vec::new();
        if let Ok(mut cache) = self.chunk_cache.lock() {
            for x in min[0].floor() as i32..=max[0].floor() as i32 {
                for y in min[1].floor() as i32..=max[1].floor() as i32 {
                    for z in min[2].floor() as i32..=max[2].floor() as i32 {
                        // Chunk pas encore arrivé : de l'air, comme `World::getBlockAt` de PMMP. Le lire
                        // le générait sur place, dans la boucle principale, à chaque pas d'un joueur
                        // qui devance ses chunks (40-PERFORMANCE.md).
                        if !cache.is_loaded(x, z) {
                            continue;
                        }
                        let id = cache.get_block(x, y, z);
                        if let Some(name) = blocks::state_name(id) {
                            found.push((id, name));
                        }
                    }
                }
            }
        }
        for (id, name) in found {
            if !self.is_alive() {
                return;
            }
            self.on_entity_inside(id, name);
        }
    }

    /// `Block::onEntityInside` des blocs qui agissent sur le joueur.
    fn on_entity_inside(&mut self, runtime_id: u32, name: &'static str) {
        match name {
            "minecraft:lava" | "minecraft:flowing_lava" => {
                let mut source = DamageSource::by_block(name, DamageCause::Lava, 4.0);
                self.attack(&mut source);
                self.set_on_fire(8);
                self.player.fall_distance = 0.0;
            }
            "minecraft:fire" | "minecraft:soul_fire" => {
                let damage = if name == "minecraft:soul_fire" {
                    2.0
                } else {
                    1.0
                };
                let mut source = DamageSource::by_block(name, DamageCause::Fire, damage);
                self.attack(&mut source);
                self.set_on_fire(8);
            }
            "minecraft:campfire" | "minecraft:soul_campfire" => {
                // PMMP `Campfire::onEntityInside` : seulement allumé (`extinguished` faux).
                let lookup = crate::world::block_state_lookup::state_int;
                if lookup(runtime_id, "extinguished").unwrap_or(0) == 0 {
                    let damage = if name == "minecraft:soul_campfire" {
                        2.0
                    } else {
                        1.0
                    };
                    let mut source = DamageSource::by_block(name, DamageCause::Fire, damage);
                    self.attack(&mut source);
                    self.set_on_fire(8);
                }
            }
            "minecraft:magma" => {
                let frost_walker = enchantment_level(
                    &self.inventory.armor[crate::armor::SLOT_FEET].item,
                    EnchantmentKind::FrostWalker,
                );
                if !self.is_sneaking && frost_walker == 0 {
                    let mut source = DamageSource::by_block(name, DamageCause::Fire, 1.0);
                    self.attack(&mut source);
                }
            }
            "minecraft:cactus" => {
                let mut source = DamageSource::by_block(name, DamageCause::Contact, 1.0);
                self.attack(&mut source);
            }
            "minecraft:sweet_berry_bush" => {
                // PMMP : à partir de l'âge 1 (`STAGE_BUSH_NO_BERRIES`).
                let lookup = crate::world::block_state_lookup::state_int;
                if lookup(runtime_id, "growth").unwrap_or(0) >= 1 {
                    self.player.fall_distance = 0.0;
                    let mut source = DamageSource::by_block(name, DamageCause::Contact, 1.0);
                    self.attack(&mut source);
                }
            }
            "minecraft:water" | "minecraft:flowing_water" => {
                self.player.fall_distance = 0.0;
                if self.player.fire_ticks > 0 {
                    self.extinguish();
                }
            }
            "minecraft:web" => self.player.fall_distance = 0.0,
            "minecraft:powder_snow" => {
                // Allay `BlockPowderSnowBaseComponentImpl::onEntityInside` : pas avec des bottes de cuir.
                let boots = &self.inventory.armor[crate::armor::SLOT_FEET].item;
                let leather = !boots.is_air()
                    && crate::item_registry::item_name_by_id(boots.id)
                        == Some("minecraft:leather_boots");
                if !leather {
                    self.player.in_powder_snow = true;
                }
            }
            _ => {}
        }
    }

    /// Allay `EntityLivingComponentImpl::tickFreeze`.
    fn tick_freeze(&mut self) {
        let old = self.player.freeze_ticks;
        if self.player.in_powder_snow {
            if self.player.freeze_ticks < MAX_FREEZE_TICKS {
                self.player.freeze_ticks += 1;
            }
            if self.player.freeze_ticks >= MAX_FREEZE_TICKS
                && self.player.game_tick.is_multiple_of(40)
            {
                self.attack(&mut DamageSource::new(DamageCause::Freezing, 1.0));
            }
        } else if self.player.freeze_ticks > 0 {
            self.player.freeze_ticks -= 1;
        }
        self.player.in_powder_snow = false;
        if self.player.freeze_ticks != old {
            self.player.metadata_dirty = true;
        }
    }

    /// Téléportation par le serveur (`Entity::teleport`) : la chute repart de zéro, et les
    /// mouvements envoyés par le client avant d'avoir reçu la téléportation sont ignorés
    /// (`InGamePacketHandler::$forceMoveSync`).
    pub(crate) fn on_teleported(&mut self, eye_position: [f32; 3]) {
        // `Player::teleport` réveille le joueur, sans le poser à côté du lit.
        self.wake_up(false);
        self.player.fall_distance = 0.0;
        self.player.teleport_pending = Some(eye_position);
    }

    /// PlayerAuthInput encore envoyé avant que le client ait reçu la téléportation
    /// (`InGamePacketHandler::handlePlayerAuthInput`, `$forceMoveSync`) : à plus d'un bloc de la
    /// destination, il est ignoré ; le premier proche lève le verrou. Le test se fait avant que la
    /// position du joueur soit remplacée, sinon le mouvement suivant, à la destination, passe pour un
    /// saut de 130 blocs et l'anti-vol renvoie le joueur en arrière.
    // shortcut: un paquet resté à la même position est ignoré en entier, alors que PMMP traite encore ses
    // actions ($hasMoved faux) ; à reprendre si une action envoyée juste avant une téléportation se perd.
    pub(in crate::connection) fn stale_teleport_input(&mut self, eye_position: [f32; 3]) -> bool {
        let Some(expected) = self.player.teleport_pending else {
            return false;
        };
        let d: f32 = (0..3)
            .map(|i| (eye_position[i] - expected[i]).powi(2))
            .sum();
        if d > 1.0 {
            return true;
        }
        self.player.teleport_pending = None;
        false
    }

    /// Mouvement reçu du client (`Entity::move` pour un joueur) : blocs traversés puis
    /// `updateFallState`. `dy` : déplacement vertical ; `self.on_ground` vient du client.
    pub(in crate::connection) fn on_player_moved(&mut self, dy: f32) {
        if !self.is_alive() {
            return;
        }
        self.check_block_intersections();
        if dy < self.player.fall_distance {
            self.player.fall_distance -= dy;
        } else {
            self.player.fall_distance = 0.0;
        }
        // En vol, la chute ne compte pas (PMMP). En vol plané, elle repart de 1 tant que la descente reste
        // sous 0,5 bloc par tick (dragonfly `Player::Move`) : seul un piqué fait mal à l'atterrissage.
        if self.player.flying {
            self.player.fall_distance = 0.0;
        }
        if self.player.gliding && dy >= -0.5 {
            self.player.fall_distance = 1.0;
        }
        // Le client ralentit sa descente à la réception de MobEffect. Le serveur efface la
        // distance accumulée, y compris si l'effet expire avant l'atterrissage.
        if self.player.effects.has(EffectKind::SlowFalling) {
            self.player.fall_distance = 0.0;
        }
        // Relevés `volants_shoulder2` et `volants_shoulder3` (BDS 1.26.70.3) : les perroquets quittent l'épaule
        // dès que la chute dépasse 2 blocs (2,03, 2,05 et 2,11 oui, 1,25 non), en l'air ou à l'atterrissage.
        if self.player.fall_distance > SHOULDER_DROP_FALL {
            self.player.shoulder_drop = true;
        }
        if self.on_ground && self.player.fall_distance > 0.0 {
            self.on_hit_ground();
            self.player.fall_distance = 0.0;
        }
    }

    /// `Living::onHitGround` : bloc d'atterrissage, dégâts de chute, sons.
    fn on_hit_ground(&mut self) {
        let feet = self.feet_position();
        let mut landed = self.block_at(feet[0], feet[1], feet[2]);
        let air = crate::world::block_registry::BLOCKS.air;
        if landed == air || !crate::block_liquid::is_solid(landed) {
            landed = self.block_at(feet[0], feet[1] - 1.0, feet[2]);
        }
        // Block::onEntityLand des blocs qui amortissent.
        match blocks::state_name(landed) {
            Some("minecraft:bed") if !self.is_sneaking => self.player.fall_distance *= 0.5,
            Some("minecraft:hay_block") => self.player.fall_distance *= 0.2,
            Some("minecraft:slime") if !self.is_sneaking => self.player.fall_distance = 0.0,
            // BDS 1.26.70.3 : une chute de dix blocs sur un échafaudage ne fait aucun dégât
            // (`echafaudage/chute-sur-echafaudage`).
            // shortcut: seule l'arrivée sur le dessus est relevée ; montée, descente et joueur accroupi dans
            // l'échafaudage se jouent chez le client, distance de chute non remise à zéro en grimpant
            Some("minecraft:scaffolding") => self.player.fall_distance = 0.0,
            _ => {}
        }
        // Terre labourée piétinée (`Farmland::onEntityLand`, système de blocs).
        if let Ok(mut cache) = self.chunk_cache.lock() {
            let below = [
                feet[0].floor() as i32,
                (feet[1] - 0.0625).floor() as i32,
                feet[2].floor() as i32,
            ];
            crate::block::families::ground::Farmland::on_entity_land(
                &mut crate::block::world::BlockWorld::new(&mut cache),
                below,
                self.player.fall_distance,
            );
        }
        let jump_boost = self.player.effects.level(EffectKind::JumpBoost) as f32;
        let damage = if self.player.flying {
            0.0
        } else {
            damage::fall_damage(self.player.fall_distance, jump_boost)
        };
        if damage > 0.0 {
            self.attack(&mut DamageSource::new(DamageCause::Fall, damage));
            let sound = if damage > 4.0 {
                LevelSoundEvent::actor_sound(
                    "fall.big",
                    self.feet_position(),
                    "minecraft:player",
                    self.entity_unique_id,
                    false,
                )
            } else {
                LevelSoundEvent::actor_sound(
                    "fall.small",
                    self.feet_position(),
                    "minecraft:player",
                    -1,
                    false,
                )
            };
            self.broadcast_sound_all(sound);
        }
    }
}
