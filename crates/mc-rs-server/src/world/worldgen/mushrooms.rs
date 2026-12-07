//! Champignons géants du `surface_pass` de BDS. La règle des champignonnières lance une tentative
//! par chunk. En forêt sombre, le sélecteur pondéré réserve 75 tickets sur 1 000 au champignon,
//! sur les 16 tentatives de la règle des arbres. Dans un marais, `LegacySwampFoliageFeature`
//! appelle le champignon après l'arbre et peut faire descendre sa tige sous l'eau.
//!
//! Forme et tirages de `HugeMushroomFeature` (BDS 1.26.52.3 Linux, ELF 0xd2e7e20 et 0xd2e8090).

use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::noise_chunk::{grid_index, terrain_grid, MAX_Y, MIN_Y, SEA_LEVEL};
use super::ore_features::{fnv1_64, rule_seed, ChunkBiomes, SUB_CHUNKS};
use crate::block::{physics, state};
use crate::world::block_registry::BLOCKS;

const ISLAND_RULE: &str = "minecraft:mushroom_island_surface_huge_mushroom_feature";
const FOREST_RULE: &str = "minecraft:roofed_forest_surface_roofed_tree_feature_rules";
const SWAMP_RULE: &str = "minecraft:swamp_surface_swamp_foliage_feature";
const MAX_RADIUS: i32 = 3;

#[derive(Clone, Copy)]
enum Kind {
    Brown,
    Red,
}

#[derive(Clone, Copy)]
struct Shape {
    kind: Kind,
    height: i32,
}

static CAPS: LazyLock<[[u32; 9]; 2]> = LazyLock::new(|| {
    ["brown_mushroom_block", "red_mushroom_block"].map(|name| {
        let id = state::default_state(name).expect("bloc de chapeau dans la palette");
        std::array::from_fn(|i| {
            state::with_int(id, "huge_mushroom_bits", i as i32 + 1)
                .expect("état de chapeau dans la palette")
        })
    })
});

static STEM: LazyLock<u32> = LazyLock::new(|| {
    let id = state::default_state("mushroom_stem").expect("tige dans la palette");
    state::with_int(id, "huge_mushroom_bits", 10).expect("état de tige dans la palette")
});

impl Shape {
    fn draw(rng: &mut BedrockRandom) -> Self {
        let kind = match rng.next_int(2) {
            0 => Kind::Brown,
            _ => Kind::Red,
        };
        let mut height = 4 + rng.next_int(3);
        if rng.next_int(12) == 0 {
            height *= 2;
        }
        Self { kind, height }
    }

    fn blocks(self, [x, y, z]: [i32; 3], mut write: impl FnMut([i32; 3], u32)) {
        let top = y + self.height;
        let (first, cap) = match self.kind {
            Kind::Brown => (top, &CAPS[0]),
            Kind::Red => (top - 3, &CAPS[1]),
        };
        for layer in first..=top {
            let radius = match self.kind {
                Kind::Brown => 3,
                Kind::Red => 1 + i32::from(layer < top),
            };
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let (ax, az) = (dx.abs(), dz.abs());
                    if radius > 1 && ax == radius && az == radius {
                        continue;
                    }
                    if layer < top && ax < radius && az < radius {
                        continue;
                    }
                    // Les deux cases qui bordent un angle coupé exposent les mêmes faces.
                    let edge_x = ax == radius || (ax == radius - 1 && az == radius);
                    let edge_z = az == radius || (az == radius - 1 && ax == radius);
                    let bits =
                        5 + dx.signum() * i32::from(edge_x) + 3 * dz.signum() * i32::from(edge_z);
                    write([x + dx, layer, z + dz], cap[(bits - 1) as usize]);
                }
            }
        }
        for layer in y..top {
            write([x, layer, z], *STEM);
        }
    }
}

fn is_soil(id: u32) -> bool {
    matches!(
        state::short_name(id),
        "grass_block" | "dirt" | "coarse_dirt" | "podzol" | "mycelium" | "dirt_with_roots"
    )
}

fn has_room(id: u32) -> bool {
    id == BLOCKS.air || state::name(id).ends_with("_leaves")
}

#[derive(Clone, Copy)]
enum Rule {
    Island,
    Forest,
    Swamp,
}

