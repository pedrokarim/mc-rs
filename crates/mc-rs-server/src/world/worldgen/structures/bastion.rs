//! Vestiges de bastion du Nether (`NetherFortressFeature` pour le placement, départ 0x4f3ee00 puis 0xd3ac6c0,
//! pièce de vtable 0xf462618, BDS 1.26.52.3, Linux, adresses de l'image).
//!
//! Placement : la grille des forteresses ([`crate::world::nether_fortress`]), quand le tirage `nextInt(6)` de
//! la région vaut 2 ou plus et que le coin du chunk de départ n'est pas dans un delta de basalte.
//! `/locate structure bastion_remnant` rend le centre du chunk de départ du premier bastion trouvé en anneaux
//! de régions autour de celle de l'origine (x croissant, puis z croissant dans un anneau), et non le plus
//! proche. Relevé : les 49 réponses de BDS 1.26.66.1 depuis le centre des régions -3 à 3 ; les six départs que
//! BDS ne rend jamais sont tous dans un delta de basalte.
//!
//! Départ, tiré dans le générateur du test de la région, qui continue : rotation `r(4)`, puis un des quatre
//! pools de départ par `r(4)` (pont, salle du trésor, étable des hoglins, logements), puis un élément du pool.
//! Les pièces sont assemblées par [`super::jigsaw_placement`] depuis `(16 cx, 0, 16 cz)`, sans bloc puzzle
//! d'ancrage, jusqu'à une profondeur de 15 et dans 80 blocs autour du centre. La hauteur d'une pièce vaut le
//! niveau de la mer du Nether plus un (vtable + 0x70, 0xd3aca80), 33.
//!
//! Pools, éléments et listes de processeurs : inscrits en dur dans BDS, relevés dans
//! `data/structures/pools/bastion.json`. Les créatures (piglins, brutes, hoglins) sont des gabarits
//! `.mcstructure` d'une entité, raccordés comme les autres pièces.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::canvas::{Canvas, StructureMob};
use super::jigsaw::{self, BoundingBox, JigsawData, Piece};
use super::jigsaw_placement;
use super::template::{self, Rotation};
use crate::block_entities::BlockEntity;
use crate::world::dimension_grid::DimGrid;
use crate::world::nether_fortress;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Pools de départ, dans l'ordre du tirage (0xd3ac6c0).
const START_POOLS: [&str; 4] = [
    "minecraft:bastion/bridge/start",
    "minecraft:bastion/treasure/starters",
    "minecraft:bastion/hoglin_stable/origin",
    "minecraft:bastion/units/air_base",
];
/// Profondeur maximale de l'assemblage (0xd3ac6c0).
const MAX_DEPTH: i32 = 15;
/// Distance au centre de la pièce de départ (0xd3ac6c0).
const MAX_DISTANCE: i32 = 80;
/// Hauteur d'une pièce : niveau de la mer du Nether (32) plus un (0xd3aca80).
const PIECE_HEIGHT: i32 = 33;
/// Anneaux de régions parcourus par `/locate`.
const LOCATE_MAX_RING: i32 = 8;
/// Biome refusé au coin du chunk de départ.
const BASALT_DELTAS: u32 = crate::world::nether_biomes::BASALT_DELTAS;
/// Chunks au plus entre le chunk de départ et une pièce : 80 blocs autour du centre de la pièce de départ, qui
/// est à moins de 32 blocs du coin du chunk.
const REACH: i32 = 7;

/// Pools des bastions (`data/structures/pools/bastion.json`).
static DATA: LazyLock<JigsawData> = LazyLock::new(|| {
    JigsawData::parse(template::data_file("pools/bastion.json").expect("pools des bastions"))
});

/// Pièces d'un bastion et leur emprise totale.
struct Bastion {
    pieces: Vec<Piece>,
    bounds: BoundingBox,
}

/// Chunk de départ et générateur du bastion de la région `(rx, rz)`, s'il y en a un.
///
/// shortcut: biome lu au coin du chunk de départ, position déduite des réponses de `/locate` de BDS et non lue
/// dans le code de BDS, à reprendre si un bastion manque ou est en trop au bord d'un delta de basalte.
fn start(seed: u64, rx: i32, rz: i32) -> Option<((i32, i32), BedrockRandom)> {
    nether_fortress::bastion_start(seed, rx, rz).filter(|&((cx, cz), _)| {
        crate::world::nether_generator::chunk_biomes(seed, cx, cz)[0] != BASALT_DELTAS
    })
}

