//! Sortie des portails de l'End ouverts par la mort du dragon, relevée sur BDS 1.26.52.3 (Linux) et
//! contrôlée sur BDS 1.26.66.1.
//!
//! BDS ne cherche pas la sortie quand un joueur entre dans le portail, comme Java : la mort du dragon met
//! dans une file du `DragonFight` la paire (portail, cible) (0x4a7e020), et le tick du combat (0x4a813f0)
//! la traite dès que les zones des deux bouts sont chargées. La cible (0x5326360) part de la direction du
//! portail, à 1024 blocs du centre, recule de 16 en 16 tant que le chunk a du relief puis avance tant qu'il
//! n'en a pas. Ensuite :
//! - recherche d'un point d'arrivée (0x5327000) à ±16 blocs de la cible, sur de la pierre de l'End ; sans
//!   résultat, une petite île est posée en `(x, 75, z)` ;
//! - le portail de retour se pose 10 blocs au-dessus du bloc plein le plus haut à ±16 blocs (0x5326d80) ;
//! - `ExitPortal` du portail ouvert : le point d'arrivée le plus proche du portail de retour, un bloc
//!   au-dessus ;
//! - `ExitPortal` du portail de retour : le point d'arrivée le plus proche du portail ouvert, à ±48 blocs.
//!
//! Le joueur qui entre dans un portail arrive un bloc au-dessus de `ExitPortal`, au centre du bloc
//! (`EndGatewayBlockActor::tick`, 0x5325a30).
//!
//! À chaque chargement depuis le disque d'un portail qui a une sortie, BDS met une vérification dans la même
//! file (0x4a7ebd0, [`check_exits`]) : la sortie du portail est recherchée de nouveau si elle n'est pas un
//! endroit où se tenir, et celle du portail le plus proche de cette sortie (son portail jumeau) l'est
//! toujours, sur la pierre de l'End à ±16 blocs.

use super::block_registry::BLOCKS;
use super::chunk_cache::ChunkCache;
use super::dimension_grid::DimGrid;
use super::end_terrain::{EndTerrain, HEIGHT};
use super::worldgen::bedrock_random::BedrockRandom;
use crate::block::physics;
use crate::block_entities::{BlockEntity, BlockEntityKind};

/// Distance de départ de la cible.
const TARGET_DISTANCE: f32 = 1024.0;
/// Pas de la marche vers la cible.
const TARGET_STEP: f32 = 16.0;
/// Pas au plus, dans chaque sens.
const TARGET_STEPS: usize = 16;
/// Hauteur du départ de la recherche du bloc du dessus (`0xc9e3230` part de y = 127).
const SEARCH_TOP: i32 = 127;
/// Hauteur de la petite île posée faute de point d'arrivée.
const ISLAND_Y: i32 = 75;
/// Hauteur du portail de retour au-dessus du bloc le plus haut.
const GATEWAY_RISE: i32 = 10;

/// Résultat de l'appairage d'un portail ouvert par la mort du dragon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayPair {
    /// Centre du portail de retour.
    pub exit_gateway: [i32; 3],
    /// `ExitPortal` du portail ouvert.
    pub source_exit: [i32; 3],
    /// `ExitPortal` du portail de retour.
    pub return_exit: [i32; 3],
}

/// Cible de la sortie du portail `gateway` (0x5326360), avec `y = 0`.
pub fn target(terrain: &EndTerrain, gateway: [i32; 3]) -> [i32; 3] {
    let x = gateway[0] as f32;
    let z = gateway[2] as f32;
    let length = (z * z + (0.0 + x * x)).sqrt();
    let (dir_x, dir_z) = if length < 1.0e-4 {
        (0.0, 0.0)
    } else {
        (x / length, z / length)
    };
    let (step_x, step_z) = (dir_x * TARGET_STEP, dir_z * TARGET_STEP);
    let (mut vx, mut vz) = (dir_x * TARGET_DISTANCE, dir_z * TARGET_DISTANCE);
    let cell = |v: f32| v.floor() as i32;
    if has_terrain(terrain, cell(vx), cell(vz)) {
        for _ in 0..TARGET_STEPS {
            vx -= step_x;
            vz -= step_z;
            if !has_terrain(terrain, cell(vx), cell(vz)) {
                break;
            }
        }
    }
    if !has_terrain(terrain, cell(vx), cell(vz)) {
        for _ in 0..TARGET_STEPS {
            vx += step_x;
            vz += step_z;
            if has_terrain(terrain, cell(vx), cell(vz)) {
                break;
            }
        }
    }
    [cell(vx), 0, cell(vz)]
}

