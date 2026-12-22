//! Creation of the group once the natural spawner has drawn a rule: size, species, young, events of the members.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_proto::packets::player::MetadataValue;
use rand::Rng;
use serde::Deserialize;

use super::{
    herd_size, hides_no_surface, holds_water, permuted, phantom, population_cap, slime, Counted,
    Pass, SpawnPlace, CAP_REGION_RADIUS, GLOBAL_CAP,
};
use crate::entity_interact::mob_riding;
use crate::entity_interact::state::{keys, set_meta, types};
use crate::mob_entities::{MobEntity, MobKind};
use crate::spawn_rules_vanilla::{Condition, Herd, Population};
use crate::world::block_registry::BLOCKS;

const SPAWN_EVENTS_JSON: &str = include_str!("../../data/spawn_events.json");

/// What the entity definitions make of the spawn rules (`scripts/dev/build_spawn_rules.py`).
#[derive(Deserialize)]
struct SpawnEvents {
    /// Chance out of 10,000 that `minecraft:entity_spawned` gives a young.
    #[serde(default)]
    baby_chance: u32,
    /// Appearance set by an event of the group.
    #[serde(default)]
    looks: HashMap<String, Look>,
}

#[derive(Deserialize)]
struct Look {
    variant: Option<i32>,
    mark_variant: Option<i32>,
    color: Option<i8>,
    color2: Option<i8>,
}

static SPAWN_EVENTS: LazyLock<HashMap<String, SpawnEvents>> =
    LazyLock::new(|| serde_json::from_str(SPAWN_EVENTS_JSON).expect("valid spawn_events.json"));

/// Rule kept by the draw.
#[derive(Clone, Copy)]
pub(super) struct Choice {
    pub kind: MobKind,
    pub population: Population,
    pub condition: &'static Condition,
}

/// Where the group appears.
#[derive(Clone, Copy)]
pub(super) struct Site<'a> {
    /// Feet of the mob, in blocks.
    pub pos: [i32; 3],
    pub place: SpawnPlace,
    pub biome_tags: &'a [String],
}

/// Is the member a young? `minecraft:entity_born` always gives one, an event that asks for an adult or a rider never
/// does, and otherwise the definition of the species has its own chance (one in four for the rabbit, one in twenty for
/// the cow).
fn is_baby(rng: &mut impl Rng, kind: MobKind, events: &[&str]) -> bool {
    if events.contains(&"minecraft:entity_born") {
        return true;
    }
    let mounted = [
        mob_riding::SPAWN_WITH_RIDER,
        mob_riding::CAMEL_HUSK_RIDERS,
        mob_riding::AS_RIDER,
    ];
    if events.iter().any(|event| mounted.contains(event)) {
        return false;
    }
    match SPAWN_EVENTS.get(kind.actor_type()) {
        Some(e) => e.baby_chance > 0 && rng.gen_range(0..10_000u32) < e.baby_chance,
        None => crate::entity_interact::spawn_rolls::summoned_baby(kind, None, rng),
    }
}

/// Does `change_to_skeleton` (`stray.json`) make skeletons of the herd? Always underground, and one time in five
/// elsewhere. BDS 1.26.70.3 creates whole herds of skeletons in the ice plains, never a mixed one, and none of the 77
/// strays seen turned into a skeleton afterwards.
fn becomes_skeletons(rng: &mut impl Rng, condition: &Condition, place: SpawnPlace) -> bool {
    condition.spawn_event.as_deref() == Some("change_to_skeleton")
        && (place == SpawnPlace::Cave || rng.gen_range(0..100u32) < 20)
}

/// How far below the surface of the water the highest member of a water herd appears, `None` for a species placed on
/// the ground. BDS 1.26.70.3: the members share a column and each one draws its height among four blocks (376 fish and
/// dolphins of five seas from 58 to 61 under a surface at 62, 42 squids and nautiluses from 57 to 60). The axolotl and
/// the drowned stay on the ground.
fn swim_depth(kind: MobKind) -> Option<i32> {
    match kind {
        MobKind::Cod
        | MobKind::Salmon
        | MobKind::TropicalFish
        | MobKind::Pufferfish
        | MobKind::Dolphin => Some(1),
        MobKind::Squid | MobKind::GlowSquid | MobKind::Nautilus => Some(2),
        _ => None,
    }
}

