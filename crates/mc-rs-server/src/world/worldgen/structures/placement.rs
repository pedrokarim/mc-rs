//! Placement des structures de l'overworld, comme BDS : grille de régions, un chunk candidat par région,
//! puis un test de biome.
//!
//! Bedrock reprend les grilles de Java (`spacing`, `separation`, sel des `structure_set` vanilla) mais tire
//! le décalage dans la région avec son propre générateur : un MT19937 initialisé avec les 32 bits de poids
//! faible de `rx * 341873128712 + rz * 132897987541 + graine + sel` ([`BedrockRandom`]). Le décalage est
//! `next_int(spacing - separation)` (« linéaire ») ou la moyenne entière de deux tirages (« triangulaire »),
//! d'abord en x puis en z.
//!
//! Les structures décrites par un `structure_set` des packs de BDS (ruines de sentier) et les chambres
//! d'épreuves tirent ce décalage avec `java.util.Random` semé par les 64 bits de la même somme, comme Java.
//!
//! Chaque réglage a été retrouvé sur les réponses de `/locate structure` de BDS 1.26.52.3 (graine
//! 4817747595384169343, origines tous les 750 blocs de -3000 à 3000) : tous les chunks rendus par BDS sont
//! le candidat de leur région (village 41/41, temple 24/24, ruines 55/55, monument 12/12, épave 34/34,
//! avant-poste 14/14, cité antique 10/10, manoir 1/1). Mesure complète et méthode : dev-docs/14.

use super::super::bedrock_random::BedrockRandom;
use super::super::rng::JavaRandom;

/// Répartition d'une structure sur la grille de régions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spread {
    /// Côté d'une région, en chunks.
    pub spacing: i32,
    /// Écart minimal entre deux structures voisines, en chunks.
    pub separation: i32,
    pub salt: i32,
    /// Moyenne de deux tirages au lieu d'un seul.
    pub triangular: bool,
    /// Tirages par `java.util.Random` au lieu du MT19937 de Bedrock.
    pub java: bool,
}

impl Spread {
    const fn new(spacing: i32, separation: i32, salt: i32, triangular: bool) -> Self {
        Self {
            spacing,
            separation,
            salt,
            triangular,
            java: false,
        }
    }

    /// Répartition linéaire tirée par le MT19937 de Bedrock.
    pub(crate) const fn linear(spacing: i32, separation: i32, salt: i32) -> Self {
        Self::new(spacing, separation, salt, false)
    }

    /// Placement `minecraft:random_spread` linéaire tiré par `java.util.Random`.
    const fn java(spacing: i32, separation: i32, salt: i32) -> Self {
        Self {
            spacing,
            separation,
            salt,
            triangular: false,
            java: true,
        }
    }

    /// Chunk candidat de la région `(rx, rz)`.
    pub fn candidate(&self, seed: u64, rx: i32, rz: i32) -> (i32, i32) {
        let mixed = self.region_seed(seed, rx, rz);
        let gap = self.spacing - self.separation;
        if self.java {
            let mut rng = JavaRandom::new(mixed as u64);
            let ox = rng.next_int(gap);
            let oz = rng.next_int(gap);
            return (rx * self.spacing + ox, rz * self.spacing + oz);
        }
        self.bedrock_candidate(mixed as u32, rx, rz).0
    }

    /// Candidat de la région `(rx, rz)` d'une répartition tirée par le MT19937 de Bedrock, avec le générateur
    /// après ses tirages : BDS passe ce générateur à la structure qui a fait le test (le départ d'une ruine
    /// sous-marine est tiré dans celui du dernier test de monument, voir `ocean_ruin`).
    pub fn bedrock_candidate_random(
        &self,
        seed: u64,
        rx: i32,
        rz: i32,
    ) -> ((i32, i32), BedrockRandom) {
        self.bedrock_candidate(self.region_seed(seed, rx, rz) as u32, rx, rz)
    }

    /// Graine de la région `(rx, rz)`.
    fn region_seed(&self, seed: u64, rx: i32, rz: i32) -> i64 {
        (rx as i64)
            .wrapping_mul(341_873_128_712)
            .wrapping_add((rz as i64).wrapping_mul(132_897_987_541))
            .wrapping_add(seed as i64)
            .wrapping_add(self.salt as i64)
    }

    fn bedrock_candidate(&self, mixed: u32, rx: i32, rz: i32) -> ((i32, i32), BedrockRandom) {
        let gap = self.spacing - self.separation;
        let mut rng = BedrockRandom::new(mixed);
        let mut offset = || {
            if self.triangular {
                (rng.next_int(gap) + rng.next_int(gap)) / 2
            } else {
                rng.next_int(gap)
            }
        };
        let ox = offset();
        let oz = offset();
        ((rx * self.spacing + ox, rz * self.spacing + oz), rng)
    }