/// Vrai si le relief seul (sans piliers ni décoration) du chunk du bloc `(x, z)` monte au-dessus de y = 0
/// (0x5326b30 : hauteur maximale de la carte des hauteurs du générateur, moins 1, non nulle).
fn has_terrain(terrain: &EndTerrain, x: i32, z: i32) -> bool {
    let (chunk_x, chunk_z) = (x >> 4, z >> 4);
    let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
    let mut grid = DimGrid::new(base_x, base_z, 0, HEIGHT);
    terrain.fill(&mut grid, chunk_x, chunk_z);
    (0..16).any(|dx| {
        (0..16).any(|dz| {
            (1..HEIGHT).any(|y| grid.get_world(base_x + dx, y, base_z + dz) != BLOCKS.air)
        })
    })
}

/// Matériau qui bloque le mouvement (octets 1 et 3 du matériau dans BDS) ; pour les blocs de l'End, le
/// matériau solide relevé sur BDS.
fn solid(block: u32) -> bool {
    physics::is_material_solid(block)
}

/// Bloc plein : matériau solide et cube complet (drapeau `0x40000` du bloc dans BDS).
fn full(block: u32) -> bool {
    solid(block) && physics::is_full_cube(block)
}

/// Bedrock, quel que soit son état (BDS compare le bloc, pas l'état ; les portails posent du bedrock
/// `infiniburn_bit`).
fn is_bedrock(block: u32) -> bool {
    crate::player::blocks::is(block, "minecraft:bedrock")
}

/// Premier bloc solide sous le premier air de la colonne, en partant de `y` (0xc9e3230).
fn top_solid(cache: &mut ChunkCache, x: i32, y: i32, z: i32) -> Option<i32> {
    let mut y = y.min(SEARCH_TOP);
    loop {
        if y < 0 {
            return None;
        }
        let air = cache.get_block(x, y, z) == BLOCKS.air;
        y -= 1;
        if air {
            break;
        }
    }
    while y >= 0 {
        if solid(cache.get_block(x, y, z)) {
            return Some(y);
        }
        y -= 1;
    }
    None
}

/// Point d'arrivée le plus proche de `pos` sur le carré de ±16 `radius` blocs (0x5327000, sans le repli
/// des anciens mondes) : un bloc du dessus solide sous deux blocs non pleins, de la pierre de l'End si
/// `end_stone_only`. Les points entourés de huit blocs non vides, sans liquide au-dessus, passent devant
/// les autres. La colonne d'un portail (bedrock au sommet, portail deux blocs plus bas) compte pour le sol
/// sous le portail, quel qu'il soit.
pub fn spawn_search(
    cache: &mut ChunkCache,
    pos: [i32; 3],
    end_stone_only: bool,
    radius: i32,
) -> Option<[i32; 3]> {
    nearest_spawn(cache, pos, end_stone_only, radius)
}

/// [`spawn_search`] avec le repli de 0x5327000 : sans aucun point, le dessus de la première pile de blocs
/// pleins au-dessus de `pos` dans sa colonne, ou `pos`.
fn spawn_search_or_column(cache: &mut ChunkCache, pos: [i32; 3]) -> [i32; 3] {
    if let Some(p) = nearest_spawn(cache, pos, true, 1) {
        return p;
    }
    let [x, _, z] = pos;
    let Some(start) = (pos[1].max(0)..HEIGHT).find(|&y| full(cache.get_block(x, y, z))) else {
        return pos;
    };
    (start..HEIGHT)
        .find(|&y| cache.get_block(x, y, z) == BLOCKS.air)
        .map_or(pos, |y| [x, y - 1, z])
}

