//! Surfaces des biomes du Nether de BDS : nylium, blocs de verrues, sable et sol des âmes, basalte.
//!
//! Chaque biome a un « surface builder » décrit dans sa définition (`minecraft:surface_builder`), appelé
//! colonne par colonne (x puis z) par `NetherGenerator::loadChunk` (0x1481ec000) juste après le bedrock,
//! avec le même générateur aléatoire et la profondeur de surface de
//! [`super::nether_terrain::NetherTerrain::surface_depths`]. Relevé sur BDS 1.26.52.3 (Windows) :
//! - `minecraft:overworld` (0x145809ef0 ; enfer, forêts carmin et biscornue) : l'ancien
//!   `generateBiomeTerrain` de Java, de haut en bas, plus les variantes de
//!   `minecraft:surface_material_adjustments` (0x143907ca0) choisies par un bruit simplex de 3 octaves ;
//! - `minecraft:capped` (0x145809370 ; vallée des âmes, deltas de basalte) : de bas en haut, un sol et un
//!   plafond dont le matériau est celui du bruit de Perlin le plus fort parmi ceux de la liste.

use super::block_registry::BLOCKS;
use super::dimension_grid::DimGrid;
use super::legacy_noise::{LegacyPerlinNoise, LegacySimplexOctaves};
use super::nether_biomes;
use super::nether_terrain::{NetherTerrain, HEIGHT};
use super::worldgen::bedrock_random::BedrockRandom;

/// Niveau de la mer du Nether (`variable.sea_level`).
pub const SEA_LEVEL: i32 = 32;
/// Fréquence du bruit des variantes quand la définition n'en donne pas.
const DEFAULT_ADJUSTMENT_FREQUENCY: f32 = 0.0625;

/// Matériaux de `minecraft:overworld`.
#[derive(Clone, Copy)]
struct Materials {
    top: u32,
    mid: u32,
    sea_floor: u32,
    foundation: u32,
    sea: u32,
}

/// Une entrée de `surface_material_adjustments` : les matériaux remplacés quand le bruit tombe dans
/// `[noise_min ; noise_max[` et que y est dans `[y_min ; y_max]`.
struct Adjustment {
    frequency: f32,
    noise_min: f32,
    noise_max: f32,
    y_min: i32,
    y_max: i32,
    top: Option<u32>,
    mid: Option<u32>,
    sea_floor: Option<u32>,
}

impl Adjustment {
    fn apply(&self, materials: &mut Materials) {
        if let Some(b) = self.top {
            materials.top = b;
        }
        if let Some(b) = self.mid {
            materials.mid = b;
        }
        if let Some(b) = self.sea_floor {
            materials.sea_floor = b;
        }
    }
}

struct OverworldSurface {
    materials: Materials,
    sea_floor_depth: i32,
    adjustments: Vec<Adjustment>,
}

/// Un matériau de `minecraft:capped` et son bruit (une octave de Perlin).
struct NoisyMaterial {
    block: u32,
    noise: LegacyPerlinNoise,
}

struct CappedSurface {
    floor: Vec<NoisyMaterial>,
    ceiling: Vec<NoisyMaterial>,
    /// Gravier des plages : matériau et bruit de seuil.
    beach: Option<NoisyMaterial>,
}

/// Bruit d'une octave de Perlin tiré d'un Mersenne Twister neuf (0x145e26db0).
fn single_octave(seed: u32) -> LegacyPerlinNoise {
    LegacyPerlinNoise::new(&mut BedrockRandom::new(seed), 1)
}

impl CappedSurface {
    /// Les bruits des matériaux reçoivent les graines `seed`, `seed + 1`… dans l'ordre sol puis plafond
    /// (0x1458091f0) ; celui des plages reçoit `seed` (0x1458090b0).
    fn new(seed: u32, floor: &[&str], ceiling: &[&str], beach: Option<&str>) -> Self {
        let mut next = seed;
        let mut noisy = |name: &str| {
            let material = NoisyMaterial {
                block: BLOCKS.get(name),
                noise: single_octave(next),
            };
            next = next.wrapping_add(1);
            material
        };
        let floor = floor.iter().map(|n| noisy(n)).collect();
        let ceiling = ceiling.iter().map(|n| noisy(n)).collect();
        let beach = beach.map(|n| NoisyMaterial {
            block: BLOCKS.get(n),
            noise: single_octave(seed),
        });
        Self {
            floor,
            ceiling,
            beach,
        }
    }
}

