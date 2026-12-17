//! Ruines sous-marines (`OceanRuinFeature`, `OceanRuinStart` et `OceanRuinPieces::OceanRuinPiece` de BDS
//! 1.26.52.3, Linux : test du chunk 0x4e7d710, départ 0x4e7d890, ajout des pièces 0x4e7ecf0, `postProcess`
//! 0x4e80060, blocs de données 0x4e80ed0 ; pose commune `TemplateStructurePiece::postProcess` 0xd37f3a0 et
//! `LegacyStructureTemplate::placeInWorld` 0xd2b7a10 ; processeur plafonné 0xd331010).
//!
//! Départ : le test du chunk vérifie qu'aucun monument ne naît dans les chunks `cx - 5 ..= cx + 4` ×
//! `cz - 5 ..= cz + 4`, en passant au test du monument le générateur de la structure ; le départ est donc
//! tiré dans le générateur du dernier test, celui de la région de `(cx + 4, cz + 4)` après ses quatre
//! tirages. Viennent ensuite la rotation `r(4)`, la grande ruine (`nextFloat <= grande`), le gabarit, puis,
//! pour une grande ruine, l'amas (`nextFloat <= amas`) de quatre à sept petites ruines autour. Les ruines
//! froides posent trois pièces au même endroit (briques, fissurées 0,7, moussues 0,5).
//!
//! Pièce, pour chaque chunk que touche sa boîte, avec le générateur de ce chunk :
//! - hauteur : carte des hauteurs à l'origine, puis descente dans chaque colonne de l'emprise à travers
//!   l'air et l'eau ; si le point le plus bas est à plus de 3 blocs sous la carte des hauteurs et qu'assez de
//!   colonnes sont profondes, la pièce descend juste au-dessus de ce point ;
//! - intégrité : un MT19937 semé par la graine du chunk tire un flottant par bloc non ignoré du gabarit
//!   (blocs de données compris), qui doit être `<=` à l'intégrité ;
//! - coffre des blocs de données `chest` : bloc posé à la place du bloc de données, coffre juste dessous ;
//! - archéologie : les sables (ruine chaude) ou graviers (ruine froide) posés dans le chunk sont mélangés
//!   par un Xoroshiro semé par la position de la pièce, et les cinq premiers encore en place deviennent
//!   suspects.
//!
//! Relevé sur BDS 1.26.66 (graine 4817747595384169343) : gabarit, rotation et origine des six ruines relevées,
//! blocs retirés par l'intégrité et blocs suspects de deux ruines entières (voir les tests).

use super::biome_ok;
use super::canvas::Canvas;
use super::piece::block;
use super::place::{fill_loot, world_pos};
use super::placement::GridStructure;
use super::template::{self, Rotation, Template, BLOCK_TABLE};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::{BiomeProbe, MIN_Y, SEA_LEVEL};
use crate::world::worldgen::rng::XoroshiroRandom;

/// Chunks au plus entre le chunk de départ et une case d'une ruine (amas compris).
pub(super) const REACH: i32 = 3;

/// Petites ruines chaudes, dans l'ordre de la table de BDS.
const WARM_SMALL: [&str; 8] = [
    "ruin_warm1",
    "ruin_warm2",
    "ruin_warm3",
    "ruin_warm4",
    "ruin_warm5",
    "ruin_warm6",
    "ruin_warm7",
    "ruin_warm8",
];
const WARM_BIG: [&str; 4] = [
    "big_ruin_warm4",
    "big_ruin_warm5",
    "big_ruin_warm6",
    "big_ruin_warm7",
];
/// Petites ruines froides : la première, `ruin4`, n'a pas de variante fissurée ni moussue et sert aux trois
/// pièces.
const COLD_SMALL: [&str; 9] = [
    "ruin4", "ruin1", "ruin2", "ruin3", "ruin4", "ruin5", "ruin6", "ruin7", "ruin8",
];
const COLD_BIG: [&str; 4] = ["big_ruin1", "big_ruin2", "big_ruin3", "big_ruin8"];

