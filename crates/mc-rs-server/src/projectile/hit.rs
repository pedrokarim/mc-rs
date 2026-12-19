//! What a projectile does when it hits: the common `onHit`, splash potions, entities and blocks.

use super::*;

impl Projectile {
    /// `onHit` of each projectile, called before `onHitEntity` or `onHitBlock`.
    pub(super) fn on_hit(
        &mut self,
        object: &HitObject,
        result: &RayHit,
        cache: &mut ChunkCache,
        events: &mut Vec<Event>,
    ) {
        match self.kind {
            ProjectileKind::Arrow => {
                if matches!(object, HitObject::Block(_)) {
                    self.critical = false;
                }
                self.metadata_dirty = true;
                // BDS 1.26.70.3 (`survie-combat/squelette-tir`): `bow.hit` carries the arrow type, whether it hits the
                // player or a block (1.26.66.1 sent it without a type).
                let payload = LevelSoundEvent::actor_sound(
                    LevelSoundEvent::BOW_HIT,
                    to_f32(self.position),
                    self.actor_type(),
                    -1,
                    false,
                )
                .encode();
                if matches!(object, HitObject::Entity(_)) {
                    // Arrow stuck in a player: `bow.hit` leaves after the hit and the removal of the arrow (BDS 1.26.66.1,
                    // `survie-combat/squelette`).
                    events.push(Event::AfterSync(Box::new(Event::Broadcast {
                        dimension: self.dimension,
                        position: to_f32(self.position),
                        id: packet_id::LEVEL_SOUND_EVENT,
                        payload,
                    })));
                } else {
                    self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
                }
            }
            ProjectileKind::Snowball => {
                for _ in 0..6 {
                    self.level_event(
                        events,
                        LevelEvent::PARTICLE_PROJECTILE_HIT,
                        PARTICLE_SNOWBALL_POOF,
                    );
                }
            }
            ProjectileKind::Egg => {
                let egg = crate::item_registry::network_id("minecraft:egg").unwrap_or(0);
                for _ in 0..6 {
                    self.level_event(
                        events,
                        LevelEvent::PARTICLE_PROJECTILE_HIT,
                        egg << 16 | PARTICLE_ITEM_BREAK,
                    );
                }
                // PMMP does not hatch the egg (`//TODO`); Allay: 1 chance in 8, then 1 in 32 of getting four, chicks
                // put at the point of impact.
                let mut rng = rand::thread_rng();
                if rng.gen_range(0..8) == 0 {
                    let count = if rng.gen_range(0..32) == 0 { 4 } else { 1 };
                    events.push(Event::Chicks {
                        dimension: self.dimension,
                        position: to_f32(result.point),
                        count,
                    });
                }
            }
            ProjectileKind::EnderPearl => {
                if let Some(owner) = self.owner {
                    events.push(Event::Teleport {
                        owner,
                        target: result.point,
                    });
                }
            }
            ProjectileKind::ExperienceBottle => {
                self.level_event(
                    events,
                    LevelEvent::PARTICLE_SPLASH,
                    DEFAULT_SPLASH_COLOR as i32,
                );
                self.land_sound(events);
                let amount = rand::thread_rng().gen_range(3..=11);
                events.push(Event::DropXp {
                    dimension: self.dimension,
                    position: to_f32(self.position),
                    amount,
                });
            }
            ProjectileKind::SplashPotion => self.splash(object, result, cache, events),
            ProjectileKind::Charge(DRAGON_FIREBALL) => self.dragon_breath(events),
            // shortcut: `iceballbreak` particles of the ice ball on contact not measured on BDS, revisit with a measured frostbite shot.
            ProjectileKind::Charge(kind) if crate::mob_wither::is_skull(kind) => {
                events.push(Event::WitherSkull {
                    dimension: self.dimension,
                    center: to_f32(result.point),
                    owner: self.owner,
                    hit: match object {
                        HitObject::Entity(target) => Some(*target),
                        HitObject::Block(_) => None,
                    },
                });
            }
            // Llama spit and fireballs: `undefined` with the projectile type, at the arrival point (BDS 1.26.70.3,
            // `monstres/lama`, `volants-restes/blaze-tirs` and `ghast-tirs`).
            // A ghast fireball that has already hit does not replay its impact.
            ProjectileKind::Charge(LLAMA_SPIT | SMALL_FIREBALL | GHAST_FIREBALL)
                if self.fuse.is_none() =>
            {
                let payload = LevelSoundEvent::actor_sound(
                    LevelSoundEvent::UNDEFINED,
                    to_f32(self.position),
                    self.actor_type(),
                    -1,
                    false,
                )
                .encode();
                self.broadcast(events, packet_id::LEVEL_SOUND_EVENT, payload);
            }
            ProjectileKind::Trident | ProjectileKind::IceBall | ProjectileKind::Charge(_) => {}
        }
    }

