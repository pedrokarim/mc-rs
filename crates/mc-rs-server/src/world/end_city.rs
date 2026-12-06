//! Cités de l'End de BDS 1.26.52.3 (Linux) : placement, `/locate structure end_city`, création des pièces
//! ([`super::end_city_pieces`]), puis pose dans un chunk.
//!
//! Placement (`EndCityFeature::isFeatureChunk`, 0x4f400e0) : régions de 20 chunks, écart 11, sel 10387313,
//! décalage triangulaire (moyenne de deux `nextInt(9)`, x puis z) d'un MT19937 semé par la région. Le chunk
//! doit être à plus de 64 chunks du centre (`cx² + cz² > 4096`), puis la hauteur du départ doit atteindre 60.
//!
//! Hauteur du départ (0x4f402f0, `getYPosForStructure` de Java) : la rotation de la cité est le tirage 32
//! bits `& 3` d'un MT19937 semé par `cx + 10387313 cz` ; sur le relief seul du chunk, la plus petite des
//! hauteurs des colonnes (7, 7), (7, 7 ± 5), (7 ± 5, 7) et (7 ± 5, 7 ± 5), les signes suivant la rotation.
//! BDS prend la case libre au-dessus du plus haut bloc (Java prend le bloc), et la cité est posée à cette
//! hauteur, au centre du chunk.
//!
//! Création (0x4f40a30) : le générateur du test continue et tire toutes les pièces ; la rotation vient du
//! MT19937 de la hauteur.
//!
//! Pose : comme les forteresses, la passe des structures de `TheEndGenerator::postProcess` (0x5296930, puis
//! 0xca70f80) passe avant la décoration, avec un générateur semé par la graine du chunk ; chaque pièce qui
//! touche le chunk y pose son gabarit, puis ses blocs de données (`handleDataMarker`, 0x4f492d0) :
//! - `Chest` : le coffre du dessous, s'il est dans le chunk, reçoit la table
//!   `loot_tables/chests/end_city_treasure.json` et une graine `nextInt()` ;
//! - `Elytra` : un cadre tourné vers le sud avant rotation de la pièce, une élytre dedans ;
//! - `Sentry` : un shulker (entité, voir le raccourci de [`place_in_chunk`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::block_registry::BLOCKS;
use super::block_state_lookup;
use super::dimension_grid::DimGrid;
use super::end_city_pieces::{Bounds, CityPiece};
use super::end_terrain::{EndTerrain, HEIGHT};
use super::nether_fortress_pieces::Shapes;
use super::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::worldgen::structures::place::{self, Placement, TemplateSink};
use super::worldgen::structures::placement::Spread;
use super::worldgen::structures::template::Rotation;
use crate::block_entities::{BlockEntity, BlockEntityKind};

/// Grille des cités de l'End.
const SPREAD: Spread = Spread {
    spacing: 20,
    separation: 11,
    salt: 10_387_313,
    triangular: true,
    java: false,
};

/// Multiplicateur de `cz` dans la graine de la rotation (le sel de la grille).
const ROTATION_SALT: i32 = 10_387_313;
/// Hauteur minimale du départ.
const MIN_HEIGHT: i32 = 60;
/// Distance au centre, en chunks au carré, à dépasser.
const MIN_DISTANCE_SQ: i64 = 4096;
/// Rayon en chunks autour du départ dans lequel tiennent toutes les pièces (vérifié par
/// `cities_fit_in_reach`).
const REACH: i32 = 16;
/// Anneaux de régions parcourus par `/locate`.
const LOCATE_MAX_RING: i32 = 8;
/// Table de butin des coffres.
const LOOT: &str = "loot_tables/chests/end_city_treasure.json";

/// Cité créée : pièces dans l'ordre de création et boîte totale.
struct City {
    pieces: Vec<CityPiece>,
    bounds: Bounds,
}

