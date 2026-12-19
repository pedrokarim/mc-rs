//! Santé du joueur : coups encaissés, mort, réapparition, effets, dégâts de l'environnement et
//! métadonnées. Port de PMMP `Player::attack`, `Living::attack`, `Entity::attack`,
//! `Living::applyPostDamageEffects`, `Human::applyPostDamageEffects`, `setHealth`,
//! `Player::onDeath`, `Player::actuallyRespawn`, `Entity::entityBaseTick`,
//! `Living::entityBaseTick`, `Human::entityBaseTick`, `Entity::updateFallState` et
//! `Living::onHitGround`. Le gel dans la neige poudreuse, absent de PMMP, suit Allay.

use rand::{seq::IteratorRandom, Rng};
use tracing::info;

use mc_rs_proto::packets::combat;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    entity_flags, player_metadata, AttributeModifier, ItemStack, ItemStackWrapper, MetadataValue,
    SetActorData,
};
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent, MobEffect};

use super::Connection;
use crate::attribute::ids;
use crate::combat_packets::{self, actor_event, respawn_state};
use crate::effects::{EffectAction, EffectInstance, EffectKind};
use crate::enchantments::EnchantmentKind;
use crate::inventory_manager::InvKey;
use crate::item_extra_data::enchantment_level;
use crate::player::damage::{
    self, Attacker, AttackerKind, DamageCause, DamageModifier, DamageSource, DefenseState,
};
use crate::player::{blocks, WorldRequest, EYE_HEIGHT, MAX_AIR_TICKS, MAX_DEAD_TICKS};
use crate::player::{PlayerState, MAX_FREEZE_TICKS};

/// Chute qui fait descendre les perroquets des épaules.
const SHOULDER_DROP_FALL: f32 = 2.0;

/// Largeur et hauteur de la boîte du joueur (PMMP `Human::getInitialSizeInfo`, 0.6 × 1.8).
const PLAYER_WIDTH: f32 = 0.6;
const PLAYER_HEIGHT: f32 = 1.8;

/// Ce qu'un joueur porte, lu pour les modificateurs de dégâts.
fn armor_piece_enchantments(stack: &ItemStack) -> Vec<(EnchantmentKind, u8)> {
    use EnchantmentKind as E;
    [
        E::Protection,
        E::FireProtection,
        E::FeatherFalling,
        E::BlastProtection,
        E::ProjectileProtection,
    ]
    .into_iter()
    .map(|kind| (kind, enchantment_level(stack, kind)))
    .filter(|(_, level)| *level > 0)
    .collect()
}

fn is_totem(stack: &ItemStack) -> bool {
    !stack.is_air()
        && crate::item_registry::item_name_by_id(stack.id) == Some("minecraft:totem_of_undying")
}

