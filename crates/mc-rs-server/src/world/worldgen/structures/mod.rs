//! Structures de l'overworld : placement (identique à BDS), `/locate`, génération.

mod buried_treasure;
pub(crate) mod canvas;
mod desert_pyramid;
pub(crate) mod generate;
mod igloo;
mod jungle_temple;
pub mod mineshaft;
mod piece;
pub(crate) mod place;
pub mod placement;
mod shapes;
mod shipwreck;
pub mod stronghold;
mod swamp_hut;
pub mod template;

use super::noise_chunk::BiomeProbe;
use placement::GridStructure;

/// Biomes où chaque structure peut naître (étiquettes `has_structure` de vanilla, résolues).
fn allowed_biomes(kind: GridStructure) -> &'static [&'static str] {
    match kind {
        GridStructure::Village => &[
            "plains",
            "meadow",
            "desert",
            "savanna",
            "snowy_plains",
            "taiga",
            // Bedrock seulement : BDS accepte un village en taïga enneigée (dev-docs/14).
            "snowy_taiga",
        ],
        GridStructure::Temple => &[
            "desert",
            "jungle",
            "bamboo_jungle",
            "swamp",
            "snowy_plains",
            "snowy_slopes",
            "snowy_taiga",
        ],
        GridStructure::OceanRuins => &[
            "cold_ocean",
            "deep_cold_ocean",
            "deep_frozen_ocean",
            "deep_ocean",
            "frozen_ocean",
            "ocean",
            "deep_lukewarm_ocean",
            "lukewarm_ocean",
            "warm_ocean",
        ],
        GridStructure::Monument => &[
            "deep_cold_ocean",
            "deep_frozen_ocean",
            "deep_lukewarm_ocean",
            "deep_ocean",
        ],
        GridStructure::Mansion => &["dark_forest", "pale_garden"],
        GridStructure::Shipwreck => &[
            "cold_ocean",
            "deep_cold_ocean",
            "deep_frozen_ocean",
            "deep_lukewarm_ocean",
            "deep_ocean",
            "frozen_ocean",
            "lukewarm_ocean",
            "ocean",
            "warm_ocean",
            "beach",
            "snowy_beach",
        ],
        // Identifiants Bedrock 16, 26, 25 et 15 du constructeur de `BuriedTreasureFeature` ; le 15 (rivage
        // des champs de champignons) n'existe plus dans la génération actuelle.
        GridStructure::BuriedTreasure => &["beach", "snowy_beach", "stony_shore"],
        GridStructure::RuinedPortal => &[],
        // Étiquette `has_structure_trail_ruins` des biomes du pack `vanilla` de BDS : taiga, cold_taiga,
        // mega_taiga, redwood_taiga_mutated, birch_forest_mutated et jungle.
        GridStructure::TrailRuins => &[
            "taiga",
            "snowy_taiga",
            "old_growth_pine_taiga",
            "old_growth_spruce_taiga",
            "old_growth_birch_forest",
            "jungle",
        ],
        // Tous les biomes de l'overworld sauf la deep dark (test à part dans `biome_ok`).
        GridStructure::TrialChambers => &[],
        GridStructure::PillagerOutpost => &[
            "cherry_grove",
            "desert",
            "frozen_peaks",
            "grove",
            "jagged_peaks",
            "meadow",
            "plains",
            "savanna",
            "snowy_plains",
            "snowy_slopes",
            "stony_peaks",
            "taiga",
            // Bedrock seulement, comme le village.
            "snowy_taiga",
        ],
        GridStructure::AncientCity => &["deep_dark"],
    }
}

/// Biomes qu'un monument tolère autour de lui (étiquette `required_ocean_monument_surrounding` de vanilla :
/// océans et rivières).
const MONUMENT_SURROUNDING: &[&str] = &[
    "cold_ocean",
    "deep_cold_ocean",
    "deep_frozen_ocean",
    "deep_lukewarm_ocean",
    "deep_ocean",
    "frozen_ocean",
    "lukewarm_ocean",
    "ocean",
    "warm_ocean",
    "river",
    "frozen_river",
];

