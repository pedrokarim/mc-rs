//! Avant-postes de pillards (`PillagerOutpostFeature`, `PillagerOutpostStart` et `PillagerOutpostPiece` de
//! BDS 1.26.52.3, Linux : test du chunk 0x4e83110, départ 0x4e83390, `postProcess` du départ 0x4e84280,
//! `postProcess` de la pièce 0x4e84ce0, blocs de données 0x4e85170 ; pose commune
//! `TemplateStructurePiece::postProcess` 0xd37f3a0).
//!
//! Départ, tiré dans le générateur du test de la grille (région de l'avant-poste, après ses quatre tirages) :
//! rotation `r(4)`, tour (`watchtower`) et tour envahie de végétation (`watchtower_overgrown`, intégrité 0,05)
//! au coin du chunk ; puis quatre emplacements autour de la tour (`r(8)` en x puis en z, décalés de +12 ou
//! -20), chacun gardé si `nextFloat < 0,9`, avec sa rotation `r(4)` et l'un des sept décors `r(7)`.
//!
//! Hauteur d'une pièce, lue une fois sur la carte des hauteurs en cinq points de son emprise (centre et milieu
//! des quatre bords) : la tour se pose à la moyenne du plus bas et du plus haut point, ou 4 blocs sous le plus
//! haut si l'écart dépasse 8 ; un décor se pose à la hauteur du centre, sauf si l'écart dépasse 8 ou qu'un
//! liquide occupe l'un des cinq points juste sous sa hauteur provisoire : il n'est alors pas posé. Cette
//! hauteur provisoire, bas de la boîte posé par le constructeur de la pièce (0x4e84580), est le niveau de la
//! mer de la dimension (champ 0xac, qui borne aussi le plus bas des cinq points) : un décor au-dessus d'un
//! fleuve ou de la mer n'est pas posé.
//!
//! Après les pièces, le départ prolonge vers le bas chaque bloc de la couche inférieure de chaque pièce, à
//! travers l'air et les liquides : le bloc lui-même s'il est plein, sinon de la pierre (`cobblestone`, bloc 0xf71bea0 de BDS : sous une liane de la tour, BDS pose cette
//! pierre).
//!
//! Relevé sur BDS 1.26.66 (graine 4817747595384169343) : rotation, origine et gabarit de chaque pièce des trois
//! avant-postes des chunks (-52, -61), (-135, -61) et (-70, -128) (voir les tests).

use super::canvas::Canvas;
use super::ocean_ruin::{
    footprint, heightmap, place_with_integrity, touches_chunk, TemplatePlacement,
};
use super::piece::is_liquid;
use super::place::fill_loot;
use super::place::world_pos;
use super::placement::GridStructure;
use super::template::{self, Rotation, Template};
use crate::block::physics;
use crate::block_entities::BlockEntityKind;
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::SEA_LEVEL;

/// Chunks au plus entre le chunk de départ et une case d'un avant-poste (décors compris).
pub(super) const REACH: i32 = 3;

/// Décors autour de la tour, dans l'ordre de la table de BDS (0xef8e5b8).
const FEATURES: [&str; 7] = [
    "pillageroutpost/feature_cage1",
    "pillageroutpost/feature_cage2",
    "pillageroutpost/feature_cage_with_allays",
    "pillageroutpost/feature_logs",
    "pillageroutpost/feature_targets",
    "pillageroutpost/feature_tent1",
    "pillageroutpost/feature_tent2",
];

/// Probabilité de garder un emplacement de décor (0x11983f4).
const FEATURE_CHANCE: f32 = 0.9;
/// Intégrité de la tour envahie de végétation (0x1198844).
const OVERGROWN_INTEGRITY: f32 = 0.05;
/// Écart de hauteur au-delà duquel la tour s'enfonce et le décor n'est pas posé.
const MAX_SPREAD: i32 = 8;
/// Plus bas y prolongé par les fondations : la boucle de BDS s'arrête quand la case du dessus est à y = 2.
const FOUNDATION_FLOOR: i32 = 2;

/// Pièce d'un avant-poste.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct OutpostPiece {
    /// Gabarit, `pillageroutpost/...`.
    pub template: &'static str,
    pub x: i32,
    pub z: i32,
    pub rot: Rotation,
    pub integrity: f32,
    /// Décor (drapeau 0x1a1 de la pièce) : hauteur et test de liquide différents de la tour.
    pub feature: bool,
}

