//! Générateur de monde moderne (architecture Minecraft 1.18+ « Caves & Cliffs »).
//!
//! Density-functions + bruit Perlin + biomes multi-noise, porté depuis le
//! worldgen vanilla Java (données verbatim dans `data/worldgen/`, que Bedrock
//! reproduit depuis l'unification). Distinct du générateur legacy
//! `super::terrain_generator` (heightmap PMMP), qui reste en place le temps de
//! la migration.

pub mod aquifer;
pub mod bedrock_random;
pub mod blended_noise;
pub mod canyon;
pub mod carver;
pub mod climate;
pub mod data;
pub mod decoration;
pub mod deep_dark;
pub mod density;
pub mod disks;
pub mod dungeons;
pub mod features;
mod fifo_cache;
pub mod lakes;
mod mushrooms;
pub mod noise_chunk;
pub mod ore_features;
pub mod perlin;
pub mod rng;
pub mod sculk;
pub mod spawn_finder;
pub mod spline;
pub mod structures;
pub mod surface;
pub mod surface_decor;
pub mod trees;
