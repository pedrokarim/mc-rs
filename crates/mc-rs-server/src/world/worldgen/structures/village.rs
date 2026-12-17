//! Villages (`VillageFeature`, `VillageStart` et `VillagePiece` de BDS 1.26.52.3, Linux, adresses de l'image :
//! départ 0xd37f680, création du départ 0x50bbad0, pièce 0xd37ff60..0xd3801f0, `postProcess` 0xd3bd7e0).
//!
//! Départ, tiré dans le générateur du test de la grille : rotation `r(4)`, puis `nextFloat < 0,02` pour un
//! village abandonné (zombies, toiles d'araignée). Le type vient du biome au centre du chunk
//! (`minecraft:village_type` des biomes de Bedrock : désert, glace, savane, taïga, sinon plaines) ; le pool de
//! départ est `village/[abandoned/]<type>/town_centers`, dont un élément est tiré par `r(taille)`. Les pièces
//! sont assemblées par [`super::jigsaw`] jusqu'à une profondeur de 6.
//!
//! Hauteur d'une pièce (`VillagePiece`, vtable + 0x70) : hauteur du terrain du générateur dans la colonne,
//! au moins le niveau de la mer.
//!
//! Pose d'une pièce rigide (vtable + 0x90) : elle n'est posée que si l'un des cinq points sous elle (centre deux
//! blocs sous sa couche inférieure, coins un bloc sous elle) n'est pas de l'air. Ensuite, comme le demandent
//! les drapeaux 3 de tous les éléments des villages :
//! - fondations : sous chaque bloc de la couche inférieure, `r(3)` puis un remplissage de 2 à 4 blocs à
//!   travers l'air et les liquides, avec le bloc de surface du biome (de la terre à la place de l'herbe) ;
//! - dans un carré de 25 blocs autour du centre, un bloc qui tombe (sable, gravier) juste sous la pièce, et
//!   suspendu au-dessus de l'air ou de l'eau, reçoit dessous du grès, du grès rouge ou de la pierre.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use super::canvas::Canvas;
use super::jigsaw::{self, BoundingBox, Piece, Projection, VILLAGE};
use super::piece::is_liquid;
use super::placement::GridStructure;
use super::template::Rotation;
use crate::world::block_registry::BLOCKS;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::{surfaces_of, BiomeProbe, SEA_LEVEL};

/// Profondeur maximale de l'assemblage (0xd37f680).
const MAX_DEPTH: i32 = 6;
/// Probabilité d'un village abandonné (0x1198b4c).
const ABANDONED_CHANCE: f32 = 0.02;
/// Chunks au plus entre le chunk de départ et une pièce : chercher les départs voisins aussi loin, puis garder
/// ceux dont l'emprise touche le chunk.
pub(super) const REACH: i32 = 12;

/// Type de village (`VillageTypeComponent`), dans l'ordre de l'énumération de BDS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VillageType {
    Desert,
    Snowy,
    Savanna,
    Taiga,
    Plains,
}

impl VillageType {
    /// Type d'après le biome (nom Java) : `minecraft:village_type` des biomes de Bedrock (`desert`, `ice` pour
    /// les plaines enneigées, `savanna`, `taiga` pour la taïga et la taïga enneigée), plaines sinon.
    pub(super) fn of_biome(biome: &str) -> Self {
        match biome {
            "desert" => Self::Desert,
            "snowy_plains" => Self::Snowy,
            "savanna" => Self::Savanna,
            "taiga" | "snowy_taiga" => Self::Taiga,
            _ => Self::Plains,
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Desert => "desert",
            Self::Snowy => "snowy",
            Self::Savanna => "savanna",
            Self::Taiga => "taiga",
            Self::Plains => "plains",
        }
    }
}

/// Pièces d'un village et leur emprise totale.
#[derive(Debug)]
pub(super) struct Village {
    pub kind: VillageType,
    pub abandoned: bool,
    pub pieces: Vec<Piece>,
    pub bounds: BoundingBox,
}

/// Générateur du départ du village du chunk `(cx, cz)` : celui du test de sa région.
fn start_random(seed: u64, cx: i32, cz: i32) -> BedrockRandom {
    let spread = GridStructure::Village.spread();
    spread
        .bedrock_candidate_random(seed, spread.region_of(cx), spread.region_of(cz))
        .1
}