fn nearest_spawn(
    cache: &mut ChunkCache,
    pos: [i32; 3],
    end_stone_only: bool,
    radius: i32,
) -> Option<[i32; 3]> {
    let gateway = BLOCKS.get("minecraft:end_gateway");
    let end_stone = BLOCKS.get("minecraft:end_stone");
    let reach = radius * 16;
    let mut best: Option<(i64, [i32; 3])> = None;
    let mut preferred: Option<(i64, [i32; 3])> = None;
    for x in pos[0] - reach..=pos[0] + reach {
        for z in pos[2] - reach..=pos[2] + reach {
            let Some(mut y) = top_solid(cache, x, SEARCH_TOP, z) else {
                continue;
            };
            let block = cache.get_block(x, y, z);
            let mut scored = false;
            if is_bedrock(block) && cache.get_block(x, y - 2, z) == gateway {
                let Some(ground) = top_solid(cache, x, y - 2, z) else {
                    continue;
                };
                y = ground;
                if full(cache.get_block(x, y + 1, z)) || full(cache.get_block(x, y + 2, z)) {
                    continue;
                }
                scored = true;
            } else if !end_stone_only {
                if is_bedrock(block)
                    || full(cache.get_block(x, y + 1, z))
                    || full(cache.get_block(x, y + 2, z))
                {
                    continue;
                }
                let d = distance(pos, [x, y, z]);
                keep(&mut best, d, [x, y, z]);
                continue;
            } else if block == end_stone {
                scored = true;
            }
            if !scored {
                continue;
            }
            let above_liquid = crate::player::blocks::is_liquid(cache.get_block(x, y + 1, z));
            let open = above_liquid
                || [
                    (1, 0),
                    (-1, 0),
                    (0, -1),
                    (0, 1),
                    (1, -1),
                    (1, 1),
                    (-1, -1),
                    (-1, 1),
                ]
                .iter()
                .any(|&(dx, dz)| cache.get_block(x + dx, y, z + dz) == BLOCKS.air);
            let d = distance(pos, [x, y, z]);
            keep(&mut best, d, [x, y, z]);
            if !open {
                keep(&mut preferred, d, [x, y, z]);
            }
        }
    }
    preferred.or(best).map(|(_, p)| p)
}

/// Carré de la distance entre les centres des blocs (exact en `f32` dans BDS à ces distances).
fn distance(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3)
        .map(|i| (b[i] - a[i]) as i64 * (b[i] - a[i]) as i64)
        .sum()
}

/// Garde le premier point à la plus petite distance.
fn keep(slot: &mut Option<(i64, [i32; 3])>, d: i64, p: [i32; 3]) {
    if slot.is_none_or(|(best, _)| d < best) {
        *slot = Some((d, p));
    }
}

/// Bloc plein le plus haut sur le carré de ±`radius` autour de `pos` (0x5326d80, `findTallestBlock` de
/// Java) : x puis z, le premier gagne à hauteur égale ; sans `allow_bedrock`, ni la colonne centrale ni le
/// bedrock. `pos` si rien n'est trouvé.
pub fn tallest_block(
    cache: &mut ChunkCache,
    pos: [i32; 3],
    radius: i32,
    allow_bedrock: bool,
) -> [i32; 3] {
    let mut found: Option<[i32; 3]> = None;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if !allow_bedrock && dx == 0 && dz == 0 {
                continue;
            }
            let (x, z) = (pos[0] + dx, pos[2] + dz);
            let floor = found.map_or(0, |p| p[1]);
            let mut y = HEIGHT - 1;
            while y > floor {
                let block = cache.get_block(x, y, z);
                if full(block) && (allow_bedrock || !is_bedrock(block)) {
                    found = Some([x, y, z]);
                    break;
                }
                y -= 1;
            }
        }
    }
    found.filter(|p| *p != [0, 0, 0]).unwrap_or(pos)
}

/// Graine de la petite île posée faute de point d'arrivée (0x4a7ea80) : `hash_combine` de Boost sur x, y et
/// z, les deux premiers mélanges sur 64 bits.
fn island_seed([x, y, z]: [i32; 3]) -> u32 {
    const GOLDEN: u64 = 0x9e37_79b9;
    let a = (x as i64 as u64).wrapping_add(GOLDEN);
    let b = a
        ^ (y as i64 as u64)
            .wrapping_add(a << 6)
            .wrapping_add(a >> 2)
            .wrapping_add(GOLDEN);
    (b as u32)
        ^ (z as u32)
            .wrapping_add(GOLDEN as u32)
            .wrapping_add((b as u32) << 6)
            .wrapping_add((b >> 2) as u32)
}

