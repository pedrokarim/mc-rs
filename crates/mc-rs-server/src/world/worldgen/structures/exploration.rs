//! Structure visée par une carte d'exploration (fonction `exploration_map` des tables de butin et d'échange, et
//! carte remplie de même valeur donnée par `/give`).
//!
//! Relevé sur BDS 1.26.70.3 (suite `cartes`, harnais `give-<valeur>`, `tresor-naufrage`, `deja-generees` et
//! `locate`, graine 4817747595384169343) : la carte vise la structure que rend `/locate structure <type> true`
//! (nouveaux chunks seulement) depuis le lieu du tirage, limitée à la variante de la destination (village d'un
//! type, temple de la jungle, cabane des marais, pyramide, ruines chaudes). Un chunk de structure déjà généré
//! est sauté : après une visite du trésor de (216, -104), la carte et `/locate … true` passent à celui de
//! (72, -232). Trois cartes de suite visent le même trésor : BDS ne note pas les structures déjà visées.
//!
//! Le point suivi est celui de `/locate` avec sa hauteur : 64 pour les structures de Bedrock, la hauteur tirée
//! pour les chambres d'épreuves ((89, -24, 647)) ; la mine rend le coin nord-ouest de son chunk, comme `/locate`.
//! A camp map aims at the nearest camp of its structure, at the generation point of its tent ([`super::abandoned_camp`]).

use super::generate::{temple_kind, TempleKind};
use super::placement::GridStructure;
use super::village::VillageType;
use super::{abandoned_camp, locate_where, mineshaft, ocean_ruin};
use crate::world::worldgen::noise_chunk::BiomeProbe;

/// Ce que cherche une destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Any(GridStructure),
    Village(VillageType),
    Temple(TempleKind),
    WarmOceanRuins,
    Mineshaft,
    /// Camp of one structure of the `minecraft:abandoned_camp` set (identifier without `minecraft:`).
    Camp(&'static str),
}

fn target(destination: &str) -> Option<Target> {
    use GridStructure as G;
    Some(match destination {
        "monument" => Target::Any(G::Monument),
        "mansion" => Target::Any(G::Mansion),
        "buriedtreasure" | "buried_treasure" => Target::Any(G::BuriedTreasure),
        // shortcut: chambres d'épreuves cherchées comme les autres structures ; depuis (0, 0), BDS saute les cinq
        // candidats les plus proches ((103, 121), puis (-279, 169), (231, -361), (-471, -407), (-217, 649), aucun
        // dans un chunk généré sauf le premier) et vise (89, -24, 647), même après une visite de ce chunk. À
        // reprendre en relevant `/locate structure trial_chambers true` depuis plusieurs points.
        "trial_chambers" => Target::Any(G::TrialChambers),
        "buried_ancient_city" => Target::Any(G::AncientCity),
        "village_snowy" => Target::Village(VillageType::Snowy),
        "village_taiga" => Target::Village(VillageType::Taiga),
        "village_plains" => Target::Village(VillageType::Plains),
        "village_savanna" => Target::Village(VillageType::Savanna),
        "village_desert" => Target::Village(VillageType::Desert),
        "jungle_temple" => Target::Temple(TempleKind::JunglePyramid),
        "swamp_hut" => Target::Temple(TempleKind::SwampHut),
        "desert_pyramid" => Target::Temple(TempleKind::DesertPyramid),
        "warm_ocean_ruins" => Target::WarmOceanRuins,
        "buried_mineshaft" => Target::Mineshaft,
        "abandoned_camp_dappled_forest" => Target::Camp("abandoned_camp_dappled_forest"),
        "abandoned_camp_bamboo_jungle" => Target::Camp("abandoned_camp_bamboo_jungle"),
        "abandoned_camp_birch_forest" => Target::Camp("abandoned_camp_birch_forest"),
        "abandoned_camp_cherry_grove" => Target::Camp("abandoned_camp_cherry_grove"),
        "abandoned_camp_extreme_hills_plus_trees" => {
            Target::Camp("abandoned_camp_extreme_hills_plus_trees")
        }
        "abandoned_camp_flower_forest" => Target::Camp("abandoned_camp_flower_forest"),
        "abandoned_camp_pale_garden" => Target::Camp("abandoned_camp_pale_garden"),
        "abandoned_camp_swampland" => Target::Camp("abandoned_camp_swampland"),
        _ => return None,
    })
}

