//! Hits taken: damage, armor, knockback and the effects that follow.

use super::*;

impl Connection {
    // ── Coups encaissés ────────────────────────────────────────────────────

    /// Règles de jeu qui annulent une cause de dégâts (vanilla ; PMMP n'a pas de règles).
    fn damage_allowed_by_rules(&self, cause: DamageCause) -> bool {
        let rule = match cause {
            DamageCause::Fall => "fallDamage",
            DamageCause::Fire | DamageCause::FireTick | DamageCause::Lava => "fireDamage",
            DamageCause::Drowning => "drowningDamage",
            DamageCause::Freezing => "freezeDamage",
            _ => return true,
        };
        self.game_rules.bool(rule)
    }

    /// Ce que `applyDamageModifiers` lit sur le joueur pour cette cause.
    fn defense_state(&self, cause: DamageCause) -> DefenseState {
        let mut armor_points = 0;
        let mut armor_toughness = 0;
        let mut pieces = Vec::new();
        for slot in &self.inventory.armor {
            if let Some(info) = crate::armor::armor_info(slot.item.id) {
                if !slot.item.is_air() {
                    armor_points += info.defense_points;
                    armor_toughness += info.toughness;
                    pieces.push(armor_piece_enchantments(&slot.item));
                }
            }
        }
        let helmet = &self.inventory.armor[crate::armor::SLOT_HEAD].item;
        DefenseState {
            last_damage_base_in_cooldown: if self.player.attack_time > 0 {
                self.player
                    .last_damage
                    .as_ref()
                    .map(DamageSource::base_damage)
            } else {
                None
            },
            armor_points,
            armor_toughness,
            resistance_level: self.player.effects.level(EffectKind::Resistance),
            armor_epf: damage::armor_epf(&pieces, cause),
            absorption: self.absorption(),
            wears_helmet: !helmet.is_air() && crate::armor::armor_info(helmet.id).is_some(),
            health: self.player.health,
            holds_totem: is_totem(&self.inventory.held_item().item)
                || is_totem(&self.inventory.offhand.item),
        }
    }

    /// `Living::getHighestArmorEnchantmentLevel`.
    fn highest_armor_enchantment(&self, kind: EnchantmentKind) -> u8 {
        self.inventory
            .armor
            .iter()
            .map(|s| enchantment_level(&s.item, kind))
            .max()
            .unwrap_or(0)
    }

    /// `Player::attack` → `Human` → `Living::attack` → `Entity::attack`. La source ressort
    /// annulée ou non, avec ses modificateurs : l'attaquant en lit le résultat (son, coup
    /// critique, enchantements).
    pub fn attack(&mut self, source: &mut DamageSource) {
        if !self.is_in_game() || !self.is_alive() {
            source.cancelled = true;
            return;
        }
        // Player::attack : le créatif et le spectateur n'encaissent que le suicide.
        if matches!(self.gamemode, 1 | 3) && source.cause != DamageCause::Suicide {
            source.cancelled = true;
        }
        if !self.damage_allowed_by_rules(source.cause) {
            source.cancelled = true;
        }

        // Living::attack
        if self.player.no_damage_ticks > 0 && source.cause != DamageCause::Suicide {
            source.cancelled = true;
        }
        if self.player.effects.has(EffectKind::FireResistance)
            && matches!(
                source.cause,
                DamageCause::Fire | DamageCause::FireTick | DamageCause::Lava
            )
        {
            source.cancelled = true;
        }
        if source.cause != DamageCause::Suicide {
            let defense = self.defense_state(source.cause);
            let roll = damage::epf_roll(&mut rand::thread_rng());
            damage::apply_damage_modifiers(source, &defense, roll);
        }
        if source.attacker.is_some() && source.is_explosion() {
            let base = source.knockback;
            let blast = f32::from(self.highest_armor_enchantment(EnchantmentKind::BlastProtection));
            source.knockback = base - base.min(base * blast * 0.15);
        }

        // Entity::attack : événement pour les extensions, puis la santé.
        self.call_damage_event(source);
        if source.cancelled {
            return;
        }
        // Allay : le totem passe avant le bouclier ; un coup paré n'enlève rien.
        if source.modifier(DamageModifier::Totem) >= 0.0 && self.block_with_shield(source) {
            source.blocked_by_shield = true;
            source.cancelled = true;
            return;
        }
        self.player.last_damage = Some(source.clone());
        // BDS 1.26.70.3 : type de l'attaquant au blessé, avant le recul (suites `survie-combat`, `entites`).
        if let Some(actor_type) = source.attacker.as_ref().and_then(attacker_actor_type) {
            self.player.out.to_self.push((
                packet_id::SET_LAST_HURT_BY,
                mc_rs_proto::packets::combat::set_last_hurt_by(actor_type),
            ));
        }
        if source.final_damage() > 0.0 && source.cause != DamageCause::Suicide {
            let mut center = self.feet_position();
            center[1] += 0.9;
            if let Some(reaction) = crate::effect_reactions::on_hurt(
                &self.player.effects,
                center,
                self.current_dimension,
                self.yaw,
                self.pitch,
            ) {
                self.player
                    .out
                    .requests
                    .push(WorldRequest::EffectReaction(reaction));
            }
        }
        self.set_health(self.player.health - source.final_damage());

        if self.player.attack_time <= 0 {
            // Coup « à froid » : recul et animation.
            self.player.attack_time = source.attack_cooldown;
            let feet = self.feet_position();
            let direction = match (&source.child, &source.attacker) {
                (Some(child), _) => Some((child.motion[0], child.motion[2])),
                (None, Some(attacker)) => Some((
                    feet[0] - attacker.position[0],
                    feet[2] - attacker.position[2],
                )),
                (None, None) => source
                    .knockback_from
                    .map(|origin| (feet[0] - origin[0], feet[2] - origin[2])),
            };
            if let Some((dx, dz)) = direction.filter(|_| source.knockback != 0.0) {
                if source.knockback_enchantment > 0 {
                    self.knock_back_enchanted(dx, dz, source);
                } else {
                    self.knock_back(dx, dz, source.knockback, source.vertical_knockback_limit);
                }
            } else if source.knockback_up && source.knockback != 0.0 {
                self.knock_up(source.knockback, source.vertical_knockback_limit);
            }
            if self.is_alive() {
                self.broadcast_actor_event(
                    actor_event::HURT_ANIMATION,
                    source.cause.actor_damage_cause(),
                );
            }
        }

        if self.is_alive() {
            self.apply_post_damage_effects(source);
        }
    }

