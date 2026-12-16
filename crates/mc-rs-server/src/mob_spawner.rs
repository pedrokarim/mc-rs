//! Apparition naturelle des mobs, selon le cycle de Bedrock.
//!
//! Règles de Bedrock (page « Mob spawning » du wiki Minecraft, section Bedrock Edition), recoupées par
//! la mesure sur BDS 1.26.66.1 (même graine, joueur immobile, distance de simulation 4, 10 min de nuit et
//! 10 min de jour ; chiffres dans `dev-docs/18-MOB-AI.md`) :
//!
//! - chaque chunk simulé (à moins de 4 chunks d'un joueur) tente une apparition avec une chance de
//!   11 sur 2 000 par tick de jeu ;
//! - la tentative tire une colonne au hasard dans le chunk et la descend : le premier bloc au dessus plein
//!   surmonté d'un bloc traversable est un point de surface, chaque suivant plus bas un point de grotte ;
//! - les conditions admises par le biome, le milieu, la hauteur, la difficulté et la lumière
//!   forment une seule liste pondérée. À midi, les animaux et le slime peuvent y figurer ensemble ;
//! - après le tirage, la règle retenue doit accepter le sol et la distance au joueur (24 à 44 blocs
//!   par défaut). Un refus termine l'essai ;
//! - plafonds par population sur les 9 × 9 chunks autour du chunk tenté, séparés entre surface et
//!   grotte (monstres 8 et 16, animaux 4 et 0, aquatiques 36 et 0, ambiants 0 et 2), plafond global
//!   de 200. La limite de densité réduit la taille du groupe selon le nombre de places de l'espèce ;
//! - le tirage de taille favorise les petits groupes. Les membres apparaissent au même point
//!   (BDS : jusqu'à quatre zombies aux mêmes coordonnées).
//!
//! Lumière : la lumière du ciel est baissée par l'heure (sur BDS, de nuit, les animaux n'apparaissent
//! que près des lumières d'un village). Hormis les slimes, les monstres de l'Overworld veulent en plus
//! une lumière de bloc nulle et un ciel sous 7.

use rand::Rng;

use crate::mob_entities::{MobEntity, MobEntityManager, MobKind};
use crate::player_registry::PlayerRegistry;
use crate::projectile::ray::collision_boxes;
use crate::spawn_rules_vanilla::{self as rules, Condition, Population};
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use crate::world::tick::WorldState;

pub mod phantom;
mod slime;

/// Chance d'une tentative par chunk simulé et par tick de jeu.
const ATTEMPT_CHANCE: (u32, u32) = (11, 2000);
/// Distance au joueur le plus proche (distance de simulation 4).
const MIN_PLAYER_DISTANCE: f32 = 24.0;
const MAX_PLAYER_DISTANCE: f32 = 44.0;
/// Demi-côté, en chunks, de la zone de 9 × 9 chunks où les plafonds sont comptés.
const CAP_REGION_RADIUS: i32 = 4;
/// Plafond global (mobs qui ont une règle d'apparition).
const GLOBAL_CAP: usize = 200;
/// Hauteur des yeux d'un joueur (la position du registre est celle des yeux).
const PLAYER_EYE_HEIGHT: f32 = 1.62;

/// Lieu d'apparition d'un mob : il compte dans le plafond de surface ou dans celui des grottes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnPlace {
    Surface,
    Cave,
}

/// Plafond d'une population dans la zone de 9 × 9 chunks, par dimension et par lieu (wiki, tableau
/// « Population caps » de Bedrock).
fn population_cap(population: Population, dimension: i32, place: SpawnPlace) -> usize {
    let surface = place == SpawnPlace::Surface;
    match (dimension, population) {
        (0, Population::Ambient) => [0, 2][usize::from(!surface)],
        (0, Population::Animal) => [4, 0][usize::from(!surface)],
        (0, Population::Monster) => [8, 16][usize::from(!surface)],
        (0, Population::Pillager) => 8,
        (0, Population::WaterAnimal) => [36, 0][usize::from(!surface)],
        (1, Population::Animal) => [0, 4][usize::from(!surface)],
        (1, Population::Monster) => [0, 16][usize::from(!surface)],
        (2, Population::Ambient) => [0, 2][usize::from(!surface)],
        (2, Population::Animal) => [4, 0][usize::from(!surface)],
        (2, Population::Monster) => [10, 8][usize::from(!surface)],
        (2, Population::Pillager) => 8,
        (2, Population::WaterAnimal) => [36, 0][usize::from(!surface)],
        _ => 0,
    }
}