/// Générateur du départ de l'avant-poste du chunk `(cx, cz)` : celui du test de sa région.
fn start_random(seed: u64, cx: i32, cz: i32) -> BedrockRandom {
    let spread = GridStructure::PillagerOutpost.spread();
    spread
        .bedrock_candidate_random(seed, spread.region_of(cx), spread.region_of(cz))
        .1
}

/// Pièces de l'avant-poste du chunk `(cx, cz)` tirées dans `rng` (0x4e83390).
fn start_pieces(rng: &mut BedrockRandom, cx: i32, cz: i32) -> Vec<OutpostPiece> {
    let rot = Rotation::from_quarters(rng.next_int(4) as usize);
    let (x, z) = (cx * 16, cz * 16);
    let tower = |template, integrity| OutpostPiece {
        template,
        x,
        z,
        rot,
        integrity,
        feature: false,
    };
    let mut pieces = vec![
        tower("pillageroutpost/watchtower", 1.0),
        tower("pillageroutpost/watchtower_overgrown", OVERGROWN_INTEGRITY),
    ];

    // Coin bas de la tour (emprise fixe de 16 × 16 tournée), décalé de 8.
    let (ex, ez) = rot.apply(15, 15);
    let (base_x, base_z) = (x.min(x + ex) + 8, z.min(z + ez) + 8);
    let mut spots = Vec::with_capacity(4);
    for (dx, dz) in [(12, 12), (-20, 12), (12, -20), (-20, -20)] {
        let sx = rng.next_int(8) + dx;
        spots.push((sx, rng.next_int(8) + dz));
    }
    for (sx, sz) in spots {
        if rng.next_float() >= FEATURE_CHANCE {
            continue;
        }
        let rot = Rotation::from_quarters(rng.next_int(4) as usize);
        pieces.push(OutpostPiece {
            template: FEATURES[rng.next_int(7) as usize],
            x: sx + base_x,
            z: sz + base_z,
            rot,
            integrity: 1.0,
            feature: true,
        });
    }
    pieces
}

/// Pose dans le `canvas` la part des avant-postes `starts` (chunks de départ acceptés par la grille et le
/// biome) qui tombe dans son chunk.
///
/// shortcut: avec plusieurs avant-postes sur le chunk, l'ordre de la table de départs de BDS n'est pas
/// reproduit (même limite que les ruines sous-marines), à reprendre si deux avant-postes voisins sont relevés.
pub(super) fn build(canvas: &mut Canvas, seeds: &ChunkSeeds, starts: &[(i32, i32)]) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let chunk_seed = seeds.at(cx, cz);
    let mut rng = BedrockRandom::new(chunk_seed);
    for &(sx, sz) in starts {
        let mut start_rng = start_random(canvas.seed, sx, sz);
        let mut placed = Vec::new();
        for piece in start_pieces(&mut start_rng, sx, sz) {
            let Some(tpl) = template::get(piece.template) else {
                continue;
            };
            let area = footprint(&tpl, piece.x, piece.z, piece.rot);
            let y = if touches_chunk(area, cx, cz) {
                post_process(canvas, &piece, &tpl, chunk_seed, &mut rng)
            } else {
                None
            };
            placed.push((area, y.unwrap_or(SEA_LEVEL)));
        }
        for (area, y) in placed {
            foundation(canvas, area, y);
        }
    }
}

/// Hauteur de la pièce (0x4e84ce0), `None` pour un décor qui n'est pas posé.
fn piece_y(canvas: &mut Canvas, piece: &OutpostPiece, tpl: &Template) -> Option<i32> {
    let (x0, x1, z0, z1) = footprint(tpl, piece.x, piece.z, piece.rot);
    let (hx, hz) = ((x1 - x0 + 1) >> 1, (z1 - z0 + 1) >> 1);
    let (mx, mz) = (x0 + hx, z0 + hz);
    // Centre, puis bords est, sud, ouest et nord, dans l'ordre de BDS.
    let points = [(mx, mz), (mx + hx, mz), (mx, mz + hz), (x0, mz), (mx, z0)];
    let heights = points.map(|(x, z)| heightmap(canvas, x, z));
    let high = *heights.iter().max().unwrap();
    let low = (*heights.iter().min().unwrap()).max(SEA_LEVEL);
    if piece.feature {
        // Hors du chunk, l'eau est déduite du terrain : sous le niveau de la mer, au-dessus du sol.
        // shortcut: sans les aquifères ni les grottes des chunks voisins, à reprendre si un décor posé par
        // mc-rs au bord de l'eau manque chez BDS (ou l'inverse).
        let below = SEA_LEVEL - 1;
        let liquid = points.iter().any(|&(x, z)| match canvas.get(x, below, z) {
            Some(b) => is_liquid(b),
            None => canvas.above_top_solid(x, z) <= below,
        });
        if liquid || high - low > MAX_SPREAD {
            return None;
        }
        return Some(heights[0]);
    }
    Some(if high - low <= MAX_SPREAD {
        (low + high) / 2
    } else {
        high - 4
    })
}

