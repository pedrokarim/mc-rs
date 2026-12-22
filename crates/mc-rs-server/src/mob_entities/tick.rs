//! One game tick of the mobs of a dimension (`MobEntityManager::tick`), one function per step.

use std::collections::HashMap;

use super::*;
use crate::ai::bee::FlightRequest;
use crate::ai::kinetic::{self, Wielder};
use crate::entity_interact::mob_riding;
use mc_rs_proto::packets::player::entity_flags;
use mc_rs_proto::packets::world::LevelSoundEvent;

mod mob;
mod movement;
mod signals;

use mob::tick_mob;

/// Flight requests left to `MobEntityManager::apply_bee_requests` once every mob has moved.
type BeeRequests = Vec<(u64, FlightRequest)>;

/// What every mob reads during the tick, gathered before the first one moves.
struct TickContext<'a> {
    players: &'a [PlayerSnapshot],
    is_day: bool,
    end_crystals: u32,
    mob_griefing: bool,
    /// Players plus the villagers and wandering traders of the dimension.
    hunted: Vec<PlayerSnapshot>,
    /// `hunted` as the drowned sees it.
    drowned_hunted: Vec<PlayerSnapshot>,
    /// Players plus the mobs a wither targets, empty without a wither.
    wither_prey: Vec<PlayerSnapshot>,
    /// Mobs villagers flee, empty without a villager.
    villager_threats: Vec<crate::ai::memory::Threat>,
    /// Adults in love: runtime id, species, position.
    lovers: Vec<(u64, MobKind, [f32; 3])>,
    /// Riders steering a zombie horse, by horse.
    drivers: HashMap<u64, Wielder>,
}

/// A mob seen as a target, in the shape of a player.
fn as_target(e: &MobEntity) -> PlayerSnapshot {
    PlayerSnapshot {
        runtime_id: e.base.entity_runtime_id,
        position: e.base.position,
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: true,
    }
}

impl MobEntityManager {
    pub fn tick(
        &mut self,
        chunk_cache: &mut ChunkCache,
        players: &[PlayerSnapshot],
        is_day: bool,
    ) -> TickResult {
        let mut out = TickResult::default();
        if self.difficulty == 0 {
            let ids: Vec<_> = self
                .entities
                .iter()
                .filter(|(_, entity)| {
                    entity.base.dimension == chunk_cache.dimension()
                        && entity.kind.despawns_in_peaceful()
                })
                .map(|(&id, _)| id)
                .collect();
            out.despawned
                .extend(ids.into_iter().filter_map(|id| self.remove(id)));
        }
        self.births.append(&mut self.pending_births);
        let ids = self.entities.keys().copied().collect::<Vec<_>>();
        let mut context = self.tick_context(chunk_cache, players, is_day);
        self.tick_effects(&ids, &mut out);
        // Read after the effects, which change the horses' speed.
        context.lovers = self.lovers();
        context.drivers = self.kinetic_drivers(chunk_cache.dimension());

        let mut to_despawn = Vec::new();
        let mut bee_requests = Vec::new();
        for entity_id in ids {
            let Some(entity) = self.entities.get_mut(&entity_id) else {
                continue;
            };
            let ai = self.ai.get_mut(&entity_id);
            if tick_mob(
                entity_id,
                entity,
                ai,
                chunk_cache,
                &context,
                &mut out,
                &mut bee_requests,
            ) {
                to_despawn.push(entity_id);
            }
        }

        // Mobs passagers : à leur siège (`entity_interact::mob_riding`).
        mob_riding::follow(self);
        self.sync_riders(context.drivers, &mut out);

        // Abeilles : entrée dans la ruche (retirée du monde comme un mob qui disparaît), colère portée au groupe,
        // sorties de ruche.
        let mut bee_packets = Vec::new();
        self.apply_bee_requests(
            chunk_cache,
            bee_requests,
            &mut to_despawn,
            &mut out.block_changes,
            &mut bee_packets,
        );
        crate::mob_beehive::watch(self, chunk_cache, players);
        crate::mob_beehive::release(self, chunk_cache, players, is_day, &mut out.block_changes);

        // Retire les mobs despawnés (entité + composant IA) et les renvoie pour
        // que `server/mob_step.rs` broadcast leur RemoveEntity.
        if !to_despawn.is_empty() {
            for id in to_despawn {
                if let Some(e) = self.remove(id) {
                    out.despawned.push(e);
                }
            }
            // One of a pair can leave before the other.
            mob_riding::release_gone(self);
        }

        // Les mobs qui se chevauchent se poussent (`mob_push`).
        self.push_entities(chunk_cache.dimension(), players);

        // Reproduction : apparie deux adultes en amour, de même espèce, proches.
        self.try_breed();

        // Sorts de l'évocateur, crocs et minuterie des vex.
        let mut spells = crate::mob_spells::SpellOutput::default();
        spells.packets.append(&mut bee_packets);
        self.tick_spells(chunk_cache, players, &mut spells);
        out.metadata_updates.append(&mut spells.metadata);
        out.damage_requests.append(&mut spells.damage);

        self.tick_cures(chunk_cache, &mut out.sounds);
        let dimension = chunk_cache.dimension();
        self.tick_withers(dimension, &mut out);
        self.tick_corpses(dimension, &mut out);
        self.size_attacks(chunk_cache, &mut out.attack_requests);

        out.dimension_packets = spells.packets;
        out.fang_hits = spells.hits;
        out
    }