/// Les feuilles ne sont pas un sol d'apparition et ne comptent pas dans la colonne : le sol sous un
/// arbre reste un point de surface. Relevé sur BDS 1.26.66.1 (monde plat, nuit, 5 min, une couche de
/// feuilles de chêne à 4 blocs au-dessus de l'herbe sur la moitié de l'anneau) : 0 mob sur les
/// feuilles, 19 dessous, 21 sur la moitié à découvert ; mc-rs en faisait 22, 78 et 17, le sol sous
/// les feuilles comptant comme une grotte.
// shortcut: seules les feuilles sont relevées ; verre, glace et autres blocs que Bedrock refuse
// peut-être comme sol restent des sols, à mesurer de la même façon si un écart apparaît.
fn is_skipped_ground(runtime_id: u32) -> bool {
    BLOCKS
        .name_for(runtime_id)
        .is_some_and(|name| name.ends_with("_leaves") || name.ends_with("_leaves_flowered"))
}

/// Le bloc a-t-il un dessus plein (une boîte de collision qui couvre toute sa face du haut) ?
fn has_full_top(runtime_id: u32) -> bool {
    collision_boxes(runtime_id).iter().any(|b| {
        b.max[1] >= 1.0 && b.min[0] <= 0.0 && b.min[2] <= 0.0 && b.max[0] >= 1.0 && b.max[2] >= 1.0
    })
}

/// Un mob déjà présent, pour les plafonds.
struct Counted {
    kind: MobKind,
    population: Population,
    place: SpawnPlace,
    chunk: (i32, i32),
}

impl Counted {
    fn new(kind: MobKind, place: SpawnPlace, feet: [f32; 3]) -> Option<Self> {
        Some(Self {
            kind,
            population: rules::for_entity(kind.actor_type())?.population,
            place,
            chunk: ((feet[0].floor() as i32) >> 4, (feet[2].floor() as i32) >> 4),
        })
    }
}

/// État d'un tick du spawner pour une dimension.
struct Pass<'a> {
    cache: &'a mut ChunkCache,
    mobs: &'a mut MobEntityManager,
    players: Vec<[f32; 3]>,
    phantom_players: &'a [phantom::PhantomPlayer],
    counted: Vec<Counted>,
    difficulty: i32,
    sky_reduction: u8,
    thunder: bool,
    world_time: i32,
    dimension: i32,
    /// Filtres des conditions déclenchées par un événement (patrouilles).
    events: crate::raid::patrol::EventContext<'a>,
}

/// Tick du spawner naturel d'une dimension, une fois par tick de jeu.
#[allow(clippy::too_many_arguments)]
pub fn tick<R: Rng>(
    rng: &mut R,
    registry: &PlayerRegistry,
    cache: &mut ChunkCache,
    mobs: &mut MobEntityManager,
    difficulty: i32,
    world: &mut WorldState,
    mob_events: &crate::commands::MobEvents,
    phantom_players: &[phantom::PhantomPlayer],
) {
    let dimension = cache.dimension();
    let players: Vec<[f32; 3]> = registry
        .players
        .values()
        .filter(|p| p.dimension == dimension)
        .map(|p| {
            [
                p.position[0],
                p.position[1] - PLAYER_EYE_HEIGHT,
                p.position[2],
            ]
        })
        .collect();
    if players.is_empty() {
        return;
    }
    let counted: Vec<Counted> = mobs
        .all()
        .filter(|m| m.base.dimension == dimension)
        .filter_map(|m| {
            Counted::new(
                m.kind,
                // Un mob qui n'est pas né du spawner (invoqué, élevé) compte en surface.
                m.natural.unwrap_or(SpawnPlace::Surface),
                m.base.position,
            )
        })
        .collect();
    if counted.len() >= GLOBAL_CAP {
        return;
    }

    // Chunks simulés : disque de `tick_radius` chunks autour de chaque joueur.
    let radius = cache.block_updates.rules.tick_radius;
    let mut chunks: Vec<(i32, i32)> = Vec::new();
    for p in &players {
        let (pcx, pcz) = ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let c = (pcx + dx, pcz + dz);
                if dx * dx + dz * dz <= radius * radius && !chunks.contains(&c) {
                    chunks.push(c);
                }
            }
        }
    }
    let sky_reduction = cache.block_updates.rules.sky_light_reduction;
    let mut pass = Pass {
        cache,
        mobs,
        players,
        phantom_players: if dimension == 0 { phantom_players } else { &[] },
        counted,
        difficulty,
        sky_reduction,
        thunder: world.is_thunderstorm(),
        world_time: world.time,
        dimension,
        events: crate::raid::patrol::EventContext {
            mob_events,
            age: world.age,
            timers: &mut world.spawn_delays,
        },
    };
    for (cx, cz) in chunks {
        if !rng.gen_ratio(ATTEMPT_CHANCE.0, ATTEMPT_CHANCE.1) {
            continue;
        }
        if !pass.cache.is_loaded(cx * 16, cz * 16) {
            continue;
        }
        pass.attempt_column(rng, cx, cz);
    }
}