    /// `SplashPotion::onHit`.
    fn splash(
        &mut self,
        object: &HitObject,
        result: &RayHit,
        cache: &mut ChunkCache,
        events: &mut Vec<Event>,
    ) {
        let effects = crate::player::items::potion_effects(u32::from(self.potion));
        let color = mix_effect_colors(&effects).unwrap_or(DEFAULT_SPLASH_COLOR);
        self.level_event(events, LevelEvent::PARTICLE_SPLASH, color as i32);

        if self.linger {
            // A lingering potion breaks without the six shards of the splash potion, and its `land` sound leaves
            // with the cloud, one tick later (BDS 1.26.70.3, `nuages/persistant-regeneration`).
            let cloud = EffectCloud::new(
                EffectCloud::at_block(self.position),
                self.dimension,
                self.owner,
                cloud::LINGERING,
                self.potion,
                effects.clone(),
            )
            .with_spawn_sound(self.land_sound_payload());
            events.push(Event::Cloud(Box::new(cloud)));
        } else {
            // BDS 1.26.66.1 adds six shards of the bottle, absent from PMMP.
            let bottle = crate::item_registry::network_id("minecraft:splash_potion").unwrap_or(0);
            for _ in 0..6 {
                self.level_event(
                    events,
                    LevelEvent::PARTICLE_PROJECTILE_HIT,
                    bottle << 16 | PARTICLE_ITEM_BREAK,
                );
            }
            self.land_sound(events);
        }

        if !self.linger && !effects.is_empty() {
            events.push(Event::Splash {
                dimension: self.dimension,
                position: self.position,
                area: self.bbox().expanded(4.125, 2.125, 4.125),
                potion: self.potion,
                direct_hit: match object {
                    HitObject::Entity(target) => Some(target.runtime_id),
                    HitObject::Block(_) => None,
                },
            });
        }

        // Water potion on a block: puts out the fire on the side hit and around it.
        if effects.is_empty() && self.potion == 0 {
            if let HitObject::Block(block) = object {
                let side = side_of(*block, result.face);
                let mut changes = Vec::new();
                for pos in [
                    side,
                    [side[0], side[1], side[2] - 1],
                    [side[0], side[1], side[2] + 1],
                    [side[0] - 1, side[1], side[2]],
                    [side[0] + 1, side[1], side[2]],
                ] {
                    let id = cache.get_block(pos[0], pos[1], pos[2]);
                    if matches!(
                        BLOCKS.name_for(id),
                        Some("minecraft:fire" | "minecraft:soul_fire")
                    ) {
                        cache.set_block(pos[0], pos[1], pos[2], BLOCKS.air);
                        changes.push((pos, BLOCKS.air));
                    }
                }
                if !changes.is_empty() {
                    events.push(Event::Blocks {
                        dimension: self.dimension,
                        changes,
                    });
                }
            }
        }
    }