/// Appaire le portail `gateway`, déjà posé : petite île si besoin, portail de retour, et les deux
/// `ExitPortal`. Les blocs posés sont ajoutés à `placed`.
pub fn pair(
    cache: &mut ChunkCache,
    terrain: &EndTerrain,
    gateway: [i32; 3],
    placed: &mut Vec<([i32; 3], u32)>,
) -> GatewayPair {
    let goal = target(terrain, gateway);
    let arrival = match spawn_search(cache, goal, true, 1) {
        Some(p) => p,
        None => {
            let center = [goal[0], ISLAND_Y, goal[2]];
            let mut random = BedrockRandom::new(island_seed(center));
            let end_stone = BLOCKS.get("minecraft:end_stone");
            let island: Vec<_> = super::end_decorate::end_island_positions(center, &mut random)
                .into_iter()
                .map(|p| (p, end_stone))
                .collect();
            place(cache, &island);
            placed.extend(island);
            center
        }
    };
    let top = tallest_block(cache, arrival, 16, true);
    let exit_gateway = [top[0], top[1] + GATEWAY_RISE, top[2]];
    let blocks = super::end_decorate::gateway_blocks(exit_gateway);
    place(cache, &blocks);
    placed.extend(blocks);
    // BDS passe ce point à `findTallestBlock` sur la zone chargée autour du portail ouvert, qui ne contient
    // pas les chunks de la cible : rien n'y est trouvé et le point revient tel quel.
    let landing = spawn_search(cache, exit_gateway, false, 1).unwrap_or([0, 0, 0]);
    let source_exit = [landing[0], landing[1] + 1, landing[2]];
    let return_exit = spawn_search(cache, gateway, false, 3).unwrap_or([0, 0, 0]);
    GatewayPair {
        exit_gateway,
        source_exit,
        return_exit,
    }
}

/// Vrai si l'on peut se tenir en `pos` : deux blocs non pleins sur un bloc plein (0x4a7ebd0 ; le drapeau
/// `0x400` des blocs, testé aussi par BDS, n'est pas repris).
fn standable(cache: &mut ChunkCache, [x, y, z]: [i32; 3]) -> bool {
    !full(cache.get_block(x, y, z))
        && !full(cache.get_block(x, y + 1, z))
        && full(cache.get_block(x, y - 1, z))
}

/// Nouvelle sortie d'un portail dont la sortie `exit` n'est pas un endroit où se tenir : le point d'arrivée
/// sur la pierre de l'End à ±16 blocs, après une petite île posée en `exit` s'il n'y en a aucun.
fn search_again(cache: &mut ChunkCache, exit: [i32; 3]) -> [i32; 3] {
    if let Some(p) = nearest_spawn(cache, exit, true, 1) {
        return p;
    }
    let mut random = BedrockRandom::new(island_seed(exit));
    let end_stone = BLOCKS.get("minecraft:end_stone");
    for p in super::end_decorate::end_island_positions(exit, &mut random) {
        cache.set_block(p[0], p[1], p[2], end_stone);
    }
    spawn_search_or_column(cache, exit)
}

/// Portail (block entity `EndGateway`) le plus proche de `pos`, centres des blocs, à ±32 blocs sur chaque
/// axe.
fn nearest_gateway(cache: &mut ChunkCache, pos: [i32; 3]) -> Option<[i32; 3]> {
    const BOX: i32 = 32;
    let mut chunks = Vec::new();
    for cx in (pos[0] - BOX) >> 4..=(pos[0] + BOX) >> 4 {
        for cz in (pos[2] - BOX) >> 4..=(pos[2] + BOX) >> 4 {
            cache.get_block(cx * 16, 0, cz * 16);
            chunks.push((cx, cz));
        }
    }
    cache
        .block_entity_positions(&chunks, &[BlockEntityKind::EndGateway])
        .into_iter()
        .filter(|g| (0..3).all(|i| (g[i] - pos[i]).abs() <= BOX))
        .min_by_key(|g| distance(pos, *g))
}