/// PMMP `Item::keepOnDeath` : NBT `minecraft:keep_on_death` non nul.
fn keeps_on_death(stack: &ItemStack) -> bool {
    crate::item_extra_data::nbt_int(stack, "minecraft:keep_on_death").unwrap_or(0) != 0
}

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
    pub(super) fn broadcast(&mut self, id: u32, payload: Vec<u8>) {
        self.player.out.to_all(id, payload);
    }

    pub(super) fn broadcast_sound_all(&mut self, sound: LevelSoundEvent) {
        self.broadcast(packet_id::LEVEL_SOUND_EVENT, sound.encode());
    }

    pub(super) fn broadcast_actor_event(&mut self, event: u32, data: i32) {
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

    fn absorption(&self) -> f32 {
        self.attributes.must_get(ids::ABSORPTION).current_value
    }

    fn set_absorption(&mut self, value: f32) {
        self.attributes
            .must_get_mut(ids::ABSORPTION)
            .set_value(value, true);
    }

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
    pub(super) fn damage_armor_slot(&mut self, slot: usize, amount: u32) {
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

    // ── Mort et réapparition ───────────────────────────────────────────────

    /// `Human::getDrops` : inventaire, armure et main secondaire, sans Malédiction de disparition
    /// ni objets gardés à la mort.
    fn death_drops(&self) -> Vec<ItemStack> {
        self.inventory
            .slots
            .iter()
            .chain(self.inventory.armor.iter())
            .chain(std::iter::once(&self.inventory.offhand))
            .map(|s| &s.item)
            .filter(|item| !item.is_air())
            .filter(|item| {
                enchantment_level(item, EnchantmentKind::VanishingCurse) == 0
                    && !keeps_on_death(item)
            })
            .cloned()
            .collect()
    }

    fn xp_level(&self) -> i32 {
        self.attributes
            .must_get(ids::EXPERIENCE_LEVEL)
            .current_value as i32
    }

    /// `Player::onDeath`.
    fn on_death(&mut self) {
        let mut out = Vec::new();
        self.inventory_manager.on_current_window_remove(&mut out);
        self.finish_closed_windows();
        self.player.out.to_self.extend(out);

        let feet = self.feet_position();
        self.player.out.requests.extend(
            crate::effect_reactions::on_death(
                &self.player.effects,
                feet,
                self.current_dimension,
                // BDS 1.26.66.1, cx-vent-mort-du-joueur : 0,1 bloc au-dessus des yeux.
                super::PLAYER_EYE_HEIGHT + 0.1,
            )
            .map(WorldRequest::EffectReaction),
        );
        self.player.death_position = Some((
            [
                feet[0].floor() as i32,
                feet[1].floor() as i32,
                feet[2].floor() as i32,
            ],
            self.current_dimension,
        ));
        self.player.metadata_dirty = true;

        let name = self.display_name.clone().unwrap_or_default();
        let (key, params) = damage::death_message(&name, self.player.last_damage.as_ref());
        let keep = self.game_rules.bool("keepInventory");
        let xp = if self.has_finite_resources() {
            (7 * self.xp_level()).clamp(0, 100) as u32
        } else {
            0
        };
        let mut ev = crate::event::player::PlayerDeathEvent {
            player_addr: self.addr,
            player_name: self.display_name.clone().unwrap_or_default(),
            death_message: key.clone(),
            drops: self.death_drops(),
            xp_drop: xp,
            keep_inventory: keep,
            keep_xp: keep,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }

        if !ev.keep_inventory {
            for stack in ev.drops {
                self.player.out.requests.push(WorldRequest::DropItem {
                    stack,
                    position: feet,
                });
            }
            self.clear_inventory_on_death();
        }
        if !ev.keep_xp {
            if ev.xp_drop > 0 {
                self.player.out.requests.push(WorldRequest::DropXp {
                    position: feet,
                    amount: ev.xp_drop,
                });
            }
            for id in [ids::EXPERIENCE_LEVEL, ids::EXPERIENCE] {
                self.attributes.must_get_mut(id).set_value(0.0, true);
            }
        }

        // Message : une extension peut le vider ; un message modifié n'est pas encore pris en
        // charge (seule la clé de traduction calculée est envoyée).
        if !ev.death_message.is_empty() && self.game_rules.bool("showDeathMessages") {
            self.player
                .out
                .requests
                .push(WorldRequest::BroadcastText(combat::text_translation(
                    &key, &params,
                )));
        }

        self.broadcast_actor_event(actor_event::DEATH_ANIMATION, 0);
        self.player.dead_ticks = 0;

        // DeathPacketHandler::setUp. PMMP y met le point de réapparition ; BDS 1.26.66.1 la position
        // (des yeux) où le joueur est mort, et seulement au clic sur « Réapparaître » le point
        // lui-même (banc de parité : `survie-vie/mort-et-objets`, `survie-sauvegarde/point-de-reapparition`,
        // `survie-combat/squelette`).
        let respawn =
            combat_packets::encode_respawn(self.position, respawn_state::SEARCHING_FOR_SPAWN);
        self.player.out.to_self.push((packet_id::RESPAWN, respawn));
        let died = self.player_died_event();
        self.player
            .out
            .to_self
            .push((packet_id::LEGACY_TELEMETRY_EVENT, died));
        self.player
            .out
            .to_self
            .push((packet_id::DEATH_INFO, combat::death_info(&key, &params)));
        let sleeping = self.sleeping_players_packet();
        self.player
            .out
            .to_self
            .push((packet_id::LEVEL_EVENT_GENERIC, sleeping));
        info!("[{}] mort : {} {:?}", self.addr, key, params);
    }

    /// Statistique `PlayerDied`, que BDS 1.26.66.1 envoie au mort juste avant le DeathInfo : type d'acteur de
    /// l'instigateur (`ActorType::Undefined` sans instigateur), sa variante, cause des derniers dégâts. Relevé :
    /// `/kill` donne (1, -1, 13), une chute (1, -1, 5), un `/damage` porté par un zombie (199456, 0, 2).
    // shortcut: variante de l'instigateur 0 (relevé pour un zombie), à relever sur BDS pour un mob à variantes (chat,
    // cheval)
    fn player_died_event(&self) -> Vec<u8> {
        let damage = self.player.last_damage.as_ref();
        let instigator = damage
            .and_then(|d| d.attacker.as_ref())
            .and_then(attacker_actor_type)
            .unwrap_or(crate::actor_types::UNDEFINED);
        mc_rs_proto::packets::telemetry::PlayerDiedEvent {
            actor_unique_id: self.entity_unique_id,
            instigator_actor_type: instigator,
            instigator_variant: if instigator == crate::actor_types::UNDEFINED {
                -1
            } else {
                0
            },
            damage_cause: damage.map_or(-1, |d| d.cause.actor_damage_cause()),
            in_raid: self.player.in_raid,
        }
        .encode()
    }

    /// Vide l'inventaire en gardant les objets marqués « gardés à la mort », sélection en 0.
    fn clear_inventory_on_death(&mut self) {
        for slot in 0..self.inventory.slots.len() {
            if !keeps_on_death(&self.inventory.slots[slot].item)
                && !self.inventory.slots[slot].item.is_air()
            {
                self.inventory_manager.set_slot(
                    &mut self.inventory,
                    InvKey::Main,
                    slot,
                    ItemStack::AIR,
                );
            }
        }
        for slot in 0..4 {
            if !keeps_on_death(&self.inventory.armor[slot].item)
                && !self.inventory.armor[slot].item.is_air()
            {
                self.inventory_manager.set_slot(
                    &mut self.inventory,
                    InvKey::Armor,
                    slot,
                    ItemStack::AIR,
                );
            }
        }
        if !keeps_on_death(&self.inventory.offhand.item) && !self.inventory.offhand.item.is_air() {
            self.inventory_manager.set_slot(
                &mut self.inventory,
                InvKey::Offhand,
                0,
                ItemStack::AIR,
            );
        }
        self.inventory.held_slot = 0;
        self.player.held_item_dirty = true;
    }

    /// `Player::respawn` → `actuallyRespawn`, sur l'action RESPAWN du client (par PlayerAction ou
    /// par les actions de bloc de PlayerAuthInput).
    pub fn respawn(&mut self) -> Vec<Vec<u8>> {
        if self.is_alive() {
            return Vec::new();
        }
        let mut out = Vec::new();

        let respawn_position = match self.pending_respawn.take() {
            Some(position) => position,
            None => self.respawn_target().1,
        };
        let mut ev = crate::event::player::PlayerRespawnEvent {
            player_addr: self.addr,
            player_name: self.display_name.clone().unwrap_or_default(),
            respawn_position,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }

        // Mort hors de la dimension du point de réapparition sans être passé par `handle_client_respawn` :
        // renaissance dans cette dimension.
        let target = self.respawn_dimension();
        if self.current_dimension != target {
            self.current_dimension = target;
            self.chunk_cache = self.worlds.arc(target);
            self.sent_chunks.clear();
            self.chunk_load_queue.clear();
            self.visible_entities.clear();
            self.last_chunk_x = (ev.respawn_position[0].floor() as i32) >> 4;
            self.last_chunk_z = (ev.respawn_position[2].floor() as i32) >> 4;
            self.chunk_order_countdown = 0;
            let change = mc_rs_proto::packets::dimension::ChangeDimension {
                dimension: target,
                position: ev.respawn_position,
                respawn: true,
                loading_screen_id: None,
            };
            out.push(self.encode_compressed_packet(packet_id::CHANGE_DIMENSION, &change.encode()));
        }
        // Le client se place lui-même au point du Respawn READY_TO_SPAWN : BDS 1.26.70.3 n'envoie pas de
        // MovePlayer (harnais `joueur/reapparition`).
        self.position = ev.respawn_position;
        self.on_teleported(ev.respawn_position);
        self.chunk_order_countdown = 0;

        self.is_sprinting = false;
        self.is_sneaking = false;
        self.player.flying = false;
        self.player.gliding = false;
        self.player.fire_ticks = 0;
        self.player.air_ticks = MAX_AIR_TICKS;
        self.player.breathing = true;
        self.player.freeze_ticks = 0;
        self.player.fall_distance = 0.0;
        self.player.dead_ticks = 0;
        // BDS conserve le compteur à l'écran de mort et le remet à zéro à la réapparition.
        self.player.time_since_rest = 0;
        self.player.no_damage_ticks = 60;
        self.player.attack_time = 0;
        self.player.last_damage = None;
        self.player.set_using_item(false);

        self.clear_effects();
        self.set_health(self.max_health());
        // Le maximum de la saturation suit la faim depuis le dernier repas (`add_saturation`) ; il revient à
        // celui de la faim, comme les attributs recréés de PMMP.
        // shortcut: maximum de saturation après la mort non mesuré sur BDS, à relever si un harnais le compare
        let max_food = self.attributes.must_get(ids::HUNGER).max_value;
        self.attributes.must_get_mut(ids::SATURATION).max_value = max_food;
        for (id, attribute) in self.attributes.attrs.iter_mut() {
            if id != ids::EXPERIENCE && id != ids::EXPERIENCE_LEVEL {
                attribute.reset_to_default();
                attribute.desynchronized = true;
            }
        }
        self.attributes
            .must_get_mut(ids::HEALTH)
            .set_value(self.player.health, true);

        // spawnToAll : les autres joueurs l'avaient retiré après l'animation de mort ; ils le retrouvent, avec
        // son équipement, au prochain tick de jeu (`player/presence.rs`).
        self.player.despawned_for_viewers = false;

        // Santé puis attributs et données de l'entité, comme BDS 1.26.70.3 (harnais `joueur/reapparition`), qui
        // n'envoie pas d'UpdateAbilities : les capacités du joueur n'ont pas changé.
        let mut health = mc_rs_proto::io::ProtoWriter::with_capacity(4);
        health.write_var_i32(self.player.health.ceil() as i32);
        out.push(self.encode_compressed_packet(packet_id::SET_HEALTH, health.as_bytes()));
        let desync = self.attributes.drain_desync();
        if !desync.is_empty() {
            let payload =
                super::inventory::encode_update_attributes(self.entity_runtime_id, &desync);
            out.push(self.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &payload));
        }
        let data = self.metadata_packet();
        out.push(self.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &data));
        self.player
            .out
            .to_viewers
            .push((packet_id::SET_ACTOR_DATA, data));
        self.player.metadata_dirty = false;
        // shortcut: inventaire renvoyé en entier à la réapparition (PMMP), BDS n'envoie rien quand il est vide ;
        // à mesurer avec un inventaire gardé (keepInventory) avant de retirer cet envoi
        self.push_inventory_sync(&mut out);

        info!("[{}] réapparition", self.addr);
        out
    }

    /// RespawnPacket du client : à `CLIENT_READY_TO_SPAWN`, confirmer par `READY_TO_SPAWN` à la position
    /// des yeux (`DeathPacketHandler::handleRespawn`). BDS 1.26.66.1 envoie avant lui un
    /// `SEARCHING_FOR_SPAWN` au bloc des pieds du point de réapparition.
    pub(super) fn handle_client_respawn(
        &mut self,
        reader: &mut mc_rs_proto::io::ProtoReader,
    ) -> Vec<Vec<u8>> {
        // Vec3 position, u8 état, VarU64 acteur.
        let _ = (
            reader.read_f32_le(),
            reader.read_f32_le(),
            reader.read_f32_le(),
        );
        let state = reader.read_u8().unwrap_or(0);
        // Un joueur vivant n'a rien à attendre : BDS 1.26.70.3 ne répond pas (harnais `joueur/reapparition` joué
        // sans la mort qui le précède).
        if state != respawn_state::CLIENT_READY_TO_SPAWN || self.is_alive() {
            return Vec::new();
        }
        // Ancre vidée ou cassée depuis : plus de point propre, retour au point du monde.
        // shortcut: BDS envoie peut-être un message (`tile.respawn_anchor.notValid` chez Java), jamais relevé ; à
        // mesurer avec une ancre vidée avant la mort
        if let Some(anchor) = self.spawn_anchor {
            if !self.anchor_is_charged(anchor) {
                self.has_personal_spawn = false;
                self.spawn_dimension = 0;
                self.spawn_anchor = None;
                self.spawn_position = self.worlds.wait_default_spawn();
            }
        }
        // Mort hors de la dimension du point de réapparition (l'Overworld sans point propre) : passage dans cette
        // dimension avant les Respawn, comme BDS, puis le point y est cherché.
        // shortcut: seul le retour dans l'Overworld est relevé sur BDS (`dimensions/mort-dans-le-nether`) ; le
        // passage vers le Nether d'un joueur mort ailleurs avec une ancre suit le même chemin sans relevé, à
        // mesurer avec une mort dans l'Overworld après `ancre-nether`
        let mut out = Vec::new();
        let target = self.respawn_dimension();
        let leaving = self.current_dimension != target && !self.is_alive();
        if leaving {
            self.enter_dimension_for_respawn(target, &mut out);
        }
        let (spawn_block, position) = self.respawn_target();
        if leaving {
            self.send_respawn_dimension_change(target, spawn_block, &mut out);
        }
        self.pending_respawn = Some(position);
        let searching =
            combat_packets::encode_respawn(spawn_block, respawn_state::SEARCHING_FOR_SPAWN);
        let ready = combat_packets::encode_respawn(position, respawn_state::READY_TO_SPAWN);
        out.push(self.encode_compressed_packet(packet_id::RESPAWN, &searching));
        out.push(self.encode_compressed_packet(packet_id::RESPAWN, &ready));
        if let Some(anchor) = self.spawn_anchor {
            self.deplete_spawn_anchor(anchor);
        }
        out
    }

    /// Dimension où le joueur réapparaît : celle de son point propre, sinon l'Overworld.
    fn respawn_dimension(&self) -> i32 {
        if self.has_personal_spawn {
            self.spawn_dimension
        } else {
            0
        }
    }

    /// Point de réapparition, comme BDS 1.26.66.1 (banc de parité, `survie-regles` : `rayon-zero`,
    /// `rayon-deux`, `reapparition-immediate`) : le bloc annoncé en `SEARCHING_FOR_SPAWN` et la position des
    /// yeux où le joueur revient. Avec un point propre (lit, `/spawnpoint`), ce point. Sinon le point du monde :
    /// annoncé à la hauteur 32 767 si le monde n'en garde pas la hauteur ; `spawnRadius` à 0, le joueur revient
    /// sur ce bloc, sans le centrer ; au-delà, sur le dessus d'une colonne tirée dans le carré de ce rayon autour
    /// du point (Java `ServerPlayer::adjustSpawnLocation`), au centre du bloc.
    fn respawn_target(&self) -> ([f32; 3], [f32; 3]) {
        let eye = super::PLAYER_EYE_HEIGHT;
        if self.has_personal_spawn || self.current_dimension != 0 {
            // Bloc des pieds. La marge absorbe l'erreur des f32 : 201.62 - 1.62 donne 199.999995, que
            // floor() ramènerait à 199.
            let [x, y, z] = self.spawn_position;
            let block = [x.floor(), (y - eye + 1e-3).floor(), z.floor()];
            return (block, self.spawn_position);
        }
        let [x, y, z] = self.world_spawn_block.unwrap_or([
            self.spawn_position[0].floor() as i32,
            UNKNOWN_SPAWN_HEIGHT,
            self.spawn_position[2].floor() as i32,
        ]);
        let block = [x as f32, y as f32, z as f32];
        let radius = self.game_rules.int("spawnRadius").max(0);
        if radius == 0 {
            let feet = if y == UNKNOWN_SPAWN_HEIGHT {
                self.surface_feet(x, z)
                    .unwrap_or(self.spawn_position[1] - eye)
            } else {
                y as f32
            };
            return (block, [x as f32, feet + eye, z as f32]);
        }
        let side = 2 * radius as i64 + 1;
        let count = side * side;
        let step = coprime_step(count);
        let start = rand::Rng::gen_range(&mut rand::thread_rng(), 0..count);
        for i in 0..count {
            let k = (start + step * i) % count;
            let cx = x + (k % side) as i32 - radius;
            let cz = z + (k / side) as i32 - radius;
            if let Some(feet) = self.surface_feet(cx, cz) {
                return (block, [cx as f32 + 0.5, feet + eye, cz as f32 + 0.5]);
            }
        }
        (block, self.spawn_position)
    }

    /// Hauteur des pieds sur le plus haut bloc plein d'une colonne chargée, deux blocs d'air au-dessus.
    fn surface_feet(&self, x: i32, z: i32) -> Option<f32> {
        let mut cache = self.chunk_cache.lock().ok()?;
        if !cache.is_loaded(x, z) {
            return None;
        }
        super::spawn::find_surface_in_loaded_world(&mut cache, x, z).map(|y| (y + 1) as f32)
    }

    /// AddPlayer de ce joueur pour un autre (même contenu qu'à la connexion).
    pub(crate) fn add_player_packet(&self) -> Vec<u8> {
        mc_rs_proto::packets::player::AddPlayer {
            uuid: self.uuid.map(|u| *u.as_bytes()).unwrap_or([0u8; 16]),
            username: self.display_name.clone().unwrap_or_default(),
            runtime_entity_id: self.entity_runtime_id,
            platform_chat_id: String::new(),
            position: self.position,
            velocity: [0.0, 0.0, 0.0],
            pitch: self.pitch,
            yaw: self.yaw,
            head_yaw: self.head_yaw,
            gamemode: super::announced_game_type(self.gamemode, self.world_gamemode),
            entity_unique_id: self.entity_unique_id,
            permission_level: if self.is_op { 2 } else { 1 },
            command_permission: if self.is_op { 1 } else { 0 },
            build_platform: self.build_platform,
            metadata: {
                let mut metadata = self.player_metadata();
                metadata.extend(mc_rs_proto::packets::player::add_player_extra_metadata());
                metadata
            },
        }
        .encode()
    }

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
    pub(super) fn restore_saved_survival(&mut self, saved: &crate::player_data::PlayerSaveData) {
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
    pub(super) fn restore_saved_health(&mut self, health: f32, food: f32) {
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

    // ── Effets ─────────────────────────────────────────────────────────────

    /// `Living::addEffect` (`EffectManager::add`) : vrai si l'effet a été appliqué.
    pub fn add_effect(&mut self, effect: EffectInstance) -> bool {
        match self.player.effects.add(effect) {
            Some(action) => {
                self.apply_effect_action(action);
                true
            }
            None => false,
        }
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
    fn announce_added_effect(
        &mut self,
        effect: &EffectInstance,
        replaced: Option<&EffectInstance>,
        event_id: u8,
    ) {
        if let Some(old) = replaced {
            self.effect_side_effects(old, false);
        }
        self.effect_side_effects(effect, true);
        let pkt = MobEffect {
            actor_runtime_id: self.entity_runtime_id,
            event_id,
            effect_id: i32::from(effect.kind.id()),
            amplifier: i32::from(effect.amplifier),
            particles: effect.visible,
            duration_ticks: if effect.is_infinite() {
                -1
            } else {
                effect.duration_ticks
            },
            tick: super::input_tick::effect_tick(effect.kind, self.tick),
            ambient: effect.ambient,
        };
        self.player
            .out
            .to_self
            .push((packet_id::MOB_EFFECT, pkt.encode()));
        self.player.metadata_dirty = true;
    }

    fn apply_effect_action(&mut self, action: EffectAction) {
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
            EffectAction::Feed { food, saturation } => {
                self.hunger.add_food(&mut self.attributes, food);
                self.hunger.add_saturation(&mut self.attributes, saturation);
            }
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
                // PMMP (`MobEffectPacket::remove`) met tout à zéro ; BDS 1.26.66.1 garde l'amplificateur,
                // les particules et la durée restante (574 ticks pour un /effect clear une seconde après
                // un effet de 30 s, 0 à l'expiration).
                let pkt = MobEffect {
                    actor_runtime_id: self.entity_runtime_id,
                    event_id: MobEffect::EVENT_REMOVE,
                    effect_id: i32::from(effect.kind.id()),
                    amplifier: i32::from(effect.amplifier),
                    particles: effect.visible,
                    duration_ticks: if effect.is_infinite() {
                        -1
                    } else {
                        effect.duration_ticks.max(0)
                    },
                    tick: super::input_tick::effect_tick(effect.kind, self.tick),
                    ambient: effect.ambient,
                };
                self.player
                    .out
                    .to_self
                    .push((packet_id::MOB_EFFECT, pkt.encode()));
                self.player.metadata_dirty = true;
            }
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

    // ── Tick ───────────────────────────────────────────────────────────────

    /// Un tick de jeu (20 par seconde) de la santé : `Entity`, `Living` puis `Human::entityBaseTick`,
    /// gel (Allay), objets portés. Les paquets partent par la boîte d'envoi du joueur.
    pub(super) fn tick_health(&mut self) {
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
    pub(super) fn standing_on_block(&self) -> bool {
        let blocks = &crate::world::block_registry::BLOCKS;
        let feet_y = self.position[1] - super::PLAYER_EYE_HEIGHT;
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
    pub(super) fn check_block_intersections(&mut self) {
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
    pub(super) fn stale_teleport_input(&mut self, eye_position: [f32; 3]) -> bool {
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
    pub(super) fn on_player_moved(&mut self, dy: f32) {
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

    // ── Métadonnées ────────────────────────────────────────────────────────

    /// SetActorData complet du joueur (PMMP `Entity`, `Living`, `Human` et
    /// `Player::syncNetworkData`).
    pub fn metadata_packet(&self) -> Vec<u8> {
        SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata: self.player_metadata(),
            tick: 0,
        }
        .encode()
    }

    pub(crate) fn player_metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        let name = self.display_name.clone().unwrap_or_default();
        let player = &self.player;
        // Spectateur : drapeaux du joueur sans collision, comme BDS 1.26.70.3 (`commandes/gamemode-spectator`).
        let mut flags = if self.gamemode == 3 {
            entity_flags::PLAYER_BASE & !entity_flags::HAS_COLLISION
        } else {
            entity_flags::PLAYER_BASE
        };
        let invisible = player.effects.has(EffectKind::Invisibility);
        let set = |flags: &mut i64, bit: u32, on: bool| {
            if on {
                *flags |= 1 << bit;
            } else {
                *flags &= !(1 << bit);
            }
        };
        set(&mut flags, flag::ONFIRE, player.fire_ticks > 0);
        set(&mut flags, flag::SNEAKING, self.is_sneaking);
        set(&mut flags, flag::SPRINTING, self.is_sprinting);
        set(&mut flags, flag::ACTION, player.is_using_item());
        set(&mut flags, flag::INVISIBLE, invisible);
        set(&mut flags, flag::BREATHING, player.breathing);
        set(&mut flags, flag::GLIDING, player.gliding);
        set(&mut flags, flag::SWIMMING, self.is_swimming);
        set(&mut flags, flag::SPIN_ATTACK, player.spin_attack_ticks > 0);
        set(
            &mut flags,
            flag::AFFECTED_BY_GRAVITY,
            !player.effects.has(EffectKind::Levitation),
        );
        let mut flags2 = entity_flags::PLAYER_BASE_2;
        set(&mut flags2, flag::BLOCKING - 64, player.blocking);

        let mut md = player_metadata(&name, flags, self.player_index);
        let mut put = |key: u32, ty: u32, value: MetadataValue| match md
            .iter_mut()
            .find(|(k, _, _)| *k == key)
        {
            Some(entry) => *entry = (key, ty, value),
            None => md.push((key, ty, value)),
        };
        put(7, 1, MetadataValue::Short(player.air_ticks as i16));
        // Joueur accroupi : boîte haute de 1,49 bloc ; relevé, BDS renvoie 1,8 (BDS 1.26.70.3,
        // `effets/furtivite-rapide`). Absente des métadonnées tant qu'elle n'a pas changé, comme à la connexion.
        if self.is_sneaking {
            put(54, 3, MetadataValue::Float(SNEAKING_HEIGHT));
        } else if self.player.box_height_sent {
            put(54, 3, MetadataValue::Float(PLAYER_HEIGHT));
        }
        // Attaque tournoyante : boîte haute de 0,6 bloc (BDS 1.26.70.3, `armes/trident-impulsion`).
        if player.spin_attack_ticks > 0 {
            put(54, 3, MetadataValue::Float(0.6));
        }
        // `Player::syncNetworkData` : `PLAYER_FLAGS` (bit `SLEEP`) et `PLAYER_BED_POSITION`.
        put(
            26,
            0,
            MetadataValue::Byte(if player.sleeping.is_some() { 1 << 1 } else { 0 }),
        );
        put(28, 6, MetadataValue::Pos(player.sleeping.unwrap_or([0; 3])));
        put(92, 7, MetadataValue::Long(flags2));
        put(
            120,
            3,
            MetadataValue::Float(player.freeze_ticks as f32 / MAX_FREEZE_TICKS as f32),
        );
        let (death_pos, has_died) = match player.death_position {
            Some((pos, dim)) if dim == self.current_dimension => (pos, 1),
            _ => ([0; 3], 0),
        };
        put(127, 6, MetadataValue::Pos(death_pos));
        put(128, 2, MetadataValue::Int(self.current_dimension));
        put(129, 0, MetadataValue::Byte(has_died));
        put(131, 7, MetadataValue::Long(visible_effects_bits(player)));
        md
    }

    /// Paquets d'équipement vus par les autres : main (MobEquipment) et armure
    /// (MobArmorEquipment), comme PMMP à chaque changement de ces inventaires.
    pub(crate) fn equipment_packets(&self) -> Vec<(u32, Vec<u8>)> {
        let held = self.inventory.held_slot;
        let item = ItemStackWrapper::new(self.inventory.held_item().item.clone(), 0);
        let armor =
            std::array::from_fn(|i| ItemStackWrapper::new(self.inventory.armor[i].item.clone(), 0));
        vec![
            (
                packet_id::MOB_EQUIPMENT,
                mc_rs_proto::packets::player::MobEquipment::encode_item(
                    self.entity_runtime_id,
                    &item,
                    held,
                ),
            ),
            (
                packet_id::MOB_ARMOR_EQUIPMENT,
                combat::mob_armor_equipment(self.entity_runtime_id, &armor),
            ),
        ]
    }

    /// Son de pose d'une pièce d'armure, quel que soit le chemin qui l'a posée (demande d'inventaire,
    /// clic dans le vide, commande). BDS 1.26.66.1 le joue pour toute pièce d'un autre type que la
    /// précédente, rien pour la même pièce reposée ni pour une case vidée, au type `minecraft:player`
    /// avec l'identifiant du joueur, à une hauteur propre à la case : 1,52 au-dessus des pieds pour la
    /// tête, 0,9 pour le torse et les jambes, les pieds pour les bottes (harnais
    /// `survie-combat/armure` et `armure-pose`).
    ///
    /// La case changée part aussi aux autres joueurs : un MobArmourEquipment par pièce changée, dans l'ordre
    /// des changements, chacun avec l'armure telle qu'elle est après ce changement (BDS 1.26.70.3 : plastron
    /// puis casque posés par deux `/replaceitem`, deux paquets ; `/clear` retire le casque, puis le plastron ;
    /// harnais `survie-regles/armure-visible`). Une case vidée sans passer par `slot_mut` (`/clear`) se range
    /// dans l'ordre des cases.
    ///
    /// En main secondaire, seul le bouclier sonne (`armor.equip_generic` à 0,9) ; le totem et les
    /// flèches posés au même endroit ne jouent rien (`armure-pose`).
    fn announce_armor_changes(&mut self) {
        const HEIGHTS: [f32; 5] = [1.52, 0.9, 0.9, 0.0, 0.9];
        let writes = self.inventory.take_armor_writes();
        let current: [ItemStack; 4] = std::array::from_fn(|i| self.inventory.armor[i].item.clone());
        let shown = self.player.shown_armor.replace(current.clone());
        let worn: [i32; 5] = std::array::from_fn(|i| self.equipped_item(i).id);
        let Some(previous) = self.player.worn_armor.replace(worn) else {
            return;
        };
        let mut state = shown.unwrap_or_else(|| current.clone());
        let mut order: Vec<usize> = writes.into_iter().filter(|&slot| slot < 4).collect();
        let rest: Vec<usize> = (0..5).filter(|slot| !order.contains(slot)).collect();
        order.extend(rest);
        for slot in order {
            if slot < 4 && state[slot] != current[slot] {
                state[slot] = current[slot].clone();
                let armor = std::array::from_fn(|i| ItemStackWrapper::new(state[i].clone(), 0));
                self.player.out.to_viewers.push((
                    packet_id::MOB_ARMOR_EQUIPMENT,
                    combat::mob_armor_equipment(self.entity_runtime_id, &armor),
                ));
            }
            if worn[slot] == previous[slot] {
                continue;
            }
            let item = self.equipped_item(slot).clone();
            if item.is_air()
                || (slot == 4 && crate::player::items::item_name(&item) != Some("minecraft:shield"))
            {
                continue;
            }
            let feet = self.feet_position();
            let sound = LevelSoundEvent::actor_sound(
                crate::player::items::armor_equip_sound(
                    crate::player::items::item_name(&item).unwrap_or_default(),
                ),
                [feet[0], feet[1] + HEIGHTS[slot], feet[2]],
                "minecraft:player",
                self.entity_unique_id,
                false,
            );
            self.broadcast_sound_all(sound);
        }
    }

    /// Les quatre cases d'armure, puis la main secondaire.
    fn equipped_item(&self, index: usize) -> &ItemStack {
        match self.inventory.armor.get(index) {
            Some(slot) => &slot.item,
            None => &self.inventory.offhand.item,
        }
    }

    /// Fin de tick : métadonnées et équipement changés partent à tous ceux qui voient le joueur.
    pub(crate) fn flush_player_state(&mut self) {
        self.announce_armor_changes();
        if self.player.metadata_dirty && self.is_in_game() {
            self.player.metadata_dirty = false;
            let data = self.metadata_packet();
            self.player.box_height_sent |= self.is_sneaking || self.player.spin_attack_ticks > 0;
            self.broadcast(packet_id::SET_ACTOR_DATA, data);
        }
        if self.player.held_item_dirty {
            self.player.held_item_dirty = false;
            let packet = self.equipment_packets().swap_remove(0);
            self.player.out.to_viewers.push(packet);
        }
    }
}

/// Hauteur de la boîte du joueur accroupi, relevée sur BDS 1.26.70.3.
const SNEAKING_HEIGHT: f32 = 1.49;
/// Modificateur de Vitesse des âmes : identifiant de Java, nom relevé tel quel sur BDS 1.26.70.3.
const SOUL_SPEED_MODIFIER_ID: &str = "87f46a96-686f-4796-b035-22e16ee9e038";
const SOUL_SPEED_MODIFIER_NAME: &str = "Sprinting speed boost";
/// Profondeur du bloc qui règle la marche (Java `getBlockPosBelowThatAffectsMyMovement`).
const SOUL_SPEED_PROBE: f32 = 0.500_001;

/// Bits de drapeaux d'entité (PMMP `EntityMetadataFlags`) ; au-delà de 63 ils vont dans `FLAGS2`.
mod flag {
    pub const ONFIRE: u32 = 0;
    pub const SNEAKING: u32 = 1;
    pub const SPRINTING: u32 = 3;
    pub const ACTION: u32 = 4;
    pub const INVISIBLE: u32 = 5;
    pub const GLIDING: u32 = 32;
    pub const BREATHING: u32 = 35;
    pub const AFFECTED_BY_GRAVITY: u32 = 49;
    pub const SPIN_ATTACK: u32 = 56;
    pub const SWIMMING: u32 = 57;
    pub const BLOCKING: u32 = 72;
}

/// `Living::syncNetworkData` : les 8 premiers effets visibles (avec bulles), triés par
/// identifiant, 6 bits d'identifiant et 1 bit « ambiant » chacun.
fn visible_effects_bits(player: &PlayerState) -> i64 {
    crate::effects::pack_visible_effects(
        player
            .effects
            .all()
            .iter()
            .filter(|e| e.visible && e.kind.has_bubbles())
            .map(|e| (e.kind.id(), e.ambient)),
    )
}

/// Hauteur annoncée par BDS 1.26.66.1 pour un point du monde dont il ne garde pas la hauteur.
const UNKNOWN_SPAWN_HEIGHT: i32 = 32_767;

/// Java `ServerPlayer::getCoprime` : un pas premier avec `count`, pour parcourir toutes les colonnes du carré
/// une fois chacune.
fn coprime_step(count: i64) -> i64 {
    if count <= 16 {
        count - 1
    } else {
        17
    }
}

/// Type complet (`ActorType`, drapeaux compris) de l'attaquant, tel que BDS l'envoie dans `SetLastHurtBy` et
/// dans la statistique `PlayerDied`.
fn attacker_actor_type(attacker: &crate::player::damage::Attacker) -> Option<i32> {
    use crate::player::damage::AttackerKind;
    match &attacker.kind {
        AttackerKind::Player { .. } => crate::actor_types::value("minecraft:player"),
        AttackerKind::Mob { actor_type } | AttackerKind::Object { actor_type } => {
            crate::actor_types::value(actor_type)
        }
        AttackerKind::Firework => crate::actor_types::value("minecraft:fireworks_rocket"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_effects_are_packed_like_pmmp() {
        let mut player = PlayerState::default();
        player
            .effects
            .add(EffectInstance::new(EffectKind::Speed, 100, 0));
        let mut ambient = EffectInstance::new(EffectKind::Regeneration, 100, 0);
        ambient.ambient = true;
        player.effects.add(ambient);
        // Soin instantané : pas de bulles.
        player
            .effects
            .add(EffectInstance::new(EffectKind::InstantHealth, 1, 0));
        // Vitesse (1) puis Régénération (10, ambiant).
        assert_eq!(
            visible_effects_bits(&player),
            ((1 << 1) << 7) | (10 << 1) | 1
        );
    }
}