/// Hauteur de pose d'une pièce dans la colonne `(x, z)` (0xd37ff60), terrain du générateur lu chunk par chunk.
fn piece_height(
    seed: u64,
    cache: &mut HashMap<(i32, i32), Box<[[i32; 16]; 16]>>,
    x: i32,
    z: i32,
) -> i32 {
    let key = (x >> 4, z >> 4);
    let s = cache
        .entry(key)
        .or_insert_with(|| surfaces_of(seed, key.0, key.1));
    (s[(x & 15) as usize][(z & 15) as usize] + 1).max(SEA_LEVEL)
}

/// Type du village du chunk de départ `(cx, cz)` : biome du centre du chunk, à la surface lue au coin nord-ouest.
pub(super) fn kind_at(probe: &BiomeProbe, cx: i32, cz: i32) -> VillageType {
    let y = probe.surface_y(cx * 16, cz * 16);
    VillageType::of_biome(probe.name(cx * 16 + 8, y, cz * 16 + 8))
}

/// Assemble le village du chunk de départ `(cx, cz)` (0x50bbad0 puis 0xd37f680).
fn assemble(probe: &BiomeProbe, seed: u64, cx: i32, cz: i32) -> Option<Village> {
    let mut rng = start_random(seed, cx, cz);
    let rot = Rotation::from_quarters(rng.next_int(4) as usize);
    let abandoned = rng.next_float() < ABANDONED_CHANCE;
    let y = probe.surface_y(cx * 16, cz * 16);
    let kind = kind_at(probe, cx, cz);
    let data = &*VILLAGE;
    let pool_name = format!(
        "minecraft:village/{}{}/town_centers",
        if abandoned { "abandoned/" } else { "" },
        kind.folder()
    );
    let pool = data.pool(&pool_name)?;
    let start = pool.elements[rng.next_int(pool.elements.len() as i32) as usize].clone();
    let mut cache = HashMap::new();
    let pieces = jigsaw::assemble(
        data,
        start,
        (cx * 16, y, cz * 16),
        rot,
        MAX_DEPTH,
        &mut rng,
        |x, z| piece_height(seed, &mut cache, x, z),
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
    Some(Village {
        kind,
        abandoned,
        pieces,
        bounds,
    })
}

type LayoutCache = HashMap<(u64, i32, i32), Option<Arc<Village>>>;
/// Villages déjà assemblés : chaque chunk d'un village rejoue sa pose, l'assemblage ne se fait qu'une fois.
static LAYOUTS: LazyLock<Mutex<LayoutCache>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Villages gardés au plus en mémoire.
const LAYOUT_CAPACITY: usize = 256;

/// Village du chunk de départ `(cx, cz)`, assemblé au premier appel.
pub(super) fn layout(probe: &BiomeProbe, seed: u64, cx: i32, cz: i32) -> Option<Arc<Village>> {
    if let Some(v) = LAYOUTS.lock().unwrap().get(&(seed, cx, cz)) {
        return v.clone();
    }
    let village = assemble(probe, seed, cx, cz).map(Arc::new);
    let mut cache = LAYOUTS.lock().unwrap();
    if cache.len() >= LAYOUT_CAPACITY {
        cache.clear();
    }
    cache.insert((seed, cx, cz), village.clone());
    village
}

/// Pose dans le `canvas` la part des villages `starts` (chunks de départ acceptés par la grille et le biome)
/// qui tombe dans son chunk.
pub(super) fn build(
    canvas: &mut Canvas,
    probe: &BiomeProbe,
    seeds: &ChunkSeeds,
    starts: &[(i32, i32)],
) {
    let (cx, cz) = (canvas.chunk_x, canvas.chunk_z);
    let chunk_seed = seeds.at(cx, cz);
    for &(sx, sz) in starts {
        let Some(village) = layout(probe, canvas.seed, sx, sz) else {
            continue;
        };
        if !village.bounds.touches_chunk(cx, cz) {
            continue;
        }
        let mut rng = BedrockRandom::new(chunk_seed);
        canvas.keep_template_edges(true);
        for piece in &village.pieces {
            if piece.bb.touches_chunk(cx, cz) {
                post_process(canvas, probe, piece, chunk_seed, &mut rng);
            }
        }
        canvas.keep_template_edges(false);
    }
}

/// `postProcess` d'une pièce (0xd3bd7e0).
fn post_process(
    canvas: &mut Canvas,
    probe: &BiomeProbe,
    piece: &Piece,
    chunk_seed: u32,
    rng: &mut BedrockRandom,
) {
    let data = &*VILLAGE;
    if piece.element.projection == Projection::TerrainMatching {
        let markers = jigsaw::place_element(canvas, data, piece, chunk_seed, rng);
        spawn_markers(canvas, &markers, piece.element.mobs.as_deref());
        return;
    }
    if !supported(canvas, &piece.bb) {
        return;
    }
    let markers = jigsaw::place_element(canvas, data, piece, chunk_seed, rng);
    spawn_markers(canvas, &markers, piece.element.mobs.as_deref());
    foundations(canvas, probe, &piece.bb, rng);
    prop_falling_blocks(canvas, &piece.bb);
}

/// Créatures des blocs de données des gabarits (villageois, golems, chats, animaux des enclos) : la donnée
/// est l'identifiant de l'entité, suivi de son événement d'apparition (`minecraft:villager_v2:
/// minecraft:spawn_from_village`). Le bloc de données lui-même n'est pas posé (0xd3b7a10 saute les blocs de
/// structure).
///
/// shortcut: la créature apparaît au centre de la case, position relevée sur les villages de BDS à un bloc
/// près (les créatures y ont bougé) ; à reprendre avec la fonction de BDS qui lit ces blocs de données.
///
/// Les éléments des villages abandonnés nomment une liste de remplacements (`mobs`), appliquée à la donnée
/// avant de faire apparaître la créature ([`abandoned_marker`]).
fn spawn_markers(canvas: &mut Canvas, markers: &[((i32, i32, i32), String)], mobs: Option<&str>) {
    for ((x, y, z), data) in markers {
        let Some(data) = abandoned_marker(mobs, data) else {
            continue;
        };
        let Some((identifier, event)) = entity_marker(data) else {
            continue;
        };
        let at = [*x as f32 + 0.5, *y as f32, *z as f32 + 0.5];
        canvas.add_template_mob(identifier, event, at);
    }
}

/// Donnée d'entité après les remplacements de la liste `mobs` d'un élément de village abandonné, `None` si la
/// créature n'apparaît pas. Les deux listes de BDS (créées en 0x50d2920) : `minecraft:abandoned_mobs` (maisons)
/// change le villageois en zombie-villageois, `minecraft:abandoned_golems` (places) retire le golem. Les chats et
/// les animaux restent.
fn abandoned_marker<'a>(mobs: Option<&str>, data: &'a str) -> Option<&'a str> {
    match (mobs, data) {
        (
            Some("minecraft:abandoned_mobs"),
            "minecraft:villager_v2:minecraft:spawn_from_village",
        ) => Some("minecraft:zombie_villager_v2:from_village"),
        (Some("minecraft:abandoned_golems"), "minecraft:iron_golem:minecraft:from_village") => None,
        _ => Some(data),
    }
}