impl Pass<'_> {
    /// Descend une colonne tirée au hasard dans le chunk : un point de surface puis les points de grotte.
    fn attempt_column<R: Rng>(&mut self, rng: &mut R, cx: i32, cz: i32) {
        let x = cx * 16 + rng.gen_range(0..16);
        let z = cz * 16 + rng.gen_range(0..16);
        let top = self.cache.highest_loaded_y(x, z);
        let min_y =
            crate::dimensions::DimensionId::from_id(self.dimension).map_or(-64, |d| d.min_y());
        let mut place = SpawnPlace::Surface;
        let mut above = self.cache.get_block(x, top + 1, z);
        for y in (min_y..=top).rev() {
            let block = self.cache.get_block(x, y, z);
            if is_skipped_ground(block) {
                above = block;
                continue;
            }
            if has_full_top(block) && collision_boxes(above).is_empty() {
                self.attempt_at(rng, [x, y + 1, z], block, above, place);
                place = SpawnPlace::Cave;
            }
            above = block;
        }
    }

    /// Tentative au point `pos` (pieds du mob), posé sur `ground`, dans le bloc `at`.
    fn attempt_at<R: Rng>(
        &mut self,
        rng: &mut R,
        pos: [i32; 3],
        ground: u32,
        at: u32,
        place: SpawnPlace,
    ) {
        let feet = [pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5];
        let distance = self
            .players
            .iter()
            .map(|p| (0..3).map(|i| (p[i] - feet[i]).powi(2)).sum::<f32>().sqrt())
            .fold(f32::MAX, f32::min);
        let [x, y, z] = pos;
        let at_name = BLOCKS.name_for(at).unwrap_or("");
        let underwater = crate::block_attachment::is_water(at_name);
        let biome_tags: &[String] =
            crate::biomes_vanilla::for_biome(self.cache.biome_identifier_at(x, y, z))
                .map(|d| d.tags.as_slice())
                .unwrap_or(&[]);
        let block_light = self.cache.block_light_at(x, y, z);
        let sky_light = self.cache.potential_sky_light_at(x, y, z);
        let light_for = |condition: &Condition| {
            // BDS 1.26.66.1, 0x143af6b2b : en plein orage, les règles qui le demandent
            // corrigent la lumière du ciel de 10. Les monstres partagent alors le tirage.
            let reduction =
                if self.thunder && condition.brightness.is_some_and(|b| b.adjust_for_weather) {
                    10
                } else {
                    self.sky_reduction
                };
            let sky = sky_light.saturating_sub(reduction);
            (block_light.max(sky), sky)
        };

        // BDS 1.26.66.1, 0x14175e270 : la liste du biome passe par le validateur avant le tirage.
        // Les populations partagent cette liste et n'interviennent que dans le calcul des plafonds.
        let mut candidates: Vec<(MobKind, Population, &'static Condition)> = Vec::new();
        // Condition déclenchée par un événement et ouverte : elle passe avant le tirage au poids.
        let mut event_choice: Option<(MobKind, Population, &'static Condition)> = None;
        let nearest_player = self.players.iter().copied().min_by(|a, b| {
            let d = |p: &[f32; 3]| (0..3).map(|i| (p[i] - feet[i]).powi(2)).sum::<f32>();
            d(a).total_cmp(&d(b))
        });
        for (id, rule) in rules::all() {
            // `minecraft:pillager_patrol` n'est pas une entité : elle donne celle de son `permute_type`.
            let Some(kind) = MobKind::parse(id).or_else(|| {
                rule.conditions
                    .iter()
                    .find(|c| c.event_driven)
                    .and_then(|c| c.permute.first())
                    .and_then(|(_, other)| other.as_deref())
                    .and_then(|other| MobKind::parse(other.split('<').next().unwrap_or(other)))
            }) else {
                continue;
            };
            if (kind == MobKind::Phantom && self.dimension != 0)
                || (self.difficulty == 0 && kind.despawns_in_peaceful())
            {
                continue;
            }
            for c in &rule.conditions {
                if (!c.event_driven && c.weight == 0) || c.underwater != underwater {
                    continue;
                }
                let place_ok = match place {
                    SpawnPlace::Surface => c.surface || c.underwater,
                    SpawnPlace::Cave => c.underground || c.underwater,
                };
                if !place_ok
                    || c.lava
                    || c.difficulty
                        .is_some_and(|(lo, hi)| self.difficulty < lo || self.difficulty > hi)
                    || c.height.is_some_and(|(lo, hi)| y < lo || y > hi)
                    || !c.biome_allows(biome_tags)
                {
                    continue;
                }
                let (light, sky_light) = light_for(c);
                if c.brightness.is_some_and(|b| light < b.min || light > b.max) {
                    continue;
                }
                if kind == MobKind::Slime {
                    if self.dimension != 0
                        || matches!(at_name, "minecraft:lava" | "minecraft:flowing_lava")
                        || !slime::allows(rng, pos, biome_tags, light, self.world_time)
                    {
                        continue;
                    }
                // Le phantom et le cheval zombie utilisent la plage de lumière de leur règle.
                } else if !matches!(kind, MobKind::Phantom | MobKind::ZombieHorse)
                    && rule.population == Population::Monster
                    && self.dimension == 0
                    && (block_light > 0 || sky_light >= 7)
                {
                    continue;
                }
                if c.event_driven {
                    if event_choice.is_none()
                        && !c.village.is_some_and(|filter| {
                            nearest_player.is_some_and(|player| {
                                crate::raid::patrol::player_in_village(
                                    self.mobs.villages.get(&self.dimension),
                                    player,
                                    filter,
                                )
                            })
                        })
                        && self.events.opens(rng, c)
                    {
                        event_choice = Some((kind, rule.population, c));
                    }
                    continue;
                }
                candidates.push((kind, rule.population, c));
            }
        }
        let (kind, population, condition) = match event_choice {
            Some(choice) => choice,
            None => {
                let total: u32 = candidates.iter().map(|(_, _, c)| c.weight).sum();
                if total == 0 {
                    return;
                }
                let mut roll = rng.gen_range(0..total);
                let Some(&choice) = candidates.iter().find(|(_, _, c)| {
                    if roll < c.weight {
                        true
                    } else {
                        roll -= c.weight;
                        false
                    }
                }) else {
                    return;
                };
                choice
            }
        };

        // BDS revalide la règle retenue à 0x141da13e2. Ici, seul le test du slime de marais
        // comporte un tirage qui peut changer le résultat au même point.
        if kind == MobKind::Slime
            && y >= 40
            && !slime::allows(
                rng,
                pos,
                biome_tags,
                light_for(condition).0,
                self.world_time,
            )
        {
            return;
        }
        // BDS vérifie le bloc et la distance à 0x141da149e. Un échec ne relance pas le tirage.
        let (min_distance, max_distance) = condition
            .distance
            .unwrap_or((MIN_PLAYER_DISTANCE, MAX_PLAYER_DISTANCE));
        if distance < min_distance
            || distance > max_distance
            || !condition.block_allows(BLOCKS.name_for(ground).unwrap_or(""))
        {
            return;
        }

        let chunk = (x >> 4, z >> 4);
        let in_region = |m: &&Counted| {
            (m.chunk.0 - chunk.0).abs() <= CAP_REGION_RADIUS
                && (m.chunk.1 - chunk.1).abs() <= CAP_REGION_RADIUS
                && m.place == place
        };
        let cap = population_cap(population, self.dimension, place);
        let density = match place {
            SpawnPlace::Surface => condition.density_surface,
            SpawnPlace::Cave => condition.density_underground,
        };

        // BDS 1.26.66.1, 0x141da1552 et 0x141da15c6 : les places du plafond global et de la
        // densité réduisent la taille demandée. Le plafond de population est vérifié à 0x141da186b.
        let mut size = herd_size(condition.herd, rng.gen()) as usize;
        size = size.min(GLOBAL_CAP.saturating_sub(self.counted.len()));
        if let Some(limit) = density {
            let same = self
                .counted
                .iter()
                .filter(in_region)
                .filter(|m| m.kind == kind)
                .count();
            size = size.min((limit as usize).saturating_sub(same));
        }

        let mut member = kind;
        let mut spawned = 0;
        for _ in 0..size {
            let present = self
                .counted
                .iter()
                .filter(in_region)
                .filter(|m| m.population == population)
                .count();
            if present >= cap {
                break;
            }
            let member_event;
            (member, member_event) = permuted(rng, member, &condition.permute);
            // vanilla_1.26.0/__brarchive/spawn_rules.brarchive, zombie_horse.json.
            let with_rider = member == MobKind::ZombieHorse
                && condition.herd_event.as_deref()
                    == Some(crate::entity_interact::mob_riding::SPAWN_WITH_RIDER);
            let feet = if member == MobKind::Phantom {
                let Some(position) = phantom::position(self, rng, feet) else {
                    continue;
                };
                position
            } else if matches!(
                member,
                MobKind::Bat | MobKind::ZombieHorse | MobKind::Pillager
            ) {
                // AddActor de BDS 1.26.66.1, cx-bat-cave-bds-02 et cx-rythme-nuit-base-bds-01 ; patrouilles de
                // BDS 1.26.70.3 (suite patrouilles-apparition).
                [pos[0] as f32 + 0.49, feet[1], pos[2] as f32 + 0.49]
            } else {
                feet
            };
            // Le tirage du groupe minecraft:entity_spawned fixe la boîte du slime avant la collision.
            let slime = (member == MobKind::Slime).then(|| MobEntity::spawn(member, feet));
            if slime.is_some() && !slime::allows_creation(rng, self.cache.is_flat()) {
                continue;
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
                continue;
            }
            // shortcut: 5 % de bébés pour tous les animaux, poids de `minecraft:entity_spawned` de la
            // vache, du cochon et du mouton ; à lire dans la définition de chaque espèce.
            let entity = slime.unwrap_or_else(|| {
                if population == Population::Animal && rng.gen_range(0..100) < 5 {
                    MobEntity::spawn_baby(member, feet)
                } else {
                    MobEntity::spawn(member, feet)
                }
            });
            let rid = entity.base.entity_runtime_id;
            self.mobs.insert(entity);
            if let Some(mob) = self.mobs.get_mut(rid) {
                mob.spawned_in_world(biome_tags, self.difficulty);
                // Événements du groupe : celui de `permute_type`, puis `initial_event` pour les premiers membres
                // et `event` après les `event_skip_count` premiers (capitaine puis suiveurs d'une patrouille).
                let index = spawned as u32;
                let events =
                    member_event
                        .into_iter()
                        .chain(
                            condition
                                .herd_initial_event
                                .as_ref()
                                .filter(|(_, count)| index < *count)
                                .map(|(event, _)| event.as_str()),
                        )
                        .chain(condition.herd_event.as_deref().filter(|_| {
                            condition.event_driven && index >= condition.herd_event_skip
                        }));
                for event in events {
                    crate::raid::captain::apply_spawn_event(mob, Some(event), self.difficulty);
                }
            }
            self.mobs.set_dimension(rid, self.dimension);
            self.mobs.mark_natural(rid, place);
            // BDS 1.26.66.1, 0x141da1e18 : le compteur de population utilise la variante créée.
            if let Some(entry) = Counted::new(member, place, feet) {
                self.counted.push(entry);
            }
            if with_rider {
                crate::entity_interact::mob_riding::spawn_zombie_rider(
                    self.mobs,
                    rid,
                    self.difficulty,
                );
            }
            spawned += 1;
        }
        if spawned > 0 {
            if let Some(filter) = &condition.delay {
                self.events.consume(rng, filter);
            }
        }
        tracing::debug!(
            "[spawner] {:?} ×{} en ({x},{y},{z}) ({:?}, {:?})",
            kind,
            spawned,
            place,
            population
        );
    }
}

/// BDS 1.26.66.1, 0x141da1429–0x141da1454 : arrondit le carré du tirage étalé sur les bornes.
fn herd_size((min, max): (u32, u32), roll: f32) -> u32 {
    min + (roll * roll * (max - min) as f32).round() as u32
}

/// BDS 1.26.66.1, 0x141da1915 : un choix sans identifiant conserve la variante du groupe. Renvoie aussi
/// l'événement d'apparition du choix (`minecraft:pillager<minecraft:spawn_as_patrol_follower>`).
fn permuted<'a, R: Rng>(
    rng: &mut R,
    current: MobKind,
    permute: &'a [(u32, Option<String>)],
) -> (MobKind, Option<&'a str>) {
    let total: u32 = permute.iter().map(|(w, _)| *w).sum();
    if total == 0 {
        return (current, None);
    }
    let mut roll = rng.gen_range(0..total);
    for (weight, other) in permute {
        if roll < *weight {
            let Some(id) = other.as_deref() else {
                return (current, None);
            };
            let (entity, event) = match id.split_once('<') {
                Some((entity, rest)) => (entity, rest.strip_suffix('>')),
                None => (id, None),
            };
            return (MobKind::parse(entity).unwrap_or(current), event);
        }
        roll -= weight;
    }
    (current, None)
}