    /// Région qui contient le chunk `c` (division arrondie vers le bas).
    pub fn region_of(&self, c: i32) -> i32 {
        c.div_euclid(self.spacing)
    }
}

/// Structures placées sur une grille de régions, avec le nom de `/locate structure` de Bedrock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GridStructure {
    Village,
    /// Pyramide du désert, temple de la jungle, cabane de sorcière ou igloo selon le biome.
    Temple,
    /// Ruines sous-marines (`ruins`).
    OceanRuins,
    Monument,
    Mansion,
    Shipwreck,
    PillagerOutpost,
    AncientCity,
    /// Trésor enfoui (`BuriedTreasureFeature`, 0x4e3f4a0 : grille de 4 chunks, écart 2, deux tirages par axe).
    BuriedTreasure,
    /// Portail en ruine (`RuinedPortalFeature`, 0x4e87a80 : grille de 40 chunks, écart 15, sans test de biome).
    RuinedPortal,
    /// Ruines de sentier (`structure_set` `minecraft:trail_ruins` du pack `vanilla_1.19.80`).
    TrailRuins,
    /// Chambres d'épreuves (réglages de Java : grille de 34 chunks, écart 12, sel 94251327).
    TrialChambers,
    /// Abandoned camps (`structure_set` `minecraft:abandoned_camp` of the `vanilla_1.26.50` pack): located for the
    /// exploration maps only, not in [`Self::ALL`] (neither placed nor answered by `/locate`).
    AbandonedCamp,
}

impl GridStructure {
    pub const ALL: [GridStructure; 12] = [
        Self::Village,
        Self::Temple,
        Self::OceanRuins,
        Self::Monument,
        Self::Mansion,
        Self::Shipwreck,
        Self::PillagerOutpost,
        Self::AncientCity,
        Self::BuriedTreasure,
        Self::RuinedPortal,
        Self::TrailRuins,
        Self::TrialChambers,
    ];

    /// Nom accepté par `/locate structure` (celui de Bedrock).
    pub fn locate_name(self) -> &'static str {
        match self {
            Self::Village => "village",
            Self::Temple => "temple",
            Self::OceanRuins => "ruins",
            Self::Monument => "monument",
            Self::Mansion => "mansion",
            Self::Shipwreck => "shipwreck",
            Self::PillagerOutpost => "pillager_outpost",
            Self::AncientCity => "ancient_city",
            Self::BuriedTreasure => "buried_treasure",
            Self::RuinedPortal => "ruined_portal",
            Self::TrailRuins => "trail_ruins",
            Self::TrialChambers => "trial_chambers",
            Self::AbandonedCamp => "abandoned_camp",
        }
    }

    pub fn from_locate_name(name: &str) -> Option<Self> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        Self::ALL.into_iter().find(|s| s.locate_name() == name)
    }

    pub fn spread(self) -> Spread {
        match self {
            Self::Village => Spread::new(34, 8, 10_387_312, true),
            Self::Temple => Spread::new(32, 8, 14_357_617, false),
            Self::OceanRuins => Spread::new(20, 8, 14_357_621, false),
            Self::Monument => Spread::new(32, 5, 10_387_313, true),
            Self::Mansion => Spread::new(80, 20, 10_387_319, true),
            Self::Shipwreck => Spread::new(24, 4, 165_745_295, false),
            Self::PillagerOutpost => Spread::new(80, 24, 165_745_296, true),
            Self::AncientCity => Spread::new(24, 8, 20_083_232, true),
            Self::BuriedTreasure => Spread::new(4, 2, 16_842_397, true),
            Self::RuinedPortal => Spread::new(40, 15, 40_552_231, false),
            Self::TrailRuins => Spread::java(34, 8, 83_469_867),
            Self::TrialChambers => Spread::java(34, 12, 94_251_327),
            Self::AbandonedCamp => Spread::java(37, 8, 91_231_127),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chunks rendus par `/locate structure` de BDS (graine 4817747595384169343) pour les placements tirés
    /// par `java.util.Random`.
    #[test]
    fn java_spreads_match_bds() {
        let seed = 4_817_747_595_384_169_343u64;
        let trial = GridStructure::TrialChambers.spread();
        assert_eq!(trial.candidate(seed, -6, -6), (-203, -195));
        let trail = GridStructure::TrailRuins.spread();
        assert_eq!(trail.candidate(seed, -7, -6), (-222, -182));
        assert_eq!(trail.candidate(seed, -3, 0), (-99, 3));
        // Chunks of the camp maps given by `/give filled_map 1 <15..22>` (suite `cartes`).
        let camp = GridStructure::AbandonedCamp.spread();
        assert_eq!(camp.candidate(seed, 8, 10), (304, 393));
        assert_eq!(camp.candidate(seed, 1, 12), (47, 466));
        assert_eq!(camp.candidate(seed, -7, -6), (-232, -214));
    }
}
