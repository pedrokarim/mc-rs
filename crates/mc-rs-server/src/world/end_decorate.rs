//! Décoration des îles extérieures de l'End : petites îles flottantes, plantes de chorus et portails de
//! l'End naturels.
//!
//! Relevé sur BDS 1.26.52.3 (Windows), `TheEndGenerator::postProcess` (0x148245110), le `populate` de
//! `ChunkGeneratorEnd` de Java 1.12. Le générateur aléatoire d'un chunk est le Mersenne Twister de la
//! décoration ([`ChunkSeeds`]). Au-delà de 64 chunks du centre (`cx² + cz² > 4096`) :
//! - si la hauteur d'île du point (1, 1) du chunk est sous -20, une chance sur 14 de poser une petite île
//!   (`EndIslandFeature`, 0x144c12ac0) en `(8 + r16, 55 + r16, 8 + r16)`, et une sur 4 d'en reposer une au
//!   même endroit ;
//! - si elle dépasse 40 : `r5` plantes de chorus (`ChorusFlowerBlock::generatePlant`, 0x148b29a60) sur les
//!   colonnes `(8 + r16, 8 + r16)`, puis une chance sur 700 d'un portail de l'End (0x144c120f0).
//!
//! Les objets d'un chunk débordent sur ses voisins : un chunk reçoit ceux de ses voisins nord-ouest, nord et
//! ouest et les siens. Ils sont posés sur une zone de 3 × 3 chunks de relief, dans cet ordre.

use super::block_registry::BLOCKS;
use super::block_state_lookup;
use super::dimension_grid::DimGrid;
use super::end_terrain::{EndTerrain, HEIGHT};
use super::worldgen::bedrock_random::{BedrockRandom, ChunkSeeds};

/// Directions horizontales tirées par `nextInt(4)` : nord, est, sud, ouest (`(dx, dz)`).
const DIRECTIONS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
/// Distance horizontale maximale d'une plante de chorus à son pied.
const CHORUS_REACH: i32 = 8;

/// Décore le chunk `grid` (relief et piliers déjà posés).
pub fn decorate(grid: &mut DimGrid, chunk_x: i32, chunk_z: i32, seed: u64, terrain: &EndTerrain) {
    let seeds = ChunkSeeds::new(seed);
    let sources = [
        (chunk_x - 1, chunk_z - 1),
        (chunk_x - 1, chunk_z),
        (chunk_x, chunk_z - 1),
        (chunk_x, chunk_z),
    ];
    if !sources.iter().any(|&(x, z)| decorates(terrain, x, z)) {
        return;
    }
    let mut region = Region::new(chunk_x, chunk_z, grid, terrain);
    for (x, z) in sources {
        decorate_chunk(
            &mut region,
            terrain,
            x,
            z,
            &mut BedrockRandom::new(seeds.at(x, z)),
        );
    }
    region.release(grid);
}

/// Vrai si le chunk peut recevoir une île ou des chorus (hors de l'île centrale et de son anneau vide).
fn decorates(terrain: &EndTerrain, chunk_x: i32, chunk_z: i32) -> bool {
    if !outer(chunk_x, chunk_z) {
        return false;
    }
    let height = terrain.island_height(chunk_x, chunk_z, 1, 1);
    !(-20.0..=40.0).contains(&height)
}

fn outer(chunk_x: i32, chunk_z: i32) -> bool {
    let (x, z) = (chunk_x as i64, chunk_z as i64);
    (z * z + x * x) as u64 > 4096
}

