//! Passe des structures d'un chunk : chaque structure dont l'emprise peut toucher le chunk est rejouée
//! depuis le chunk qui la construit chez BDS, et seule la part du chunk est écrite.

use super::canvas::Canvas;
use super::placement::GridStructure;
use super::{biome_ok, desert_pyramid, igloo, jungle_temple, shipwreck, swamp_hut};
use crate::block_entities::BlockEntity;
use crate::world::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Chunks candidats de `kind` à `reach` chunks au plus du chunk `(cx, cz)`, acceptés par le test de biome.
pub(super) fn starts_near(
    probe: &BiomeProbe,
    seed: u64,
    kind: GridStructure,
    cx: i32,
    cz: i32,
    reach: i32,
) -> Vec<(i32, i32)> {
    let spread = kind.spread();
    let mut out = Vec::new();
    for rx in spread.region_of(cx - reach)..=spread.region_of(cx + reach) {
        for rz in spread.region_of(cz - reach)..=spread.region_of(cz + reach) {
            let (sx, sz) = spread.candidate(seed, rx, rz);
            if (sx - cx).abs() <= reach && (sz - cz).abs() <= reach && biome_ok(probe, kind, sx, sz)
            {
                out.push((sx, sz));
            }
        }
    }
    out
}

/// Bâtiment du temple d'un chunk candidat, d'après le biome au centre du chunk (`RandomScatteredLargeFeature`
/// de BDS 1.26.52.3, 0x4e86de0 : identifiants de biome Bedrock 2 désert, 12, 30 et 184 enneigés, 6 marais,
/// 21 et 22 jungle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TempleKind {
    DesertPyramid,
    Igloo,
    SwampHut,
    JunglePyramid,
}

pub(crate) fn temple_kind(probe: &BiomeProbe, cx: i32, cz: i32) -> Option<TempleKind> {
    let (x, z) = (cx * 16 + 8, cz * 16 + 8);
    match probe.name(x, probe.surface_y(x, z), z) {
        "desert" => Some(TempleKind::DesertPyramid),
        "snowy_plains" | "snowy_taiga" | "snowy_slopes" => Some(TempleKind::Igloo),
        "swamp" => Some(TempleKind::SwampHut),
        "jungle" | "bamboo_jungle" => Some(TempleKind::JunglePyramid),
        _ => None,
    }
}

