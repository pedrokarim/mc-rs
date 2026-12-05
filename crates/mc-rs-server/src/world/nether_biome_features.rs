//! Passe des biomes de la décoration du Nether (`NetherGenerator`, méthode `0x1c0` = `0x5163db0` du
//! `bedrock_server` Linux 1.26.52.3) : features des règles `definitions/feature_rules` dont le filtre
//! de biome vise un biome du Nether.

use super::dimension_grid::DimArea;
use super::worldgen::bedrock_random::BedrockRandom;

/// Pose les features de biome du chunk source `(chunk_x, chunk_z)`.
pub fn decorate(_area: &mut DimArea, _chunk_x: i32, _chunk_z: i32, _r: &mut BedrockRandom) {}