/// `postProcess` d'une pièce dans le chunk du `canvas` ; rend la hauteur de la pièce, `None` si elle n'est
/// pas posée.
fn post_process(
    canvas: &mut Canvas,
    piece: &OutpostPiece,
    tpl: &Template,
    chunk_seed: u32,
    rng: &mut BedrockRandom,
) -> Option<i32> {
    let y = piece_y(canvas, piece, tpl)?;
    let origin = (piece.x, y, piece.z);
    // shortcut: un coffre de la tour envahie (gardé une fois sur vingt) remplace celui de la tour avec une
    // block entity vide ; BDS garde peut-être la table de butin déjà posée, à reprendre si un tel coffre est
    // relevé.
    let placement = TemplatePlacement {
        origin,
        rot: piece.rot,
        integrity: piece.integrity,
        ignore_air: false,
    };
    place_with_integrity(canvas, tpl, &placement, chunk_seed, rng);
    for m in &tpl.markers {
        let (x, my, z) = world_pos(origin, piece.rot, m.pos);
        if canvas.get(x, my, z).is_none() {
            continue;
        }
        data_marker(canvas, &m.metadata, (x, my, z), rng);
    }
    Some(y)
}

/// Bloc de données (0x4f85170) : les créatures gardent la case du bloc, vidé, et apparaissent à son coin
/// (`postProcessMobsAt`, 0x4f85720) : golem de fer de la cage (`cage`), pillard (`pillager`), capitaine
/// (`captain`, événement `minecraft:spawn_as_illager_captain`), `nextInt(3) + 1` allays (`Group of Allays`,
/// champ 0x1a4 de la pièce, 3).
fn data_marker(
    canvas: &mut Canvas,
    metadata: &str,
    (x, y, z): (i32, i32, i32),
    rng: &mut BedrockRandom,
) {
    let corner = super::woodland_mansion::corner;
    if metadata.starts_with("cage") {
        canvas.set(x, y, z, BLOCKS.air);
        canvas.add_mob("minecraft:iron_golem", None, corner(x, y, z));
    } else if metadata.starts_with("pillager") {
        canvas.set(x, y, z, BLOCKS.air);
        canvas.add_mob("minecraft:pillager", None, corner(x, y, z));
    } else if metadata.starts_with("captain") {
        canvas.set(x, y, z, BLOCKS.air);
        let event = Some("minecraft:spawn_as_illager_captain");
        canvas.add_mob("minecraft:pillager", event, corner(x, y, z));
    } else if metadata.starts_with("Group of Allays") {
        canvas.set(x, y, z, BLOCKS.air);
        for _ in 0..=rng.next_int(3) {
            canvas.add_mob("minecraft:allay", None, corner(x, y, z));
        }
    }
    if !metadata.starts_with("topChest") {
        return;
    }
    // Le coffre est déjà posé par le gabarit, juste dessous : BDS ne fait que lui donner sa table de butin.
    let Some(be) = canvas
        .block_entities
        .iter_mut()
        .find(|b| b.position == [x, y - 1, z] && b.kind == BlockEntityKind::Chest)
    else {
        return;
    };
    fill_loot(
        be,
        "loot_tables/chests/pillager_outpost.json",
        rng.next_int_unbounded() as u32,
    );
}