/// Le candidat `(cx, cz)` de la grille accepte-t-il la structure ? Biome lu au centre du chunk
/// (`cx * 16 + 8`, `cz * 16 + 8`) : à la surface préliminaire du terrain pour les structures de surface, à
/// y = -27 pour la cité antique (hauteur de départ de son puzzle). Le monument exige en plus des océans ou des
/// rivières dans un rayon de 29 blocs, comme vanilla. Mesure contre BDS : dev-docs/14.
pub(crate) fn biome_ok(probe: &BiomeProbe, kind: GridStructure, cx: i32, cz: i32) -> bool {
    if kind == GridStructure::RuinedPortal {
        return true;
    }
    let (x, z) = (cx * 16 + 8, cz * 16 + 8);
    let y = match kind {
        GridStructure::AncientCity => -27,
        // shortcut: hauteur de départ fixée au milieu de `uniform(-40, -20)` de Java, à reprendre avec la
        // génération des chambres (le tirage de la hauteur précède le test de biome).
        GridStructure::TrialChambers => -30,
        // `start_height` absolu -15 projeté sur la surface (`heightmap_projection: world_surface`).
        GridStructure::TrailRuins => probe.surface_y(x, z) - 15,
        _ => probe.surface_y(x, z),
    };
    if kind == GridStructure::TrialChambers {
        return probe.name(x, y, z) != "deep_dark";
    }
    if !allowed_biomes(kind).contains(&probe.name(x, y, z)) {
        return false;
    }
    if kind == GridStructure::Monument {
        // `BiomeSource.getBiomesWithin(x, y, z, 29)` : toutes les cases de 4 blocs du carré.
        let (q0x, q0z, qy) = ((x - 29) >> 2, (z - 29) >> 2, y >> 2);
        let (q1x, q1z) = ((x + 29) >> 2, (z + 29) >> 2);
        for qx in q0x..=q1x {
            for qz in q0z..=q1z {
                if !MONUMENT_SURROUNDING.contains(&probe.name(qx << 2, qy << 2, qz << 2)) {
                    return false;
                }
            }
        }
    }
    if kind == GridStructure::BuriedTreasure {
        // `0x4e3f4a0` : test du `BiomeSource` dans un rayon de 3 blocs, comme celui du monument.
        let (q0x, q0z, qy) = ((x - 3) >> 2, (z - 3) >> 2, y >> 2);
        let (q1x, q1z) = ((x + 3) >> 2, (z + 3) >> 2);
        let allowed = allowed_biomes(kind);
        for qx in q0x..=q1x {
            for qz in q0z..=q1z {
                if !allowed.contains(&probe.name(qx << 2, qy << 2, qz << 2)) {
                    return false;
                }
            }
        }
    }
    true
}

/// Chunk de la structure `kind` dans la région `(rx, rz)`, s'il y en a une.
pub fn structure_in_region(
    probe: &BiomeProbe,
    seed: u64,
    kind: GridStructure,
    rx: i32,
    rz: i32,
) -> Option<(i32, i32)> {
    let (cx, cz) = kind.spread().candidate(seed, rx, rz);
    biome_ok(probe, kind, cx, cz).then_some((cx, cz))
}

/// Anneaux de régions parcourus au plus par `/locate structure`.
const LOCATE_MAX_RING: i32 = 100;