/// Point suivi par la carte de `destination` cherchée depuis `(x, z)`, en sautant les chunks de structure pour
/// lesquels `known` est vrai ; `None` pour une destination inconnue ou sans structure trouvée.
pub fn find(
    seed: u64,
    destination: &str,
    x: i32,
    z: i32,
    known: &dyn Fn(i32, i32) -> bool,
) -> Option<[i32; 3]> {
    let probe = BiomeProbe::new(seed);
    let grid = |kind: GridStructure, variant: &dyn Fn(i32, i32) -> bool| {
        locate_where(seed, kind, x, z, &|cx, cz| {
            !known(cx, cz) && variant(cx, cz)
        })
        .map(|(x, y, z)| [x, y, z])
    };
    match target(destination)? {
        Target::Any(kind) => grid(kind, &|_, _| true),
        Target::Village(kind) => grid(GridStructure::Village, &|cx, cz| {
            super::village::kind_at(&probe, cx, cz) == kind
        }),
        Target::Temple(kind) => grid(GridStructure::Temple, &|cx, cz| {
            temple_kind(&probe, cx, cz) == Some(kind)
        }),
        Target::WarmOceanRuins => grid(GridStructure::OceanRuins, &|cx, cz| {
            ocean_ruin::is_warm(&probe, cx, cz)
        }),
        Target::Camp(id) => grid(GridStructure::AbandonedCamp, &|cx, cz| {
            abandoned_camp::camp_at(&probe, cx, cz).is_some_and(|(camp, _)| camp == id)
        }),
        Target::Mineshaft => {
            mineshaft::locate_where(seed, x, z, &|cx, cz| !known(cx, cz)).map(|(x, z)| [x, 64, z])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    /// Points suivis par les cartes données par `/give filled_map 1 <valeur>` sur BDS 1.26.70.3, joueur en
    /// (0,5, 200, 0,5) (suite `cartes`), chunks d'apparition générés. Les chambres d'épreuves n'y sont pas (voir
    /// [`target`]).
    #[test]
    fn map_targets_match_bds() {
        let spawn = |cx: i32, cz: i32| cx.abs() <= 8 && cz.abs() <= 8;
        let cases: [(&str, [i32; 3]); 13] = [
            ("monument", [-120, 64, -808]),
            ("mansion", [5640, 64, 1832]),
            ("buriedtreasure", [216, 64, -104]),
            ("village_snowy", [-296, 64, 2888]),
            ("village_taiga", [-360, 64, 1736]),
            ("village_plains", [-376, 64, 760]),
            ("village_savanna", [72, 64, -440]),
            ("village_desert", [296, 64, -1960]),
            ("jungle_temple", [648, 64, -872]),
            ("swamp_hut", [-3896, 64, -3560]),
            ("buried_ancient_city", [1688, 64, -648]),
            ("buried_mineshaft", [288, 64, -304]),
            ("warm_ocean_ruins", [-600, 64, -472]),
        ];
        for (destination, expected) in cases {
            assert_eq!(
                find(SEED, destination, 0, 0, &spawn),
                Some(expected),
                "{destination}"
            );
        }
        assert_eq!(
            find(SEED, "desert_pyramid", 0, 0, &spawn),
            Some([88, 64, -2040])
        );
        let camps: [(&str, [i32; 3]); 8] = [
            ("abandoned_camp_bamboo_jungle", [4867, 102, 6292]),
            ("abandoned_camp_birch_forest", [228, 68, 1277]),
            ("abandoned_camp_cherry_grove", [3709, 104, 5732]),
            ("abandoned_camp_dappled_forest", [-3523, 64, -1948]),
            ("abandoned_camp_extreme_hills_plus_trees", [4493, 77, 2084]),
            ("abandoned_camp_flower_forest", [-4348, 102, 1981]),
            ("abandoned_camp_pale_garden", [756, 116, 7454]),
            ("abandoned_camp_swampland", [-3715, 64, -3420]),
        ];
        for (destination, expected) in camps {
            assert_eq!(
                find(SEED, destination, 0, 0, &spawn),
                Some(expected),
                "{destination}"
            );
        }
    }

    /// Harnais `deja-generees` : le chunk du trésor de (216, -104) visité, BDS vise celui de (72, -232).
    #[test]
    fn generated_chunk_is_skipped() {
        let visited = |cx: i32, cz: i32| (cx - 13).abs() <= 6 && (cz + 7).abs() <= 6;
        assert_eq!(
            find(SEED, "buriedtreasure", 0, 0, &visited),
            Some([72, 64, -232])
        );
    }
}