    /// Targets of the mobs of this dimension; lovers and riders are filled after the status effects.
    fn tick_context<'a>(
        &self,
        chunk_cache: &ChunkCache,
        players: &'a [PlayerSnapshot],
        is_day: bool,
    ) -> TickContext<'a> {
        // Joueurs, plus les villageois et marchands vivants de la dimension : cibles des espèces qui les chassent
        // (`ai::species::villager_target`).
        let dimension = chunk_cache.dimension();
        let hunted: Vec<PlayerSnapshot> = players
            .iter()
            .copied()
            .chain(
                self.entities
                    .values()
                    .filter(|e| {
                        e.base.dimension == dimension
                            && matches!(e.kind, MobKind::Villager | MobKind::WanderingTrader)
                            && e.health() > 0.0
                    })
                    .map(as_target),
            )
            .collect();
        // Le noyé ne prend un villageois pour cible que s'il est dans l'eau ou s'il fait nuit (`drowned.json` :
        // `in_water` du villageois ou `is_daytime` faux).
        let drowned_hunted: Vec<PlayerSnapshot> = hunted
            .iter()
            .copied()
            .filter(|t| !t.mob || !is_day || in_water(chunk_cache, t.position))
            .collect();
        // Joueurs, plus les mobs que le wither prend pour cible (`ai::species::mob_target`), s'il y a un wither.
        let wither_prey: Vec<PlayerSnapshot> = if self
            .entities
            .values()
            .any(|e| e.kind == MobKind::Wither && e.base.dimension == dimension)
        {
            players
                .iter()
                .copied()
                .chain(
                    self.entities
                        .values()
                        .filter(|e| e.base.dimension == dimension && e.is_wither_prey())
                        .map(as_target),
                )
                .collect()
        } else {
            Vec::new()
        };
        // Living mobs the villagers flee (`ai::species::villager_avoids`), if there is a villager.
        let villager_threats: Vec<_> = if self
            .entities
            .values()
            .any(|e| e.kind == MobKind::Villager && e.base.dimension == dimension)
        {
            self.entities
                .values()
                .filter(|e| {
                    e.base.dimension == dimension
                        && e.health() > 0.0
                        && crate::ai::species::villager_avoids(e.kind)
                })
                .map(|e| crate::ai::memory::Threat {
                    position: e.base.position,
                    start_distance: crate::ai::species::flight_start_distance(e.kind),
                })
                .collect()
        } else {
            Vec::new()
        };
        TickContext {
            players,
            is_day,
            end_crystals: self.end_crystals,
            mob_griefing: self.mob_griefing,
            hunted,
            drowned_hunted,
            wither_prey,
            villager_threats,
            lovers: Vec::new(),
            drivers: HashMap::new(),
        }
    }

    /// Adultes en amour, pour que chacun rejoigne son partenaire (`behavior.breed`).
    fn lovers(&self) -> Vec<(u64, MobKind, [f32; 3])> {
        self.entities
            .values()
            .filter(|e| e.in_love > 0 && !e.baby && e.breed_cooldown == 0)
            .map(|e| (e.base.entity_runtime_id, e.kind, e.base.position))
            .collect()
    }

    /// The rider steering each zombie horse of the dimension, with the horse's speed.
    fn kinetic_drivers(&self, dimension: i32) -> HashMap<u64, Wielder> {
        self.all()
            .filter(|m| m.kind == MobKind::ZombieHorse && m.base.dimension == dimension)
            .filter_map(|horse| {
                let rider = mob_riding::kinetic_driver(self, horse)?;
                let speed = horse
                    .base
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name == "minecraft:movement")?
                    .current;
                Some((
                    horse.base.entity_runtime_id,
                    Wielder {
                        runtime_id: rider.base.entity_runtime_id,
                        position: rider.base.position,
                        speed,
                        mounted: true,
                    },
                ))
            })
            .collect()
    }

    /// Effets de statut (`mob_effects`), un tick de jeu pour chaque mob.
    fn tick_effects(&mut self, ids: &[u64], out: &mut TickResult) {
        for id in ids {
            let Some(entity) = self.entities.get_mut(id) else {
                continue;
            };
            let unique = entity.base.entity_unique_id;
            let steps = crate::mob_effects::tick(entity);
            if steps.is_empty() {
                continue;
            }
            let outcome = self.resolve_effect_steps(*id, steps);
            for (packet, bytes) in outcome.packets {
                out.viewer_packets.push((unique, packet, bytes));
            }
            for (amount, cause) in outcome.damage {
                out.damage_requests.push((*id, amount, cause));
            }
        }
    }

    /// Riders of the zombie horses: aim, flags and target key shown to the players.
    fn sync_riders(&mut self, drivers: HashMap<u64, Wielder>, out: &mut TickResult) {
        for (horse, driver) in drivers {
            let Some(ai) = self.ai.get(&horse) else {
                continue;
            };
            let Some(rider) = self.entities.get_mut(&driver.runtime_id) else {
                continue;
            };
            if let Some(aim) = ai.memory.kinetic_look {
                mob_riding::aim_zombie_rider(rider, aim);
            }
            let breathing = rider.base.set_entity_flag(entity_flags::BREATHING, true);
            let using = rider
                .base
                .set_entity_flag(entity_flags::USING_ITEM, ai.memory.kinetic_using);
            let target = sync_target_key(&mut rider.base, ai.memory.target());
            let moving = rider.base.set_entity_flag(entity_flags::MOVING, false);
            if breathing || using || moving || target.is_some() {
                out.metadata_updates.push((
                    rider.base.entity_unique_id,
                    rider.base.metadata_delta_packet(&[0, 6]),
                ));
            }
        }
    }

    /// Withers de cette dimension : charge, moitié de vie (`mob_wither`).
    fn tick_withers(&mut self, dimension: i32, out: &mut TickResult) {
        let mut withers = crate::mob_wither::WitherOutput {
            viewer_packets: std::mem::take(&mut self.wither_packets),
            ..Default::default()
        };
        for mob in self
            .entities
            .values_mut()
            .filter(|m| m.kind == MobKind::Wither && m.base.dimension == dimension)
        {
            crate::mob_wither::tick(mob, &mut withers);
        }
        out.viewer_packets.append(&mut withers.viewer_packets);
        out.sounds.append(&mut withers.sounds);
        out.wither_explosions = withers.explosions;
        out.wither_block_breaks = withers.block_breaks;
    }

    /// Corps des mobs morts de cette dimension, retirés à la fin de l'animation de mort.
    fn tick_corpses(&mut self, dimension: i32, out: &mut TickResult) {
        let mut i = 0;
        while i < self.corpses.len() {
            let corpse = &mut self.corpses[i];
            if corpse.dimension == dimension {
                corpse.ticks = corpse.ticks.saturating_sub(1);
                if let Some(dying) = corpse.wither.as_mut() {
                    let (packet, sound) = dying.tick(corpse.ticks);
                    out.viewer_packets.push((
                        corpse.unique,
                        mc_rs_proto::packets::packet_id::SET_ACTOR_DATA,
                        packet,
                    ));
                    out.sounds.extend(sound.map(|bytes| (dimension, bytes)));
                }
                if corpse.ticks == 0 {
                    let corpse = self.corpses.swap_remove(i);
                    if let Some((kind, position, size)) = corpse.split {
                        self.split_slime(kind, position, size, corpse.dimension);
                    }
                    out.corpses_removed.push(corpse);
                    continue;
                }
            }
            i += 1;
        }
    }

    /// Dégâts de la taille pour les slimes (le petit slime ne blesse pas).
    fn size_attacks(&self, chunk_cache: &mut ChunkCache, attack_requests: &mut Vec<AiEffect>) {
        attack_requests.retain_mut(|effect| match effect {
            AiEffect::Attack {
                attacker_runtime_id,
                damage,
                kinetic,
                ..
            } => {
                if let Some(d) = self
                    .entities
                    .get(attacker_runtime_id)
                    .and_then(MobEntity::size_attack)
                {
                    *damage = d;
                }
                *damage > 0.0 && kinetic.is_none_or(|hit| hit.clear(chunk_cache))
            }
            _ => true,
        });
    }
}