/// Décalage de l'origine de la ruine dans son chunk selon la rotation.
const ROTATION_OFFSET: [(i32, i32); 4] = [(0, 0), (15, 0), (15, 15), (0, 15)];

/// Intégrité de la première pièce (table 0x14f07d8, indexée par « grande ruine ») et des pièces froides
/// fissurées et moussues.
const INTEGRITY_SMALL: f32 = 0.8;
const INTEGRITY_BIG: f32 = 0.9;
const INTEGRITY_CRACKED: f32 = 0.7;
const INTEGRITY_MOSSY: f32 = 0.5;

/// Blocs rendus suspects au plus par pièce et par chunk (processeur plafonné construit par 0x4e80060).
const ARCHAEOLOGY_LIMIT: usize = 5;

/// Réglage des ruines d'un biome (champs 0x44 à 0x4c du biome, posés par l'enregistrement des biomes de
/// BDS, 0x4a51696 à 0x4a52503).
#[derive(Debug, Clone, Copy, PartialEq)]
struct BiomeConfig {
    warm: bool,
    /// Probabilité d'une grande ruine.
    large: f32,
    /// Probabilité d'un amas autour d'une grande ruine.
    cluster: f32,
}

/// Vrai si les ruines du chunk de départ `(cx, cz)` sont des ruines chaudes (biome du centre du chunk à la surface).
pub(super) fn is_warm(probe: &BiomeProbe, cx: i32, cz: i32) -> bool {
    let (x, z) = (cx * 16 + 8, cz * 16 + 8);
    biome_config(probe.name(x, probe.surface_y(x, z), z)).warm
}

fn biome_config(biome: &str) -> BiomeConfig {
    let (warm, large, cluster) = match biome {
        // Identifiants Bedrock 40 à 43.
        "warm_ocean" | "deep_warm_ocean" | "lukewarm_ocean" | "deep_lukewarm_ocean" => {
            (true, 0.3, 0.5)
        }
        // 24, 45 et 47.
        "deep_ocean" | "deep_cold_ocean" | "deep_frozen_ocean" => (false, 0.5, 0.4),
        // 0, 10, 44 et 46 : `ocean`, `legacy_frozen_ocean`, `cold_ocean`, `frozen_ocean`.
        // shortcut: un biome hors des océans (lu à la surface préliminaire, qui peut différer du test de
        // biome) prend le réglage de l'océan, alors que BDS lit les champs jamais posés de ce biome ; à reprendre
        // si une ruine relevée sur BDS tombe dans ce cas.
        _ => (false, 0.3, 0.25),
    };
    BiomeConfig {
        warm,
        large,
        cluster,
    }
}

/// Pièce d'une ruine.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RuinPiece {
    /// Gabarit, `ruin/...`.
    pub template: String,
    pub x: i32,
    pub z: i32,
    pub rot: Rotation,
    pub integrity: f32,
    pub large: bool,
    pub warm: bool,
}

/// Générateur du départ de la ruine du chunk `(cx, cz)`, `None` si un monument naît trop près (la ruine
/// n'est alors pas créée).
fn start_random(probe: &BiomeProbe, seed: u64, cx: i32, cz: i32) -> Option<BedrockRandom> {
    let spread = GridStructure::Monument.spread();
    let (x0, x1, z0, z1) = (cx - 5, cx + 4, cz - 5, cz + 4);
    for rx in spread.region_of(x0)..=spread.region_of(x1) {
        for rz in spread.region_of(z0)..=spread.region_of(z1) {
            let (mx, mz) = spread.candidate(seed, rx, rz);
            if (x0..=x1).contains(&mx)
                && (z0..=z1).contains(&mz)
                && biome_ok(probe, GridStructure::Monument, mx, mz)
            {
                return None;
            }
        }
    }
    Some(last_monument_test_random(seed, cx, cz))
}