/// Matériau dont le bruit, en `(x / 16, niveau de la mer, z / 16)`, est le plus fort ; à égalité, le
/// premier.
fn strongest(materials: &[NoisyMaterial], x: i32, z: i32) -> u32 {
    let (sx, sz) = (x as f32 * 0.0625, z as f32 * 0.0625);
    let mut best = &materials[0];
    if materials.len() > 1 {
        let mut best_value = -1.0f32;
        for m in materials {
            let v = m.noise.sample(sx, SEA_LEVEL as f32, sz) * m.noise.norm();
            if best_value < v {
                best = m;
                best_value = v;
            }
        }
    }
    best.block
}

/// Surfaces des cinq biomes pour une graine.
pub struct NetherSurfaces {
    hell: OverworldSurface,
    crimson: OverworldSurface,
    warped: OverworldSurface,
    soulsand: CappedSurface,
    basalt: CappedSurface,
}

impl NetherSurfaces {
    /// Matériaux recopiés des définitions de biomes de BDS (`hell`, `crimson_forest`, `warped_forest`,
    /// `soulsand_valley`, `basalt_deltas`).
    pub fn new(seed: u64) -> Self {
        let b = |name: &str| BLOCKS.get(name);
        let netherrack = b("minecraft:netherrack");
        let forest = |nylium: u32| Materials {
            top: nylium,
            mid: netherrack,
            sea_floor: nylium,
            foundation: netherrack,
            sea: BLOCKS.lava,
        };
        let full = |frequency, noise_min, noise_max| Adjustment {
            frequency,
            noise_min,
            noise_max,
            y_min: 0,
            y_max: HEIGHT - 1,
            top: None,
            mid: None,
            sea_floor: None,
        };
        let bare_patches = Adjustment {
            top: Some(netherrack),
            sea_floor: Some(netherrack),
            ..full(0.1, 0.4, 1.0)
        };
        let seed32 = seed as u32;
        Self {
            hell: OverworldSurface {
                materials: Materials {
                    top: netherrack,
                    mid: netherrack,
                    sea_floor: netherrack,
                    foundation: netherrack,
                    sea: BLOCKS.lava,
                },
                sea_floor_depth: 7,
                adjustments: vec![
                    Adjustment {
                        y_min: SEA_LEVEL - 3,
                        y_max: SEA_LEVEL + 2,
                        top: Some(b("minecraft:gravel")),
                        sea_floor: Some(b("minecraft:gravel")),
                        ..full(0.031_25, -1.0, -0.4)
                    },
                    Adjustment {
                        y_min: SEA_LEVEL - 3,
                        y_max: SEA_LEVEL + 2,
                        top: Some(b("minecraft:soul_sand")),
                        mid: Some(b("minecraft:soul_sand")),
                        sea_floor: Some(b("minecraft:soul_sand")),
                        ..full(0.031_25, 0.4, 1.0)
                    },
                ],
            },
            crimson: OverworldSurface {
                materials: forest(b("minecraft:crimson_nylium")),
                sea_floor_depth: 1,
                adjustments: vec![
                    Adjustment {
                        top: Some(netherrack),
                        sea_floor: Some(netherrack),
                        ..full(0.1, 0.4, 1.0)
                    },
                    Adjustment {
                        top: Some(b("minecraft:nether_wart_block")),
                        sea_floor: Some(b("minecraft:nether_wart_block")),
                        ..full(DEFAULT_ADJUSTMENT_FREQUENCY, -0.75, -0.5)
                    },
                ],
            },
            warped: OverworldSurface {
                materials: forest(b("minecraft:warped_nylium")),
                sea_floor_depth: 1,
                adjustments: vec![bare_patches],
            },
            soulsand: CappedSurface::new(
                seed32,
                &["minecraft:soul_sand", "minecraft:soul_soil"],
                &["minecraft:soul_sand", "minecraft:soul_soil"],
                Some("minecraft:gravel"),
            ),
            basalt: CappedSurface::new(
                seed32,
                &["minecraft:basalt", "minecraft:blackstone"],
                &["minecraft:basalt"],
                None,
            ),
        }
    }