    /// `Projectile::onHitEntity` et ses surcharges. Vrai si la flèche poursuit son trajet.
    pub(super) fn on_hit_entity(
        &mut self,
        target: Target,
        cache: &ChunkCache,
        thundering: bool,
        events: &mut Vec<Event>,
    ) -> bool {
        let is_trident = self.kind == ProjectileKind::Trident;
        // Cible déjà traversée, retouchée au tick suivant : BDS 1.26.70.3 joue `bow.hit` sans blesser ni user la
        // perforation (`armes/arbalete-perforation` : 7 contacts pour 5 zombies blessés en Perforation IV).
        if matches!(
            self.kind,
            ProjectileKind::Arrow | ProjectileKind::Charge(GHAST_FIREBALL)
        ) && self.pierced.contains(&target.runtime_id)
        {
            return true;
        }
        let mut damage = self.result_damage(&mut rand::thread_rng());
        // Flèche d'arc : le coup critique compte pour ce coup, puis la flèche le perd.
        if self.kind == ProjectileKind::Arrow && !self.crossbow {
            self.critical = false;
        }
        // Boule de neige sur un blaze : 3 points (BDS 1.26.66.1, `/summon snowball` au-dessus d'un blaze ; Java
        // `Snowball::onHitEntity`).
        if self.kind == ProjectileKind::Snowball && target.actor_type == "minecraft:blaze" {
            damage = SNOWBALL_BLAZE_DAMAGE as f32;
        }
        if is_trident {
            let impaling = enchantment_level(&self.item, EnchantmentKind::Impaling);
            if impaling > 0 {
                damage += trident::impaling_bonus(impaling, cache, target.feet(), target.bbox);
            }
        }
        // The dragon fireball does no contact damage: `on_hit` of `dragon_fireball.json` has no `impact_damage`.
        if damage >= 0.0 && self.kind != ProjectileKind::Charge(DRAGON_FIREBALL) {
            events.push(Event::Damage {
                owner: self.owner,
                target,
                damage,
                motion: self.motion,
                is_trident,
                on_fire: self.fire_ticks > 0 || self.kind == ProjectileKind::Charge(SMALL_FIREBALL),
                punch: if self.kind == ProjectileKind::Arrow {
                    self.punch
                } else {
                    0.0
                },
                knockback: !matches!(
                    self.kind,
                    ProjectileKind::Charge(LLAMA_SPIT | GHAST_FIREBALL)
                ),
                incendiary: self.kind == ProjectileKind::Charge(SMALL_FIREBALL),
            });
            // Boule de feu du ghast : elle poursuit sa course et explose au tick suivant (BDS 1.26.70.3,
            // `volants-restes/ghast-tirs` : explosion 1,4 à 2 blocs derrière le joueur touché).
            if self.kind == ProjectileKind::Charge(GHAST_FIREBALL) {
                self.fuse.get_or_insert(1);
                self.pierced.push(target.runtime_id);
                return true;
            }
        }
        if self.kind == ProjectileKind::Arrow && self.piercing_passes < self.piercing_level {
            self.piercing_passes += 1;
            self.pierced.push(target.runtime_id);
            return true;
        }
        if is_trident {
            self.can_collide = false;
            self.sound(events, LevelSoundEvent::ITEM_TRIDENT_HIT);
            if let Some(position) =
                trident::channeling_position(&self.item, cache, target.feet(), thundering)
            {
                let sound = LevelSoundEvent::actor_sound(
                    LevelSoundEvent::ITEM_TRIDENT_THUNDER,
                    position,
                    target.actor_type,
                    crate::player_registry::unique_id_of(target.runtime_id),
                    false,
                );
                events.push(Event::Broadcast {
                    dimension: self.dimension,
                    position,
                    id: packet_id::LEVEL_SOUND_EVENT,
                    payload: sound.encode(),
                });
                events.push(Event::StrikeLightning {
                    dimension: self.dimension,
                    position,
                });
            }
            self.motion = [
                self.motion[0] * -0.01,
                self.motion[1] * -0.1,
                self.motion[2] * -0.01,
            ];
            self.try_start_returning(events);
        } else {
            self.despawn = true;
        }
        false
    }

