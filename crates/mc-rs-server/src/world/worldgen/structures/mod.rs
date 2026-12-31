//! Structures de l'overworld : placement (identique à BDS), `/locate`, génération.

pub(crate) mod abandoned_camp;
mod ancient_city;
pub(crate) mod bastion;
mod buried_treasure;
pub(crate) mod canvas;
pub mod exploration;
pub use canvas::StructureMob;
mod desert_pyramid;
pub(crate) mod generate;
mod igloo;
mod jigsaw;
mod jigsaw_placement;
mod jigsaw_structure;
pub(crate) use jigsaw_structure::{placement, Request as PlacementRequest};
mod jungle_temple;
pub mod mineshaft;
mod mineshaft_pieces;
mod ocean_monument;
mod ocean_ruin;
mod outpost;
mod piece;
pub(crate) mod place;
pub mod placement;
pub(crate) mod ruined_portal;
pub(crate) mod shapes;
mod shipwreck;
pub mod stronghold;
mod stronghold_pieces;
mod swamp_hut;
pub mod template;
mod template_block_entity;
pub(crate) mod terrain_adjustment;
mod village;
mod woodland_mansion;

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
        // Liste de BDS 1.26.52.3 (0x50bbe49, identifiants Bedrock 193, 29, 157, 188, 187, 194) : les biomes de
        // grotte y sont, car le biome est lu à la surface préliminaire du coin du chunk, souvent sous le relief.
        GridStructure::Mansion => &[
            "pale_garden",
            "dark_forest",
            "dripstone_caves",
            "lush_caves",
            "sulfur_caves",
        ],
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
        // Biome tags of each camp structure, read at its generation point (`abandoned_camp`).
        GridStructure::AbandonedCamp => &[],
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

/// `BiomeSource::containsOnly` (vtable + 0x38) : toutes les cases de 4 blocs du carré de rayon `r` autour de
/// `(x, z)`, à la hauteur `y`, ont un biome qui vérifie `ok`.
fn all_within(
    probe: &BiomeProbe,
    x: i32,
    y: i32,
    z: i32,
    r: i32,
    ok: impl Fn(&str) -> bool,
) -> bool {
    let qy = y >> 2;
    ((x - r) >> 2..=(x + r) >> 2)
        .all(|qx| ((z - r) >> 2..=(z + r) >> 2).all(|qz| ok(probe.name(qx << 2, qy << 2, qz << 2))))
}

/// Rayon du test de biome de `isFeatureChunk` chez BDS 1.26.52.3 (village 0x4fbb850, monument 0x4e5e7b0,
/// manoir 0x4fbc500, trésor 0x4e3f4a0 ; 0 pour les ruines 0x4e7d710, l'épave 0x4e9d1f0, l'avant-poste
/// 0x4e83110 et le temple 0x4e86b40).
fn biome_radius(kind: GridStructure) -> i32 {
    match kind {
        GridStructure::Village => 2,
        GridStructure::BuriedTreasure => 3,
        GridStructure::Monument => 16,
        GridStructure::Mansion => 32,
        _ => 0,
    }
}