/// Générateur laissé par le dernier test de monument, celui du chunk `(cx + 4, cz + 4)`.
fn last_monument_test_random(seed: u64, cx: i32, cz: i32) -> BedrockRandom {
    let spread = GridStructure::Monument.spread();
    let (x, z) = (cx + 4, cz + 4);
    spread
        .bedrock_candidate_random(seed, spread.region_of(x), spread.region_of(z))
        .1
}

/// Pièces de la ruine du chunk `(cx, cz)` tirées dans `rng` (0x4e7d890).
fn start_pieces(rng: &mut BedrockRandom, cx: i32, cz: i32, config: BiomeConfig) -> Vec<RuinPiece> {
    let quarters = rng.next_int(4) as usize;
    let rot = Rotation::from_quarters(quarters);
    let (dx, dz) = ROTATION_OFFSET[quarters];
    let (x, z) = (cx * 16 + dx, cz * 16 + dz);
    let large = rng.next_float() <= config.large;
    let integrity = if large {
        INTEGRITY_BIG
    } else {
        INTEGRITY_SMALL
    };
    let mut pieces = Vec::new();
    add_pieces(&mut pieces, rng, config.warm, (x, z), rot, large, integrity);
    if !large || rng.next_float() > config.cluster {
        return pieces;
    }

    // Amas : huit emplacements autour de la grande ruine (x tiré avant z), quatre à sept retenus.
    let (ex, ez) = rot.apply(15, 15);
    let (x_lo, x_hi) = (x.min(x + ex), x.max(x + ex));
    let (z_lo, z_hi) = (z.min(z + ez), z.max(z + ez));
    let mut spot = |bx: i32, rx: i32, bz: i32, rz: i32| {
        let sx = x_lo + bx + rng.next_int(rx);
        (sx, z_lo + bz + rng.next_int(rz))
    };
    let mut spots = vec![
        spot(-15, 7, 17, 6),
        spot(-15, 7, 1, 6),
        spot(-15, 7, -12, 4),
        spot(1, 6, 17, 6),
        spot(1, 6, -12, 2),
        spot(17, 6, 19, 5),
        spot(17, 6, 1, 6),
        spot(17, 6, -12, 4),
    ];
    let count = rng.next_int(4) + 4;
    for _ in 0..count {
        let (sx, sz) = spots.remove(rng.next_int(spots.len() as i32) as usize);
        let small_rot = Rotation::from_quarters(rng.next_int(4) as usize);
        let (fx, fz) = small_rot.apply(5, 6);
        let overlaps = sx.min(sx + fx) <= x_hi
            && sx.max(sx + fx) >= x_lo
            && sz.min(sz + fz) <= z_hi
            && sz.max(sz + fz) >= z_lo;
        if !overlaps {
            add_pieces(
                &mut pieces,
                rng,
                config.warm,
                (sx, sz),
                small_rot,
                false,
                INTEGRITY_SMALL,
            );
        }
    }
    pieces
}

/// Ajoute la ruine en `(x, z)` : une pièce chaude, ou les trois pièces d'une ruine froide (0x4e7ecf0).
fn add_pieces(
    out: &mut Vec<RuinPiece>,
    rng: &mut BedrockRandom,
    warm: bool,
    (x, z): (i32, i32),
    rot: Rotation,
    large: bool,
    integrity: f32,
) {
    let piece = |template: String, integrity: f32| RuinPiece {
        template,
        x,
        z,
        rot,
        integrity,
        large,
        warm,
    };
    if warm {
        let name = if large {
            WARM_BIG[rng.next_int(4) as usize]
        } else {
            WARM_SMALL[rng.next_int(8) as usize]
        };
        out.push(piece(format!("ruin/{name}"), integrity));
        return;
    }
    let (index, base) = if large {
        let i = rng.next_int(4) as usize;
        (i, COLD_BIG[i])
    } else {
        let i = rng.next_int(9) as usize;
        (i, COLD_SMALL[i])
    };
    for (state, integrity) in [
        ("brick", integrity),
        ("cracked", INTEGRITY_CRACKED),
        ("mossy", INTEGRITY_MOSSY),
    ] {
        let name = if !large && index == 0 {
            format!("ruin/{base}")
        } else {
            format!("ruin/{base}_{state}")
        };
        out.push(piece(name, integrity));
    }
}