    /// `Projectile::onHitBlock` et ses surcharges. `true` si le projectile a cassé le bloc et vole encore.
    pub(super) fn on_hit_block(
        &mut self,
        block: [i32; 3],
        result: &RayHit,
        cache: &mut ChunkCache,
        events: &mut Vec<Event>,
    ) -> bool {
        // shortcut: les autres `Block::onProjectileHit` (TNT allumée par une flèche enflammée, cloche) ne sont pas
        // branchés, à ajouter dans `block::projectile_hit` quand un harnais les mesurera
        let broken = crate::block::projectile_hit::break_on_impact(
            &mut crate::block::world::BlockWorld::new(cache),
            block,
            self.kind == ProjectileKind::Trident,
        );
        if broken && matches!(self.kind, ProjectileKind::Arrow | ProjectileKind::Trident) {
            return true;
        }
        self.block_hit = Some(block);
        // Bloc cible : puissance selon le point touché, 20 ticks pour une flèche ou un trident, 8 sinon
        // (banc `capteurs/cible-centre` et `cible-bord`).
        if let Some(face) = crate::block::facing::Facing::from_index(i32::from(result.face)) {
            let level = crate::block::redstone::sources::Target::hit(
                &mut crate::block::world::BlockWorld::new(cache),
                block,
                face,
                result.point.map(|v| v as f32),
                matches!(self.kind, ProjectileKind::Arrow | ProjectileKind::Trident),
            );
            // TargetBlockHit statistic to the shooter (BDS 1.26.70.3, `succes/cible-fleche`).
            // shortcut: only an arrow sends it, other projectiles are not measured; to measure with a snowball.
            if let (Some(level), Some(owner), ProjectileKind::Arrow) =
                (level, self.owner, self.kind)
            {
                events.push(Event::TargetHit { owner, level });
            }
        }
        match self.kind {
            ProjectileKind::Arrow => {
                let payload = combat_packets::encode_actor_event(
                    self.runtime_id(),
                    actor_event::ARROW_SHAKE,
                    7,
                );
                self.pending.push((packet_id::ACTOR_EVENT, payload));
            }
            ProjectileKind::Trident => {
                self.can_collide = true;
                self.sound(events, LevelSoundEvent::ITEM_TRIDENT_HIT_GROUND);
                self.try_start_returning(events);
            }
            // Boule du ghast : arrêtée au bloc, explosion au tick suivant (BDS 1.26.70.3, `volants-restes/ghast-tirs`).
            ProjectileKind::Charge(GHAST_FIREBALL) => {
                self.fuse.get_or_insert(1);
            }
            // Petite boule de feu : feu dans l'air devant la face touchée si `mobGriefing` le permet
            // (`fire_affected_by_griefing` de `small_fireball.json` ; BDS 1.26.70.3, `volants-restes/blaze-tirs` : feu
            // au sol là où les boules retombent).
            // Dragon fireball: removed at the first block (`remove_on_hit` of `dragon_fireball.json`), its cloud
            // left by `on_hit`.
            ProjectileKind::Charge(DRAGON_FIREBALL) => self.despawn = true,
            ProjectileKind::Charge(SMALL_FIREBALL) => {
                if let Some(face) = crate::block::facing::Facing::from_index(i32::from(result.face))
                {
                    let mut w = crate::block::world::BlockWorld::new(cache);
                    if w.rules().mob_griefing {
                        crate::block::families::fire::place(&mut w, face.side(block));
                    }
                }
                self.despawn = true;
            }
            kind if kind.is_throwable() => self.despawn = true,
            _ => {}
        }
        false
    }
}