/// Fondations sous la couche inférieure de la pièce d'emprise `area`, posée à la hauteur `y` (0x4e84280).
///
/// shortcut: BDS saute aussi les blocs qui portent le drapeau 0x20 de leurs propriétés (non identifié) ; mc-rs
/// ne saute que l'air, à reprendre si une colonne de fondation de trop apparaît sous un bloc non plein.
///
/// shortcut: le bloc prolongé tel quel est celui dont l'octet 0x71 de l'état est levé (le même que teste le
/// rail des mines) ; mc-rs le rend par « cube plein », qui donne la pierre relevée sur BDS sous les barrières
/// et les lianes (« a une collision » y prolongeait les barrières), à reprendre si un autre bloc non plein se
/// prolonge chez BDS.
fn foundation(canvas: &mut Canvas, (x0, x1, z0, z1): (i32, i32, i32, i32), y: i32) {
    let cobblestone = BLOCKS.get("minecraft:cobblestone");
    for x in x0..=x1 {
        for z in z0..=z1 {
            let Some(top) = canvas.get(x, y, z) else {
                continue;
            };
            if top == BLOCKS.air {
                continue;
            }
            let fill = if physics::is_full_cube(top) {
                top
            } else {
                cobblestone
            };
            let mut below = y - 1;
            while below + 1 > FOUNDATION_FLOOR {
                match canvas.get(x, below, z) {
                    Some(b) if b == BLOCKS.air || is_liquid(b) => canvas.set(x, below, z, fill),
                    _ => break,
                }
                below -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// Gabarit (sans le dossier), rotation (quarts de tour) et origine de chaque pièce.
    fn summary(pieces: &[OutpostPiece]) -> Vec<(&str, usize, i32, i32)> {
        pieces
            .iter()
            .map(|p| {
                let name = p.template.trim_start_matches("pillageroutpost/");
                (name, p.rot.quarters(), p.x, p.z)
            })
            .collect()
    }

    /// Pièces des trois avant-postes relevés sur BDS 1.26.66 : chaque pièce posée par BDS y est retrouvée bloc
    /// pour bloc à son origine et avec sa rotation. À (-135, -61), les deux derniers décors manquent chez BDS
    /// (non posés à cause de leur hauteur).
    #[test]
    fn starts_match_bds() {
        let tower = |rot, x, z| {
            vec![
                ("watchtower", rot, x, z),
                ("watchtower_overgrown", rot, x, z),
            ]
        };
        let cases = [
            ((-52, -61), {
                let mut v = tower(3, -832, -976);
                v.extend([
                    ("feature_cage_with_allays", 0, -812, -969),
                    ("feature_targets", 1, -809, -999),
                ]);
                v
            }),
            ((-135, -61), {
                let mut v = tower(3, -2160, -976);
                v.extend([
                    ("feature_logs", 0, -2134, -969),
                    ("feature_logs", 1, -2134, -996),
                    ("feature_tent2", 2, -2171, -999),
                ]);
                v
            }),
            ((-70, -128), {
                let mut v = tower(1, -1120, -2048);
                v.extend([
                    ("feature_cage_with_allays", 2, -1112, -2027),
                    ("feature_cage2", 3, -1146, -2021),
                    ("feature_logs", 3, -1112, -2053),
                    ("feature_logs", 2, -1141, -2060),
                ]);
                v
            }),
        ];
        for ((cx, cz), expected) in cases {
            let mut rng = start_random(SEED, cx, cz);
            assert_eq!(
                summary(&start_pieces(&mut rng, cx, cz)),
                expected,
                "avant-poste {cx},{cz}"
            );
        }
    }

    #[test]
    fn every_template_exists() {
        for name in FEATURES.iter().chain(&[
            "pillageroutpost/watchtower",
            "pillageroutpost/watchtower_overgrown",
        ]) {
            assert!(template::get(name).is_some(), "{name}");
        }
    }

    /// Le coffre de la tour est juste sous le bloc de données `topChest`.
    #[test]
    fn top_chest_sits_on_chest() {
        let tpl = template::get("pillageroutpost/watchtower").unwrap();
        let marker = tpl
            .markers
            .iter()
            .find(|m| m.metadata == "topChest")
            .unwrap();
        let (x, y, z) = marker.pos;
        let below = tpl.blocks.iter().find(|b| b.pos == (x, y - 1, z)).unwrap();
        let id = template::BLOCK_TABLE.block(below.state, Rotation::None, false);
        assert_eq!(BLOCKS.name_for(id), Some("minecraft:chest"));
    }
}