    /// Pose les surfaces du chunk, colonne par colonne (x puis z). `biomes` est indexé `x * 16 + z`.
    pub fn build(
        &self,
        grid: &mut DimGrid,
        chunk_x: i32,
        chunk_z: i32,
        biomes: &[u32; 256],
        terrain: &NetherTerrain,
        random: &mut BedrockRandom,
    ) {
        let depths = terrain.surface_depths(chunk_x, chunk_z);
        let material_noise = &terrain.material_noise;
        for lx in 0..16usize {
            for lz in 0..16usize {
                let x = chunk_x * 16 + lx as i32;
                let z = chunk_z * 16 + lz as i32;
                let depth = depths[lz * 16 + lx];
                match biomes[lx * 16 + lz] {
                    nether_biomes::CRIMSON_FOREST => {
                        self.crimson
                            .build(grid, x, z, depth, material_noise, random)
                    }
                    nether_biomes::WARPED_FOREST => {
                        self.warped.build(grid, x, z, depth, material_noise, random)
                    }
                    nether_biomes::SOULSAND_VALLEY => {
                        self.soulsand.build(grid, x, z, depth, random)
                    }
                    nether_biomes::BASALT_DELTAS => self.basalt.build(grid, x, z, depth, random),
                    _ => self.hell.build(grid, x, z, depth, material_noise, random),
                }
            }
        }
    }
}

impl OverworldSurface {
    /// `generateBiomeTerrain` de BDS (0x145809ef0), sans ce que le Nether ne rencontre pas (eau, glace,
    /// sable, pentes raides) : de y = 127 à y = 1, la première netherrack sous de l'air reçoit le
    /// matériau du dessus, les `profondeur` suivantes celui du dessous ; sous le niveau de la mer moins
    /// `sea_floor_depth + profondeur`, le fond marin.
    fn build(
        &self,
        grid: &mut DimGrid,
        x: i32,
        z: i32,
        surface_depth: f32,
        material_noise: &LegacySimplexOctaves,
        random: &mut BedrockRandom,
    ) {
        let netherrack = BLOCKS.get("minecraft:netherrack");
        let air = BLOCKS.air;
        // Variantes retenues pour la colonne, avec leurs hauteurs.
        let active: Vec<&Adjustment> = self
            .adjustments
            .iter()
            .filter(|a| {
                let v = material_noise.sample_3d_normalized(x as f32, 0.0, z as f32, a.frequency);
                a.noise_min <= v && v < a.noise_max
            })
            .collect();
        let materials_at = |base: Materials, y: i32| {
            let mut m = base;
            for a in active.iter().filter(|a| a.y_min <= y && y <= a.y_max) {
                a.apply(&mut m);
            }
            m
        };
        // Les variantes qui couvrent le haut de la colonne valent pour toute la colonne.
        let base = materials_at(self.materials, HEIGHT - 1);
        let depth = (random.next_float() * 0.25 + surface_depth / 3.0 + 3.0) as i32;
        let floor_limit = SEA_LEVEL - (self.sea_floor_depth + depth);
        let (mut top, mut filler) = (base.top, base.mid);
        // La netherrack collée sous le plafond de bedrock reçoit elle aussi le matériau du dessus.
        let mut remaining = -1;
        for y in (1..HEIGHT).rev() {
            let block = grid.get_world(x, y, z);
            if block == BLOCKS.bedrock {
                continue;
            }
            if block == air {
                remaining = -1;
                continue;
            }
            if block != netherrack {
                continue;
            }
            let m = materials_at(base, y);
            if remaining == -1 {
                let (mut new_top, new_filler) = if depth <= 0 {
                    (air, m.foundation)
                } else if (SEA_LEVEL - 4..=SEA_LEVEL + 1).contains(&y) {
                    (m.top, m.mid)
                } else {
                    (top, filler)
                };
                if y < SEA_LEVEL && new_top == air {
                    new_top = m.sea;
                }
                top = new_top;
                filler = new_filler;
                remaining = depth;
                if y < SEA_LEVEL - 1 {
                    if y == 1 || y < floor_limit {
                        grid.set(x, y, z, m.sea_floor);
                        top = air;
                        filler = m.foundation;
                    } else {
                        grid.set(x, y, z, filler);
                    }
                } else {
                    grid.set(x, y, z, top);
                }
            } else if remaining < 1 {
                grid.set(x, y, z, m.foundation);
            } else {
                grid.set(x, y, z, filler);
                remaining -= 1;
            }
        }
    }
}