impl Rule {
    const ALL: [Self; 3] = [Self::Island, Self::Forest, Self::Swamp];

    fn hash(self) -> u32 {
        fnv1_64(match self {
            Self::Island => ISLAND_RULE,
            Self::Forest => FOREST_RULE,
            Self::Swamp => SWAMP_RULE,
        }) as u32
    }

    fn biome(self) -> &'static str {
        match self {
            Self::Island => "minecraft:mushroom_fields",
            Self::Forest => "minecraft:dark_forest",
            Self::Swamp => "minecraft:swamp",
        }
    }
}

fn rule_biomes(names: &[String]) -> &[u16; 3] {
    static RULE_BIOMES: OnceLock<[u16; 3]> = OnceLock::new();
    RULE_BIOMES.get_or_init(|| {
        Rule::ALL.map(|rule| names.iter().position(|name| name == rule.biome()).unwrap() as u16)
    })
}

pub(super) fn uses_terrain_view(surface: &[[u16; 16]; 16], names: &[String]) -> bool {
    let rule_biomes = rule_biomes(names);
    surface.iter().flatten().any(|id| rule_biomes.contains(id))
}

/// Les champignons empruntent la boucle de population des arbres. Les lectures des chunks voisins
/// partent du terrain avant décoration, pour rejouer la même forme de part et d'autre d'une frontière.
/// shortcut: les collisions suivent l'ordre de cette boucle, reprendre l'arbitrage si l'ordre de
/// décoration des voisins par BDS peut être reproduit.
pub(super) struct MushroomPass {
    seed: u64,
    seeds: Option<ChunkSeeds>,
    target: (i32, i32),
    views: HashMap<(i32, i32), Box<[u32]>>,
    placed: HashMap<[i32; 3], u32>,
}

impl MushroomPass {
    pub(super) fn new(seed: u64, cx: i32, cz: i32) -> Self {
        Self {
            seed,
            seeds: None,
            target: (cx, cz),
            views: HashMap::new(),
            placed: HashMap::new(),
        }
    }

    fn get(&mut self, pos @ [x, y, z]: [i32; 3]) -> u32 {
        if let Some(&block) = self.placed.get(&pos) {
            return block;
        }
        let cx = x >> 4;
        let cz = z >> 4;
        self.views
            .entry((cx, cz))
            .or_insert_with(|| terrain_grid(self.seed, cx, cz))
            [grid_index((x & 15) as usize, y, (z & 15) as usize)]
    }

    fn top(&mut self, x: i32, z: i32, mut y: i32) -> i32 {
        while y > MIN_Y && !physics::is_material_solid(self.get([x, y, z])) {
            y -= 1;
        }
        y + 1
    }