    fn call_damage_event(&mut self, source: &mut DamageSource) {
        let mut ev = crate::event::entity::EntityDamageEvent {
            target_entity_id: self.entity_runtime_id,
            cause: source.cause,
            base_damage: source.base_damage(),
            final_damage: source.final_damage(),
            knockback: source.knockback,
            attacker_entity_id: source.attacker.as_ref().map(|a| a.runtime_id),
            cancelled: source.cancelled,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }
        source.cancelled = ev.cancelled;
        source.knockback = ev.knockback;
    }

    /// `Living::knockBack` puis `Player::setMotion` : le serveur ne suit pas le mouvement du
    /// joueur, le mouvement courant est pris nul (PMMP : `$this->motion` d'un joueur reste nul
    /// hors recul).
    pub fn knock_back(&mut self, dx: f32, dz: f32, force: f32, vertical_limit: f32) {
        let resistance = self
            .attributes
            .must_get(ids::KNOCKBACK_RESISTANCE)
            .current_value;
        let roll: f32 = rand::thread_rng().gen();
        if let Some(motion) =
            damage::knockback_motion(dx, dz, force, vertical_limit, resistance, [0.0; 3], roll)
        {
            self.player.tick_motion = Some((self.player.game_tick, motion));
            let payload =
                combat_packets::encode_set_actor_motion(self.entity_runtime_id, motion, 0);
            self.broadcast(packet_id::SET_ACTOR_MOTION, payload);
            self.follow_knockback(motion);
        }
    }

    /// Knockback of a hit without a direction ([`DamageSource::knockback_up`]).
    fn knock_up(&mut self, force: f32, vertical_limit: f32) {
        let resistance = self
            .attributes
            .must_get(ids::KNOCKBACK_RESISTANCE)
            .current_value;
        let roll: f32 = rand::thread_rng().gen();
        if let Some(motion) = damage::knockup_motion(force, vertical_limit, resistance, roll) {
            self.player.tick_motion = Some((self.player.game_tick, motion));
            let payload =
                combat_packets::encode_set_actor_motion(self.entity_runtime_id, motion, 0);
            self.broadcast(packet_id::SET_ACTOR_MOTION, payload);
            self.follow_knockback(motion);
        }
    }