/// Décalages `(x, z)` du second point de mesure de la hauteur selon la rotation.
const MEASURE_X: [i32; 4] = [12, 2, 2, 12];
const MEASURE_Z: [i32; 4] = [12, 12, 2, 2];

/// Rotation de la cité du chunk `(cx, cz)`.
fn rotation(cx: i32, cz: i32) -> usize {
    let seed = cz.wrapping_mul(ROTATION_SALT).wrapping_add(cx) as u32;
    (BedrockRandom::new(seed).next_u32() & 3) as usize
}

/// Hauteur du départ d'une cité dans le chunk `(cx, cz)` (0x4f402f0).
fn start_height(terrain: &EndTerrain, cx: i32, cz: i32) -> i32 {
    let mut grid = DimGrid::new(cx * 16, cz * 16, 0, HEIGHT);
    terrain.fill(&mut grid, cx, cz);
    let rot = rotation(cx, cz);
    let column = |x: i32, z: i32| {
        (0..HEIGHT)
            .rev()
            .find(|&y| grid.get_world(cx * 16 + x, y, cz * 16 + z) != BLOCKS.air)
            .map_or(0, |y| y + 1)
    };
    let (x1, z1) = (MEASURE_X[rot], MEASURE_Z[rot]);
    column(7, 7)
        .min(column(7, z1))
        .min(column(x1, 7))
        .min(column(x1, z1))
}

/// Départ de la région `(rx, rz)` s'il porte une cité : chunk, hauteur et générateur après le test.
fn start(seed: u64, rx: i32, rz: i32) -> Option<((i32, i32), i32, BedrockRandom)> {
    let ((cx, cz), rng) = SPREAD.bedrock_candidate_random(seed, rx, rz);
    let (x, z) = (cx as i64, cz as i64);
    if x * x + z * z <= MIN_DISTANCE_SQ {
        return None;
    }
    let height = start_height(&super::end_generator::terrain(seed), cx, cz);
    (height >= MIN_HEIGHT).then_some(((cx, cz), height, rng))
}

/// `/locate structure end_city` : centre du chunk de départ. Comme pour les structures de la grille de
/// l'overworld, les régions sont parcourues par anneaux autour de celle de l'origine, et BDS rend le premier
/// départ accepté du premier anneau qui en a un, dans l'ordre `rx` puis `rz` croissants (relevé : 13 réponses
/// de BDS 1.26.66.1, test `locate_matches_bds`).
pub fn locate(seed: u64, x: i32, z: i32) -> Option<(i32, i32)> {
    let (orx, orz) = (SPREAD.region_of(x >> 4), SPREAD.region_of(z >> 4));
    for ring in 0..=LOCATE_MAX_RING {
        for rx in orx - ring..=orx + ring {
            for rz in orz - ring..=orz + ring {
                if (rx - orx).abs() != ring && (rz - orz).abs() != ring {
                    continue;
                }
                if let Some(((cx, cz), _, _)) = start(seed, rx, rz) {
                    return Some((cx * 16 + 8, cz * 16 + 8));
                }
            }
        }
    }
    None
}

/// Cité de la région `(rx, rz)`, gardée en mémoire : chaque chunk de son emprise la redemande.
fn city(seed: u64, rx: i32, rz: i32) -> Option<Arc<City>> {
    type Cache = HashMap<(u64, i32, i32), Option<Arc<City>>>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let key = (seed, rx, rz);
    if let Some(found) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&key)) {
        return found.clone();
    }
    let built = start(seed, rx, rz).map(|((cx, cz), height, mut rng)| {
        let origin = (cx * 16 + 8, height, cz * 16 + 8);
        let rotation = Rotation::from_quarters(rotation(cx, cz));
        let pieces = super::end_city_pieces::create(&mut rng, origin, rotation);
        let bounds = pieces
            .iter()
            .skip(1)
            .fold(pieces[0].bounds, |b, p| b.union(&p.bounds));
        Arc::new(City { pieces, bounds })
    });
    let mut guard = CACHE.lock().unwrap();
    let cache = guard.get_or_insert_with(HashMap::new);
    if cache.len() > 256 {
        cache.clear();
    }
    cache.insert(key, built.clone());
    built
}