/// Pose dans le `canvas` la part des ruines `starts` (chunks de départ acceptés par la grille et le biome) qui
/// tombe dans son chunk.
///
/// shortcut: quand plusieurs ruines touchent le chunk, BDS les traite dans l'ordre de sa table de départs
/// (non reproduit) et leurs coffres tirent dans le même générateur ; mc-rs suit l'ordre des régions, à
/// reprendre si deux ruines voisines relevées sur BDS ont des coffres différents.
pub(super) fn build(
    canvas: &mut Canvas,
    probe: &BiomeProbe,
    seeds: &ChunkSeeds,
    starts: &[(i32, i32)],
) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let chunk_seed = seeds.at(cx, cz);
    // Générateur du `postProcess` de la structure dans ce chunk (resemé pour chaque structure).
    let mut rng = BedrockRandom::new(chunk_seed);
    for &(sx, sz) in starts {
        let Some(mut start_rng) = start_random(probe, canvas.seed, sx, sz) else {
            continue;
        };
        let (x, z) = (sx * 16 + 8, sz * 16 + 8);
        let config = biome_config(probe.name(x, probe.surface_y(x, z), z));
        for piece in start_pieces(&mut start_rng, sx, sz, config) {
            let Some(tpl) = template::get(&piece.template) else {
                continue;
            };
            if touches_chunk(footprint(&tpl, piece.x, piece.z, piece.rot), cx, cz) {
                post_process(canvas, &piece, &tpl, chunk_seed, &mut rng);
            }
        }
    }
}

/// Emprise `(x_lo, x_hi, z_lo, z_hi)`, bornes comprises, du gabarit posé en `(x, z)` avec la rotation `rot`.
pub(super) fn footprint(tpl: &Template, x: i32, z: i32, rot: Rotation) -> (i32, i32, i32, i32) {
    let (ex, ez) = rot.apply(tpl.size.0 - 1, tpl.size.2 - 1);
    (x.min(x + ex), x.max(x + ex), z.min(z + ez), z.max(z + ez))
}

/// L'emprise touche-t-elle le chunk `(cx, cz)` ?
pub(super) fn touches_chunk(
    (x_lo, x_hi, z_lo, z_hi): (i32, i32, i32, i32),
    cx: i32,
    cz: i32,
) -> bool {
    let (x0, z0) = (cx * 16, cz * 16);
    x_lo <= x0 + 15 && x_hi >= x0 && z_lo <= z0 + 15 && z_hi >= z0
}

/// Hauteur de la carte des hauteurs de BDS dans la colonne `(x, z)` : au-dessus du plus haut bloc qui
/// arrête la lumière, eau comprise.
///
/// shortcut: lue sur le terrain avant décoration (sans grottes ni structures déjà posées), à reprendre si une
/// ruine posée sur la terre ferme ou un avant-poste diffère de BDS en hauteur.
pub(super) fn heightmap(canvas: &mut Canvas, x: i32, z: i32) -> i32 {
    canvas.above_top_solid(x, z).max(SEA_LEVEL)
}