/// Identifiant et événement d'un bloc de données d'entité (`minecraft:cow`, `minecraft:cat:
/// minecraft:spawn_from_village`), `None` pour une autre donnée.
fn entity_marker(data: &str) -> Option<(&str, Option<&str>)> {
    let rest = data.strip_prefix("minecraft:")?;
    match rest.find(':') {
        Some(i) => Some((&data[..10 + i], Some(&rest[i + 1..]))),
        None => Some((data, None)),
    }
}

/// Bloc en `(x, y, z)` ; hors du chunk, terrain estimé (plein sous la surface, eau jusqu'au niveau de la mer,
/// air au-dessus).
///
/// shortcut: hors du chunk, ni grottes ni structures déjà posées, à reprendre si une pièce posée au bord d'un
/// chunk manque chez mc-rs (ou l'inverse).
fn block_at(canvas: &mut Canvas, x: i32, y: i32, z: i32) -> u32 {
    if let Some(b) = canvas.get(x, y, z) {
        return b;
    }
    if y < canvas.above_top_solid(x, z) {
        BLOCKS.stone
    } else if y < SEA_LEVEL {
        BLOCKS.water
    } else {
        BLOCKS.air
    }
}

/// Test d'appui (0xd3801f0) : centre deux blocs sous la pièce, puis les quatre coins un bloc sous elle ; la
/// pièce n'est pas posée si les cinq sont de l'air.
fn supported(canvas: &mut Canvas, bb: &BoundingBox) -> bool {
    if bb.x0 >= bb.x1 {
        return true;
    }
    let (mx, mz) = bb.center_xz();
    let y = bb.y0 - 1;
    [
        (mx, y - 1, mz),
        (bb.x0, y, bb.z0),
        (bb.x0, y, bb.z1),
        (bb.x1, y, bb.z1),
        (bb.x1, y, bb.z0),
    ]
    .iter()
    .any(|&(x, y, z)| block_at(canvas, x, y, z) != BLOCKS.air)
}

