//! Piliers d'obsidienne de l'End (`SpikeFeature`), relevés sur un monde de BDS 1.26.66.1.
//!
//! Les dix piliers sont posés sur un cercle de rayon 42 autour du portail de sortie. Le rang `l` (0 à 9)
//! de chaque position vient d'un mélange de `0..10` par un Mersenne Twister initialisé avec les 32 bits
//! faibles de la graine (voir [`shuffled`]). Le rang donne le rayon `2 + l / 3`, la hauteur `76 + 3 l` et la
//! cage de fer (rangs 1 et 2). Comme dans Java 1.12 : obsidienne sur `dx² + dz² <= r² + 1` sous la
//! hauteur, air au-dessus de y = 65 dans la boîte du pilier, un bloc de bedrock au sommet et le cristal
//! juste au-dessus.

use super::block_registry::BLOCKS;
use super::dimension_grid::DimGrid;
use super::worldgen::bedrock_random::BedrockRandom;

/// Positions des piliers, dans l'ordre de leur rang (`(int)(42 cos(2(-π + iπ/10)))`, idem en sinus).
const POSITIONS: [(i32, i32); 10] = [
    (42, 0),
    (33, 24),
    (12, 39),
    (-12, 39),
    (-33, 24),
    (-42, 0),
    (-33, -24),
    (-12, -39),
    (12, -39),
    (33, -24),
];

/// Un pilier de l'End.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndSpike {
    pub x: i32,
    pub z: i32,
    /// Rayon de la colonne d'obsidienne (2 à 5).
    pub radius: i32,
    /// Y du bloc de bedrock du sommet.
    pub height: i32,
    /// Cage de barreaux de fer autour du cristal.
    pub guarded: bool,
}

impl EndSpike {
    /// Y du cristal de l'End et du feu qu'il entretient, sur la bedrock du sommet.
    pub fn crystal_y(&self) -> i32 {
        self.height + 1
    }
}

/// `0..count` mélangé comme BDS mélange les piliers et les portails de l'End : pour `i` de 1 à
/// `count - 1`, échange de `i` avec `nextInt(i + 1)`. Relevé sur les piliers et sur la liste `Gateways` du
/// `DragonFight` d'un monde de BDS.
pub fn shuffled(seed: u64, count: usize) -> Vec<usize> {
    let mut random = BedrockRandom::new(seed as u32);
    let mut list: Vec<usize> = (0..count).collect();
    for i in 1..count {
        let j = random.next_int(i as i32 + 1) as usize;
        list.swap(i, j);
    }
    list
}

/// Les dix piliers d'une graine.
pub fn end_spikes(seed: u64) -> Vec<EndSpike> {
    let ranks = shuffled(seed, 10);
    POSITIONS
        .iter()
        .zip(ranks)
        .map(|(&(x, z), rank)| {
            let l = rank as i32;
            EndSpike {
                x,
                z,
                radius: 2 + l / 3,
                height: 76 + l * 3,
                guarded: l == 1 || l == 2,
            }
        })
        .collect()
}

/// Blocs d'un pilier, comme `SpikeFeature::placeSpike` : obsidienne sur `dx² + dz² <= r² + 1` sous la hauteur, air
/// au-dessus de y = 65 dans la boîte du pilier, cage de fer si le pilier est gardé, bedrock au sommet, marquée
/// `infiniburn_bit` comme chez BDS (le feu du cristal ne s'y éteint pas). Servent à la génération et aux piliers
/// refaits par la réapparition du dragon.
pub fn spike_blocks(spike: &EndSpike) -> Vec<([i32; 3], u32)> {
    let obsidian = BLOCKS.get("minecraft:obsidian");
    let iron_bars = BLOCKS.get("minecraft:iron_bars");
    let mut blocks = Vec::new();
    let r = spike.radius;
    for dx in -r..=r {
        for dz in -r..=r {
            let inside = dx * dx + dz * dz <= r * r + 1;
            for y in 0..=spike.height + 10 {
                if inside && y < spike.height {
                    blocks.push(([spike.x + dx, y, spike.z + dz], obsidian));
                } else if y > 65 {
                    blocks.push(([spike.x + dx, y, spike.z + dz], BLOCKS.air));
                }
            }
        }
    }
    if spike.guarded {
        for dx in -2..=2i32 {
            for dz in -2..=2i32 {
                if dx.abs() == 2 || dz.abs() == 2 {
                    for dy in 0..3 {
                        blocks.push(([spike.x + dx, spike.height + dy, spike.z + dz], iron_bars));
                    }
                }
                blocks.push(([spike.x + dx, spike.height + 3, spike.z + dz], iron_bars));
            }
        }
    }
    blocks.push((
        [spike.x, spike.height, spike.z],
        super::end_podium::infiniburn_bedrock(),
    ));
    blocks
}

/// Pose les piliers dans `grid` (seule la partie dans le chunk est écrite).
pub fn place(grid: &mut DimGrid, seed: u64) {
    let fire = BLOCKS.get("minecraft:fire");
    for spike in end_spikes(seed) {
        for ([x, y, z], block) in spike_blocks(&spike) {
            grid.set(x, y, z, block);
        }
        // Le feu vient du cristal chez BDS (il l'allume à chacun de ses ticks dans l'End, comme
        // `DragonFightManager::tick`) ; le cristal n'existant qu'au début du combat, le générateur le pose pour que
        // les chunks ressemblent à ceux d'un monde de BDS.
        grid.set(spike.x, spike.crystal_y(), spike.z, fire);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: u64 = 4_817_747_595_384_169_343;

    #[test]
    fn ranks_match_bds_world() {
        // Hauteurs des piliers relevées sur BDS pour cette graine, dans l'ordre des positions.
        let heights: Vec<i32> = end_spikes(SEED).iter().map(|s| s.height).collect();
        assert_eq!(heights, vec![94, 76, 79, 91, 100, 97, 85, 82, 88, 103]);
        let guarded: Vec<(i32, i32)> = end_spikes(SEED)
            .iter()
            .filter(|s| s.guarded)
            .map(|s| (s.x, s.z))
            .collect();
        assert_eq!(guarded, vec![(12, 39), (-12, -39)]);
    }

    #[test]
    fn gateway_order_matches_bds_world() {
        // Liste `Gateways` du `DragonFight` du même monde.
        assert_eq!(
            shuffled(SEED, 20),
            vec![16, 10, 1, 17, 8, 7, 11, 15, 4, 9, 13, 3, 12, 0, 14, 18, 19, 5, 2, 6]
        );
    }
}
