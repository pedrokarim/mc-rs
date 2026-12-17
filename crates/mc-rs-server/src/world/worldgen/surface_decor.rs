//! Surface vegetation of BDS: the feature rules of the first and after-surface passes that place grass, tall grass,
//! flowers and bushes. The rules and their features are read from `data/worldgen/bedrock/surface_decor.json`, built
//! from the vanilla packs of BDS by `scripts/dev/build_surface_decor.py`.
//!
//! Placement as in BDS 1.26.70.3, measured on 100 plains chunks of seed 4817747595384169343 (99% of the plants at
//! their BDS block):
//!
//! - a rule (Windows `0x14580b170`) seeds a first MT19937 with [`rule_seed`]; it draws the chance
//!   (`nextInt(denominator)`, nothing when the chance is certain), then x and z (`nextInt(16)` each); the height is
//!   `query.heightmap` at that column. A second MT19937 with the same seed goes to the placed feature and serves all
//!   its iterations. When the chunk has several biomes, a position is kept only where its biome is the one passing;
//! - `scatter_feature` draws its offsets in its evaluation order (`zyx` for all of these), then calls its feature;
//! - `single_block_feature` draws its block (`nextInt` of the summed weights, Windows `0x143badfc0`) before any
//!   check, even when it has a single block;
//! - the tall grass draws once for its lower half and once more when it places it;
//! - `LegacyFlowerFeature` (ELF `0x51d18f0`) draws nothing when its origin is not air; otherwise it picks the flower
//!   (ELF `0xd2d6c50`), then for each try places it where it survives and draws the next offset (six draws).
//!
//! A chunk replays the rules of its 3×3 neighbourhood, chunk by chunk from north-west to south-east. The draws of a
//! feature depend on the world (a placed lower half, an air origin): so that they stay the same whichever chunk
//! replays the rule, they are decided on the heightmap of the noise ([`SurfaceDecor::place`], `top_of`), shared by
//! all chunks. The blocks are then written in the current chunk where its own grid allows them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use serde::Deserialize;

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::fifo_cache::FifoCache;
use super::noise_chunk::{grid_index, MAX_Y, MIN_Y, SEA_LEVEL};
use super::ore_features::{fnv1_64, rule_seed, ChunkBiomes, Coordinate};
use crate::block::state;
use crate::block::support::is_flower_soil;
use crate::world::block_registry::BLOCKS;
use crate::world::legacy_noise::LegacySimplexNoise;

/// Passes in the order a chunk runs them.
const PASSES: [&str; 4] = [
    "first_pass",
    "before_surface_pass",
    "surface_pass",
    "after_surface_pass",
];

#[derive(Deserialize)]
struct RawDecor {
    rules: Vec<RawRule>,
    features: HashMap<String, RawFeature>,
}

#[derive(Deserialize)]
struct RawRule {
    id: String,
    pass: String,
    iterations: Iterations,
    scatter_chance: Option<(u32, u32)>,
    x: (String, i32, i32),
    z: (String, i32, i32),
    feature: String,
    biomes: Vec<String>,
}

/// Iterations of a rule.
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Iterations {
    Constant(i32),
    /// `query.noise((originx + offset) / scale, (originz + offset) / scale) < threshold ? below : otherwise`.
    Noise {
        offset: i32,
        scale: f32,
        threshold: f32,
        below: i32,
        otherwise: i32,
    },
}