/// Assemble le bastion de la région `(rx, rz)`, s'il y en a un.
fn assemble(seed: u64, rx: i32, rz: i32) -> Option<Bastion> {
    let ((cx, cz), mut rng) = start(seed, rx, rz)?;
    let rot = Rotation::from_quarters(rng.next_int(4) as usize);
    let data = &*DATA;
    let pool = data.pool(START_POOLS[rng.next_int(START_POOLS.len() as i32) as usize])?;
    let start = pool.elements[rng.next_int(pool.elements.len() as i32) as usize].clone();
    let pieces = jigsaw_placement::assemble(
        data,
        start,
        (cx * 16, 0, cz * 16),
        rot,
        &jigsaw_placement::Limits {
            anchor: "",
            max_depth: MAX_DEPTH,
            distance: MAX_DISTANCE,
        },
        &mut rng,
        |_, _| PIECE_HEIGHT,
    );
    let mut bounds = pieces[0].bb;
    for p in &pieces[1..] {
        bounds.x0 = bounds.x0.min(p.bb.x0);
        bounds.y0 = bounds.y0.min(p.bb.y0);
        bounds.z0 = bounds.z0.min(p.bb.z0);
        bounds.x1 = bounds.x1.max(p.bb.x1);
        bounds.y1 = bounds.y1.max(p.bb.y1);
        bounds.z1 = bounds.z1.max(p.bb.z1);
    }
    Some(Bastion { pieces, bounds })
}

type LayoutCache = HashMap<(u64, i32, i32), Option<Arc<Bastion>>>;
/// Bastions déjà assemblés : chaque chunk d'un bastion rejoue sa pose, l'assemblage ne se fait qu'une fois.
static LAYOUTS: LazyLock<Mutex<LayoutCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Bastions gardés au plus en mémoire.
const LAYOUT_CAPACITY: usize = 64;

/// Bastion de la région `(rx, rz)`, assemblé au premier appel.
fn layout(seed: u64, rx: i32, rz: i32) -> Option<Arc<Bastion>> {
    if let Some(b) = LAYOUTS.lock().unwrap().get(&(seed, rx, rz)) {
        return b.clone();
    }
    let bastion = assemble(seed, rx, rz).map(Arc::new);
    let mut cache = LAYOUTS.lock().unwrap();
    if cache.len() >= LAYOUT_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, rx, rz), bastion.clone());
    bastion
}

/// Pose dans `grid` (chunk `(cx, cz)` du Nether) la part des bastions qui le touchent ; rend leurs coffres, leur
/// générateur de cubes de magma et leurs créatures. Appelé avant la décoration, comme les forteresses.
pub(crate) fn place_in_chunk(
    grid: &mut DimGrid,
    cx: i32,
    cz: i32,
    seed: u64,
    block_entities: &mut Vec<BlockEntity>,
    mobs: &mut Vec<StructureMob>,
) {
    let (cells, min_y, height) = grid.cells_mut();
    let mut canvas = Canvas::nether(cells, seed, cx, cz, min_y, height);
    let chunk_seed = ChunkSeeds::new(seed).at(cx, cz);
    let regions =
        |c: i32| nether_fortress::region_of(c - REACH)..=nether_fortress::region_of(c + REACH);
    for rx in regions(cx) {
        for rz in regions(cz) {
            let Some(bastion) = layout(seed, rx, rz) else {
                continue;
            };
            if !bastion.bounds.touches_chunk(cx, cz) {
                continue;
            }
            // Un générateur par structure, semé par la graine du chunk (0xc970f80).
            let mut rng = BedrockRandom::new(chunk_seed);
            for piece in bastion.pieces.iter().filter(|p| p.bb.touches_chunk(cx, cz)) {
                jigsaw::place_element(&mut canvas, &DATA, piece, chunk_seed, &mut rng);
            }
        }
    }
    canvas.finish_shapes();
    block_entities.append(&mut canvas.block_entities);
    mobs.append(&mut canvas.mobs);
}