/// Vérification de BDS au chargement du portail `gateway` de sortie `exit` (0x4a7ebd0, appelée deux fois) ;
/// renvoie les sorties à changer, `(portail, nouvelle sortie)`, sans les écrire.
pub fn check_exits(
    cache: &mut ChunkCache,
    gateway: [i32; 3],
    exit: [i32; 3],
) -> Vec<([i32; 3], [i32; 3])> {
    let mut changes = Vec::new();
    if !standable(cache, exit) {
        changes.push((gateway, search_again(cache, exit)));
    }
    // Second appel : la position du portail n'est jamais un endroit où se tenir ; le portail le plus proche
    // de la sortie reçoit une sortie recherchée autour de la sienne.
    let twin = nearest_gateway(cache, exit);
    let twin_exit = twin.and_then(|t| cache.block_entity(t)?.exit_portal);
    if let (Some(twin), Some(twin_exit)) = (twin, twin_exit) {
        changes.push((twin, search_again(cache, twin_exit)));
    }
    changes
}

/// Pose les block entities des deux portails d'une paire. BDS recharge depuis le disque le chunk du portail
/// de retour avant qu'un joueur n'y arrive : sa vérification est mise en attente.
pub fn store_pair(cache: &mut ChunkCache, gateway: [i32; 3], pair: &GatewayPair) {
    for (position, exit, pending) in [
        (gateway, pair.source_exit, false),
        (pair.exit_gateway, pair.return_exit, true),
    ] {
        let mut be = BlockEntity::new(BlockEntityKind::EndGateway, position);
        be.exit_portal = Some(exit);
        be.exit_check_pending = pending;
        cache.set_block_entity(be);
    }
}

/// Fait les vérifications en attente des portails à moins de `radius` chunks du chunk `center` (les block
/// entities que BDS fait vivre autour d'un joueur).
pub fn run_pending_checks(cache: &mut ChunkCache, center: (i32, i32), radius: i32) {
    // shortcut: la correction des anciennes sorties (drapeau 0xf0 de 0x5225540 : sortie à moins de 100 blocs
    // d'un portail à moins de 300 du centre, remplacée par la cible) n'est pas reprise ; à porter si l'on
    // importe des mondes d'avant cette correction.
    let mut chunks = Vec::new();
    for cx in center.0 - radius..=center.0 + radius {
        for cz in center.1 - radius..=center.1 + radius {
            chunks.push((cx, cz));
        }
    }
    for gateway in cache.block_entity_positions(&chunks, &[BlockEntityKind::EndGateway]) {
        let Some(be) = cache.block_entity(gateway) else {
            continue;
        };
        let (true, Some(exit)) = (be.exit_check_pending, be.exit_portal) else {
            continue;
        };
        let mut be = be.clone();
        be.exit_check_pending = false;
        cache.set_block_entity(be);
        for (target, new_exit) in check_exits(cache, gateway, exit) {
            if let Some(mut be) = cache.block_entity(target).cloned() {
                be.exit_portal = Some(new_exit);
                cache.set_block_entity(be);
            }
        }
    }
}

fn place(cache: &mut ChunkCache, blocks: &[([i32; 3], u32)]) {
    for &(p, block) in blocks {
        cache.set_block(p[0], p[1], p[2], block);
    }
}