/// Décoration d'un chunk, posée dans la zone.
fn decorate_chunk(
    region: &mut Region,
    terrain: &EndTerrain,
    chunk_x: i32,
    chunk_z: i32,
    random: &mut BedrockRandom,
) {
    if !outer(chunk_x, chunk_z) {
        return;
    }
    let (base_x, base_z) = (chunk_x * 16, chunk_z * 16);
    // Un tirage part avant, dans la décoration du biome (appel virtuel de `postProcess`, non décompilé) :
    // c'est la seule façon de retrouver la première plante de chorus de chaque chunk de BDS.
    random.next_u32();
    if terrain.island_height(chunk_x, chunk_z, 1, 1) < -20.0 && random.next_u32().is_multiple_of(14)
    {
        let a = random.next_u32();
        let b = random.next_u32();
        let c = random.next_u32();
        let center = [
            base_x + 8 + (a & 15) as i32,
            55 + (b & 15) as i32,
            base_z + 8 + (c & 15) as i32,
        ];
        end_island(region, center, random);
        if random.next_u32() & 3 == 0 {
            end_island(region, center, random);
        }
    }
    if terrain.island_height(chunk_x, chunk_z, 1, 1) > 40.0 {
        let count = random.next_u32() % 5;
        let mut planted = 0;
        let last = loop {
            let a = random.next_u32();
            if planted >= count {
                break a;
            }
            let b = random.next_u32();
            let x = (base_x | 8) + (a & 15) as i32;
            let z = (base_z | 8) + (b & 15) as i32;
            let y = region.height(x, z);
            if y > 0
                && region.get(x, y, z) == BLOCKS.air
                && region.get(x, y - 1, z) == region.end_stone
            {
                let root = [x, y, z];
                region.set(root, region.chorus_plant);
                grow_chorus(region, root, root, random, 0);
            }
            planted += 1;
        };
        if last.is_multiple_of(700) {
            let a = random.next_u32();
            let b = random.next_u32();
            let x = (base_x | 8) + (a & 15) as i32;
            let z = (base_z | 8) + (b & 15) as i32;
            let y = region.height(x, z);
            if y > 0 {
                let y = (y + 3) as u16 as i32 + (random.next_u32() % 7) as i32;
                // shortcut: BDS renonce au portail si l'un des quatre chunks en diagonale est déjà terminé, ce qui
                // dépend de l'ordre de génération ; mc-rs le pose toujours. À revoir si un écart apparaît.
                end_gateway(region, [x, y, z]);
            }
        }
    }
}

/// Petite île flottante (0x144c12ac0) posée dans la zone.
fn end_island(region: &mut Region, center: [i32; 3], random: &mut BedrockRandom) {
    let end_stone = region.end_stone;
    for p in end_island_positions(center, random) {
        region.set(p, end_stone);
    }
}

/// Blocs de pierre de l'End d'une petite île flottante (0x144c12ac0) : des disques de rayon `4 + r3`, qui
/// rétrécissent de `r2 + 0,5` à chaque couche en descendant.
pub fn end_island_positions(center: [i32; 3], random: &mut BedrockRandom) -> Vec<[i32; 3]> {
    let mut positions = Vec::new();
    let mut radius = (random.next_u32() % 3) as f32 + 4.0;
    let mut dy = 0;
    while radius > 0.5 {
        let low = (-radius).floor() as i32;
        let high = radius.ceil() as i32;
        let limit = (radius + 1.0) * (radius + 1.0);
        for dx in low..=high {
            for dz in low..=high {
                if ((dz * dz + dx * dx) as f32) <= limit {
                    positions.push([center[0] + dx, center[1] + dy, center[2] + dz]);
                }
            }
        }
        radius -= (random.next_u32() % 2) as f32 + 0.5;
        dy -= 1;
    }
    positions
}

/// Croissance d'une plante de chorus (0x148b29a60) depuis `pos`, à `depth` embranchements du pied `root`.
fn grow_chorus(
    region: &mut Region,
    pos: [i32; 3],
    root: [i32; 3],
    random: &mut BedrockRandom,
    depth: i32,
) {
    let height = (random.next_u32() % 4) as i32 + 1 + i32::from(depth == 0);
    for j in 1..=height {
        let p = [pos[0], pos[1] + j, pos[2]];
        if !region.neighbors_empty(p, None) {
            return;
        }
        let plant = region.chorus_plant;
        region.set(p, plant);
    }
    let top = [pos[0], pos[1] + height, pos[2]];
    let mut branched = false;
    if depth < 4 {
        let tries = (random.next_u32() % 4) as i32 + i32::from(depth == 0);
        for _ in 0..tries {
            let (dx, dz) = DIRECTIONS[(random.next_u32() % 4) as usize];
            let p = [top[0] + dx, top[1], top[2] + dz];
            if (root[0] - p[0]).abs() < CHORUS_REACH
                && (root[2] - p[2]).unsigned_abs() < CHORUS_REACH as u32
                && region.get(p[0], p[1], p[2]) == BLOCKS.air
                && region.get(p[0], p[1] - 1, p[2]) == BLOCKS.air
                && region.neighbors_empty(p, Some((-dx, -dz)))
            {
                branched = true;
                let plant = region.chorus_plant;
                region.set(p, plant);
                grow_chorus(region, p, root, random, depth + 1);
            }
        }
    }
    if !branched {
        let flower_block = region.chorus_flower;
        region.set(top, flower_block);
    }
}