    /// Knockback of a hit from a weapon with the Knockback enchantment: BDS 1.26.70.3 sends the hit's knockback and
    /// the enchantment's combined, twice (`damage::enchanted_knockback`).
    fn knock_back_enchanted(&mut self, dx: f32, dz: f32, source: &DamageSource) {
        let resistance = self
            .attributes
            .must_get(ids::KNOCKBACK_RESISTANCE)
            .current_value;
        let roll: f32 = rand::thread_rng().gen();
        // shortcut: a knockback resistance roll that cancels the hit's knockback cancels the enchantment's too,
        // never measured on BDS; to measure with a netherite armour on the target.
        let Some(base) = damage::knockback_motion(
            dx,
            dz,
            source.knockback,
            source.vertical_knockback_limit,
            resistance,
            [0.0; 3],
            roll,
        ) else {
            return;
        };
        let motion = damage::enchanted_knockback(base, dx, dz, source.knockback_enchantment);
        self.player.tick_motion = Some((self.player.game_tick, motion));
        for _ in 0..2 {
            let payload =
                combat_packets::encode_set_actor_motion(self.entity_runtime_id, motion, 0);
            self.broadcast(packet_id::SET_ACTOR_MOTION, payload);
        }
        self.follow_knockback(motion);
    }

    /// `Living::applyPostDamageEffects` puis `Human::applyPostDamageEffects`.
    fn apply_post_damage_effects(&mut self, source: &DamageSource) {
        let absorption = (self.absorption() + source.modifier(DamageModifier::Absorption)).max(0.0);
        self.set_absorption(absorption);
        if source.can_be_reduced_by_armor() {
            self.damage_armor(source.base_damage());
        }

        if let Some(attacker) = &source.attacker {
            let mut rng = rand::thread_rng();
            let mut thorns_damage = 0;
            for slot in 0..4 {
                let item = &self.inventory.armor[slot].item;
                if item.is_air() || crate::armor::armor_info(item.id).is_none() {
                    continue;
                }
                let level = u32::from(enchantment_level(item, EnchantmentKind::Thorns));
                if level == 0 {
                    continue;
                }
                if rng.gen_range(0..=99) < level * 15 {
                    self.damage_armor_slot(slot, 3);
                    thorns_damage += if level > 10 {
                        level - 10
                    } else {
                        1 + rng.gen_range(0..=3)
                    };
                } else {
                    // Épines use la pièce même quand elles ne se déclenchent pas.
                    self.damage_armor_slot(slot, 1);
                }
            }
            if thorns_damage > 0 {
                let (strength, weakness) = self.attacker_effect_levels();
                let thorns = DamageSource::by_entity(
                    self.as_attacker(),
                    DamageCause::Magic,
                    thorns_damage as f32,
                    strength,
                    weakness,
                );
                self.player.out.requests.push(WorldRequest::DamageEntity {
                    runtime_id: attacker.runtime_id,
                    source: Box::new(thorns),
                });
            }
        }
        // PMMP ne lit ce modificateur que pour un `EntityDamageByEntityEvent` : un bloc qui tombe
        // y est toujours une entité ; ici la source d'un bloc tombé peut ne pas avoir d'auteur.
        if source.modifier(DamageModifier::ArmorHelmet) < 0.0 {
            let helmet = &self.inventory.armor[crate::armor::SLOT_HEAD].item;
            if !helmet.is_air() && crate::armor::armor_info(helmet.id).is_some() {
                let final_damage = source.final_damage();
                let roll: f32 = rand::thread_rng().gen();
                let wear = (final_damage * 4.0 + roll * final_damage * 2.0).round() as u32;
                self.damage_armor_slot(crate::armor::SLOT_HEAD, wear);
            }
        }

        // Human : le totem a empêché la mort.
        if source.modifier(DamageModifier::Totem) < 0.0 {
            self.clear_effects();
            // Effets, ordre et niveaux relevés sur BDS 1.26.70.3 (suite `objets`, `dans-le-vide-totem_of_undying`) :
            // Régénération II 45 s, Absorption II 5 s, Résistance au feu I 40 s (PMMP : 40 s et niveau II).
            self.add_effect(EffectInstance::new(EffectKind::Regeneration, 45 * 20, 1));
            self.add_effect(EffectInstance::new(EffectKind::Absorption, 5 * 20, 1));
            self.add_effect(EffectInstance::new(EffectKind::FireResistance, 40 * 20, 0));
            self.broadcast_actor_event(actor_event::CONSUME_TOTEM, 0);
            let sound = LevelEvent {
                event_id: LevelEvent::SOUND_TOTEM,
                position: self.feet_position(),
                event_data: 0,
            }
            .encode();
            self.broadcast(packet_id::LEVEL_EVENT, sound);
            self.pop_totem();
        }
    }