/// Sets the coat or the species that `event` gives (`minecraft:make_white`, `minecraft:become_clownfish`).
fn apply_look(mob: &mut MobEntity, event: &str) {
    let Some(look) = SPAWN_EVENTS
        .get(mob.kind.actor_type())
        .and_then(|e| e.looks.get(event))
    else {
        return;
    };
    for (key, value) in [
        (keys::VARIANT, look.variant),
        (keys::MARK_VARIANT, look.mark_variant),
    ] {
        if let Some(value) = value {
            set_meta(&mut mob.base, key, types::INT, MetadataValue::Int(value));
        }
    }
    for (key, value) in [(keys::COLOR, look.color), (keys::COLOR_2, look.color2)] {
        if let Some(value) = value {
            set_meta(
                &mut mob.base,
                key,
                types::BYTE,
                MetadataValue::Byte(value as _),
            );
        }
    }
}

impl Pass<'_> {
    /// Mobs of the 9 × 9 chunks around `site` that count for the same place, kept by `filter`.
    fn count_near(&self, site: &Site, filter: impl Fn(&Counted) -> bool) -> usize {
        let chunk = (site.pos[0] >> 4, site.pos[2] >> 4);
        self.counted
            .iter()
            .filter(|m| {
                (m.chunk.0 - chunk.0).abs() <= CAP_REGION_RADIUS
                    && (m.chunk.1 - chunk.1).abs() <= CAP_REGION_RADIUS
                    && m.place == site.place
            })
            .filter(|m| filter(m))
            .count()
    }

    /// Number of members to try: the size drawn, reduced to the places left.
    fn group_size<R: Rng>(&self, rng: &mut R, choice: &Choice, herd: &Herd, site: &Site) -> usize {
        // BDS 1.26.66.1, 0x141da1552 et 0x141da15c6 : les places du plafond global et de la
        // densité réduisent la taille demandée. Le plafond de population est vérifié à 0x141da186b.
        // The zombified piglin asks for two to four and always comes alone: 118 out of 118 in three biomes of the Nether on
        // BDS 1.26.70.3, where the piglins of the same places come in groups.
        if choice.kind == MobKind::ZombifiedPiglin {
            return 1;
        }
        let size = herd_size(herd.size, rng.gen()) as usize;
        let size = size.min(GLOBAL_CAP.saturating_sub(self.counted.len()));
        let density = match site.place {
            SpawnPlace::Surface => choice.condition.density_surface,
            SpawnPlace::Cave => choice.condition.density_underground,
        };
        density.map_or(size, |limit| {
            let same = self.count_near(site, |m| m.kind == choice.kind);
            size.min((limit as usize).saturating_sub(same))
        })
    }

    /// Feet of a member, `None` when a phantom finds no player to fly over.
    fn member_feet<R: Rng>(&self, rng: &mut R, member: MobKind, pos: [i32; 3]) -> Option<[f32; 3]> {
        let [x, y, z] = pos.map(|v| v as f32);
        if let Some(depth) = swim_depth(member) {
            // On the corner of the block.
            let highest = self.water_surface(pos) - depth;
            let height = highest - rng.gen_range(0..4);
            return Some([x, height.max(pos[1]) as f32, z]);
        }
        if member == MobKind::Phantom {
            return phantom::position(self, rng, [x + 0.5, y, z + 0.5]);
        }
        // AddActor of BDS 1.26.70.3: 36 species of the suites `apparition-*`.
        Some([x + 0.49, y, z + 0.49])
    }

    /// Highest block of the water above `pos`, ice included.
    fn water_surface(&self, [x, y, z]: [i32; 3]) -> i32 {
        let mut top = y;
        while top < y + 384 {
            let block = self.cache.peek_block(x, top + 1, z).unwrap_or(BLOCKS.air);
            if !holds_water(self.cache, [x, top + 1, z], block) && !hides_no_surface(block) {
                break;
            }
            top += 1;
        }
        top
    }

    /// Creates the group of `choice` at `site`, member after member.
    pub(super) fn spawn_herd<R: Rng>(&mut self, rng: &mut R, choice: Choice, site: Site) {
        let condition = choice.condition;
        let herd = match condition.herds.as_slice() {
            [only] => only,
            several => &several[rng.gen_range(0..several.len())],
        };
        let size = self.group_size(rng, &choice, herd, &site);
        let cap = population_cap(choice.population, self.dimension, site.place);
        let mut member = if becomes_skeletons(rng, condition, site.place) {
            MobKind::Skeleton
        } else {
            choice.kind
        };
        let mut spawned = 0;
        for _ in 0..size {
            if self.count_near(&site, |m| m.population == choice.population) >= cap {
                break;
            }
            let member_event;
            (member, member_event) = permuted(rng, member, &condition.permute);
            let events: Vec<&str> = member_event
                .into_iter()
                .chain(herd.events(spawned))
                .collect();
            if self.spawn_member(rng, member, &events, &site) {
                spawned += 1;
            }
        }
        if spawned > 0 {
            if let Some(filter) = &condition.delay {
                self.events.consume(rng, filter);
            }
        }
        tracing::debug!(
            "[spawner] {:?} ×{} en {:?} ({:?}, {:?})",
            choice.kind,
            spawned,
            site.pos,
            site.place,
            choice.population
        );
    }

    /// Creates one member; `false` when its place refuses it.
    fn spawn_member<R: Rng>(
        &mut self,
        rng: &mut R,
        member: MobKind,
        events: &[&str],
        site: &Site,
    ) -> bool {
        let Some(feet) = self.member_feet(rng, member, site.pos) else {
            return false;
        };
        // Le tirage du groupe minecraft:entity_spawned fixe la boîte du slime avant la collision.
        let slime = (member == MobKind::Slime).then(|| MobEntity::spawn(member, feet));
        if slime.is_some() && !slime::allows_creation(rng, self.cache.is_flat()) {
            return false;
        }
        let (width, height) = slime
            .as_ref()
            .map_or_else(|| member.size(), MobEntity::box_size);
        if !crate::mob_physics::fits(
            self.cache,
            feet.map(f64::from),
            f64::from(width),
            f64::from(height),
        ) {
            return false;
        }
        let entity = slime.unwrap_or_else(|| {
            if is_baby(rng, member, events) {
                MobEntity::spawn_baby(member, feet)
            } else {
                MobEntity::spawn(member, feet)
            }
        });
        let rid = entity.base.entity_runtime_id;
        self.mobs.insert(entity);
        if let Some(mob) = self.mobs.get_mut(rid) {
            mob.spawned_in_world(site.biome_tags, self.difficulty);
            for event in events {
                apply_look(mob, event);
                crate::raid::captain::apply_spawn_event(mob, Some(event), self.difficulty);
            }
        }
        self.mobs.set_dimension(rid, self.dimension);
        self.mobs.mark_natural(rid, site.place);
        // BDS 1.26.66.1, 0x141da1e18 : le compteur de population utilise la variante créée.
        if let Some(entry) = Counted::new(member, site.place, feet) {
            self.counted.push(entry);
        }
        // Riders of the zombie horse and of the camel husk, mount of the drowned.
        for event in events {
            for (companion, _) in
                mob_riding::spawn_event_pair(self.mobs, rid, event, self.difficulty)
            {
                // It leaves with its herd and counts at the same place. The rider of the zombie horse has its own mark.
                // shortcut: saved with `NaturalSpawn`, which BDS does not write for that rider; to check when a save of BDS
                // holds a ridden camel husk or zombie nautilus.
                if let Some(mob) = self.mobs.get_mut(companion).filter(|m| !m.zombie_rider) {
                    mob.natural = Some(site.place);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity_interact::state::meta_int;
    use crate::mob_entities::MobEntityManager;
    use crate::spawn_rules_vanilla::for_entity;
    use crate::world::chunk_cache::ChunkCache;

    /// Spawns groups of the condition number `condition` of `kind` in a flat world until `count` mobs exist.
    fn spawn(kind: MobKind, condition: usize, count: usize) -> Vec<Vec<MobEntity>> {
        let mut cache = ChunkCache::with_shared_storage(None, 7, "flat", 0);
        // Loads the chunk of the site: a mob never fits in a chunk that is not there.
        cache.get_block(30, -60, 2);
        let mut rng = rand::thread_rng();
        let rule = for_entity(kind.actor_type()).expect("rule");
        let mut groups = Vec::new();
        while groups.iter().map(Vec::len).sum::<usize>() < count {
            let mut mobs = MobEntityManager::new();
            let mut pass = Pass {
                cache: &mut cache,
                mobs: &mut mobs,
                players: vec![[0.5, -60.0, 0.5]],
                phantom_players: &[],
                counted: Vec::new(),
                difficulty: 2,
                sky_reduction: 0,
                thunder: false,
                world_time: 6_000,
                dimension: 0,
                events: crate::raid::patrol::EventContext::for_tests(),
            };
            let choice = Choice {
                kind,
                population: rule.population,
                condition: &rule.conditions[condition],
            };
            let site = Site {
                pos: [30, -60, 2],
                place: SpawnPlace::Surface,
                biome_tags: &[],
            };
            pass.spawn_herd(&mut rng, choice, site);
            let mut group: Vec<MobEntity> = mobs.all().cloned().collect();
            assert!(!group.is_empty(), "{kind:?} found no place");
            group.sort_by_key(|m| m.base.entity_runtime_id);
            groups.push(group);
        }
        groups
    }

    #[test]
    fn a_horse_herd_has_one_coat() {
        let groups = spawn(MobKind::Horse, 0, 300);
        let mut coats = std::collections::BTreeSet::new();
        for group in &groups {
            assert!(
                (2..=6).contains(&group.len()) || group.len() <= 4,
                "{}",
                group.len()
            );
            let first = meta_int(&group[0].base, keys::VARIANT).expect("coat");
            assert!(group
                .iter()
                .all(|m| meta_int(&m.base, keys::VARIANT) == Some(first)));
            coats.insert(first);
        }
        assert_eq!(coats, (0..7).collect());
    }

    #[test]
    fn foxes_after_the_second_are_young() {
        for group in spawn(MobKind::Fox, 0, 200) {
            assert!(group.iter().skip(2).all(|m| m.baby));
        }
    }

    #[test]
    fn young_follow_the_chance_of_their_species() {
        let share = |kind| {
            let mobs: Vec<_> = spawn(kind, 0, 2_000).into_iter().flatten().collect();
            mobs.iter().filter(|m| m.baby).count() as f64 / mobs.len() as f64
        };
        let (rabbit, cow, creeper) = (
            share(MobKind::Rabbit),
            share(MobKind::Cow),
            share(MobKind::Creeper),
        );
        assert!((0.20..0.30).contains(&rabbit), "{rabbit}");
        assert!((0.03..0.075).contains(&cow), "{cow}");
        assert_eq!(creeper, 0.0);
    }

    #[test]
    fn zombified_piglins_come_alone() {
        let herds = spawn(MobKind::ZombifiedPiglin, 0, 50);
        assert!(herds.iter().all(|herd| herd.len() == 1));
    }

    #[test]
    fn one_stray_in_five_turns_into_a_skeleton() {
        let herds = spawn(MobKind::Stray, 0, 2_000);
        let skeletons = |herd: &&Vec<MobEntity>| herd[0].kind == MobKind::Skeleton;
        let share = herds.iter().filter(skeletons).count() as f64 / herds.len() as f64;
        assert!((0.15..0.25).contains(&share), "{share}");
        assert!(herds
            .iter()
            .all(|herd| herd.iter().all(|m| m.kind == herd[0].kind)));
    }

    /// Pass over a flat world whose column (30, 2) holds six blocks of water above its ground.
    fn with_pond(cover: u32, test: impl FnOnce(&mut Pass)) {
        let mut cache = ChunkCache::with_shared_storage(None, 7, "flat", 0);
        for y in -60..=-55 {
            cache.set_block(30, y, 2, BLOCKS.water);
        }
        cache.set_block(30, -54, 2, cover);
        let mut mobs = MobEntityManager::new();
        test(&mut Pass {
            cache: &mut cache,
            mobs: &mut mobs,
            players: vec![[0.5, -60.0, 0.5]],
            phantom_players: &[],
            counted: Vec::new(),
            difficulty: 2,
            sky_reduction: 0,
            thunder: false,
            world_time: 6_000,
            dimension: 0,
            events: crate::raid::patrol::EventContext::for_tests(),
        });
    }

    #[test]
    fn water_herds_swim_under_the_surface() {
        let ice = crate::block::state::default_state("minecraft:ice").expect("ice");
        // Ice counts as the top of the water.
        for (cover, surface) in [(BLOCKS.air, -55), (ice, -54)] {
            with_pond(cover, |pass| {
                let mut rng = rand::thread_rng();
                for (kind, depth) in [(MobKind::Cod, 1), (MobKind::GlowSquid, 2)] {
                    let mut heights = std::collections::BTreeSet::new();
                    for _ in 0..200 {
                        let feet = pass.member_feet(&mut rng, kind, [30, -60, 2]).unwrap();
                        assert_eq!((feet[0], feet[2]), (30.0, 2.0));
                        heights.insert(feet[1] as i32);
                    }
                    let wanted = (surface - depth - 3).max(-60)..=surface - depth;
                    assert_eq!(heights, wanted.collect());
                }
                let feet = pass.member_feet(&mut rng, MobKind::Drowned, [30, -60, 2]);
                assert_eq!(feet, Some([30.49, -60.0, 2.49]));
            });
        }
    }

    #[test]
    fn sea_plants_are_under_water() {
        with_pond(BLOCKS.air, |pass| {
            for name in ["minecraft:kelp", "minecraft:seagrass", "minecraft:water"] {
                let id = crate::block::state::default_state(name).expect(name);
                assert!(holds_water(pass.cache, [0, 100, 0], id), "{name}");
            }
            assert!(!holds_water(pass.cache, [0, 100, 0], BLOCKS.air));
        });
    }

    /// Every member of a mounted herd leaves when the players are far, also after a restart.
    #[test]
    fn mounted_herds_despawn_whole() {
        let far = crate::ai::PlayerSnapshot {
            runtime_id: 77,
            position: [130.5, -60.0, 2.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        };
        for (kind, event, size) in [
            (MobKind::CamelHusk, mob_riding::CAMEL_HUSK_RIDERS, 3),
            (MobKind::Drowned, mob_riding::AS_RIDER, 2),
            (MobKind::ZombieHorse, mob_riding::SPAWN_WITH_RIDER, 2),
        ] {
            with_pond(BLOCKS.air, |pass| {
                for x in [16, 32, 48] {
                    for z in [-16, 0, 16] {
                        pass.cache.get_block(x, -60, z);
                    }
                }
                let site = Site {
                    pos: [30, -60, 2],
                    place: SpawnPlace::Cave,
                    biome_tags: &[],
                };
                assert!(pass.spawn_member(&mut rand::thread_rng(), kind, &[event], &site));
                assert_eq!(pass.mobs.all().count(), size, "{kind:?}");
                let mut reloaded = MobEntityManager::new();
                for mob in pass.mobs.all() {
                    assert!(mob.zombie_rider || mob.natural == Some(SpawnPlace::Cave));
                    let saved = mob.save_nbt(1);
                    assert!(!saved.contains_key("Persistent"), "{:?}", mob.kind);
                    reloaded.insert(MobEntity::load_nbt(&saved, 0).expect("mob"));
                }
                for mobs in [&mut *pass.mobs, &mut reloaded] {
                    // The first tick of a natural mob is skipped.
                    for _ in 0..2 {
                        mobs.tick(pass.cache, &[far], false);
                    }
                    let left: Vec<_> = mobs.all().map(|m| m.kind).collect();
                    assert!(left.is_empty(), "{kind:?}: {left:?}");
                }
            });
        }
    }

    #[test]
    fn mounted_herds_come_with_their_pair() {
        with_pond(BLOCKS.air, |pass| {
            for (kind, event, others) in [
                (
                    MobKind::CamelHusk,
                    mob_riding::CAMEL_HUSK_RIDERS,
                    vec![MobKind::Husk, MobKind::Parched],
                ),
                (
                    MobKind::Drowned,
                    mob_riding::AS_RIDER,
                    vec![MobKind::ZombieNautilus],
                ),
            ] {
                let mob = MobEntity::spawn(kind, [30.49, -60.0, 2.49]);
                let rid = mob.base.entity_runtime_id;
                pass.mobs.insert(mob);
                let made = mob_riding::spawn_event_pair(pass.mobs, rid, event, 2);
                let kinds: Vec<_> = made
                    .iter()
                    .map(|(id, _)| pass.mobs.get(*id).expect("mob").kind)
                    .collect();
                assert_eq!(kinds, others);
            }
            let rider = pass
                .mobs
                .all()
                .find(|m| m.kind == MobKind::Drowned)
                .expect("drowned");
            assert!(rider.state.vehicle.is_some());
            assert!(rider.equipment.mainhand.is_some());
            let feet = rider.base.position;
            // AddActor of BDS 1.26.70.3: 0.425 above the nautilus and 0.2 behind its middle.
            assert!((feet[1] + 59.075).abs() < 0.001, "{feet:?}");
            assert!((feet[2] - 2.3).abs() < 0.001, "{feet:?}");
        });
    }
}
