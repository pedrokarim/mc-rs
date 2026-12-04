//! Placement des structures de l'overworld, comme BDS : grille de régions, un chunk candidat par région,
//! puis un test de biome.
//!
//! Bedrock reprend les grilles de Java (`spacing`, `separation`, sel des `structure_set` vanilla) mais tire
//! le décalage dans la région avec son propre générateur : un MT19937 initialisé avec les 32 bits de poids
//! faible de `rx * 341873128712 + rz * 132897987541 + graine + sel` ([`BedrockRandom`]). Le décalage est
//! `next_int(spacing - separation)` (« linéaire ») ou la moyenne entière de deux tirages (« triangulaire »),
//! d'abord en x puis en z.
//!
//! Chaque réglage a été retrouvé sur les réponses de `/locate structure` de BDS 1.26.52.3 (graine
//! 4817747595384169343, origines tous les 750 blocs de -3000 à 3000) : tous les chunks rendus par BDS sont
//! le candidat de leur région (village 41/41, temple 24/24, ruines 55/55, monument 12/12, épave 34/34,
//! avant-poste 14/14, cité antique 10/10, manoir 1/1). Mesure complète et méthode : dev-docs/14.

use super::super::bedrock_random::BedrockRandom;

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
}

impl Spread {
    const fn new(spacing: i32, separation: i32, salt: i32, triangular: bool) -> Self {
        Self {
            spacing,
            separation,
            salt,
            triangular,
        }
    }

    /// Chunk candidat de la région `(rx, rz)`.
    pub fn candidate(&self, seed: u64, rx: i32, rz: i32) -> (i32, i32) {
        let mixed = (rx as i64)
            .wrapping_mul(341_873_128_712)
            .wrapping_add((rz as i64).wrapping_mul(132_897_987_541))
            .wrapping_add(seed as i64)
            .wrapping_add(self.salt as i64);
        let mut rng = BedrockRandom::new(mixed as u32);
        let gap = self.spacing - self.separation;
        let mut offset = || {
            if self.triangular {
                (rng.next_int(gap) + rng.next_int(gap)) / 2
            } else {
                rng.next_int(gap)
            }
        };
        let ox = offset();
        let oz = offset();
        (rx * self.spacing + ox, rz * self.spacing + oz)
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
}

impl GridStructure {
    pub const ALL: [GridStructure; 8] = [
        Self::Village,
        Self::Temple,
        Self::OceanRuins,
        Self::Monument,
        Self::Mansion,
        Self::Shipwreck,
        Self::PillagerOutpost,
        Self::AncientCity,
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
        }
    }
}