    /// Retire le totem utilisé : main principale d'abord, puis main secondaire.
    fn pop_totem(&mut self) {
        let held = self.inventory.held_slot as usize;
        if is_totem(&self.inventory.slots[held].item) {
            let mut item = self.inventory.slots[held].item.clone();
            item.count -= 1;
            let item = if item.count == 0 {
                ItemStack::AIR
            } else {
                item
            };
            self.inventory_manager
                .set_slot(&mut self.inventory, InvKey::Main, held, item);
            self.player.held_item_dirty = true;
        } else if is_totem(&self.inventory.offhand.item) {
            let mut item = self.inventory.offhand.item.clone();
            item.count -= 1;
            let item = if item.count == 0 {
                ItemStack::AIR
            } else {
                item
            };
            self.inventory_manager
                .set_slot(&mut self.inventory, InvKey::Offhand, 0, item);
        }
    }

    /// `Living::damageArmor`. Les pièces usées par un même coup partent dans un seul
    /// PlayerArmorDamage, comme chez BDS 1.26.70.3 (plastron et casque sous `/damage`, de 2 à 20
    /// points, sonde `sonde-plastron` de la doc 38).
    fn damage_armor(&mut self, damage: f32) {
        let removed = ((damage / 4.0).floor() as u32).max(1);
        let mut pairs = Vec::new();
        for slot in 0..4 {
            let item = &self.inventory.armor[slot].item;
            if !item.is_air() && crate::armor::armor_info(item.id).is_some() {
                pairs.extend(self.wear_armor_slot(slot, removed));
            }
        }
        self.send_armor_damage(&pairs);
    }

    fn send_armor_damage(&mut self, pairs: &[(i32, i16)]) {
        if !pairs.is_empty() {
            self.player.out.to_self.push((
                packet_id::PLAYER_ARMOR_DAMAGE,
                combat::player_armor_damage(pairs),
            ));
        }
    }

    /// `Living::damageItem` sur une pièce portée : usure avec Solidité, son de bris.
    ///
    /// L'usure part au joueur en PlayerArmorDamage, comme chez BDS 1.26.66.1 : casque en fer usé par
    /// `/damage @s 7` (suite survie-sauvegarde), plastron par les coups de zombie (survie-combat). Le
    /// client l'applique lui-même : la case change sans InventorySlot et garde son identifiant de pile.
    /// PMMP renvoyait la case entière.
    ///
    /// Le coup qui brise la pièce ne part pas en PlayerArmorDamage : BDS 1.26.66.1 envoie la case
    /// vidée (InventorySlot, fenêtre 120) et le son de bris à hauteur des yeux (casque de fer à 165
    /// sur 166, `survie-combat/armure-brisee`).
    pub(in crate::connection) fn damage_armor_slot(&mut self, slot: usize, amount: u32) {
        let pairs: Vec<_> = self.wear_armor_slot(slot, amount).into_iter().collect();
        self.send_armor_damage(&pairs);
    }

    /// Usure d'une pièce portée, sans l'annoncer : rend la case et la valeur de `Damage` atteinte
    /// quand la pièce s'est usée sans se briser.
    fn wear_armor_slot(&mut self, slot: usize, amount: u32) -> Option<(i32, i16)> {
        let mut item = self.inventory.armor[slot].item.clone();
        let before = crate::durability::damage_of(&item);
        let broken = crate::durability::apply_damage_with_unbreaking(
            &mut item,
            amount,
            &mut rand::thread_rng(),
        );
        let after = crate::durability::damage_of(&item);
        let worn = after > before;
        if broken {
            self.broadcast_sound_all(LevelSoundEvent::non_actor(
                LevelSoundEvent::BREAK,
                self.position,
            ));
            self.inventory_manager.set_slot(
                &mut self.inventory,
                InvKey::Armor,
                slot,
                ItemStack::AIR,
            );
            None
        } else if worn {
            if let Some(entry) = self.inventory.slot_mut(InvKey::Armor, slot) {
                entry.item = item;
            }
            Some((slot as i32, after.min(i16::MAX as u32) as i16))
        } else {
            None
        }
    }

    /// Usure de l'objet tenu après une action (`Durable::applyDamage` puis
    /// `Player::returnItemsFromAction` : seulement avec des ressources finies, son de bris).
    pub(crate) fn damage_held_item(&mut self, amount: u32) {
        if amount == 0 || !self.has_finite_resources() {
            return;
        }
        let slot = self.inventory.held_slot as usize;
        let mut item = self.inventory.slots[slot].item.clone();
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
                .set_slot(&mut self.inventory, InvKey::Main, slot, item);
            self.player.held_item_dirty = true;
        }
    }
}