/// Hauteur de l'origine de la pièce (0x4e80060).
fn piece_y(canvas: &mut Canvas, piece: &RuinPiece, tpl: &Template) -> i32 {
    let y0 = heightmap(canvas, piece.x, piece.z);
    let corner_x = piece.x + piece.rot.apply(tpl.size.0 - 1, tpl.size.2 - 1).0;
    let (x_lo, x_hi, z_lo, z_hi) = footprint(tpl, piece.x, piece.z, piece.rot);
    let mut lowest = 512;
    let mut deep = 0;
    for x in x_lo..=x_hi {
        for z in z_lo..=z_hi {
            // Descente depuis `y0 - 1` tant que le bloc est de l'air ou de l'eau, sans passer `MIN_Y + 1`.
            let top = canvas.above_top_solid(x, z) - 1;
            let h = if y0 - 1 > top {
                top.max(MIN_Y + 1)
            } else {
                y0 - 1
            };
            lowest = lowest.min(h);
            if h < y0 - 3 {
                deep += 1;
            }
        }
    }
    let mut y = y0;
    if lowest - y0 < -3 && deep > (corner_x - piece.x).abs() - 2 {
        y = lowest + 1;
    }
    y - 1
}

/// Tirage d'intégrité d'un bloc (0xd2b7a10) : toujours gardé à 1, sinon un flottant `<=` à l'intégrité.
fn keeps(rng: &mut BedrockRandom, integrity: f32) -> bool {
    integrity >= 1.0 || rng.next_float() <= integrity
}

/// Indices dans `tpl.blocks` des blocs posés malgré l'intégrité, dans l'ordre du gabarit. Avec `ignore_air`
/// (ruines sous-marines), l'air est écarté avant le tirage ; sans (avant-postes), il tire et se pose comme les
/// autres blocs. Chaque bloc de données tire aussi, à sa place dans le fichier.
fn kept_blocks(
    tpl: &Template,
    rot: Rotation,
    integrity: f32,
    ignore_air: bool,
    chunk_seed: u32,
) -> Vec<usize> {
    let mut rng = BedrockRandom::new(chunk_seed);
    let mut markers = tpl.markers.iter().map(|m| m.block_index).peekable();
    let mut kept = Vec::new();
    for (i, b) in tpl.blocks.iter().enumerate() {
        while markers.next_if(|&m| m <= i).is_some() {
            keeps(&mut rng, integrity);
        }
        let air = BLOCK_TABLE.block(b.state, rot, false) == BLOCKS.air;
        if (!air || !ignore_air) && keeps(&mut rng, integrity) {
            kept.push(i);
        }
    }
    kept
}

/// Réglages de pose d'un gabarit avec intégrité.
pub(super) struct TemplatePlacement {
    pub origin: (i32, i32, i32),
    pub rot: Rotation,
    pub integrity: f32,
    /// L'air du gabarit est écarté avant le tirage d'intégrité et jamais posé (ruines sous-marines, relevé sur
    /// six ruines de BDS) ; sinon il tire et se pose (avant-postes : l'air de la tour remplace les feuillages et
    /// l'herbe chez BDS, et les lianes gardées de la tour envahie ne correspondent qu'avec ces tirages).
    pub ignore_air: bool,
}

/// Pose du gabarit `tpl` (`LegacyStructureTemplate::placeInWorld`, 0xd2b7a10) dans le chunk du `canvas`,
/// l'intégrité tirée dans un générateur semé par `chunk_seed`. Chaque coffre gardé tire sa graine de
/// butin dans `rng`, même hors du chunk, comme dans `place::place_template`. Rend les cases posées dans le
/// chunk avec leur bloc, dans l'ordre du gabarit.
pub(super) fn place_with_integrity(
    canvas: &mut Canvas,
    tpl: &Template,
    placement: &TemplatePlacement,
    chunk_seed: u32,
    rng: &mut BedrockRandom,
) -> Vec<((i32, i32, i32), u32)> {
    let TemplatePlacement {
        origin,
        rot,
        integrity,
        ignore_air,
    } = *placement;
    let mut placed = Vec::new();
    for i in kept_blocks(tpl, rot, integrity, ignore_air, chunk_seed) {
        let b = &tpl.blocks[i];
        let id = BLOCK_TABLE.block(b.state, rot, false);
        let chest = BLOCKS.name_for(id) == Some("minecraft:chest");
        let loot_seed = chest.then(|| rng.next_int_unbounded() as u32);
        let (x, y, z) = world_pos(origin, rot, b.pos);
        if !canvas.near(x, z) {
            continue;
        }
        canvas.set(x, y, z, id);
        if canvas.get(x, y, z).is_none() {
            continue;
        }
        placed.push(((x, y, z), id));
        if let Some(seed) = loot_seed {
            let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, y, z]);
            if let Some(table) = &b.loot_table {
                fill_loot(&mut be, table, seed);
            }
            canvas.add_block_entity(be);
        }
    }
    placed
}