    fn place(&mut self, [x, y, z]: [i32; 3], mut shape: Shape, water_depth: i32) -> bool {
        let stem_y = y - water_depth;
        if stem_y <= MIN_Y
            || y + shape.height + 1 >= MAX_Y
            || !is_soil(self.get([x, stem_y - 1, z]))
        {
            return false;
        }
        for dy in 0..=shape.height + 1 {
            let radius = if dy > 3 { MAX_RADIUS } else { 0 };
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if !has_room(self.get([x + dx, y + dy, z + dz])) {
                        return false;
                    }
                }
            }
        }
        shape.height += water_depth;
        shape.blocks([x, stem_y, z], |pos, block| {
            self.placed.insert(pos, block);
        });
        true
    }

    pub(super) fn populate(
        &mut self,
        (cx, cz): (i32, i32),
        surfaces: &[[i32; 16]; 16],
        biomes: &ChunkBiomes,
        names: &[String],
    ) {
        for (rule, &biome) in Rule::ALL.into_iter().zip(rule_biomes(names)) {
            if !biomes.iter().flatten().flatten().any(|&id| id == biome) {
                continue;
            }
            let seeds = self.seeds.get_or_insert_with(|| ChunkSeeds::new(self.seed));
            let seed = rule_seed(seeds.at(cx, cz), rule.hash());
            let mut feature = BedrockRandom::new(seed);
            if matches!(rule, Rule::Swamp) {
                if biome_at(biomes, surfaces[0][0] + 1, 0, 0) == biome {
                    self.swamp((cx, cz), &mut feature);
                }
                continue;
            }
            let mut scatter = BedrockRandom::new(seed);
            let attempts = match rule {
                Rule::Island => 1,
                Rule::Forest => 16,
                Rule::Swamp => unreachable!(),
            };
            for _ in 0..attempts {
                let lx = scatter.next_int(16) as usize;
                let lz = scatter.next_int(16) as usize;
                let ground = surfaces[lx][lz];
                let x = cx * 16 + lx as i32;
                let z = cz * 16 + lz as i32;
                if biome_at(biomes, ground + 1, lx, lz) != biome {
                    continue;
                }
                let mushroom = matches!(rule, Rule::Island) || feature.next_int(1_000) < 75;
                let placed = if mushroom {
                    let shape = Shape::draw(&mut feature);
                    let y = self.top(x, z, ground);
                    self.place([x, y, z], shape, 0)
                } else {
                    false
                };
                if matches!(rule, Rule::Forest) {
                    // shortcut: les tirages des arbres du sélecteur ne sont pas rejoués, à reprendre
                    // avec le port des arbres de forêt sombre de BDS.
                    // La litière suit une pose réussie, l'herbe est tirée dans tous les cas.
                    feature.skip(6 * (20 + if placed { 96 } else { 0 }));
                }
            }
        }
    }

    fn swamp(&mut self, (cx, cz): (i32, i32), rng: &mut BedrockRandom) {
        let attempts = if rng.next_int(10) == 0 {
            (2.0 * rng.next_float()) as i32
        } else {
            7.max(rng.next_int(10)) - 5
        };
        // `LegacySwampFoliageFeature` tire d'abord 10 positions de zostères, puis un arbre
        // et un champignon de secours par essai (ELF 0x51d39d0 et 0x51d3d30).
        // shortcut: seuls les tirages de coordonnées des zostères sont rejoués. Reprendre
        // le flux aléatoire avec le port des zostères et des arbres de marais de BDS.
        rng.skip(2 * 10);
        for _ in 0..attempts {
            // Le sélecteur tire le chêne rare une fois sur 20 (ELF 0x51ea2f0).
            rng.skip(1);
            let z = cz * 16 + 1 + rng.next_int(14);
            let x = cx * 16 + 1 + rng.next_int(14);
            let shape = Shape::draw(rng);
            // Le sol noyé d'un ou deux blocs porte le champignon. La tige descend jusqu'au
            // sol, la hauteur du chapeau reste celle qui a été tirée au-dessus de l'eau.
            let depth = (1..=2)
                .take_while(|&dy| self.get([x, SEA_LEVEL - dy, z]) == BLOCKS.water)
                .count() as i32;
            if depth != 0 {
                self.place([x, SEA_LEVEL, z], shape, depth);
            }
        }
    }

    pub(super) fn apply(self, grid: &mut [u32]) {
        for ([x, y, z], block) in self.placed {
            if (x >> 4, z >> 4) == self.target {
                let i = grid_index((x & 15) as usize, y, (z & 15) as usize);
                if has_room(grid[i]) || (grid[i] == BLOCKS.water && block == *STEM) {
                    grid[i] = block;
                }
            }
        }
    }
}

fn biome_at(biomes: &ChunkBiomes, y: i32, lx: usize, lz: usize) -> u16 {
    let section = (((y - MIN_Y) >> 4) as usize).min(SUB_CHUNKS - 1);
    biomes[section][lx >> 2][lz >> 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_and_stems_match_bedrock_states() {
        for (kind, count, corner) in [(Kind::Brown, 45, [-3, 5, -2]), (Kind::Red, 45, [-2, 2, -1])]
        {
            let mut cells = HashMap::new();
            Shape { kind, height: 5 }.blocks([0, 0, 0], |pos, block| {
                assert!(cells.insert(pos, block).is_none());
            });
            assert_eq!(cells.len(), count + 5);
            assert_eq!(
                state::get_int(cells[&corner], "huge_mushroom_bits"),
                Some(1)
            );
            assert_eq!(
                state::get_int(cells[&[0, 5, 0]], "huge_mushroom_bits"),
                Some(5)
            );
            assert_eq!(
                state::get_int(cells[&[0, 4, 0]], "huge_mushroom_bits"),
                Some(10)
            );
        }
    }
}