/// Grille d'un chunk de l'End vue comme destination d'un gabarit.
struct Sink<'a> {
    grid: &'a mut DimGrid,
    chunk: (i32, i32),
    shapes: &'a mut Shapes,
    block_entities: &'a mut Vec<BlockEntity>,
}

impl TemplateSink for Sink<'_> {
    fn near(&self, x: i32, z: i32) -> bool {
        let (x0, z0) = (self.chunk.0 * 16, self.chunk.1 * 16);
        (x0 - 1..=x0 + 16).contains(&x) && (z0 - 1..=z0 + 16).contains(&z)
    }

    fn contains(&self, x: i32, z: i32) -> bool {
        x >> 4 == self.chunk.0 && z >> 4 == self.chunk.1
    }

    fn set(&mut self, x: i32, y: i32, z: i32, block: u32) {
        if self.contains(x, z) {
            self.block_entities.retain(|b| b.position != [x, y, z]);
        }
        self.shapes
            .set(self.grid, self.chunk, HEIGHT, (x, y, z), block);
    }

    fn add_block_entity(&mut self, be: BlockEntity) {
        let [x, y, z] = be.position;
        if self.contains(x, z) && (0..HEIGHT).contains(&y) {
            self.block_entities.retain(|b| b.position != be.position);
            self.block_entities.push(be);
        }
    }
    /// Relevé sur les cités de BDS : la pièce qui a un coffre de chaque côté d'un bord de chunk ne tire, dans
    /// chacun des deux chunks, que la graine du coffre qui s'y trouve.
    fn seeds_outside_chunk(&self) -> bool {
        false
    }
}

/// Pose une pièce dans le chunk, puis ses blocs de données (0x4f492d0).
fn place_piece(sink: &mut Sink, piece: &CityPiece, rng: &mut BedrockRandom) {
    let placement = Placement {
        rotation: piece.rotation,
        ignore_air: !piece.overwrite,
        wood: None,
    };
    let markers = place::place_template(sink, &piece.template, piece.origin, &placement, rng);
    template_block_entities(sink, piece);
    for marker in markers {
        let (x, y, z) = marker.pos;
        if !sink.contains(x, z) {
            continue;
        }
        if marker.metadata.starts_with("Chest") {
            let below = [x, y - 1, z];
            if !(0..HEIGHT).contains(&below[1]) {
                continue;
            }
            if let Some(be) = sink
                .block_entities
                .iter_mut()
                .find(|b| b.position == below && b.kind == BlockEntityKind::Chest)
            {
                let seed = rng.next_int_unbounded() as u32;
                place::fill_loot(be, LOOT, seed);
            }
        } else if marker.metadata.starts_with("Elytra") {
            if !(0..HEIGHT).contains(&y) {
                continue;
            }
            elytra_frame(sink, piece.rotation, [x, y, z]);
        }
    }
}