/// `postProcess` d'une pièce dans le chunk du `canvas`, avec `rng`, le générateur de la structure dans ce
/// chunk.
fn post_process(
    canvas: &mut Canvas,
    piece: &RuinPiece,
    tpl: &Template,
    chunk_seed: u32,
    rng: &mut BedrockRandom,
) {
    let y = piece_y(canvas, piece, tpl);
    let origin = (piece.x, y, piece.z);
    let input = if piece.warm {
        BLOCKS.sand
    } else {
        BLOCKS.gravel
    };
    let placement = TemplatePlacement {
        origin,
        rot: piece.rot,
        integrity: piece.integrity,
        ignore_air: true,
    };
    let placed = place_with_integrity(canvas, tpl, &placement, chunk_seed, rng);
    let mut candidates: Vec<_> = placed
        .into_iter()
        .filter(|&(_, id)| id == input)
        .map(|(pos, _)| pos)
        .collect();

    for m in &tpl.markers {
        let (x, my, z) = world_pos(origin, piece.rot, m.pos);
        if canvas.get(x, my, z).is_none() {
            continue;
        }
        // shortcut: les noyés des blocs de données `drowned` ne sont pas créés (pas d'entités à la
        // génération), à reprendre avec l'apparition des entités de structure.
        if !m.metadata.starts_with("chest") {
            continue;
        }
        canvas.set(x, my, z, marker_block(&piece.template, piece.warm));
        // shortcut: BDS ajoute de l'eau en second bloc du coffre sous le niveau de la mer ; mc-rs n'a pas de
        // second bloc à la génération, le coffre reste sec, à reprendre avec les blocs inondés.
        canvas.set(
            x,
            my - 1,
            z,
            block("chest[minecraft:cardinal_direction=east]"),
        );
        let mut be = BlockEntity::new(BlockEntityKind::Chest, [x, my - 1, z]);
        let table = if piece.large {
            "loot_tables/chests/underwater_ruin_big.json"
        } else {
            "loot_tables/chests/underwater_ruin_small.json"
        };
        fill_loot(&mut be, table, rng.next_int_unbounded() as u32);
        canvas.add_block_entity(be);
    }

    archaeology(canvas, &mut candidates, origin);
}

/// Bloc posé à la place du bloc de données d'un coffre (0x4e80ed0) : grès pour une ruine chaude, eau pour une
/// froide, gravier pour quelques gabarits de briques.
///
/// shortcut: `ruin/ruin3_brick` reçoit chez BDS un bloc non identifié (0xf71be28) ; il garde ici l'eau, ce
/// qui ne change pas le monde tant que ses variantes fissurée et moussue, posées ensuite au même endroit,
/// remettent l'eau sur ce bloc de données. À reprendre si le bloc est identifié.
fn marker_block(template: &str, warm: bool) -> u32 {
    match template {
        "ruin/big_ruin1_brick" | "ruin/big_ruin8_brick" | "ruin/ruin2_brick" => BLOCKS.gravel,
        _ if warm => BLOCKS.sandstone,
        _ => BLOCKS.water,
    }
}