/// `/locate structure bastion_remnant` : centre du chunk de départ du premier bastion des anneaux de régions.
pub fn locate(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    let (orx, orz) = (
        nether_fortress::region_of(x >> 4),
        nether_fortress::region_of(z >> 4),
    );
    for ring in 0..=LOCATE_MAX_RING {
        for rx in orx - ring..=orx + ring {
            for rz in orz - ring..=orz + ring {
                if (rx - orx).abs() != ring && (rz - orz).abs() != ring {
                    continue;
                }
                if let Some(((cx, cz), _)) = start(seed, rx, rz) {
                    return Some((cx * 16 + 8, cz * 16 + 8));
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::jigsaw::ElementKind;
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    #[test]
    fn bastion_pools_load() {
        let data = &*DATA;
        for pool in START_POOLS {
            assert!(data.pool(pool).is_some(), "{pool}");
        }
        // Poids en doublons : 1, 4, 4, 1 pour les piglins.
        assert_eq!(
            data.pool("minecraft:bastion/mobs/piglin")
                .unwrap()
                .elements
                .len(),
            10
        );
        // Deux gabarits que BDS nomme sans les livrer (petites étables 4).
        let mut missing: Vec<&str> = data
            .pools
            .values()
            .flat_map(|p| &p.elements)
            .filter(|e| matches!(e.kind, ElementKind::Missing))
            .map(|e| e.name.as_str())
            .collect();
        missing.sort();
        missing.dedup();
        assert_eq!(
            missing,
            [
                "minecraft:bastion_hoglin_stable_small_stables_inner_4",
                "minecraft:bastion_hoglin_stable_small_stables_outer_4"
            ]
        );
    }

    #[test]
    fn mob_templates_carry_their_entity() {
        let t = template::get("minecraft:bastion/mobs/sword_piglin").unwrap();
        assert_eq!(t.size, (1, 3, 1));
        assert_eq!(t.jigsaws.len(), 1);
        assert_eq!(t.jigsaws[0].name, "minecraft:mob_connector");
        assert_eq!(t.entities.len(), 1);
        assert_eq!(t.entities[0].identifier, "minecraft:piglin");
        assert_eq!(t.entities[0].pos[1], 1.0);
    }

    /// Réponses de `/locate structure bastion_remnant` de BDS 1.26.66.1 dans le Nether, depuis le centre de
    /// chaque région `(rx, rz)` de la grille, rx et rz de -3 à 3 (ligne rx, colonne rz).
    const BDS_LOCATE: [[(i32, i32); 7]; 7] = [
        [
            (-1224, -1816),
            (-1272, -280),
            (-1272, -280),
            (-1144, 216),
            (-1208, 712),
            (-1368, 1256),
            (-1048, 1560),
        ],
        [
            (-1224, -1816),
            (-568, -584),
            (-1272, -280),
            (-1272, -280),
            (-1144, 216),
            (-664, 1208),
            (-744, 1704),
        ],
        [
            (-568, -584),
            (-168, -664),
            (-568, -584),
            (-280, 296),
            (-664, 1208),
            (-168, 1336),
            (-360, 1832),
        ],
        [
            (104, -1096),
            (8, -616),
            (200, -152),
            (8, 280),
            (40, 728),
            (-168, 1336),
            (152, 1720),
        ],
        [
            (872, -1112),
            (792, -728),
            (8, -616),
            (616, 184),
            (568, 808),
            (40, 728),
            (152, 1720),
        ],
        [
            (1128, -1176),
            (872, -1112),
            (1144, -168),
            (616, 184),
            (1208, 632),
            (1320, 1272),
            (1144, 1480),
        ],
        [
            (1208, -1864),
            (1544, -888),
            (1144, -168),
            (1752, 344),
            (1720, 632),
            (1512, 1288),
            (1848, 1544),
        ],
    ];

    #[test]
    fn locate_matches_bds_from_49_regions() {
        let mut wrong = Vec::new();
        for (a, row) in BDS_LOCATE.iter().enumerate() {
            for (b, &expected) in row.iter().enumerate() {
                let (rx, rz) = (a as i32 - 3, b as i32 - 3);
                let got = locate(SEED, rx * 480 + 240, rz * 480 + 240);
                if got != Some(expected) {
                    wrong.push(((rx, rz), got, expected));
                }
            }
        }
        assert!(wrong.is_empty(), "{} écarts : {wrong:?}", wrong.len());
    }

    /// Pièces des bastions d'une graine, pour les comparer à un relevé de BDS : `MCRS_DUMP_SEED=<seed>
    /// MCRS_BASTIONS=rx,rz;rx,rz cargo test --release -p mc-rs-server --bin mc-rs-server list_bastion_pieces --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_bastion_pieces() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        for region in std::env::var("MCRS_BASTIONS").unwrap().split(';') {
            let (rx, rz) = region.split_once(',').unwrap();
            let (rx, rz) = (rx.parse().unwrap(), rz.parse().unwrap());
            let Some(b) = layout(seed, rx, rz) else {
                println!("région {rx},{rz} : pas de bastion");
                continue;
            };
            let bb = b.bounds;
            println!(
                "région {rx},{rz} : {} pièces, boîte {} {} {} {} {} {}",
                b.pieces.len(),
                bb.x0,
                bb.y0,
                bb.z0,
                bb.x1,
                bb.y1,
                bb.z1
            );
            for p in &b.pieces {
                println!(
                    "  {} {:?} {} {} {} {} {} {}",
                    p.element.name, p.rot, p.bb.x0, p.bb.y0, p.bb.z0, p.bb.x1, p.bb.y1, p.bb.z1
                );
            }
        }
    }
}