impl CappedSurface {
    /// `CappedSurfaceBuilder::buildSurfaceAt` (0x145809370) : de bas en haut, chaque passage du solide
    /// (ni air, ni lave, ni eau) au vide pose `profondeur du sol` blocs de sol sous le vide, chaque passage
    /// du vide au solide `profondeur du plafond` blocs de plafond au-dessus.
    fn build(
        &self,
        grid: &mut DimGrid,
        x: i32,
        z: i32,
        surface_depth: f32,
        random: &mut BedrockRandom,
    ) {
        let floor_depth = (surface_depth / 3.0 + 3.0 + random.next_float() * 0.25) as i32;
        let ceiling_depth = (surface_depth / 3.0 + 3.0 + random.next_float() * 0.25) as i32;
        let floor = strongest(&self.floor, x, z);
        let ceiling = strongest(&self.ceiling, x, z);
        let beach = self.beach.as_ref().and_then(|b| {
            let v = b
                .noise
                .sample(x as f32 * 0.031_25, 109.0, z as f32 * 0.031_25)
                * b.noise.norm();
            (0.0 < v).then_some(b.block)
        });
        let floor_at = |y: i32| match beach {
            Some(gravel) if (SEA_LEVEL - 5..=SEA_LEVEL).contains(&y) => gravel,
            _ => floor,
        };
        let solid = |b: u32| b != BLOCKS.air && b != BLOCKS.lava;
        let mut previous = solid(grid.get_world(x, 0, z));
        for y in 0..HEIGHT {
            let current = solid(grid.get_world(x, y, z));
            if previous != current {
                if current {
                    // Plafond : de y vers le haut.
                    let end = (y + ceiling_depth).clamp(-1, HEIGHT);
                    let mut i = y;
                    let step = if y <= end { 1 } else { -1 };
                    while i != end && solid(grid.get_world(x, i, z)) {
                        grid.set(x, i, z, ceiling);
                        i += step;
                    }
                } else {
                    // Sol : de y - 1 vers le bas.
                    let end = (y - floor_depth - 1).clamp(-1, HEIGHT);
                    let mut i = y - 1;
                    let step = if i <= end { 1 } else { -1 };
                    while i != end && solid(grid.get_world(x, i, z)) {
                        grid.set(x, i, z, floor_at(i));
                        i += step;
                    }
                }
                previous = current;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capped_floor_and_ceiling() {
        let surfaces = NetherSurfaces::new(42);
        let netherrack = BLOCKS.get("minecraft:netherrack");
        // Sol plein jusqu'à y = 59, vide, plafond à partir de y = 100.
        let mut grid = DimGrid::test_cavern(0, 0, HEIGHT, netherrack, 60, 100);
        let mut random = BedrockRandom::new(1);
        surfaces.basalt.build(&mut grid, 3, 3, 0.0, &mut random);
        let basalt = BLOCKS.get("minecraft:basalt");
        let blackstone = BLOCKS.get("minecraft:blackstone");
        let top = grid.get_world(3, 59, 3);
        assert!(top == basalt || top == blackstone);
        // Profondeur 3 : trois blocs de sol, puis la netherrack.
        assert_eq!(grid.get_world(3, 56, 3), netherrack);
        assert_eq!(grid.get_world(3, 100, 3), basalt);
        assert_eq!(grid.get_world(3, 103, 3), netherrack);
    }

    #[test]
    fn crimson_floor_gets_nylium() {
        let surfaces = NetherSurfaces::new(7);
        let netherrack = BLOCKS.get("minecraft:netherrack");
        let terrain = NetherTerrain::new(7);
        let mut nylium = 0;
        for cx in 0..4 {
            let mut grid = DimGrid::test_cavern(cx * 16, 0, HEIGHT, netherrack, 60, 100);
            let mut random = BedrockRandom::new(1);
            let biomes = [nether_biomes::CRIMSON_FOREST; 256];
            surfaces.build(&mut grid, cx, 0, &biomes, &terrain, &mut random);
            nylium += grid.count(BLOCKS.get("minecraft:crimson_nylium"));
        }
        assert!(nylium > 100, "nylium : {nylium}");
    }
}