/// Délai moyen (game ticks) entre deux salves d'un spawner actif. Vanilla : aléatoire
/// 200..800 ; on approxime par une proba par tick (pas de registre de délai par
/// spawner). À 20 TPS → ~1 salve toutes les ~20 s par spawner avec un joueur proche.
const SPAWNER_AVG_DELAY: i32 = 400;
/// Portée joueur requise (RequiredPlayerRange vanilla) + cap d'entités proches.
const SPAWNER_PLAYER_RANGE: f32 = 16.0;
const SPAWNER_MAX_NEARBY: usize = 6;
const SPAWNER_SPAWN_RANGE: i32 = 4;

/// Tick des **spawners (block entities)** d'une dimension : pour chaque spawner d'un
/// chunk chargé, si un joueur est à portée et que le cap d'entités proches n'est pas
/// atteint, fait apparaître par salves les mobs de l'EntityIdentifier (forteresse =
/// blaze). Réf comportement : `MonsterSpawner` (Bedrock).
pub fn tick_spawners<R: Rng>(
    rng: &mut R,
    registry: &PlayerRegistry,
    cache: &mut ChunkCache,
    mobs: &mut MobEntityManager,
    difficulty: i32,
) {
    // Seules les cages à blazes sont prises en charge.
    if difficulty == 0 {
        return;
    }
    let dim = cache.dimension();
    let players: Vec<[f32; 3]> = registry
        .players
        .values()
        .filter(|p| p.dimension == dim)
        .map(|p| p.position)
        .collect();
    if players.is_empty() {
        return;
    }
    let spawners = cache.mob_spawner_positions();
    for (pos, entity) in spawners {
        let center = [pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5];
        // Joueur à portée ?
        let near_player = players.iter().any(|p| {
            let (dx, dy, dz) = (p[0] - center[0], p[1] - center[1], p[2] - center[2]);
            dx * dx + dy * dy + dz * dz <= SPAWNER_PLAYER_RANGE * SPAWNER_PLAYER_RANGE
        });
        if !near_player {
            continue;
        }
        // Cap d'entités proches du spawner (MaxNearbyEntities).
        let nearby = mobs
            .all()
            .filter(|m| m.base.dimension == dim)
            .filter(|m| {
                let (dx, dz) = (
                    m.base.position[0] - center[0],
                    m.base.position[2] - center[2],
                );
                dx * dx + dz * dz <= (SPAWNER_PLAYER_RANGE * SPAWNER_PLAYER_RANGE)
            })
            .count();
        if nearby >= SPAWNER_MAX_NEARBY {
            continue;
        }
        // Délai approximé par proba/tick.
        if rng.gen_range(0..SPAWNER_AVG_DELAY) != 0 {
            continue;
        }
        // Forteresse = blaze ; sinon on ignore (autres entités = suivi).
        let kind = if entity == "minecraft:blaze" {
            MobKind::Blaze
        } else {
            continue;
        };
        // Salve : SpawnCount (1..4) mobs dans SpawnRange autour du spawner.
        let count = 1 + rng.gen_range(0..4);
        for _ in 0..count {
            let sx = center[0] + rng.gen_range(-SPAWNER_SPAWN_RANGE..=SPAWNER_SPAWN_RANGE) as f32;
            let sz = center[2] + rng.gen_range(-SPAWNER_SPAWN_RANGE..=SPAWNER_SPAWN_RANGE) as f32;
            let spawned = mobs.spawn(kind, [sx, center[1], sz]);
            mobs.set_dimension(spawned.base.entity_runtime_id, dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_are_not_spawn_ground() {
        let id = |name: &str| crate::block::state::default_state(name).expect(name);
        assert!(is_skipped_ground(id("minecraft:oak_leaves")));
        assert!(is_skipped_ground(id("minecraft:azalea_leaves_flowered")));
        assert!(!is_skipped_ground(id("minecraft:grass_block")));
    }

    #[test]
    fn spawn_rules_without_a_mob_kind() {
        // Règles dont l'entité n'existe pas dans mc-rs : la patrouille de pillards, groupe lancé par
        // l'événement `minecraft:pillager_patrols_event` (`mob_event_filter`), n'est pas une espèce.
        let unknown: Vec<&str> = rules::all()
            .map(|(id, _)| id)
            .filter(|id| MobKind::parse(id).is_none())
            .collect();
        assert_eq!(unknown, ["minecraft:pillager_patrol"]);
    }

    #[test]
    fn caps_follow_the_bedrock_table() {
        use Population::*;
        use SpawnPlace::*;
        assert_eq!(population_cap(Monster, 0, Surface), 8);
        assert_eq!(population_cap(Monster, 0, Cave), 16);
        assert_eq!(population_cap(Animal, 0, Surface), 4);
        assert_eq!(population_cap(Animal, 0, Cave), 0);
        assert_eq!(population_cap(Ambient, 0, Cave), 2);
        assert_eq!(population_cap(WaterAnimal, 0, Surface), 36);
        assert_eq!(population_cap(Monster, 1, Cave), 16);
    }

    #[test]
    fn zombie_permutes_into_zombie_villager() {
        // Condition « partout ailleurs », la dernière (soufre et glace avant elle).
        let permute = &rules::for_entity("minecraft:zombie")
            .expect("zombie")
            .conditions[2]
            .permute;
        let mut rng = rand::thread_rng();
        let villagers = (0..4000)
            .filter(|_| permuted(&mut rng, MobKind::Zombie, permute).0 != MobKind::Zombie)
            .count();
        // 5 % attendus.
        assert!((120..=280).contains(&villagers), "{villagers}");

        let mut default_roll = rand::rngs::mock::StepRng::new(0, 0);
        assert_eq!(
            permuted(&mut default_roll, MobKind::ZombieVillager, permute).0,
            MobKind::ZombieVillager
        );
        assert!(Counted::new(MobKind::ZombieVillager, SpawnPlace::Surface, [0.0; 3]).is_none());
    }

    #[test]
    fn herd_size_squares_the_roll_before_rounding() {
        assert_eq!(herd_size((2, 4), 0.49), 2);
        assert_eq!(herd_size((2, 4), 0.5), 3);
        assert_eq!(herd_size((2, 4), 0.9), 4);
        assert_eq!(herd_size((1, 1), 0.9), 1);
    }

    #[test]
    fn zombie_horse_rule_spawns_an_adult_rider_on_grass() {
        let mut cache = ChunkCache::with_shared_storage(None, 7, "flat", 0);
        let point = [30, -60, 2];
        let grass = cache.get_block(30, -61, 2);
        assert_eq!(grass, BLOCKS.grass_block);
        let mut mobs = MobEntityManager::new();
        let mut pass = Pass {
            cache: &mut cache,
            mobs: &mut mobs,
            players: vec![[0.5, -60.0, 0.5]],
            phantom_players: &[],
            counted: Vec::new(),
            difficulty: 2,
            sky_reduction: 11,
            thunder: false,
            world_time: 18_000,
            dimension: 0,
            events: crate::raid::patrol::EventContext::for_tests(),
        };
        // Le dernier poids de la liste des plaines est celui du cheval zombie.
        let mut rng = rand::rngs::mock::StepRng::new(0xff00_0000, 0);
        pass.attempt_at(
            &mut rng,
            point,
            BLOCKS.stone,
            BLOCKS.air,
            SpawnPlace::Surface,
        );
        assert_eq!(pass.mobs.all().count(), 0);
        pass.attempt_at(&mut rng, point, grass, BLOCKS.air, SpawnPlace::Surface);
        assert_eq!(pass.mobs.all().count(), 2);
        let horse = pass
            .mobs
            .all()
            .find(|mob| mob.kind == MobKind::ZombieHorse)
            .unwrap();
        let rider = pass
            .mobs
            .all()
            .find(|mob| mob.kind == MobKind::Zombie)
            .unwrap();
        assert_eq!(horse.natural, Some(SpawnPlace::Surface));
        assert!(!horse.baby && !rider.baby);
        assert_eq!(rider.state.vehicle, Some(horse.base.entity_runtime_id));
        assert_eq!(
            horse.base.links[0].rider_unique_id,
            rider.base.entity_unique_id
        );
        assert!(rider.base.links.is_empty());
        assert_eq!(rider.base.position, [30.49, -59.4, 2.49 - 0.2]);
        assert_eq!(
            rider.equipment.mainhand.as_ref().map(|item| item.id),
            crate::item_registry::network_id("minecraft:iron_spear"),
        );
        // Sauvegarde naturelle de cx-rythme-nuit-base-bds-05.
        let horse_nbt = horse.save_nbt(1);
        assert!(horse_nbt.contains_key("NaturalSpawn") && horse_nbt.contains_key("LinksTag"));
        assert!(!horse_nbt.contains_key("Persistent"));
        let rider_nbt = rider.save_nbt(1);
        assert!(!rider_nbt.contains_key("NaturalSpawn") && !rider_nbt.contains_key("Persistent"));
        assert!(MobEntity::load_nbt(&rider_nbt, 0).unwrap().zombie_rider);
    }

    /// Le plafond de population laisse une place au groupe de zombies. La densité laisse
    /// apparaître le cinquième creeper même si le tirage aléatoire vaut zéro.
    #[test]
    fn population_and_density_caps_limit_herds() {
        let dir = std::env::temp_dir().join(format!("mc-rs-spawner-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 7, "flat");
        for cx in -1..=3 {
            for cz in -1..=1 {
                cache.get_block(cx * 16, 0, cz * 16);
            }
        }
        cache.block_updates.rules.sky_light_reduction = 11;
        let surface = (-64..320)
            .rev()
            .find(|&y| cache.get_block(30, y, 2) != BLOCKS.air)
            .expect("sol")
            + 1;
        let ground = cache.get_block(30, surface - 1, 2);
        let mut mobs = MobEntityManager::new();
        let mut pass = Pass {
            cache: &mut cache,
            mobs: &mut mobs,
            players: vec![[0.5, surface as f32, 0.5]],
            phantom_players: &[],
            counted: Vec::new(),
            difficulty: 2,
            sky_reduction: 11,
            thunder: false,
            world_time: 18_000,
            dimension: 0,
            events: crate::raid::patrol::EventContext::for_tests(),
        };
        for (kind, present, roll) in [(MobKind::Zombie, 7, 0xe000_0000), (MobKind::Creeper, 4, 0)] {
            pass.counted = (0..present)
                .map(|_| Counted {
                    kind,
                    population: Population::Monster,
                    place: SpawnPlace::Surface,
                    chunk: (2, 0),
                })
                .collect();
            let mut rng = rand::rngs::mock::StepRng::new(roll, 0);
            pass.attempt_at(
                &mut rng,
                [30, surface, 2],
                ground,
                BLOCKS.air,
                SpawnPlace::Surface,
            );
            assert_eq!(pass.counted.len(), present + 1);
            assert_eq!(pass.mobs.all().filter(|mob| mob.kind == kind).count(), 1);
        }
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn natural_slime_spawns_in_daylight() {
        let dir = std::env::temp_dir().join(format!("mc-rs-spawner-slime-{}", std::process::id()));
        let mut cache = ChunkCache::new(&dir, 7, "flat");
        cache.set_block(8, -61, -24, BLOCKS.stone);
        cache.execute_light_updates();
        let mut mobs = MobEntityManager::new();
        let mut pass = Pass {
            cache: &mut cache,
            mobs: &mut mobs,
            players: vec![[8.5, -60.0, 8.5]],
            phantom_players: &[],
            counted: Vec::new(),
            difficulty: 2,
            sky_reduction: 0,
            thunder: false,
            world_time: 6_000,
            dimension: 0,
            events: crate::raid::patrol::EventContext::for_tests(),
        };
        assert_eq!(pass.cache.full_light_at(8, -60, -24, 0), 15);
        // À midi, le premier poids est celui de la poule. Le sol de pierre la refuse, même
        // si le slime aurait pu apparaître à ce point.
        let mut first_roll = rand::rngs::mock::StepRng::new(0, 0);
        pass.attempt_at(
            &mut first_roll,
            [8, -60, -24],
            BLOCKS.stone,
            BLOCKS.air,
            SpawnPlace::Surface,
        );
        assert!(pass.counted.is_empty());

        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            pass.attempt_at(
                &mut rng,
                [8, -60, -24],
                BLOCKS.stone,
                BLOCKS.air,
                SpawnPlace::Surface,
            );
        }
        assert!(pass
            .counted
            .iter()
            .any(|entry| entry.kind == MobKind::Slime));
        assert!(mobs.all().all(|mob| {
            mob.kind == MobKind::Slime
                && mob.natural == Some(SpawnPlace::Surface)
                && mob.size_attack().is_some()
        }));
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un monde plat de nuit, un joueur au centre : seuls des monstres apparaissent (l'herbe est trop
    /// sombre pour un animal), entre 24 et 44 blocs, en surface.
    #[test]
    fn monsters_spawn_at_night_between_24_and_44_blocks() {
        let dir = std::env::temp_dir().join(format!("mc-rs-spawner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 7, "flat");
        for cx in -5..=5 {
            for cz in -5..=5 {
                cache.get_block(cx * 16, 0, cz * 16);
            }
        }
        cache.block_updates.rules.sky_light_reduction = 11;
        let surface = (-64..320)
            .rev()
            .find(|&y| cache.get_block(0, y, 0) != BLOCKS.air)
            .expect("sol")
            + 1;
        let mut registry = PlayerRegistry::new();
        registry.add(
            "127.0.0.1:1".parse().expect("adresse"),
            "test".into(),
            [0; 16],
            String::new(),
            [0.5, surface as f32 + PLAYER_EYE_HEIGHT, 0.5],
        );
        let mut mobs = MobEntityManager::new();
        let mut rng = rand::thread_rng();
        let mut world = WorldState::new(false, false);
        world.time = 18_000;
        for _ in 0..2000 {
            tick(
                &mut rng,
                &registry,
                &mut cache,
                &mut mobs,
                2,
                &mut world,
                &Default::default(),
                &[],
            );
        }
        let spawned: Vec<_> = mobs.all().collect();
        assert!(!spawned.is_empty(), "aucun mob");
        for m in &spawned {
            let d =
                ((m.base.position[0] - 0.5).powi(2) + (m.base.position[2] - 0.5).powi(2)).sqrt();
            assert!((20.0..=45.0).contains(&d), "{:?} à {d}", m.kind);
            if m.zombie_rider {
                assert!(m.natural.is_none());
                assert!(m
                    .state
                    .vehicle
                    .and_then(|id| mobs.get(id))
                    .is_some_and(|horse| horse.kind == MobKind::ZombieHorse
                        && horse.natural == Some(SpawnPlace::Surface)));
            } else {
                assert!(
                    m.kind.is_hostile() || m.kind == MobKind::ZombieHorse,
                    "{:?}",
                    m.kind
                );
                assert_eq!(m.natural, Some(SpawnPlace::Surface));
            }
        }
        // Plafond de surface des monstres : 8 dans la zone de 9 × 9 chunks autour de chaque tentative.
        let counted = spawned
            .iter()
            .filter(|m| rules::for_entity(m.kind.actor_type()).is_some())
            .count();
        assert!(counted <= 8 * 4, "{counted}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