/// `/locate structure` : position (`x`, `z`, au centre du chunk comme BDS) de la structure `kind` la plus
/// proche de `(x, z)`, en parcourant les régions par anneaux autour de celle de l'origine. Le parcours
/// s'arrête dès qu'aucun candidat d'un anneau plus lointain ne peut battre le meilleur trouvé.
///
/// Chaque position rendue est celle d'une structure que BDS génère (mêmes candidats, même test de
/// biome) ; quand plusieurs structures sont proches, BDS n'en rend pas toujours la plus proche et son
/// ordre de recherche n'est pas encore identifié (dev-docs/14).
pub fn locate(seed: u64, kind: GridStructure, x: i32, z: i32) -> Option<(i32, i32)> {
    let probe = BiomeProbe::new(seed);
    let spread = kind.spread();
    let (orx, orz) = (spread.region_of(x >> 4), spread.region_of(z >> 4));
    let mut best: Option<((i32, i32), i64)> = None;
    for ring in 0..=LOCATE_MAX_RING {
        if let Some((_, d2)) = best {
            // Un candidat de l'anneau `ring` est au moins à `(ring - 1) * spacing` chunks de l'origine.
            let min = ((ring - 1).max(0) * spread.spacing * 16) as i64;
            if min * min > d2 {
                break;
            }
        }
        for rx in orx - ring..=orx + ring {
            for rz in orz - ring..=orz + ring {
                if (rx - orx).abs() != ring && (rz - orz).abs() != ring {
                    continue;
                }
                let (cx, cz) = spread.candidate(seed, rx, rz);
                let (dx, dz) = ((cx * 16 + 8 - x) as i64, (cz * 16 + 8 - z) as i64);
                let d2 = dx * dx + dz * dz;
                if best.is_some_and(|(_, b)| b <= d2) || !biome_ok(&probe, kind, cx, cz) {
                    continue;
                }
                best = Some(((cx, cz), d2));
            }
        }
    }
    best.map(|((cx, cz), _)| (cx * 16 + 8, cz * 16 + 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Comparaison avec `/locate structure` de BDS : `MCRS_LOCATE_BDS=<locate_bds.json>`
    /// (`[{kind, origin: [x, z], found: [x, z] | null}]`, graine 4817747595384169343) puis
    /// `cargo test --release -p mc-rs-server --bin mc-rs-server locate_matches_bds -- --ignored --nocapture`.
    /// Pour chaque réponse de BDS : le chunk rendu doit être accepté, et tout candidat plus proche refusé.
    #[test]
    #[ignore]
    fn locate_matches_bds() {
        let path = std::env::var("MCRS_LOCATE_BDS").expect("MCRS_LOCATE_BDS");
        let data: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let seed = 4_817_747_595_384_169_343u64;
        let probe = BiomeProbe::new(seed);
        let y: i32 = std::env::var("MCRS_PROBE_Y")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(64);
        let mut stats = std::collections::BTreeMap::<&str, (u32, u32, u32)>::new();
        for e in &data {
            let Some(kind) = GridStructure::from_locate_name(e["kind"].as_str().unwrap()) else {
                continue;
            };
            let Some(found) = e["found"].as_array() else {
                continue;
            };
            let (fx, fz) = (
                found[0].as_i64().unwrap() as i32,
                found[1].as_i64().unwrap() as i32,
            );
            let (ox, oz) = (
                e["origin"][0].as_i64().unwrap() as i32,
                e["origin"][1].as_i64().unwrap() as i32,
            );
            let spread = kind.spread();
            let (mut fcx, mut fcz) = (fx >> 4, fz >> 4);
            if matches!(
                kind,
                GridStructure::TrailRuins | GridStructure::TrialChambers
            ) {
                // BDS rend la position de la pièce de départ du puzzle, à un chunk au plus du candidat.
                let (rx, rz) = (spread.region_of(fcx), spread.region_of(fcz));
                for (cx, cz) in (rx - 1..=rx + 1)
                    .flat_map(|a| (rz - 1..=rz + 1).map(move |b| (a, b)))
                    .map(|(a, b)| spread.candidate(seed, a, b))
                {
                    if (cx - fcx).abs() <= 1 && (cz - fcz).abs() <= 1 {
                        (fcx, fcz) = (cx, cz);
                    }
                }
            }
            let dist2 = |cx: i32, cz: i32| {
                let (dx, dz) = ((cx * 16 + 8 - ox) as i64, (cz * 16 + 8 - oz) as i64);
                dx * dx + dz * dz
            };
            let st = stats.entry(kind.locate_name()).or_default();
            st.0 += 1;
            if !biome_ok(&probe, kind, fcx, fcz) {
                st.1 += 1;
                println!(
                    "{kind:?} rendu par BDS refusé : chunk {fcx},{fcz} biome {}",
                    probe.name(fcx * 16 + 8, y, fcz * 16 + 8)
                );
            }
            let (orx, orz) = (spread.region_of(ox >> 4), spread.region_of(oz >> 4));
            let ring_of = |cx: i32, cz: i32| {
                (spread.region_of(cx) - orx)
                    .abs()
                    .max((spread.region_of(cz) - orz).abs())
            };
            let fring = ring_of(fcx, fcz);
            let ring_mode = std::env::var("MCRS_RING").is_ok();
            for rx in orx - fring - 1..=orx + fring + 1 {
                for rz in orz - fring - 1..=orz + fring + 1 {
                    let (cx, cz) = spread.candidate(seed, rx, rz);
                    if (cx, cz) == (fcx, fcz) {
                        continue;
                    }
                    let ring = (rx - orx).abs().max((rz - orz).abs());
                    let better = if ring_mode {
                        ring < fring || (ring == fring && dist2(cx, cz) < dist2(fcx, fcz))
                    } else {
                        dist2(cx, cz) < dist2(fcx, fcz)
                    };
                    if better && biome_ok(&probe, kind, cx, cz) {
                        st.2 += 1;
                        println!(
                            "{kind:?} candidat meilleur accepté : chunk {cx},{cz} (anneau {ring} contre {fring}) biome {}",
                            probe.name(cx * 16 + 8, y, cz * 16 + 8)
                        );
                    }
                }
            }
        }
        for (k, (n, refused, closer)) in stats {
            println!("{k}: {n} réponses, {refused} refusées par mc-rs, {closer} candidats plus proches acceptés");
        }
    }

    /// `locate` rend un candidat accepté, et aucun candidat accepté n'est plus proche.
    #[test]
    fn locate_returns_nearest_accepted_candidate() {
        let seed = 4_817_747_595_384_169_343u64;
        let probe = BiomeProbe::new(seed);
        let (x, z) = (0, 0);
        let (fx, fz) = locate(seed, GridStructure::Village, x, z).expect("village");
        let (fcx, fcz) = (fx >> 4, fz >> 4);
        assert_eq!((fx & 15, fz & 15), (8, 8));
        assert!(biome_ok(&probe, GridStructure::Village, fcx, fcz));
        let spread = GridStructure::Village.spread();
        let d2 = |cx: i32, cz: i32| {
            let (dx, dz) = ((cx * 16 + 8 - x) as i64, (cz * 16 + 8 - z) as i64);
            dx * dx + dz * dz
        };
        for rx in -4..=4 {
            for rz in -4..=4 {
                let (cx, cz) = spread.candidate(seed, rx, rz);
                if d2(cx, cz) < d2(fcx, fcz) {
                    assert!(!biome_ok(&probe, GridStructure::Village, cx, cz));
                }
            }
        }
    }
    /// Candidats de la grille jugés par BDS (`/locate` lancé au centre de chaque candidat) :
    /// `MCRS_CANDIDATES_BDS=<candidates_bds.json>` (`[{kind, cx, cz, valid}]`).
    #[test]
    #[ignore]
    fn candidates_match_bds() {
        let path = std::env::var("MCRS_CANDIDATES_BDS").expect("MCRS_CANDIDATES_BDS");
        let data: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let probe = BiomeProbe::new(4_817_747_595_384_169_343);
        let y: i32 = std::env::var("MCRS_PROBE_Y")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(64);
        let mut stats = std::collections::BTreeMap::<&str, [u32; 4]>::new();
        for e in &data {
            let Some(kind) = GridStructure::from_locate_name(e["kind"].as_str().unwrap()) else {
                continue;
            };
            let (cx, cz) = (
                e["cx"].as_i64().unwrap() as i32,
                e["cz"].as_i64().unwrap() as i32,
            );
            let bds = e["valid"].as_bool().unwrap();
            let ours = biome_ok(&probe, kind, cx, cz);
            let st = stats.entry(kind.locate_name()).or_default();
            st[(bds as usize) * 2 + ours as usize] += 1;
            if std::env::var("MCRS_ALL").is_ok()
                && kind.locate_name() == std::env::var("MCRS_ALL").unwrap()
            {
                println!(
                    "TOUS {kind:?} {cx},{cz} BDS {bds} biome {}",
                    probe.name(cx * 16 + 8, y, cz * 16 + 8)
                );
            }
            if bds != ours && std::env::var("MCRS_VERBOSE").is_ok() {
                println!(
                    "{kind:?} {cx},{cz} BDS {bds} mc-rs {ours} biome {}",
                    probe.name(cx * 16 + 8, y, cz * 16 + 8)
                );
            }
        }
        for (k, [nn, ny, yn, yy]) in stats {
            println!(
                "{k}: accord {}/{} (BDS non/mc-rs oui {ny}, BDS oui/mc-rs non {yn})",
                nn + yy,
                nn + ny + yn + yy
            );
        }
    }
}