impl Iterations {
    /// Iterations in the chunk whose north-west corner is `(x0, z0)`.
    fn at(self, x0: i32, z0: i32) -> i32 {
        match self {
            Iterations::Constant(n) => n,
            Iterations::Noise {
                offset,
                scale,
                threshold,
                below,
                otherwise,
            } => {
                let x = (x0 + offset) as f32 / scale;
                let z = (z0 + offset) as f32 / scale;
                if query_noise(x, z) < threshold {
                    below
                } else {
                    otherwise
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawFeature {
    Scatter {
        iterations: i32,
        order: String,
        x: (String, i32, i32),
        y: (String, i32, i32),
        z: (String, i32, i32),
        feature: String,
    },
    SingleBlock {
        block: String,
        may_replace: Vec<String>,
    },
    DoublePlant {
        block: String,
        may_replace: Vec<String>,
    },
    LegacyFlower {
        kind: String,
        tries: i32,
    },
}

enum Feature {
    Scatter {
        iterations: i32,
        /// Axes in evaluation order (0 = x, 1 = y, 2 = z).
        order: [usize; 3],
        coords: [Coordinate; 3],
        feature: usize,
    },
    SingleBlock {
        block: u32,
        may_replace: Vec<u32>,
    },
    DoublePlant {
        lower: u32,
        upper: u32,
        may_replace: Vec<u32>,
    },
    /// `LegacyFlowerFeature` of the plains (kind 3).
    PlainsFlower {
        tries: i32,
    },
}

struct Rule {
    /// Low 32 bits of the FNV-1 64 of the identifier (`HashedString` of BDS).
    hash: u32,
    pass: usize,
    iterations: Iterations,
    scatter_chance: Option<(u32, u32)>,
    x: Coordinate,
    z: Coordinate,
    feature: usize,
    /// Accepted biome, by index in the biome table of mc-rs.
    biomes: Vec<bool>,
}

/// Plants an old decoration step of mc-rs places, which the rules take over in the biomes they cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorKind {
    /// Short grass and ferns of `decoration::decorate_patches`.
    Grass,
    /// Flower patches of `decoration::decorate_patches`.
    Flowers,
    /// Bushes of `decoration::decorate_special`.
    Bush,
}

/// The surface vegetation rules.
pub(super) struct SurfaceDecor {
    rules: Vec<Rule>,
    features: Vec<Feature>,
    /// Kinds of old decoration each biome no longer needs (`[grass, flowers, bush]`), by biome name.
    covered: HashMap<String, [bool; 3]>,
}

/// Simplex noise of `query.noise`: one octave seeded with 2345, sampled without offset (Windows `0x1411a24c0`).
fn query_noise(x: f32, z: f32) -> f32 {
    static NOISE: LazyLock<LegacySimplexNoise> =
        LazyLock::new(|| LegacySimplexNoise::new(&mut BedrockRandom::new(2345)));
    NOISE.sample_2d(x, z)
}

/// A block a feature tries to place, before the checks of the current chunk.
#[derive(Clone, Copy)]
struct Attempt {
    pos: [i32; 3],
    block: u32,
    feature: u32,
}

/// Placements of an origin chunk: they do not depend on the chunk being written, and the nine chunks around replay
/// them.
type Plan = Arc<Vec<Attempt>>;

/// Plans of the recent origin chunks, keyed by world seed and chunk. A plan holds a few hundred attempts.
/// Key of a plan: world seed and origin chunk.
type PlanKey = (u64, i32, i32);

static PLANS: LazyLock<Mutex<FifoCache<PlanKey, Plan>>> =
    LazyLock::new(|| Mutex::new(FifoCache::new(2048)));

/// World as the draws of an origin chunk see it: the heightmap of the noise, plus the blocks its earlier features
/// placed there.
struct Proxy<'a> {
    top_of: &'a dyn Fn(i32, i32) -> i32,
    occupied: HashSet<[i32; 3]>,
}

impl Proxy<'_> {
    fn air(&self, p: [i32; 3]) -> bool {
        p[1] >= SEA_LEVEL && p[1] > (self.top_of)(p[0], p[2]) && !self.occupied.contains(&p)
    }

    // shortcut: the ground under a plant is taken as soil wherever the heightmap is; sand of beaches and paths of
    // villages differ, to revisit when the rules of the beaches and of the deserts are ported.
    fn on_ground(&self, p: [i32; 3]) -> bool {
        p[1] == (self.top_of)(p[0], p[2]) + 1
    }
}

impl SurfaceDecor {
    /// Loads the rules; `biome_names` is the Java biome table of mc-rs (`minecraft:plains`, …).
    pub(super) fn load(biome_names: &[String]) -> Self {
        let raw: RawDecor = super::data::json_value("bedrock", "surface_decor")
            .and_then(|v| serde_json::from_value(v).ok())
            .expect("valid data/worldgen/bedrock/surface_decor.json");
        let mut index: HashMap<&str, usize> = HashMap::new();
        let names: Vec<&String> = raw.features.keys().collect();
        for (i, name) in names.iter().enumerate() {
            index.insert(name.as_str(), i);
        }
        let block = |name: &str| BLOCKS.get(name);
        let blocks = |names: &[String]| names.iter().map(|n| block(n)).collect::<Vec<u32>>();
        let features: Vec<Feature> = names
            .iter()
            .map(|name| match &raw.features[*name] {
                RawFeature::Scatter {
                    iterations,
                    order,
                    x,
                    y,
                    z,
                    feature,
                } => {
                    let axis = |c: u8| match c {
                        b'x' => 0,
                        b'y' => 1,
                        b'z' => 2,
                        _ => panic!("invalid evaluation order of {name}"),
                    };
                    let o = order.as_bytes();
                    assert_eq!(o.len(), 3, "invalid evaluation order of {name}");
                    Feature::Scatter {
                        iterations: *iterations,
                        order: [axis(o[0]), axis(o[1]), axis(o[2])],
                        coords: [
                            Coordinate::parse(x),
                            Coordinate::parse(y),
                            Coordinate::parse(z),
                        ],
                        feature: index[feature.as_str()],
                    }
                }
                RawFeature::SingleBlock {
                    block: b,
                    may_replace,
                } => Feature::SingleBlock {
                    block: block(b),
                    may_replace: blocks(may_replace),
                },
                RawFeature::DoublePlant {
                    block: b,
                    may_replace,
                } => {
                    let lower = block(b);
                    Feature::DoublePlant {
                        lower: state::with_bool(lower, "upper_block_bit", false)
                            .expect("double plant has upper_block_bit"),
                        upper: state::with_bool(lower, "upper_block_bit", true)
                            .expect("double plant has upper_block_bit"),
                        may_replace: blocks(may_replace),
                    }
                }
                RawFeature::LegacyFlower { kind, tries } => {
                    assert_eq!(kind, "plains", "unsupported legacy flower kind in {name}");
                    Feature::PlainsFlower { tries: *tries }
                }
            })
            .collect();
        let rules: Vec<Rule> = raw
            .rules
            .iter()
            .map(|r| Rule {
                hash: fnv1_64(&r.id) as u32,
                pass: PASSES
                    .iter()
                    .position(|p| *p == r.pass)
                    .unwrap_or_else(|| panic!("unknown pass of {}", r.id)),
                iterations: r.iterations,
                scatter_chance: r.scatter_chance,
                x: Coordinate::parse(&r.x),
                z: Coordinate::parse(&r.z),
                feature: index[r.feature.as_str()],
                biomes: biome_names.iter().map(|n| r.biomes.contains(n)).collect(),
            })
            .collect();
        let mut covered: HashMap<String, [bool; 3]> = HashMap::new();
        for (raw_rule, rule) in raw.rules.iter().zip(&rules) {
            let mut kinds = [false; 3];
            collect_kinds(&features, rule.feature, &mut kinds);
            for biome in &raw_rule.biomes {
                let entry = covered.entry(biome.clone()).or_default();
                for (e, k) in entry.iter_mut().zip(kinds) {
                    *e |= k;
                }
            }
        }
        Self {
            rules,
            features,
            covered,
        }
    }

    /// Whether the rules place this kind of plant in `biome`, so that the old decoration must not.
    pub(super) fn covers(&self, biome: &str, kind: DecorKind) -> bool {
        self.covered.get(biome).is_some_and(|c| c[kind as usize])
    }

    /// Places in `grid` (chunk `(cx, cz)`) the vegetation of this chunk and of its neighbours. `biomes_of` gives the
    /// biomes of any chunk, `top_of` the highest solid block of the noise at any world column.
    pub(super) fn place(
        &self,
        grid: &mut [u32],
        seed: u64,
        cx: i32,
        cz: i32,
        biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
        top_of: &dyn Fn(i32, i32) -> i32,
    ) {
        let seeds = ChunkSeeds::new(seed);
        // shortcut: BDS decorates the chunks in the order they load and the first plant keeps its block; here the
        // origin chunks go from north-west to south-east, to revisit if a load order of BDS can be reproduced.
        for oz in cz - 1..=cz + 1 {
            for ox in cx - 1..=cx + 1 {
                let plan = self.plan(seed, &seeds, ox, oz, biomes_of, top_of);
                self.write(grid, cx, cz, &plan);
            }
        }
    }

    fn plan(
        &self,
        seed: u64,
        seeds: &ChunkSeeds,
        ox: i32,
        oz: i32,
        biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
        top_of: &dyn Fn(i32, i32) -> i32,
    ) -> Plan {
        let key = (seed, ox, oz);
        if let Some(plan) = PLANS.lock().unwrap().get(&key) {
            return plan.clone();
        }
        let biomes = biomes_of(ox, oz);
        // shortcut: within a sub-chunk BDS follows the order of the biome palette, here the order of the cells (x then
        // z), as in `ore_features`; to revisit if two biomes new to the same sub-chunk change a result.
        let mut unique: Vec<u16> = Vec::new();
        for sub in biomes.iter() {
            for col in sub.iter() {
                for &b in col.iter() {
                    if !unique.contains(&b) {
                        unique.push(b);
                    }
                }
            }
        }
        let single = unique.len() == 1;
        let chunk_seed = seeds.at(ox, oz);
        let mut proxy = Proxy {
            top_of,
            occupied: HashSet::new(),
        };
        let mut out = Vec::new();
        for pass in 0..PASSES.len() {
            for &biome in &unique {
                for rule in self.rules.iter().filter(|r| {
                    r.pass == pass && r.biomes.get(biome as usize).copied().unwrap_or(false)
                }) {
                    let check = (!single).then_some((&*biomes, biome));
                    self.run_rule(rule, chunk_seed, ox, oz, check, &mut proxy, &mut out);
                }
            }
        }
        let plan = Arc::new(out);
        PLANS.lock().unwrap().insert(key, plan.clone());
        plan
    }

    /// One rule in the origin chunk `(ox, oz)` (Windows `0x14580b170`).
    #[allow(clippy::too_many_arguments)]
    fn run_rule(
        &self,
        rule: &Rule,
        chunk_seed: u32,
        ox: i32,
        oz: i32,
        check: Option<(&ChunkBiomes, u16)>,
        proxy: &mut Proxy,
        out: &mut Vec<Attempt>,
    ) {
        let seed = rule_seed(chunk_seed, rule.hash);
        let mut scatter = BedrockRandom::new(seed);
        if let Some((num, den)) = rule.scatter_chance {
            if num != den && scatter.next_u32() % den >= num {
                return;
            }
        }
        let iterations = rule.iterations.at(ox * 16, oz * 16);
        let mut feature: Option<BedrockRandom> = None;
        for _ in 0..iterations {
            // Without an evaluation order, x comes before z; the height reads the column they give.
            let lx = rule.x.sample(&mut scatter);
            let lz = rule.z.sample(&mut scatter);
            let (x, z) = (ox * 16 + lx, oz * 16 + lz);
            // shortcut: `query.heightmap` is read on the noise, without the trees and structures BDS has placed by
            // then; to revisit when the trees are at their BDS places.
            let y = (proxy.top_of)(x, z) + 1;
            if let Some((biomes, biome)) = check {
                let inside =
                    (MIN_Y..MAX_Y).contains(&y) && (0..16).contains(&lx) && (0..16).contains(&lz);
                if !inside
                    || biomes[((y - MIN_Y) >> 4) as usize][(lx >> 2) as usize][(lz >> 2) as usize]
                        != biome
                {
                    continue;
                }
            }
            let rng = feature.get_or_insert_with(|| BedrockRandom::new(seed));
            self.run_feature(rule.feature, [x, y, z], rng, proxy, out);
        }
    }

    fn run_feature(
        &self,
        index: usize,
        p: [i32; 3],
        rng: &mut BedrockRandom,
        proxy: &mut Proxy,
        out: &mut Vec<Attempt>,
    ) {
        let attempt = |pos: [i32; 3], block: u32| Attempt {
            pos,
            block,
            feature: index as u32,
        };
        match &self.features[index] {
            Feature::Scatter {
                iterations,
                order,
                coords,
                feature,
            } => {
                for _ in 0..*iterations {
                    let mut d = [0i32; 3];
                    for &axis in order {
                        d[axis] = coords[axis].sample(rng);
                    }
                    self.run_feature(
                        *feature,
                        [p[0] + d[0], p[1] + d[1], p[2] + d[2]],
                        rng,
                        proxy,
                        out,
                    );
                }
            }
            Feature::SingleBlock { block, .. } => {
                rng.next_u32();
                out.push(attempt(p, *block));
                if proxy.air(p) && proxy.on_ground(p) {
                    proxy.occupied.insert(p);
                }
            }
            Feature::DoublePlant { lower, .. } => {
                rng.next_u32();
                out.push(attempt(p, *lower));
                let up = [p[0], p[1] + 1, p[2]];
                if proxy.air(p) && proxy.on_ground(p) && proxy.air(up) {
                    rng.next_u32();
                    proxy.occupied.insert(p);
                    proxy.occupied.insert(up);
                }
            }
            Feature::PlainsFlower { tries } => {
                if !proxy.air(p) {
                    return;
                }
                let flower = plains_flower(rng, p);
                let mut q = p;
                for _ in 0..*tries {
                    out.push(attempt(q, flower));
                    if proxy.air(q) && proxy.on_ground(q) {
                        proxy.occupied.insert(q);
                    }
                    let mut offset = |mask: u32| {
                        let a = rng.next_u32() & mask;
                        let b = rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    q = [p[0] + dx, p[1] + dy, p[2] + dz];
                }
            }
        }
    }

    /// Writes in the chunk `(cx, cz)` the attempts of a plan that fall in it and that its grid allows.
    fn write(&self, grid: &mut [u32], cx: i32, cz: i32, plan: &[Attempt]) {
        for a in plan {
            let (lx, lz) = (a.pos[0] - cx * 16, a.pos[2] - cz * 16);
            let y = a.pos[1];
            if !(0..16).contains(&lx) || !(0..16).contains(&lz) || y <= MIN_Y || y >= MAX_Y - 1 {
                continue;
            }
            let (lx, lz) = (lx as usize, lz as usize);
            let at = grid_index(lx, y, lz);
            let below = grid[grid_index(lx, y - 1, lz)];
            if !is_flower_soil(state::short_name(below)) {
                continue;
            }
            match &self.features[a.feature as usize] {
                Feature::SingleBlock { may_replace, .. } => {
                    if may_replace.contains(&grid[at]) {
                        grid[at] = a.block;
                    }
                }
                Feature::DoublePlant {
                    upper, may_replace, ..
                } => {
                    let above = grid_index(lx, y + 1, lz);
                    if may_replace.contains(&grid[at]) && grid[above] == BLOCKS.air {
                        grid[at] = a.block;
                        grid[above] = *upper;
                    }
                }
                Feature::PlainsFlower { .. } => {
                    if grid[at] == BLOCKS.air {
                        grid[at] = a.block;
                    }
                }
                Feature::Scatter { .. } => {}
            }
        }
    }
}

/// Flower of the plains (ELF `0xd2d6c50`, kind 3): a tulip where the noise at `(x / 200, z / 200)` is below −0.8,
/// otherwise a dandelion one time in four, or one of four other flowers.
fn plains_flower(rng: &mut BedrockRandom, p: [i32; 3]) -> u32 {
    static FLOWERS: LazyLock<[u32; 9]> = LazyLock::new(|| {
        [
            // shortcut: order of the tulips unread (BDS fills the table at start-up), Java order assumed; to measure
            // on a BDS world where the noise is below −0.8.
            BLOCKS.get("minecraft:orange_tulip"),
            BLOCKS.get("minecraft:red_tulip"),
            BLOCKS.get("minecraft:pink_tulip"),
            BLOCKS.get("minecraft:white_tulip"),
            BLOCKS.get("minecraft:dandelion"),
            BLOCKS.get("minecraft:poppy"),
            BLOCKS.get("minecraft:azure_bluet"),
            BLOCKS.get("minecraft:oxeye_daisy"),
            BLOCKS.get("minecraft:cornflower"),
        ]
    });
    if query_noise(p[0] as f32 / 200.0, p[2] as f32 / 200.0) < -0.8 {
        return FLOWERS[rng.next_int(4) as usize];
    }
    if rng.next_int(4) < 1 {
        return FLOWERS[4];
    }
    FLOWERS[5 + rng.next_int(4) as usize]
}

/// Marks in `kinds` the plants a feature and the features it calls place.
fn collect_kinds(features: &[Feature], index: usize, kinds: &mut [bool; 3]) {
    match &features[index] {
        Feature::Scatter { feature, .. } => collect_kinds(features, *feature, kinds),
        Feature::SingleBlock { block, .. } => {
            let name = state::short_name(*block);
            if name == "bush" {
                kinds[DecorKind::Bush as usize] = true;
            } else if matches!(name, "short_grass" | "fern") {
                kinds[DecorKind::Grass as usize] = true;
            } else if crate::block::support::is_flower(name) {
                kinds[DecorKind::Flowers as usize] = true;
            }
        }
        Feature::DoublePlant { .. } => kinds[DecorKind::Grass as usize] = true,
        Feature::PlainsFlower { .. } => kinds[DecorKind::Flowers as usize] = true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plains_rules_cover_grass_flowers_and_bushes() {
        let names: Vec<String> = ["minecraft:plains", "minecraft:forest", "minecraft:desert"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers("minecraft:plains", DecorKind::Grass));
        assert!(decor.covers("minecraft:plains", DecorKind::Flowers));
        assert!(decor.covers("minecraft:plains", DecorKind::Bush));
        assert!(decor.covers("minecraft:forest", DecorKind::Bush));
        assert!(!decor.covers("minecraft:forest", DecorKind::Grass));
        assert!(!decor.covers("minecraft:desert", DecorKind::Bush));
    }

    /// First centre of the plains tall grass rule in chunk (-41, -102) of seed 4817747595384169343, and the noise
    /// of its iterations, as given by the prototype whose grass matched 98% of a BDS world.
    #[test]
    fn plains_grass_rule_draws_like_the_prototype() {
        let seeds = ChunkSeeds::new(4_817_747_595_384_169_343);
        let hash = fnv1_64("minecraft:plains_after_surface_tall_grass_feature_rules") as u32;
        let mut r = BedrockRandom::new(rule_seed(seeds.at(-41, -102), hash));
        assert_eq!((r.next_int(16), r.next_int(16)), (13, 10));
        let noise = query_noise(
            (-41 * 16 + 8) as f32 / 200.0,
            (-102 * 16 + 8) as f32 / 200.0,
        );
        assert!((noise - 0.856_661_86).abs() < 1e-6, "{noise}");
        assert!((query_noise(1.37, -2.91) - 0.062_076_56).abs() < 1e-6);
    }
}