/// Position des pieds du joueur qui entre dans un portail de sortie `exit` : un bloc au-dessus, au centre.
pub fn arrival_feet(exit: [i32; 3]) -> [f32; 3] {
    [
        exit[0] as f32 + 0.5,
        exit[1] as f32 + 1.0,
        exit[2] as f32 + 0.5,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::end_podium;

    const SEED: u64 = 4_817_747_595_384_169_343;

    #[test]
    fn island_seed_mixes_like_boost() {
        // hash_combine(hash_combine(hash_combine(0, 1), 2), 3), calculé à la main sur 64 puis 32 bits.
        let a: u64 = 1 + 0x9e37_79b9;
        let b = a ^ (2u64 + (a << 6) + (a >> 2) + 0x9e37_79b9);
        let c = (b as u32)
            ^ 3u32
                .wrapping_add(0x9e37_79b9)
                .wrapping_add((b as u32) << 6)
                .wrapping_add((b >> 2) as u32);
        assert_eq!(island_seed([1, 2, 3]), c);
    }

    /// Relevés sur BDS 1.26.66.1, un monde neuf par graine : portail ouvert par le premier dragon tué, puis
    /// portail de retour, sortie du premier et du second à leur création, puis après le passage d'un joueur
    /// par le portail de retour (vérification de 0x4a7ebd0), stable aux passages suivants.
    struct Sample {
        seed: u64,
        gateway: [i32; 3],
        exit_gateway: [i32; 3],
        source_exit: [i32; 3],
        return_exit: [i32; 3],
        checked_source_exit: [i32; 3],
        checked_return_exit: [i32; 3],
    }

    const SAMPLES: [Sample; 4] = [
        Sample {
            seed: SEED,
            gateway: [-29, 75, 91],
            exit_gateway: [-282, 68, 912],
            source_exit: [-282, 59, 912],
            return_exit: [-29, 56, 91],
            checked_source_exit: [-281, 58, 913],
            checked_return_exit: [-29, 56, 91],
        },
        Sample {
            seed: 12345,
            gateway: [91, 75, -29],
            exit_gateway: [992, 71, -315],
            source_exit: [992, 62, -315],
            return_exit: [96, 57, -26],
            checked_source_exit: [993, 61, -314],
            checked_return_exit: [96, 56, -27],
        },
        Sample {
            seed: 987_654_321,
            gateway: [-77, 75, 56],
            exit_gateway: [-787, 68, 543],
            source_exit: [-787, 59, 543],
            return_exit: [-77, 56, 48],
            checked_source_exit: [-788, 58, 544],
            checked_return_exit: [-77, 56, 47],
        },
        Sample {
            seed: 2_026_120_500,
            gateway: [91, 75, -29],
            exit_gateway: [1163, 68, -378],
            source_exit: [1163, 59, -378],
            return_exit: [91, 57, -29],
            checked_source_exit: [1164, 58, -379],
            checked_return_exit: [91, 57, -29],
        },
    ];

    fn exits(cache: &ChunkCache, a: [i32; 3], b: [i32; 3]) -> [Option<[i32; 3]>; 2] {
        [a, b].map(|g| cache.block_entity(g).unwrap().exit_portal)
    }

    #[test]
    fn gateways_pair_and_check_like_bds() {
        for s in &SAMPLES {
            let index = *crate::world::end_spikes::shuffled(s.seed, 20)
                .last()
                .unwrap() as i32;
            let gateway = end_podium::gateway_position(index);
            assert_eq!(gateway, s.gateway, "graine {}", s.seed);
            let terrain = EndTerrain::new(s.seed);
            let mut cache = ChunkCache::with_shared_storage(None, s.seed, "end", 2);
            end_podium::place(
                &mut cache,
                &crate::world::end_decorate::gateway_blocks(gateway),
            );
            let pair = pair(&mut cache, &terrain, gateway, &mut Vec::new());
            assert_eq!(pair.exit_gateway, s.exit_gateway, "graine {}", s.seed);
            assert_eq!(pair.source_exit, s.source_exit, "graine {}", s.seed);
            assert_eq!(pair.return_exit, s.return_exit, "graine {}", s.seed);

            store_pair(&mut cache, gateway, &pair);
            let r = pair.exit_gateway;
            let checked = [Some(s.checked_source_exit), Some(s.checked_return_exit)];
            run_pending_checks(&mut cache, (r[0] >> 4, r[2] >> 4), 4);
            assert_eq!(exits(&cache, gateway, r), checked, "graine {}", s.seed);
            // Rechargement des deux portails : les sorties ne bougent plus.
            for g in [gateway, r] {
                let mut be = cache.block_entity(g).cloned().unwrap();
                be.exit_check_pending = true;
                cache.set_block_entity(be);
                run_pending_checks(&mut cache, (g[0] >> 4, g[2] >> 4), 4);
                assert_eq!(exits(&cache, gateway, r), checked, "graine {}", s.seed);
            }
        }
        assert_eq!(arrival_feet([-281, 58, 913]), [-280.5, 59.0, 913.5]);
    }
}