/// Le candidat `(cx, cz)` de la grille accepte-t-il la structure ? Comme les `isFeatureChunk` de BDS : biome
/// lu autour du centre du chunk (`cx * 16 + 8`, `cz * 16 + 8`), dans le rayon de [`biome_radius`], à la
/// hauteur que le fournisseur de hauteurs de BDS donne pour le coin nord-ouest du chunk (surface
/// préliminaire) ; à y = -27 et au coin du chunk pour la cité antique. Le monument exige en plus des océans
/// ou des rivières dans un rayon de 29 blocs, l'épave un biome uniforme dans un rayon de 20 blocs (10 sur
/// une plage). Mesure contre BDS : dev-docs/14.
pub(crate) fn biome_ok(probe: &BiomeProbe, kind: GridStructure, cx: i32, cz: i32) -> bool {
    if kind == GridStructure::RuinedPortal {
        return true;
    }
    let (x, z) = (cx * 16 + 8, cz * 16 + 8);
    let mut y = probe.surface_y(cx * 16, cz * 16);
    if kind == GridStructure::Mansion {
        // BDS lit sa propre surface préliminaire (0x5288760 : densité initiale balayée par cellules de 8 blocs
        // depuis y = 248, seuil 50, à partir du décalage et du facteur du terrain, 0x5286980). Sur 32
        // candidats jugés par `/locate` de BDS, elle vaut celle de mc-rs plus 32 blocs (fenêtre compatible :
        // 32 à 35). Le même décalage appliqué aux villages les éloigne de BDS (81/84 au lieu de 83/84).
        // shortcut: décalage mesuré, pas porté ; à reprendre en portant 0x5286980 si un manoir de BDS manque
        // ou si un candidat accepté par mc-rs est refusé par BDS.
        y += 32;
    }
    match kind {
        // Biome au point de génération : centre de la pièce de départ, à la hauteur de départ.
        GridStructure::TrialChambers => {
            let seed = probe.seed();
            return jigsaw_structure::TRIAL_CHAMBERS
                .generation_point(seed, cx, cz)
                .is_some_and(|(x, y, z)| probe.name(x, y, z) != "deep_dark");
        }
        GridStructure::TrailRuins => {
            let seed = probe.seed();
            let allowed = allowed_biomes(kind);
            return jigsaw_structure::TRAIL_RUINS
                .generation_point(seed, cx, cz)
                .is_some_and(|(x, y, z)| allowed.contains(&probe.name(x, y, z)));
        }
        GridStructure::AbandonedCamp => return abandoned_camp::camp_at(probe, cx, cz).is_some(),
        // 0x4e3e390 : coin du chunk, y = -27 (hauteur de départ du puzzle), rayon 0.
        GridStructure::AncientCity => {
            return allowed_biomes(kind).contains(&probe.name(cx * 16, -27, cz * 16))
        }
        _ => {}
    }
    let allowed = allowed_biomes(kind);
    if !all_within(probe, x, y, z, biome_radius(kind), |b| allowed.contains(&b)) {
        return false;
    }
    match kind {
        GridStructure::Monument => {
            all_within(probe, x, y, z, 29, |b| MONUMENT_SURROUNDING.contains(&b))
        }
        GridStructure::Shipwreck => {
            // Biome du centre, puis le même partout dans un rayon de 20 blocs (10 pour les identifiants
            // Bedrock 15, 16 et 26 : rivage des champignons, plage, plage enneigée).
            let centre = probe.name(x, y, z);
            let r = if matches!(centre, "beach" | "snowy_beach") {
                10
            } else {
                20
            };
            all_within(probe, x, y, z, r, |b| b == centre)
        }
        _ => true,
    }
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
pub(super) const LOCATE_MAX_RING: i32 = 100;

/// `/locate structure` : position (`x`, `z`, au centre du chunk comme BDS) de la structure `kind`. Les
/// régions sont parcourues par anneaux autour de celle de l'origine ; dans le premier anneau qui a un candidat
/// accepté, BDS rend le premier dans l'ordre `rx` puis `rz` croissants, et non le plus proche (mesure du
/// 2026-12-04 contre `/locate` de BDS 1.26.52.3, 82 réponses par type : dev-docs/14).
pub fn locate(seed: u64, kind: GridStructure, x: i32, z: i32) -> Option<(i32, i32)> {
    locate_where(seed, kind, x, z, &|_, _| true).map(|(x, _, z)| (x, z))
}

/// [`locate`] limité aux candidats dont le chunk `(cx, cz)` passe `accept` : position rendue avec sa hauteur, 64
/// pour les structures de Bedrock (point que suit une carte d'exploration de BDS), la hauteur tirée pour les
/// structures puzzle portées de Java.
pub fn locate_where(
    seed: u64,
    kind: GridStructure,
    x: i32,
    z: i32,
    accept: &dyn Fn(i32, i32) -> bool,
) -> Option<(i32, i32, i32)> {
    let probe = BiomeProbe::new(seed);
    let spread = kind.spread();
    let (orx, orz) = (spread.region_of(x >> 4), spread.region_of(z >> 4));
    // Camps: the accepted candidate of the first ring that has one whose generation point is the nearest, as Java's
    // `getNearestGeneratedStructure`. On BDS 1.26.70.3 the birch forest camp map aims at (228, 1277) from (0, 0),
    // and not at the camp of (-1091, 708), met first in the order of the other structures and farther by 3 blocks
    // (its chunk corner is nearer) (suite `cartes`).
    let mut nearest: Option<(i64, (i32, i32, i32))> = None;
    for ring in 0..=LOCATE_MAX_RING {
        for rx in orx - ring..=orx + ring {
            for rz in orz - ring..=orz + ring {
                if (rx - orx).abs() != ring && (rz - orz).abs() != ring {
                    continue;
                }
                let (cx, cz) = spread.candidate(seed, rx, rz);
                if !biome_ok(&probe, kind, cx, cz) || !accept(cx, cz) {
                    continue;
                }
                if kind == GridStructure::AbandonedCamp {
                    if let Some((_, point)) = abandoned_camp::camp_at(&probe, cx, cz) {
                        let (dx, dz) = (i64::from(point.0 - x), i64::from(point.2 - z));
                        let d = dx * dx + dz * dz;
                        if nearest.is_none_or(|(best, _)| d < best) {
                            nearest = Some((d, point));
                        }
                    }
                    continue;
                }
                // Les structures puzzle portées de Java rendent leur point de génération, comme BDS.
                if let Some(s) = jigsaw_structure::ALL.iter().find(|s| s.kind == kind) {
                    return s.generation_point(seed, cx, cz);
                }
                return Some((cx * 16 + 8, 64, cz * 16 + 8));
            }
        }
        if let Some((_, point)) = nearest {
            return Some(point);
        }
    }
    None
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
        for (k, (n, refused, closer)) in &stats {
            println!("{k}: {n} réponses, {refused} refusées par mc-rs, {closer} candidats plus proches acceptés");
        }
        // Réponse de `locate` identique à celle de BDS (chunk rendu, puzzles ramenés à leur candidat).
        let mut same = std::collections::BTreeMap::<&str, (u32, u32)>::new();
        for e in &data {
            let Some(kind) = GridStructure::from_locate_name(e["kind"].as_str().unwrap()) else {
                continue;
            };
            let Some(found) = e["found"].as_array() else {
                continue;
            };
            let f = (
                found[0].as_i64().unwrap() as i32,
                found[1].as_i64().unwrap() as i32,
            );
            // Position exacte pour les structures puzzle portées de Java, chunk pour les autres.
            let exact = matches!(
                kind,
                GridStructure::TrialChambers | GridStructure::TrailRuins
            );
            let f = if exact { f } else { (f.0 >> 4, f.1 >> 4) };
            let (ox, oz) = (
                e["origin"][0].as_i64().unwrap() as i32,
                e["origin"][1].as_i64().unwrap() as i32,
            );
            let got = locate(seed, kind, ox, oz)
                .map(|(x, z)| if exact { (x, z) } else { (x >> 4, z >> 4) });
            let st = same.entry(kind.locate_name()).or_default();
            st.1 += 1;
            if got == Some(f) {
                st.0 += 1;
            } else {
                println!("{kind:?} depuis {ox},{oz} : BDS {f:?}, mc-rs {got:?}");
            }
        }
        for (k, (ok, n)) in same {
            println!("{k}: locate identique à BDS {ok}/{n}");
        }
    }

    /// Candidats de manoir jugés par `/locate structure mansion` de BDS 1.26.66, lancé au centre de chacun :
    /// 13 acceptés, 19 refusés, choisis là où la hauteur du test de biome change le verdict.
    #[test]
    fn mansion_candidates_match_bds() {
        let probe = BiomeProbe::new(4_817_747_595_384_169_343);
        let accepted = [
            (352, 114),
            (419, 337),
            (-1234, 24),
            (-391, -1241),
            (-4702, -2442),
            (-4705, 4174),
            (-4512, 911),
            (-4449, 2916),
            (-4076, -2702),
            (-3114, -3498),
            (-1661, -4771),
            (-1646, -1867),
            (1769, 1954),
        ];
        let refused = [
            (133, 209),
            (651, -1401),
            (1143, -60),
            (-3591, -2763),
            (-3414, -3812),
            (-2282, -4133),
            (-1784, -1411),
            (2435, 1718),
            (-19903, 2914),
            (-14057, 11890),
            (-2684, -13483),
            (3559, 12436),
            (5867, -3712),
            (6689, -12193),
            (12341, -7090),
            (13147, -1737),
            (13302, -14046),
            (18508, -8627),
            (19959, -3732),
        ];
        for (cx, cz) in accepted {
            assert!(
                biome_ok(&probe, GridStructure::Mansion, cx, cz),
                "manoir refusé en {cx}, {cz}"
            );
        }
        for (cx, cz) in refused {
            assert!(
                !biome_ok(&probe, GridStructure::Mansion, cx, cz),
                "manoir accepté en {cx}, {cz}"
            );
        }
    }

    /// `locate` rend un candidat accepté, et aucun candidat accepté ne le précède dans l'ordre de parcours.
    #[test]
    fn locate_returns_first_accepted_candidate() {
        let seed = 4_817_747_595_384_169_343u64;
        let probe = BiomeProbe::new(seed);
        let (fx, fz) = locate(seed, GridStructure::Village, 0, 0).expect("village");
        let (fcx, fcz) = (fx >> 4, fz >> 4);
        assert_eq!((fx & 15, fz & 15), (8, 8));
        assert!(biome_ok(&probe, GridStructure::Village, fcx, fcz));
        let spread = GridStructure::Village.spread();
        let (fr, frz) = (spread.region_of(fcx), spread.region_of(fcz));
        let ring = fr.abs().max(frz.abs());
        for rx in -ring..=ring {
            for rz in -ring..=ring {
                let r = rx.abs().max(rz.abs());
                if r < ring || (r == ring && (rx, rz) < (fr, frz)) {
                    let (cx, cz) = spread.candidate(seed, rx, rz);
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