/// Block entities écrites dans le gabarit, converties comme BDS les enregistre (relevé sur deux navires de
/// BDS 1.26.66.1) : bannières (`Base`, `Patterns`, `Type` 0), crâne (bloc choisi par `SkullType`, le gabarit
/// n'ayant qu'un bloc `skull` de Java 1.12), coffre de l'Ender, potions de l'alambic.
fn template_block_entities(sink: &mut Sink, piece: &CityPiece) {
    use mc_rs_nbt::tag::NbtTag;
    for b in &piece.template.blocks {
        let Some(nbt) = &b.nbt else {
            continue;
        };
        let (x, y, z) = place::world_pos(piece.origin, piece.rotation, b.pos);
        if !sink.contains(x, z) || !(0..HEIGHT).contains(&y) {
            continue;
        }
        let pos = [x, y, z];
        let int = |k: &str| match nbt.get(k) {
            Some(NbtTag::Int(v)) => *v,
            Some(NbtTag::Byte(v)) => i32::from(*v),
            _ => 0,
        };
        let id = match nbt.get("id") {
            Some(NbtTag::String(s)) => s.as_str(),
            _ => continue,
        };
        let block = sink.grid.get_world(x, y, z);
        let mut be = match (id, BLOCKS.name_for(block)) {
            ("Banner", _) => {
                let mut be = BlockEntity::new(BlockEntityKind::Banner, pos);
                for key in ["Base", "Patterns"] {
                    if let Some(v) = nbt.get(key) {
                        be.extra_nbt.insert(key.into(), v.clone());
                    }
                }
                be.extra_nbt.insert("Type".into(), NbtTag::Int(0));
                be
            }
            ("Skull", _) => {
                let skull_type = int("SkullType");
                if let Some(head) = SKULLS
                    .get(skull_type as usize)
                    .and_then(|name| block_state_lookup::with_name(block, name))
                {
                    sink.set(x, y, z, head);
                }
                let mut be = BlockEntity::new(BlockEntityKind::Skull, pos);
                be.extra_nbt
                    .insert("SkullType".into(), NbtTag::Byte(skull_type as i8));
                // Seize crans de 22,5° (`Rot` de Java) ; seul le cran 0 est relevé.
                be.extra_nbt
                    .insert("Rotation".into(), NbtTag::Float(int("Rot") as f32 * 22.5));
                be.extra_nbt.insert("MouthTickCount".into(), NbtTag::Int(0));
                be.extra_nbt
                    .insert("DoingAnimation".into(), NbtTag::Byte(0));
                be
            }
            (_, Some("minecraft:ender_chest")) => {
                BlockEntity::new(BlockEntityKind::EnderChest, pos)
            }
            (_, Some("minecraft:brewing_stand")) => {
                let mut be = BlockEntity::new(BlockEntityKind::BrewingStand, pos);
                if let Some(NbtTag::List(items)) = nbt.get("Items") {
                    for item in items {
                        if let Some((slot, stack)) = brewing_potion(item) {
                            if slot < be.items.len() {
                                be.items[slot] = stack;
                            }
                        }
                    }
                }
                be
            }
            _ => continue,
        };
        be.position = pos;
        sink.add_block_entity(be);
    }
}

/// Blocs de crâne de Bedrock dans l'ordre de `SkullType`.
const SKULLS: [&str; 7] = [
    "minecraft:skeleton_skull",
    "minecraft:wither_skeleton_skull",
    "minecraft:zombie_head",
    "minecraft:player_head",
    "minecraft:creeper_head",
    "minecraft:dragon_head",
    "minecraft:piglin_head",
];

/// Potion de l'alambic d'un gabarit : case de Bedrock (fioles en 1 à 3, en 0 à 2 chez Java) et objet.
///
/// shortcut: seule la potion des navires (`strong_healing`, identifiant 22 de PMMP `PotionTypeIds`) est
/// connue, à étendre quand un autre gabarit posera un alambic garni.
fn brewing_potion(
    item: &mc_rs_nbt::tag::NbtTag,
) -> Option<(usize, mc_rs_proto::packets::player::ItemStack)> {
    use mc_rs_nbt::tag::NbtTag;
    let NbtTag::Compound(c) = item else {
        return None;
    };
    let Some(NbtTag::Byte(slot)) = c.get("Slot") else {
        return None;
    };
    let Some(NbtTag::Compound(tag)) = c.get("tag") else {
        return None;
    };
    let meta = match tag.get("Potion") {
        Some(NbtTag::String(p)) if p == "minecraft:strong_healing" => 22,
        _ => return None,
    };
    let id = crate::item_registry::network_id("minecraft:potion")?;
    let mut potion = mc_rs_proto::packets::player::ItemStack::new(id, 1, 0);
    potion.meta = meta;
    Some((*slot as usize + 1, potion))
}