/// Fondations sous la couche inférieure de la pièce (bit 1 des drapeaux de l'élément) : pour chaque colonne
/// dont le bloc du bas n'est pas de l'air, `r(3)`, puis le bloc de fondation (0xd37ff90) posé vers le bas tant
/// que la case est de l'air ou un liquide, sur au plus `r + 2` blocs, dans le chunk.
///
/// shortcut: hors du chunk, le tirage dépend chez BDS de ce que le chunk voisin contient déjà (terrain seul ou
/// pièce posée) ; mc-rs le fait tirer si le terrain estimé n'est pas de l'air, à reprendre si les fondations
/// d'une pièce à cheval sur deux chunks diffèrent de BDS.
///
/// shortcut: BDS ne fait pas de fondations sous un bloc qui porte le drapeau 0x20 de ses propriétés (non
/// identifié, comme pour les avant-postes) ; mc-rs n'écarte que l'air.
fn foundations(canvas: &mut Canvas, probe: &BiomeProbe, bb: &BoundingBox, rng: &mut BedrockRandom) {
    let y0 = bb.y0;
    for x in bb.x0..=bb.x1 {
        for z in bb.z0..=bb.z1 {
            if block_at(canvas, x, y0, z) == BLOCKS.air {
                continue;
            }
            let fill = foundation_block(probe, x, y0, z);
            let depth = rng.next_int(3);
            let mut y = y0 - 1;
            while y > y0 - depth - 3 {
                match canvas.get(x, y, z) {
                    Some(b) if b == BLOCKS.air || is_liquid(b) => canvas.set(x, y, z, fill),
                    _ => break,
                }
                y -= 1;
            }
        }
    }
}

/// Bloc de fondation d'une colonne (0xd37ff90) : bloc de surface du biome, de la terre à la place de l'herbe.
///
/// shortcut: le bloc de surface est lu dans `data/biomes.json` sous le nom Java du biome, qui manque pour les
/// biomes renommés par Bedrock (plaines enneigées, taïga enneigée, badlands…) : de la terre leur est donnée,
/// juste tant que leur surface est de l'herbe.
fn foundation_block(probe: &BiomeProbe, x: i32, y: i32, z: i32) -> u32 {
    let biome = probe.name(x, y, z);
    match crate::biomes_vanilla::top_material(&format!("minecraft:{biome}")) {
        Some(top) if top != "minecraft:grass_block" => BLOCKS.get(top),
        _ => BLOCKS.dirt,
    }
}

/// Blocs qui tombent (sable, gravier) : propriété 0x10 de l'octet 0x133 de l'état chez BDS.
fn is_falling(id: u32) -> bool {
    matches!(
        BLOCKS.name_for(id),
        Some(
            "minecraft:sand"
                | "minecraft:red_sand"
                | "minecraft:gravel"
                | "minecraft:suspicious_sand"
                | "minecraft:suspicious_gravel"
        )
    ) || BLOCKS
        .name_for(id)
        .is_some_and(|n| n.ends_with("_concrete_powder"))
}