/// Pose dans `grid` (grille pleine hauteur du chunk `(cx, cz)`) les structures qui le touchent ; rend
/// leurs block entities et leurs créatures.
pub(crate) fn place_structures(
    grid: &mut [u32],
    seed: u64,
    cx: i32,
    cz: i32,
) -> (Vec<BlockEntity>, Vec<super::StructureMob>) {
    let probe = BiomeProbe::new(seed);
    let seeds = ChunkSeeds::new(seed);
    let mut canvas = Canvas::new(grid, seed, cx, cz);
    for (sx, sz) in starts_near(
        &probe,
        seed,
        GridStructure::Shipwreck,
        cx,
        cz,
        shipwreck::REACH,
    ) {
        shipwreck::build(&mut canvas, &probe, &seeds, sx, sz);
    }
    // Le plus grand rayon des bâtiments du temple (la pyramide, sur 2 × 2 chunks).
    let reach = igloo::REACH
        .max(desert_pyramid::REACH)
        .max(swamp_hut::REACH)
        .max(jungle_temple::REACH);
    for (sx, sz) in starts_near(&probe, seed, GridStructure::Temple, cx, cz, reach) {
        match temple_kind(&probe, sx, sz) {
            Some(TempleKind::Igloo) => igloo::build(&mut canvas, &seeds, sx, sz),
            Some(TempleKind::SwampHut) => swamp_hut::build(&mut canvas, &seeds, sx, sz),
            Some(TempleKind::DesertPyramid) => desert_pyramid::build(&mut canvas, &seeds, sx, sz),
            Some(TempleKind::JunglePyramid) => jungle_temple::build(&mut canvas, &seeds, sx, sz),
            None => {}
        }
    }
    for (sx, sz) in starts_near(&probe, seed, GridStructure::BuriedTreasure, cx, cz, 0) {
        super::buried_treasure::build(&mut canvas, &seeds, sx, sz);
    }
    let reach = super::ruined_portal::REACH;
    for (sx, sz) in starts_near(&probe, seed, GridStructure::RuinedPortal, cx, cz, reach) {
        super::ruined_portal::build(&mut canvas, &probe, &seeds, sx, sz);
    }
    let ruins = starts_near(
        &probe,
        seed,
        GridStructure::OceanRuins,
        cx,
        cz,
        super::ocean_ruin::REACH,
    );
    super::ocean_ruin::build(&mut canvas, &probe, &seeds, &ruins);
    let reach = super::ocean_monument::REACH;
    let monuments = starts_near(&probe, seed, GridStructure::Monument, cx, cz, reach);
    let monuments = super::ocean_monument::build(&mut canvas, &seeds, &monuments);
    let reach = super::woodland_mansion::REACH;
    let mansions = starts_near(&probe, seed, GridStructure::Mansion, cx, cz, reach);
    super::woodland_mansion::build(&mut canvas, &seeds, &mansions);
    let villages = starts_near(
        &probe,
        seed,
        GridStructure::Village,
        cx,
        cz,
        super::village::REACH,
    );
    super::village::build(&mut canvas, &probe, &seeds, &villages);
    let reach = super::outpost::REACH;
    let outposts = starts_near(&probe, seed, GridStructure::PillagerOutpost, cx, cz, reach);
    super::outpost::build(&mut canvas, &seeds, &outposts);
    // Le fort avant la mine : chez BDS, la mine qui traverse un fort y creuse son couloir.
    super::stronghold::build(&mut canvas, &probe, &seeds);
    let mines = super::mineshaft::build(&mut canvas, &probe, &seeds);
    let reach = super::ancient_city::REACH;
    let cities = starts_near(&probe, seed, GridStructure::AncientCity, cx, cz, reach);
    super::ancient_city::build(&mut canvas, &seeds, &cities);
    // shortcut: la chambre d'épreuves efface la mine qu'elle croise ; chez BDS, la mine ne creuse rien dans la
    // chambre mais pose son plancher dans le vide des salles (une centaine de blocs sur la chambre relevée qui
    // croise une mine). À reprendre en marquant les blocs de la chambre dans `Canvas`.
    for structure in super::jigsaw_structure::ALL {
        let starts = starts_near(&probe, seed, structure.kind, cx, cz, structure.reach);
        structure.build(&mut canvas, &starts);
    }
    // `postProcessMobs` de BDS (0xd351430, seulement si `doMobSpawning`) : une fois toutes les structures posées,
    // les pièces de chaque départ qui touche le chunk tirent leurs créatures dans un générateur commun.
    //
    // shortcut: ce générateur ne dépend pas de la graine chez BDS (deux mondes de même graine relevés n'ont aucun
    // wagonnet en commun) ; mc-rs prend la graine du chunk, à reprendre si sa source est retrouvée.
    let mut mobs_rng = BedrockRandom::new(seeds.at(cx, cz));
    // shortcut: ordre des structures dans ce passage non relevé (monument, puis mine), à reprendre avec la source
    // du générateur.
    super::ocean_monument::place_mobs(&mut canvas, &mut mobs_rng, &monuments);
    super::mineshaft::place_minecarts(&mut canvas, &mut mobs_rng, &mines);
    canvas.finish_shapes();
    (canvas.block_entities, canvas.mobs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wagonnets à coffre d'une mine qui croise une chambre d'épreuves (graine 4817747595384169343) : chacun sur un
    /// rail posé avec lui, avec la table de butin des mines.
    #[test]
    fn mineshaft_minecarts_stand_on_rails() {
        let seed = 4_817_747_595_384_169_343;
        let mut carts = 0;
        for (cx, cz) in [(-87, -183), (-86, -184)] {
            let (grid, _, _, _, mobs) =
                crate::world::worldgen::noise_chunk::generate_chunk_grid(cx, cz, seed);
            for mob in mobs
                .iter()
                .filter(|m| m.identifier == "minecraft:chest_minecart")
            {
                let [x, y, z] = mob.position.map(|v| v as i32);
                let i = (y - crate::world::worldgen::noise_chunk::MIN_Y) as usize * 256
                    + (x & 15) as usize * 16
                    + (z & 15) as usize;
                assert_eq!(
                    crate::world::block_registry::BLOCKS.name_for(grid[i]),
                    Some("minecraft:rail")
                );
                let loot = mob.loot.as_ref().unwrap();
                assert_eq!(loot.table, "loot_tables/chests/abandoned_mineshaft.json");
                carts += 1;
            }
        }
        assert!(carts > 0);
    }

    /// Temples d'une graine autour de l'origine, avec leur bâtiment, lancé à la demande pour choisir des
    /// zones à relever sur BDS : `MCRS_DUMP_SEED=<seed> MCRS_RADIUS=<chunks> cargo test --release -p
    /// mc-rs-server --bin mc-rs-server list_temples -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_temples() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let radius: i32 = std::env::var("MCRS_RADIUS").unwrap().parse().unwrap();
        let probe = BiomeProbe::new(seed);
        let spread = GridStructure::Temple.spread();
        for rx in spread.region_of(-radius)..=spread.region_of(radius) {
            for rz in spread.region_of(-radius)..=spread.region_of(radius) {
                let (sx, sz) = spread.candidate(seed, rx, rz);
                if biome_ok(&probe, GridStructure::Temple, sx, sz) {
                    println!("{sx},{sz} {:?}", temple_kind(&probe, sx, sz));
                }
            }
        }
    }

    /// Structures de grille d'une graine autour de l'origine, avec le biome au centre du chunk :
    /// `MCRS_DUMP_SEED=<seed> MCRS_RADIUS=<chunks> MCRS_KIND=<nom de /locate> cargo test --release -p
    /// mc-rs-server --bin mc-rs-server list_structures -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_structures() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        let radius: i32 = std::env::var("MCRS_RADIUS").unwrap().parse().unwrap();
        let kind = GridStructure::from_locate_name(&std::env::var("MCRS_KIND").unwrap()).unwrap();
        let probe = BiomeProbe::new(seed);
        let spread = kind.spread();
        for rx in spread.region_of(-radius)..=spread.region_of(radius) {
            for rz in spread.region_of(-radius)..=spread.region_of(radius) {
                let (sx, sz) = spread.candidate(seed, rx, rz);
                if biome_ok(&probe, kind, sx, sz) {
                    let (x, z) = (sx * 16 + 8, sz * 16 + 8);
                    println!("{sx},{sz} {}", probe.name(x, probe.surface_y(x, z), z));
                }
            }
        }
    }

    /// Créatures posées par les structures dans des rectangles de chunks, pour les comparer aux entités d'une
    /// sauvegarde de BDS : `MCRS_DUMP_SEED=<seed> MCRS_RECTS="cx0,cz0,cx1,cz1;..." cargo test --release -p
    /// mc-rs-server --bin mc-rs-server dump_structure_mobs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_structure_mobs() {
        let seed: u64 = std::env::var("MCRS_DUMP_SEED").unwrap().parse().unwrap();
        for rect in std::env::var("MCRS_RECTS").unwrap().split(';') {
            let v: Vec<i32> = rect.split(',').map(|n| n.trim().parse().unwrap()).collect();
            for cx in v[0]..=v[2] {
                for cz in v[1]..=v[3] {
                    let (.., mobs) =
                        crate::world::worldgen::noise_chunk::generate_chunk_grid(cx, cz, seed);
                    for m in mobs {
                        let [x, y, z] = m.position;
                        println!(
                            "MOB {} {x} {y} {z} {}",
                            m.identifier,
                            m.event.unwrap_or_default()
                        );
                    }
                }
            }
        }
    }
}
