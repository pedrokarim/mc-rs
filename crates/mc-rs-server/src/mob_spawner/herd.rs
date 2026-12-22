//! Creation of the group once the natural spawner has drawn a rule: size, species, young, events of the members.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_proto::packets::player::MetadataValue;
use rand::Rng;
use serde::Deserialize;

use super::{
    herd_size, permuted, phantom, population_cap, slime, Counted, Pass, SpawnPlace,
    CAP_REGION_RADIUS, GLOBAL_CAP,
};
use crate::entity_interact::mob_riding;
use crate::entity_interact::state::{keys, set_meta, types};
use crate::mob_entities::{MobEntity, MobKind};
use crate::spawn_rules_vanilla::{Condition, Herd, Population};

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
    if events.contains(&mob_riding::SPAWN_WITH_RIDER) || events.contains(&"minecraft:as_rider") {
        return false;
    }
    match SPAWN_EVENTS.get(kind.actor_type()) {
        Some(e) => e.baby_chance > 0 && rng.gen_range(0..10_000u32) < e.baby_chance,
        None => crate::entity_interact::spawn_rolls::summoned_baby(kind, None, rng),
    }
}

/// Species of a member after `change_to_skeleton` (`stray.json`): a skeleton underground, and one time in five
/// elsewhere.
// shortcut: the skeleton is created at once, BDS transforms the stray after half a second; to redo when the natural
// spawner can start a transformation (`lightning.rs` has the only one).
fn after_spawn_event(
    rng: &mut impl Rng,
    kind: MobKind,
    condition: &Condition,
    place: SpawnPlace,
) -> MobKind {
    if condition.spawn_event.as_deref() == Some("change_to_skeleton")
        && (place == SpawnPlace::Cave || rng.gen_range(0..100u32) < 20)
    {
        return MobKind::Skeleton;
    }
    kind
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
        let at = |offset: f32| {
            [
                pos[0] as f32 + offset,
                pos[1] as f32,
                pos[2] as f32 + offset,
            ]
        };
        match member {
            MobKind::Phantom => phantom::position(self, rng, at(0.5)),
            // AddActor de BDS 1.26.66.1, cx-bat-cave-bds-02 et cx-rythme-nuit-base-bds-01 ; patrouilles de
            // BDS 1.26.70.3 (suite patrouilles-apparition).
            MobKind::Bat | MobKind::ZombieHorse | MobKind::Pillager => Some(at(0.49)),
            _ => Some(at(0.5)),
        }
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
        let mut member = choice.kind;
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
            if self.spawn_member(rng, member, &events, condition, &site) {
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
        condition: &Condition,
        site: &Site,
    ) -> bool {
        let Some(feet) = self.member_feet(rng, member, site.pos) else {
            return false;
        };
        let member = after_spawn_event(rng, member, condition, site.place);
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
        // vanilla_1.26.0/__brarchive/spawn_rules.brarchive, zombie_horse.json.
        if member == MobKind::ZombieHorse && events.contains(&mob_riding::SPAWN_WITH_RIDER) {
            mob_riding::spawn_zombie_rider(self.mobs, rid, self.difficulty);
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
    fn one_stray_in_five_turns_into_a_skeleton() {
        let mobs: Vec<_> = spawn(MobKind::Stray, 0, 2_000)
            .into_iter()
            .flatten()
            .collect();
        let skeletons = mobs.iter().filter(|m| m.kind == MobKind::Skeleton).count();
        let share = skeletons as f64 / mobs.len() as f64;
        assert!((0.15..0.25).contains(&share), "{share}");
    }
}