/// Support des blocs qui tombent autour de la pièce (bit 2 des drapeaux, 0xd3bdb00) : dans le carré de rayon
/// 12 autour du centre, si le bloc juste sous la pièce tombe, le premier bloc qui ne tombe pas sous sa colonne
/// est remplacé, s'il est de l'air ou de l'eau, par du grès (sous du sable), du grès rouge (sous du sable rouge)
/// ou de la pierre (0xd380190).
fn prop_falling_blocks(canvas: &mut Canvas, bb: &BoundingBox) {
    let (mx, mz) = bb.center_xz();
    let y = bb.y0 - 1;
    for x in mx - 12..=mx + 12 {
        for z in mz - 12..=mz + 12 {
            let Some(top) = canvas.get(x, y, z) else {
                continue;
            };
            if !is_falling(top) {
                continue;
            }
            let prop = match BLOCKS.name_for(top) {
                Some("minecraft:sand") => BLOCKS.get("minecraft:sandstone"),
                Some("minecraft:red_sand") => BLOCKS.get("minecraft:red_sandstone"),
                _ => BLOCKS.stone,
            };
            let mut below = y - 1;
            while let Some(b) = canvas.get(x, below, z) {
                if is_falling(b) {
                    below -= 1;
                    continue;
                }
                if b == BLOCKS.air || b == BLOCKS.water {
                    canvas.set(x, below, z, prop);
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    #[test]
    fn entity_markers_split_identifier_and_event() {
        assert_eq!(
            entity_marker("minecraft:villager_v2:minecraft:spawn_from_village"),
            Some((
                "minecraft:villager_v2",
                Some("minecraft:spawn_from_village")
            ))
        );
        assert_eq!(
            entity_marker("minecraft:cow"),
            Some(("minecraft:cow", None))
        );
        assert_eq!(entity_marker("chest"), None);
        let villager = "minecraft:villager_v2:minecraft:spawn_from_village";
        assert_eq!(
            abandoned_marker(Some("minecraft:abandoned_mobs"), villager),
            Some("minecraft:zombie_villager_v2:from_village")
        );
        assert_eq!(abandoned_marker(None, villager), Some(villager));
        let golem = "minecraft:iron_golem:minecraft:from_village";
        assert_eq!(
            abandoned_marker(Some("minecraft:abandoned_golems"), golem),
            None
        );
        let cat = "minecraft:cat:minecraft:spawn_from_village";
        assert_eq!(
            abandoned_marker(Some("minecraft:abandoned_mobs"), cat),
            Some(cat)
        );
    }

    /// Abandoned villages of a seed around the origin (start chunk, kind, start piece, bounds), to pick one to measure
    /// on BDS: `MCRS_DUMP_SEED=<seed> MCRS_RADIUS=<chunks> cargo test --release -p mc-rs-server --bin mc-rs-server
    /// list_abandoned_villages -- --ignored --nocapture`. With `MCRS_ALL=1`, every village.
    #[test]
    #[ignore]
    fn list_abandoned_villages() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let radius: i32 = std::env::var("MCRS_RADIUS").unwrap().parse().unwrap();
        let all = std::env::var("MCRS_ALL").is_ok();
        let probe = BiomeProbe::new(seed);
        let spread = GridStructure::Village.spread();
        for rx in spread.region_of(-radius)..=spread.region_of(radius) {
            for rz in spread.region_of(-radius)..=spread.region_of(radius) {
                let (sx, sz) = spread.candidate(seed, rx, rz);
                if !super::super::biome_ok(&probe, GridStructure::Village, sx, sz) {
                    continue;
                }
                if let Some(v) = assemble(&probe, seed, sx, sz).filter(|v| v.abandoned || all) {
                    println!(
                        "{sx},{sz} {:?} {} {} pièces {:?} abandonné {}",
                        v.kind,
                        v.pieces[0].element.name,
                        v.pieces.len(),
                        v.bounds,
                        v.abandoned
                    );
                }
            }
        }
    }

    /// Villages d'une graine autour de l'origine, avec leurs pièces :
    /// `MCRS_DUMP_SEED=<seed> MCRS_VILLAGE=<cx>,<cz> cargo test --release -p mc-rs-server --bin mc-rs-server
    /// dump_village -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_village() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED")
            .map(|s| s.parse().unwrap())
            .unwrap_or(SEED);
        let v = std::env::var("MCRS_VILLAGE").unwrap();
        let (cx, cz) = v.split_once(',').unwrap();
        let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
        let probe = BiomeProbe::new(seed);
        let village = assemble(&probe, seed, cx, cz).unwrap();
        println!("{:?} abandonné {}", village.kind, village.abandoned);
        for p in &village.pieces {
            println!(
                "{} {} rot {} pos {:?} bb {:?}",
                p.depth,
                p.element.name,
                p.rot.quarters(),
                p.pos,
                p.bb
            );
        }
        // Hauteurs de pose autour du village, pour rejouer l'assemblage hors de Rust.
        if let Ok(out) = std::env::var("MCRS_HEIGHTS_OUT") {
            let b = village.bounds;
            let mut cache = HashMap::new();
            let mut lines = Vec::new();
            for x in b.x0 - 48..=b.x1 + 48 {
                let row: Vec<String> = (b.z0 - 48..=b.z1 + 48)
                    .map(|z| piece_height(seed, &mut cache, x, z).to_string())
                    .collect();
                lines.push(format!("{x} {} {}", b.z0 - 48, row.join(",")));
            }
            std::fs::write(
                out,
                lines.join(
                    "
",
                ),
            )
            .unwrap();
        }
    }
}