/// Portail de l'End naturel (0x144c120f0) : le bloc de portail entouré d'air, une croix de bedrock dessus
/// et dessous, et un bloc de bedrock à deux blocs au-dessus et au-dessous. Même forme pour les portails
/// ouverts par la mort du dragon (relevé dans la base de BDS).
pub fn gateway_blocks(center: [i32; 3]) -> Vec<([i32; 3], u32)> {
    let gateway = BLOCKS.get("minecraft:end_gateway");
    let bedrock = block_state_lookup::with_states(BLOCKS.bedrock, &[("infiniburn_bit", "1")])
        .unwrap_or(BLOCKS.bedrock);
    let mut blocks = Vec::with_capacity(45);
    for dx in -1..=1 {
        for dy in -2..=2i32 {
            for dz in -1..=1 {
                let block = if dy == 0 {
                    if dx == 0 && dz == 0 {
                        gateway
                    } else {
                        BLOCKS.air
                    }
                } else if (dx == 0 && dz == 0 && dy.abs() == 2)
                    || ((dx == 0 || dz == 0) && dy.abs() != 2)
                {
                    bedrock
                } else {
                    BLOCKS.air
                };
                blocks.push(([center[0] + dx, center[1] + dy, center[2] + dz], block));
            }
        }
    }
    blocks
}

fn end_gateway(region: &mut Region, center: [i32; 3]) {
    for (p, block) in gateway_blocks(center) {
        region.set(p, block);
    }
}

/// Relief de 3 × 3 chunks autour du chunk décoré, qui est au centre.
struct Region {
    min_cx: i32,
    min_cz: i32,
    chunks: Vec<DimGrid>,
    end_stone: u32,
    chorus_plant: u32,
    chorus_flower: u32,
}

impl Region {
    /// Prend la grille du chunk central et génère le relief de ses huit voisins.
    fn new(chunk_x: i32, chunk_z: i32, center: &mut DimGrid, terrain: &EndTerrain) -> Self {
        let mut chunks = Vec::with_capacity(9);
        for dx in -1..=1 {
            for dz in -1..=1 {
                let (cx, cz) = (chunk_x + dx, chunk_z + dz);
                let mut grid = DimGrid::new(cx * 16, cz * 16, 0, HEIGHT);
                if dx == 0 && dz == 0 {
                    std::mem::swap(&mut grid, center);
                } else {
                    terrain.fill(&mut grid, cx, cz);
                }
                chunks.push(grid);
            }
        }
        let chorus_flower = BLOCKS.get("minecraft:chorus_flower");
        Self {
            min_cx: chunk_x - 1,
            min_cz: chunk_z - 1,
            chunks,
            end_stone: BLOCKS.get("minecraft:end_stone"),
            chorus_plant: BLOCKS.get("minecraft:chorus_plant"),
            chorus_flower: block_state_lookup::with_states(chorus_flower, &[("age", "5")])
                .unwrap_or(chorus_flower),
        }
    }

    /// Rend la grille du chunk central.
    fn release(mut self, center: &mut DimGrid) {
        std::mem::swap(&mut self.chunks[4], center);
    }

    fn chunk(&self, x: i32, z: i32) -> Option<usize> {
        let (dx, dz) = ((x >> 4) - self.min_cx, (z >> 4) - self.min_cz);
        ((0..3).contains(&dx) && (0..3).contains(&dz)).then_some((dx * 3 + dz) as usize)
    }

    fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        self.chunk(x, z)
            .map_or(BLOCKS.air, |i| self.chunks[i].get_world(x, y, z))
    }

    fn set(&mut self, [x, y, z]: [i32; 3], block: u32) {
        if let Some(i) = self.chunk(x, z) {
            self.chunks[i].set(x, y, z, block);
        }
    }

    /// Hauteur de la colonne : le premier y au-dessus du bloc non vide le plus haut (0 si vide).
    fn height(&self, x: i32, z: i32) -> i32 {
        (0..HEIGHT)
            .rev()
            .find(|&y| self.get(x, y, z) != BLOCKS.air)
            .map_or(0, |y| y + 1)
    }

    /// Les quatre voisins horizontaux de `pos` sont de l'air, sauf celui de la direction `except`.
    fn neighbors_empty(&self, pos: [i32; 3], except: Option<(i32, i32)>) -> bool {
        DIRECTIONS.iter().all(|&(dx, dz)| {
            Some((dx, dz)) == except || self.get(pos[0] + dx, pos[1], pos[2] + dz) == BLOCKS.air
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn central_island_is_not_decorated() {
        let terrain = EndTerrain::new(1);
        let mut grid = DimGrid::new(0, 0, 0, HEIGHT);
        terrain.fill(&mut grid, 0, 0);
        let before = grid.count(BLOCKS.get("minecraft:end_stone"));
        decorate(&mut grid, 0, 0, 1, &terrain);
        assert_eq!(grid.count(BLOCKS.get("minecraft:end_stone")), before);
        assert_eq!(grid.count(BLOCKS.get("minecraft:chorus_plant")), 0);
    }
}