/// Mélange de BDS (0xd331010) : chaque case `i >= 1` est échangée avec une case tirée dans `0..=i`.
fn shuffle(cells: &mut [(i32, i32, i32)], rng: &mut XoroshiroRandom) {
    for i in 1..cells.len() {
        let j = rng.next_int_bound(i as i32 + 1) as usize;
        cells.swap(i, j);
    }
}

/// Graine de position du Xoroshiro de l'archéologie (0xd37f4a8) : `Mth::getSeed`, mais le résultat décalé de
/// 16 bits est tronqué à 32 bits signés avant l'extension.
///
/// shortcut: même calcul que `position_seed` de la pyramide du désert, écrit deux fois en attendant de le
/// ranger à un seul endroit (`rng.rs`), à faire au regroupement des deux branches.
fn position_seed(x: i32, y: i32, z: i32) -> u64 {
    let l = i64::from(x.wrapping_mul(3_129_871) ^ y) ^ i64::from(z).wrapping_mul(116_129_781);
    let l = (l.wrapping_mul(42_317_861).wrapping_add(11).wrapping_mul(l) as u64 >> 16) as i32;
    i64::from(l) as u64
}

/// Processeur d'archéologie : les cases de sable ou de gravier posées dans le chunk, mélangées, deviennent
/// suspectes, au plus [`ARCHAEOLOGY_LIMIT`] ; une case qui n'est plus du sable ou du gravier est sautée.
///
/// shortcut: mc-rs n'a pas de block entity de bloc à brosser, la table de butin
/// (`warm_ocean_ruins_brushable_block` ou `cold_ocean_ruins_brushable_block`) n'est pas posée, à reprendre
/// avec le pinceau.
fn archaeology(
    canvas: &mut Canvas,
    candidates: &mut [(i32, i32, i32)],
    (ox, oy, oz): (i32, i32, i32),
) {
    let mut rng = XoroshiroRandom::from_seed(position_seed(ox, oy, oz));
    shuffle(candidates, &mut rng);
    let mut done = 0;
    for &(x, y, z) in candidates.iter() {
        let suspicious = match canvas.get(x, y, z) {
            Some(b) if b == BLOCKS.sand => block("suspicious_sand[hanging=true]"),
            Some(b) if b == BLOCKS.gravel => block("suspicious_gravel[hanging=true]"),
            _ => continue,
        };
        canvas.set(x, y, z, suspicious);
        done += 1;
        if done == ARCHAEOLOGY_LIMIT {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_state_lookup;

    const SEED: u64 = 4_817_747_595_384_169_343;

    fn warm() -> BiomeConfig {
        biome_config("warm_ocean")
    }

    fn cold() -> BiomeConfig {
        biome_config("ocean")
    }

    /// Gabarit, rotation (quarts de tour) et origine d'une pièce.
    type Summary<'a> = (&'a str, usize, i32, i32);

    /// Gabarit, rotation et origine de chaque pièce.
    fn summary(pieces: &[RuinPiece]) -> Vec<Summary<'_>> {
        pieces
            .iter()
            .map(|p| (p.template.as_str(), p.rot.quarters(), p.x, p.z))
            .collect()
    }

    /// Les six ruines relevées sur BDS 1.26.66 : gabarit, rotation et origine retrouvés par l'ajustement des
    /// gabarits sur les blocs relevés (coffre compris).
    #[test]
    fn starts_match_bds() {
        let cases: [(i32, i32, BiomeConfig, Vec<Summary>); 6] = [
            (
                -90,
                -37,
                warm(),
                vec![("ruin/big_ruin_warm6", 3, -1440, -577)],
            ),
            (-91, 21, warm(), vec![("ruin/ruin_warm7", 2, -1441, 351)]),
            (
                -118,
                25,
                cold(),
                vec![
                    ("ruin/ruin2_brick", 0, -1888, 400),
                    ("ruin/ruin2_cracked", 0, -1888, 400),
                    ("ruin/ruin2_mossy", 0, -1888, 400),
                ],
            ),
            (
                -94,
                110,
                cold(),
                vec![
                    ("ruin/big_ruin3_brick", 3, -1504, 1775),
                    ("ruin/big_ruin3_cracked", 3, -1504, 1775),
                    ("ruin/big_ruin3_mossy", 3, -1504, 1775),
                ],
            ),
            (
                -97,
                90,
                cold(),
                vec![
                    ("ruin/ruin4", 3, -1552, 1455),
                    ("ruin/ruin4", 3, -1552, 1455),
                    ("ruin/ruin4", 3, -1552, 1455),
                ],
            ),
            (
                -96,
                -116,
                cold(),
                vec![
                    ("ruin/ruin2_brick", 0, -1536, -1856),
                    ("ruin/ruin2_cracked", 0, -1536, -1856),
                    ("ruin/ruin2_mossy", 0, -1536, -1856),
                ],
            ),
        ];
        for (cx, cz, config, expected) in cases {
            let mut rng = last_monument_test_random(SEED, cx, cz);
            let pieces = start_pieces(&mut rng, cx, cz, config);
            assert_eq!(summary(&pieces), expected, "ruine {cx},{cz}");
        }
    }

    #[test]
    fn every_template_exists() {
        let cold = COLD_SMALL
            .iter()
            .chain(COLD_BIG.iter())
            .flat_map(|b| ["brick", "cracked", "mossy"].map(move |s| format!("ruin/{b}_{s}")));
        for name in WARM_SMALL
            .iter()
            .chain(WARM_BIG.iter())
            .map(|n| format!("ruin/{n}"))
            .chain(cold)
            .chain(std::iter::once("ruin/ruin4".to_string()))
        {
            assert!(template::get(&name).is_some(), "{name}");
        }
    }

    #[test]
    fn blocks_exist() {
        for spec in [
            "chest[minecraft:cardinal_direction=east]",
            "suspicious_sand[hanging=true]",
            "suspicious_gravel[hanging=true]",
        ] {
            assert!(block_state_lookup::resolve(spec).is_some(), "{spec}");
        }
    }

    /// Ruine F relevée sur BDS (`ruin2_mossy`, origine (-1536, 49, -1856), chunk (-96, -116)) : graviers gardés
    /// par l'intégrité, mélangés, les cinq premiers sont ceux que BDS a rendus suspects.
    #[test]
    fn archaeology_matches_bds() {
        let tpl = template::get("ruin/ruin2_mossy").unwrap();
        let origin = (-1536, 49, -1856);
        let chunk_seed = ChunkSeeds::new(SEED).at(-96, -116);
        let mut cells: Vec<(i32, i32, i32)> =
            kept_blocks(&tpl, Rotation::None, INTEGRITY_MOSSY, true, chunk_seed)
                .into_iter()
                .map(|i| &tpl.blocks[i])
                .filter(|b| BLOCK_TABLE.block(b.state, Rotation::None, false) == BLOCKS.gravel)
                .map(|b| world_pos(origin, Rotation::None, b.pos))
                .collect();
        assert_eq!(cells.len(), 16);
        let mut rng = XoroshiroRandom::from_seed(position_seed(origin.0, origin.1, origin.2));
        shuffle(&mut cells, &mut rng);
        let mut first: Vec<_> = cells[..5].to_vec();
        first.sort();
        assert_eq!(
            first,
            vec![
                (-1536, 49, -1854),
                (-1536, 49, -1850),
                (-1535, 49, -1856),
                (-1533, 51, -1854),
                (-1532, 49, -1851),
            ]
        );
    }

    #[test]
    fn marker_block_follows_template() {
        assert_eq!(marker_block("ruin/ruin_warm7", true), BLOCKS.sandstone);
        assert_eq!(marker_block("ruin/ruin2_brick", false), BLOCKS.gravel);
        assert_eq!(marker_block("ruin/ruin2_mossy", false), BLOCKS.water);
    }
}