/// Cadre et son élytre : face `[sud, ouest, nord, est]` selon la rotation de la pièce.
fn elytra_frame(sink: &mut Sink, rotation: Rotation, pos: [i32; 3]) {
    const FACING: [u8; 4] = [3, 4, 2, 5];
    let facing = FACING[rotation.quarters()];
    let Some(frame) =
        block_state_lookup::resolve(&format!("minecraft:frame[facing_direction={facing}]"))
    else {
        return;
    };
    sink.set(pos[0], pos[1], pos[2], frame);
    let mut be = BlockEntity::new(BlockEntityKind::ItemFrame, pos);
    if let Some(id) = crate::item_registry::network_id("minecraft:elytra") {
        be.items = vec![mc_rs_proto::packets::player::ItemStack::new(id, 1, 0)];
    }
    sink.add_block_entity(be);
}

/// Pose dans `grid` (chunk `(cx, cz)`) les pièces des cités qui le touchent et rend leurs block entities
/// (coffres, cadres). Appelé avant la décoration, comme chez BDS.
///
/// shortcut: les shulkers des blocs `Sentry` (entités posées par 0x4f48ba0) ne sont pas créés, à ajouter
/// quand la génération pourra faire apparaître des entités.
pub fn place_in_chunk(
    grid: &mut DimGrid,
    cx: i32,
    cz: i32,
    seed: u64,
    block_entities: &mut Vec<BlockEntity>,
) {
    let mut rng: Option<BedrockRandom> = None;
    let mut shapes = Shapes::default();
    for rx in SPREAD.region_of(cx - REACH)..=SPREAD.region_of(cx + REACH) {
        for rz in SPREAD.region_of(cz - REACH)..=SPREAD.region_of(cz + REACH) {
            let Some(city) = city(seed, rx, rz) else {
                continue;
            };
            if !city.bounds.touches_chunk(cx, cz) {
                continue;
            }
            // Un générateur par type de structure, semé par la graine du chunk (0xca70f80).
            let rng =
                rng.get_or_insert_with(|| BedrockRandom::new(ChunkSeeds::new(seed).at(cx, cz)));
            let mut sink = Sink {
                grid,
                chunk: (cx, cz),
                shapes: &mut shapes,
                block_entities,
            };
            for piece in city
                .pieces
                .iter()
                .filter(|p| p.bounds.touches_chunk(cx, cz))
            {
                place_piece(&mut sink, piece, rng);
            }
        }
    }
    shapes.refresh(grid, cx, cz);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// `/locate structure end_city` de BDS 1.26.66.1 sur la graine de référence : (origine, réponse).
    const BDS_LOCATE: [((i32, i32), (i32, i32)); 13] = [
        ((0, 0), (-856, -920)),
        ((1000, 0), (1048, 392)),
        ((0, 1000), (72, 1720)),
        ((-1000, 0), (-1160, 40)),
        ((0, -1000), (-872, -1880)),
        ((1000, 1000), (680, 1080)),
        ((-1000, -1000), (-1208, -1240)),
        ((1000, -1000), (1304, -200)),
        ((-1000, 1000), (-2216, 88)),
        ((2000, 0), (1304, -200)),
        ((0, 2000), (72, 1720)),
        ((-2000, 0), (-2216, 88)),
        ((0, -2000), (-280, -2184)),
    ];

    #[test]
    fn locate_matches_bds() {
        for ((x, z), expected) in BDS_LOCATE {
            assert_eq!(locate(SEED, x, z), Some(expected), "depuis ({x}, {z})");
        }
    }

    /// Coffres des cités de BDS 1.26.66.1 sur la graine de référence (`LootTableSeed`), dont ceux de deux
    /// navires.
    const BDS_CHESTS: [([i32; 3], u32); 12] = [
        ([85, 113, 1693], 184_879_131),
        ([90, 89, 1723], 2_121_041_028),
        ([125, 131, 1649], 271_302_259),
        ([127, 131, 1649], 1_159_423_917),
        ([-1601, 110, -245], 709_490_007),
        ([-1557, 136, -316], 181_272_406),
        ([-1555, 136, -316], 272_174_118),
        ([-1549, 118, -247], 186_510_123),
        ([-1162, 99, 47], 461_209_409),
        ([-1160, 99, 49], 1_159_760_969),
        ([679, 101, 1071], 2_116_950_418),
        ([681, 101, 1073], 237_525_796),
    ];

    /// Autres block entities des deux navires de BDS, et une bannière de la même cité.
    const BDS_SHIP_ENTITIES: [(BlockEntityKind, [i32; 3]); 11] = [
        (BlockEntityKind::Banner, [44, 132, 1726]),
        (BlockEntityKind::EnderChest, [86, 113, 1693]),
        (BlockEntityKind::EnderChest, [90, 89, 1724]),
        (BlockEntityKind::Skull, [126, 135, 1642]),
        (BlockEntityKind::ItemFrame, [126, 132, 1649]),
        (BlockEntityKind::BrewingStand, [126, 134, 1667]),
        (BlockEntityKind::EnderChest, [-1601, 110, -246]),
        (BlockEntityKind::Skull, [-1556, 140, -323]),
        (BlockEntityKind::ItemFrame, [-1556, 137, -316]),
        (BlockEntityKind::BrewingStand, [-1556, 139, -298]),
        (BlockEntityKind::EnderChest, [-1549, 118, -246]),
    ];

    fn block_entities_at(pos: [i32; 3]) -> Vec<BlockEntity> {
        super::super::end_generator::generate_end_chunk(pos[0] >> 4, pos[2] >> 4, SEED).2
    }

    #[test]
    fn chests_and_ship_entities_match_bds() {
        for (pos, seed) in BDS_CHESTS {
            let found = block_entities_at(pos);
            let chest = found
                .iter()
                .find(|b| b.position == pos && b.kind == BlockEntityKind::Chest)
                .unwrap_or_else(|| panic!("coffre absent en {pos:?}"));
            let mut expected = BlockEntity::new(BlockEntityKind::Chest, pos);
            place::fill_loot(&mut expected, LOOT, seed);
            // Comparés en NBT : l'ordre des clés des enchantements dans `extra_data` n'est pas fixe.
            let nbt = |items: &[mc_rs_proto::packets::player::ItemStack]| {
                items
                    .iter()
                    .map(|i| crate::block_entities::item_compound(i, 0))
                    .collect::<Vec<_>>()
            };
            assert_eq!(chest.loot, expected.loot, "butin du coffre {pos:?}");
            let (mut chest, mut expected) = (chest.clone(), expected);
            chest.unpack_loot();
            expected.unpack_loot();
            assert_eq!(
                nbt(&chest.items),
                nbt(&expected.items),
                "butin du coffre {pos:?}"
            );
        }
        for (kind, pos) in BDS_SHIP_ENTITIES {
            let found = block_entities_at(pos);
            let be = found
                .iter()
                .find(|b| b.position == pos && b.kind == kind)
                .unwrap_or_else(|| panic!("{kind:?} absent en {pos:?}"));
            let nbt = be.to_compound();
            match kind {
                BlockEntityKind::ItemFrame => {
                    let Some(mc_rs_nbt::tag::NbtTag::Compound(item)) = nbt.get("Item") else {
                        panic!("cadre vide en {pos:?}");
                    };
                    assert_eq!(
                        item.get("Name"),
                        Some(&mc_rs_nbt::tag::NbtTag::String("minecraft:elytra".into()))
                    );
                }
                BlockEntityKind::Banner => {
                    assert_eq!(nbt.get("Base"), Some(&mc_rs_nbt::tag::NbtTag::Int(13)));
                    assert_eq!(nbt.get("Type"), Some(&mc_rs_nbt::tag::NbtTag::Int(0)));
                }
                BlockEntityKind::Skull => {
                    assert_eq!(nbt.get("SkullType"), Some(&mc_rs_nbt::tag::NbtTag::Byte(5)));
                }
                BlockEntityKind::BrewingStand => {
                    let potions: Vec<_> = be
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(_, i)| !i.is_air())
                        .map(|(slot, i)| (slot, i.meta))
                        .collect();
                    assert_eq!(potions, vec![(1, 22), (3, 22)], "alambic en {pos:?}");
                }
                _ => {}
            }
        }
    }

    /// Bannière et crânes d'une cité sauvegardés dans la LevelDB puis relus par un nouveau cache : même genre, même
    /// NBT, même bloc (la tête posée selon `SkullType`).
    #[test]
    fn banner_and_skulls_survive_save_and_reload() {
        use crate::world::chunk_cache::ChunkCache;
        let dir =
            std::env::temp_dir().join(format!("mc-rs-end-city-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let targets = [
            (BlockEntityKind::Banner, [44, 132, 1726]),
            (BlockEntityKind::Skull, [126, 135, 1642]),
            (BlockEntityKind::Skull, [-1556, 140, -323]),
        ];
        let open = || {
            ChunkCache::with_shared_storage(ChunkCache::open_shared_storage(&dir), SEED, "end", 2)
        };
        let mut generated = Vec::new();
        {
            let mut cache = open();
            for (kind, pos) in targets {
                let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
                cache.get_chunk(cx, cz);
                // Une valeur changée avant la sauvegarde prouve que la relecture vient du disque, pas d'une
                // nouvelle génération.
                let be = cache.block_entity_mut(pos).expect("block entity générée");
                assert_eq!(be.kind, kind, "{pos:?}");
                let (key, value) = match kind {
                    BlockEntityKind::Banner => ("Base", mc_rs_nbt::tag::NbtTag::Int(1)),
                    _ => ("Rotation", mc_rs_nbt::tag::NbtTag::Float(90.0)),
                };
                be.extra_nbt.insert(key.into(), value);
                let be = be.clone();
                generated.push((be.to_compound(), cache.get_block(pos[0], pos[1], pos[2])));
                assert!(
                    cache.save_chunk_now(cx, cz),
                    "chunk ({cx}, {cz}) non sauvegardé"
                );
            }
        }
        let mut cache = open();
        for ((kind, pos), (nbt, block)) in targets.into_iter().zip(generated) {
            let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
            cache.get_chunk(cx, cz);
            let be = cache.block_entity(pos).expect("block entity relue");
            assert_eq!(be.kind, kind, "{pos:?}");
            assert_eq!(be.to_compound(), nbt, "NBT relu en {pos:?}");
            assert_eq!(
                cache.get_block(pos[0], pos[1], pos[2]),
                block,
                "bloc relu en {pos:?}"
            );
        }
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cities_fit_in_reach() {
        for rx in -8..8 {
            for rz in -8..8 {
                let Some(city) = city(SEED, rx, rz) else {
                    continue;
                };
                let (cx, cz) = (city.pieces[0].origin.0 >> 4, city.pieces[0].origin.2 >> 4);
                let b = city.bounds;
                assert!(
                    b.min[0] >> 4 >= cx - REACH
                        && b.max[0] >> 4 <= cx + REACH
                        && b.min[2] >> 4 >= cz - REACH
                        && b.max[2] >> 4 <= cz + REACH,
                    "cité de la région ({rx}, {rz}) trop étendue : {b:?}"
                );
            }
        }
    }
}
