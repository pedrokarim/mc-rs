//! Surface vegetation of BDS: the feature rules that place grass, tall grass, flowers, bushes, wildflowers and the
//! trees of the birch forest. The rules and their features are read from `data/worldgen/bedrock/surface_decor.json`,
//! built from the vanilla packs of BDS by `scripts/dev/build_surface_decor.py`.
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
//!   (ELF `0xd2d6c50`), then for each try places it where it survives and draws the next offset (six draws);
//! - `FlowerBedFeature` (ELF `0x51c0110`) draws the growth then the direction of the wildflowers;
//! - `aggregate_feature` (ELF `0xd4100e0`) places its features at the same origin, up to the first success or
//!   failure; a scatter with a chance draws it once before its iterations (ELF `0xc81dab0`);
//! - `LegacyTreeFeature` (ELF `0x51d7b00`) draws its count, then z and x of each tree in the chunk, at the height of
//!   the noise; a tree draws its trunk height, checks its room, then its canopy draws one corner per corner
//!   (birch forest, 64 chunks: 168 trunks out of 192 in their BDS column).
//!
//! A chunk replays the rules of its 3×3 neighbourhood, chunk by chunk from north-west to south-east. The draws of a
//! feature depend on the world (a placed lower half, an air origin): so that they stay the same whichever chunk
//! replays the rule, they are decided on the heightmap of the noise ([`SurfaceDecor::place`], `top_of`), shared by
//! all chunks. The blocks are then written in the current chunk where its own grid allows them.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use serde::Deserialize;

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::fifo_cache::FifoCache;
use super::noise_chunk::{grid_index, MAX_Y, MIN_Y, SEA_LEVEL};
use super::ore_features::{fnv1_64, rule_seed, ChunkBiomes, Coordinate};
use crate::block::behavior::is_replaceable_default;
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
        chance: Option<RawChance>,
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
    FlowerBed {
        block: String,
    },
    Aggregate {
        early_out: String,
        features: Vec<String>,
    },
    Tree(RawTree),
    LegacyTrees {
        count: f32,
        trees: Vec<String>,
    },
    Mushroom {
        block: String,
    },
    Unported {},
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawChance {
    Ratio((u32, u32)),
    Percent {
        default: f32,
        biomes: HashMap<String, f32>,
    },
}

#[derive(Deserialize)]
struct RawTree {
    may_grow_on: Vec<String>,
    may_replace: Vec<String>,
    may_grow_through: Vec<String>,
    base_block: Vec<String>,
    trunk: RawTrunk,
    canopy: Option<RawCanopy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawTrunk {
    Simple {
        height: (i32, i32),
        block: String,
    },
    Fallen {
        length: (i32, i32),
        block: String,
        log_decoration: Option<String>,
    },
}

#[derive(Deserialize)]
struct RawCanopy {
    offset: (i32, i32),
    variation: Vec<(u32, u32)>,
    leaf: String,
}

/// Chance of a scatter feature (`ScatterParams`, ELF `0xc81dab0`).
enum Chance {
    /// Iterations when `num == den`, or when `nextInt(den) < num`.
    Ratio(u32, u32),
    /// Percentage by biome index: iterations at 100 or more, none at 0 or less, otherwise when
    /// `nextFloat() * 100 < percent`.
    Percent(Vec<f32>),
}

/// When an `aggregate_feature` stops (ELF `0xd4100e0`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum EarlyOut {
    None,
    FirstSuccess,
    FirstFailure,
}

/// `VanillaTreeFeature` (ELF `0xd2e8de0`) with a simple or fallen trunk and a simple canopy.
struct Tree {
    /// Block names, whatever their states.
    may_grow_on: Vec<&'static str>,
    may_replace: Vec<&'static str>,
    /// Blocks the trunk volume may hold besides `may_replace`: a BDS 1.26.70.3 birch forest has a birch with a grass
    /// block in the ring of radius 1 around its trunk, and 158 trunks out of 169 at their place with this list, 138
    /// without.
    may_grow_through: Vec<&'static str>,
    base: u32,
    trunk: Trunk,
    canopy: Option<Canopy>,
}

enum Trunk {
    /// `SimpleTreeTrunk` (ELF `0xd297980`), height `min + nextInt(max - min)` (`0xd298400`).
    Simple { min: i32, max: i32, log: u32 },
    /// `FallenTreeTrunk` (ELF `0xd2d39f0`), length drawn like the simple trunk (`0xd2d40c0`). `logs` holds the log
    /// along y, x and z.
    Fallen {
        min: i32,
        max: i32,
        logs: [u32; 3],
        decoration: Option<usize>,
    },
}

/// `SimpleTreeCanopy` (ELF `0xd2dd1b0`).
struct Canopy {
    min: i32,
    max: i32,
    variation: Vec<(u32, u32)>,
    leaf: u32,
}

enum Feature {
    Scatter {
        iterations: i32,
        chance: Option<Chance>,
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
    /// `FlowerBedFeature`: states by growth then direction.
    FlowerBed {
        states: [[u32; 4]; 4],
    },
    Aggregate {
        early_out: EarlyOut,
        features: Vec<usize>,
    },
    Tree(Box<Tree>),
    /// `LegacyTreeFeature` (ELF `0x51d7b00`) whose selector always gives its first tree.
    LegacyTrees {
        count: f32,
        trees: Vec<usize>,
    },
    /// `MushroomFeature` (ELF `0x49b9020`), one try.
    Mushroom {
        block: u32,
    },
    /// A feature mc-rs does not place: it fails without drawing.
    Unported,
}

/// How the blocks of an attempt are written into a chunk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Write {
    /// By the rules of the feature (`SurfaceDecor::write`).
    Plant,
    /// A log, over air and the blocks its tree may replace.
    Log,
    /// A leaf, over air and replaceable blocks.
    Leaf,
    /// The block under a trunk, over the blocks its tree may grow on.
    Base,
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
    /// Trees of the tree step of `noise_chunk`.
    Trees,
}

/// The surface vegetation rules.
pub(super) struct SurfaceDecor {
    rules: Vec<Rule>,
    features: Vec<Feature>,
    /// Kinds of old decoration each biome no longer needs (`[grass, flowers, bush, trees]`), by biome name.
    covered: HashMap<String, [bool; 4]>,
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
    write: Write,
}

/// Placements of an origin chunk: they do not depend on the chunk being written, and the nine chunks around replay
/// them.
type Plan = Arc<Vec<Attempt>>;

/// Plans of the recent origin chunks, keyed by world seed and chunk. A plan holds a few hundred attempts.
/// Key of a plan: world seed and origin chunk.
type PlanKey = (u64, i32, i32);

static PLANS: LazyLock<Mutex<FifoCache<PlanKey, Plan>>> =
    LazyLock::new(|| Mutex::new(FifoCache::new(2048)));

/// A block an earlier feature of the origin chunk placed.
#[derive(Clone, Copy)]
struct Placed {
    block: u32,
    /// Placed by a tree: the heightmap of the trees does not see it.
    tree: bool,
}

/// World as the draws of an origin chunk see it: the heightmap of the noise, plus the blocks its earlier features
/// placed there.
struct Proxy<'a> {
    top_of: &'a dyn Fn(i32, i32) -> i32,
    placed: HashMap<[i32; 3], Placed>,
}

impl Proxy<'_> {
    fn air(&self, p: [i32; 3]) -> bool {
        p[1] >= SEA_LEVEL && p[1] > (self.top_of)(p[0], p[2]) && !self.placed.contains_key(&p)
    }

    // shortcut: the ground under a plant is taken as soil wherever the heightmap is; sand of beaches and paths of
    // villages differ, to revisit when the rules of the beaches and of the deserts are ported.
    fn on_ground(&self, p: [i32; 3]) -> bool {
        p[1] == (self.top_of)(p[0], p[2]) + 1
    }

    fn put(&mut self, p: [i32; 3], block: u32, tree: bool) {
        self.placed.insert(p, Placed { block, tree });
    }

    /// Height at which `LegacyTreeFeature` places a tree: the heightmap of the chunk before its decoration, which
    /// sees neither the plants of the earlier passes nor the trees of the pass (on a BDS 1.26.70.3 birch forest, 168
    /// trunks out of 192 at their column this way, 142 when the wildflowers count).
    fn tree_height(&self, x: i32, z: i32) -> i32 {
        (self.top_of)(x, z) + 1
    }

    // shortcut: the top block of the noise is taken as one the tree may grow on; stone of the slopes and sand differ,
    // to revisit when the surface blocks of the neighbouring chunks are known before their decoration.
    fn grows_on(&self, p: [i32; 3], blocks: &[&str]) -> bool {
        match self.placed.get(&p) {
            Some(b) => blocks.contains(&state::name(b.block)),
            None => p[1] == (self.top_of)(p[0], p[2]) && p[1] >= SEA_LEVEL - 1,
        }
    }

    /// Whether the trunk volume of a tree may hold `p`: air or a block of `replace`, or a block of `through`.
    // shortcut: the noise above the base of a trunk is taken as grass; stone of the slopes differs, to revisit when the
    // surface blocks of the neighbouring chunks are known before their decoration.
    fn passable(&self, p: [i32; 3], replace: &[&str], through: &[&str]) -> bool {
        match self.placed.get(&p) {
            Some(b) => {
                replace.contains(&state::name(b.block)) || through.contains(&state::name(b.block))
            }
            None if p[1] <= (self.top_of)(p[0], p[2]) => through.contains(&"minecraft:grass_block"),
            None => self.air(p) && replace.contains(&"minecraft:air"),
        }
    }

    /// Whether `p` is air or a block of `blocks` (names).
    fn replaceable(&self, p: [i32; 3], blocks: &[&str]) -> bool {
        match self.placed.get(&p) {
            Some(b) => blocks.contains(&state::name(b.block)),
            None => self.air(p) && blocks.contains(&"minecraft:air"),
        }
    }

    /// Whether a leaf goes at `p`: air, or a plant an earlier pass placed (material air or replaceable plant of
    /// `SimpleTreeCanopy`).
    fn takes_leaf(&self, p: [i32; 3]) -> bool {
        match self.placed.get(&p) {
            Some(b) => !b.tree,
            None => self.air(p),
        }
    }

    /// Whether the block under a fallen log holds it: the noise or a log.
    fn holds(&self, p: [i32; 3]) -> bool {
        match self.placed.get(&p) {
            Some(b) => b.tree && !state::short_name(b.block).ends_with("leaves"),
            None => p[1] <= (self.top_of)(p[0], p[2]),
        }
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
        let block_names = |list: &[String]| {
            list.iter()
                .map(|n| state::name(block(n)))
                .collect::<Vec<&'static str>>()
        };
        let features: Vec<Feature> = names
            .iter()
            .map(|name| match &raw.features[*name] {
                RawFeature::Scatter {
                    iterations,
                    chance,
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
                        chance: chance.as_ref().map(|c| match c {
                            RawChance::Ratio((num, den)) => Chance::Ratio(*num, *den),
                            RawChance::Percent { default, biomes } => Chance::Percent(
                                biome_names
                                    .iter()
                                    .map(|b| biomes.get(b).copied().unwrap_or(*default))
                                    .collect(),
                            ),
                        }),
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
                RawFeature::FlowerBed { block: b } => {
                    let base = block(b);
                    let mut states = [[base; 4]; 4];
                    // Values of `minecraft:cardinal_direction` in the order of the second draw.
                    for (g, row) in states.iter_mut().enumerate() {
                        for (d, dir) in ["south", "west", "north", "east"].iter().enumerate() {
                            row[d] = state::with_int(base, "growth", g as i32)
                                .and_then(|s| {
                                    state::with_str(s, "minecraft:cardinal_direction", dir)
                                })
                                .unwrap_or_else(|| panic!("flower bed states of {name}"));
                        }
                    }
                    Feature::FlowerBed { states }
                }
                RawFeature::Aggregate {
                    early_out,
                    features,
                } => Feature::Aggregate {
                    early_out: match early_out.as_str() {
                        "none" => EarlyOut::None,
                        "first_success" => EarlyOut::FirstSuccess,
                        "first_failure" => EarlyOut::FirstFailure,
                        other => panic!("unknown early_out {other} of {name}"),
                    },
                    features: features.iter().map(|f| index[f.as_str()]).collect(),
                },
                RawFeature::Tree(t) => {
                    let trunk = match &t.trunk {
                        RawTrunk::Simple { height, block: b } => Trunk::Simple {
                            min: height.0,
                            max: height.1,
                            log: block(b),
                        },
                        RawTrunk::Fallen {
                            length,
                            block: b,
                            log_decoration,
                        } => {
                            let log = block(b);
                            let axis = |a: &str| {
                                state::with_str(log, "pillar_axis", a)
                                    .unwrap_or_else(|| panic!("pillar_axis of {b}"))
                            };
                            Trunk::Fallen {
                                min: length.0,
                                max: length.1,
                                logs: [axis("y"), axis("x"), axis("z")],
                                decoration: log_decoration.as_ref().map(|d| index[d.as_str()]),
                            }
                        }
                    };
                    let leaf = |b: &str| {
                        let id = block(b);
                        let id = state::with_bool(id, "persistent_bit", false).unwrap_or(id);
                        state::with_bool(id, "update_bit", false).unwrap_or(id)
                    };
                    Feature::Tree(Box::new(Tree {
                        may_grow_on: block_names(&t.may_grow_on),
                        may_replace: block_names(&t.may_replace),
                        may_grow_through: block_names(&t.may_grow_through),
                        base: block(&t.base_block[0]),
                        trunk,
                        canopy: t.canopy.as_ref().map(|c| Canopy {
                            min: c.offset.0,
                            max: c.offset.1,
                            variation: c.variation.clone(),
                            leaf: leaf(&c.leaf),
                        }),
                    }))
                }
                RawFeature::LegacyTrees { count, trees } => Feature::LegacyTrees {
                    count: *count,
                    trees: trees.iter().map(|f| index[f.as_str()]).collect(),
                },
                RawFeature::Mushroom { block: b } => Feature::Mushroom { block: block(b) },
                RawFeature::Unported {} => Feature::Unported,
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
        let mut covered: HashMap<String, [bool; 4]> = HashMap::new();
        for (raw_rule, rule) in raw.rules.iter().zip(&rules) {
            let mut kinds = [false; 4];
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
            placed: HashMap::new(),
        };
        let mut out = Vec::new();
        for pass in 0..PASSES.len() {
            for &biome in &unique {
                for rule in self.rules.iter().filter(|r| {
                    r.pass == pass && r.biomes.get(biome as usize).copied().unwrap_or(false)
                }) {
                    let check = (!single).then_some((&*biomes, biome));
                    self.run_rule(rule, chunk_seed, ox, oz, biome, check, &mut proxy, &mut out);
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
        biome: u16,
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
            let mut ctx = Context {
                rng,
                proxy,
                out,
                biome,
            };
            self.run_feature(rule.feature, [x, y, z], &mut ctx);
        }
    }

    /// Places feature `index` at `p`; true when it placed something (the result `aggregate_feature` and
    /// `scatter_feature` read).
    fn run_feature(&self, index: usize, p: [i32; 3], ctx: &mut Context) -> bool {
        let attempt = |pos: [i32; 3], block: u32, write: Write| Attempt {
            pos,
            block,
            feature: index as u32,
            write,
        };
        match &self.features[index] {
            Feature::Scatter {
                iterations,
                chance,
                order,
                coords,
                feature,
            } => {
                let passes = match chance {
                    None => true,
                    Some(Chance::Ratio(num, den)) => num == den || ctx.rng.next_u32() % den < *num,
                    Some(Chance::Percent(by_biome)) => {
                        let percent = by_biome[ctx.biome as usize];
                        percent >= 100.0
                            || (percent > 0.0 && ctx.rng.next_float() * 100.0 < percent)
                    }
                };
                let mut placed = false;
                for _ in 0..if passes { *iterations } else { 0 } {
                    let mut d = [0i32; 3];
                    for &axis in order {
                        d[axis] = coords[axis].sample(ctx.rng);
                    }
                    placed |=
                        self.run_feature(*feature, [p[0] + d[0], p[1] + d[1], p[2] + d[2]], ctx);
                }
                placed
            }
            Feature::SingleBlock { block, .. } => {
                ctx.rng.next_u32();
                ctx.out.push(attempt(p, *block, Write::Plant));
                let ok = ctx.proxy.air(p) && ctx.proxy.on_ground(p);
                if ok {
                    ctx.proxy.put(p, *block, false);
                }
                ok
            }
            Feature::DoublePlant { lower, upper, .. } => {
                ctx.rng.next_u32();
                ctx.out.push(attempt(p, *lower, Write::Plant));
                let up = [p[0], p[1] + 1, p[2]];
                let ok = ctx.proxy.air(p) && ctx.proxy.on_ground(p) && ctx.proxy.air(up);
                if ok {
                    ctx.rng.next_u32();
                    ctx.proxy.put(p, *lower, false);
                    ctx.proxy.put(up, *upper, false);
                }
                ok
            }
            Feature::PlainsFlower { tries } => {
                if !ctx.proxy.air(p) {
                    return false;
                }
                let flower = plains_flower(ctx.rng, p);
                let mut q = p;
                let mut placed = false;
                for _ in 0..*tries {
                    ctx.out.push(attempt(q, flower, Write::Plant));
                    if ctx.proxy.air(q) && ctx.proxy.on_ground(q) {
                        ctx.proxy.put(q, flower, false);
                        placed = true;
                    }
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    q = [p[0] + dx, p[1] + dy, p[2] + dz];
                }
                placed
            }
            Feature::FlowerBed { states } => {
                let growth = ctx.rng.next_int(4) as usize;
                let direction = ctx.rng.next_int(4) as usize;
                if !(ctx.proxy.air(p) && ctx.proxy.on_ground(p)) {
                    return false;
                }
                let block = states[growth][direction];
                ctx.out.push(attempt(p, block, Write::Plant));
                ctx.proxy.put(p, block, false);
                true
            }
            Feature::Aggregate {
                early_out,
                features,
            } => {
                let mut placed = false;
                for &f in features {
                    if self.run_feature(f, p, ctx) {
                        placed = true;
                        if *early_out == EarlyOut::FirstSuccess {
                            break;
                        }
                    } else if *early_out == EarlyOut::FirstFailure && !placed {
                        break;
                    }
                }
                placed
            }
            Feature::Tree(tree) => self.place_tree(index, tree, p, ctx),
            Feature::LegacyTrees { count, trees } => {
                let n = if ctx.rng.next_int(10) == 0 {
                    (count * ctx.rng.next_float()) as i32
                } else if *count >= 1.0 {
                    ctx.rng.next_int(10).max(7) + *count as i32 - 7
                } else {
                    i32::from(ctx.rng.next_float() < *count)
                };
                let mut placed = false;
                for _ in 0..n {
                    // The selector draws nothing when it has a single tree; z is drawn before x.
                    let z = p[2] + ctx.rng.next_int(14) + 1;
                    let x = p[0] + ctx.rng.next_int(14) + 1;
                    let y = ctx.proxy.tree_height(x, z);
                    placed |= self.run_feature(trees[0], [x, y, z], ctx);
                }
                placed
            }
            Feature::Mushroom { block } => {
                let below = [p[0], p[1] - 1, p[2]];
                let ok = ctx.proxy.air(p) && !ctx.proxy.air(below);
                if ok {
                    ctx.out.push(attempt(p, *block, Write::Plant));
                    ctx.proxy.put(p, *block, false);
                }
                // shortcut: the 1.26.52.3 code draws six offsets after its try, a BDS 1.26.70.3 fallen birch with two
                // mushrooms gives five draws per mushroom with the chance of `optional_log_brown_mushroom_feature`,
                // so four here; to measure on more mushrooms (taiga, forest).
                for _ in 0..4 {
                    ctx.rng.next_u32();
                }
                ok
            }
            Feature::Unported => false,
        }
    }

    /// `VanillaTreeFeature::place` (ELF `0xd2e8de0`): the trunk draws its height, then places itself and its canopy.
    fn place_tree(&self, index: usize, tree: &Tree, p: [i32; 3], ctx: &mut Context) -> bool {
        let push = |ctx: &mut Context, pos: [i32; 3], block: u32, write: Write| {
            ctx.out.push(Attempt {
                pos,
                block,
                feature: index as u32,
                write,
            });
            if write != Write::Base {
                ctx.proxy.put(pos, block, true);
            }
        };
        match &tree.trunk {
            Trunk::Simple { min, max, log } => {
                let height = draw_range(ctx.rng, *min, *max);
                if !fits(tree, p, height, ctx.proxy) {
                    return false;
                }
                for dy in 0..height {
                    let q = [p[0], p[1] + dy, p[2]];
                    if ctx.proxy.replaceable(q, &tree.may_replace) {
                        push(ctx, q, *log, Write::Log);
                    }
                }
                push(ctx, [p[0], p[1] - 1, p[2]], tree.base, Write::Base);
                if let Some(canopy) = &tree.canopy {
                    let top = [p[0], p[1] + height, p[2]];
                    self.place_canopy(index, canopy, top, ctx);
                }
                true
            }
            Trunk::Fallen {
                min,
                max,
                logs,
                decoration,
            } => {
                let length = draw_range(ctx.rng, *min, *max);
                if !fits(tree, p, length, ctx.proxy) {
                    return false;
                }
                // North, south, west, east (facings 2 to 5), then a gap of two or three blocks.
                const DIRS: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
                let (dx, dz) = DIRS[ctx.rng.next_int(4) as usize];
                let gap = ctx.rng.next_int(2) + 2;
                let log = if dx != 0 { logs[1] } else { logs[2] };
                // The log starts one block above the stump and drops to the first block that holds it.
                let (sx, sz) = (p[0] + dx * gap, p[2] + dz * gap);
                let mut sy = p[1] + 1;
                while sy > MIN_Y && ctx.proxy.takes_leaf([sx, sy - 1, sz]) {
                    sy -= 1;
                }
                let count = length - 2;
                let mut fits_path = true;
                let mut unsupported = 0;
                for k in 0..count {
                    let q = [sx + dx * k, sy, sz + dz * k];
                    if !ctx.proxy.takes_leaf(q) {
                        fits_path = false;
                    }
                    let held = ctx.proxy.holds([q[0], q[1] - 1, q[2]]);
                    fits_path &= unsupported < 2 || held;
                    unsupported = if held { 0 } else { unsupported + 1 };
                }
                if fits_path {
                    for k in 0..count {
                        let q = [sx + dx * k, sy, sz + dz * k];
                        push(ctx, q, log, Write::Log);
                        if let Some(d) = decoration {
                            self.run_feature(*d, q, ctx);
                        }
                    }
                }
                if ctx.proxy.replaceable(p, &tree.may_replace) {
                    push(ctx, p, logs[0], Write::Log);
                }
                push(ctx, [p[0], p[1] - 1, p[2]], tree.base, Write::Base);
                true
            }
        }
    }

    /// `SimpleTreeCanopy::place` (ELF `0xd2dd1b0`): layers from `top + min` to `top + max`, of radius
    /// `1 + trunc(max / 2) - trunc(dy / 2)`; a corner draws its variation chance of its layer and is left out when
    /// `nextInt(den) < num` (always when `num == den`, without a draw).
    fn place_canopy(&self, index: usize, canopy: &Canopy, top: [i32; 3], ctx: &mut Context) {
        // shortcut: radius 1 and slope 0.5 are the values a birch of BDS shows (the canopy of the pack gives none);
        // to read in the constructor of `SimpleTreeCanopy` when a canopy differs.
        let radius = |dy: i32| 1 + (canopy.max as f32 * 0.5) as i32 - (dy as f32 * 0.5) as i32;
        for dy in canopy.min..=canopy.max {
            let r = radius(dy);
            let (num, den) = canopy.variation[(dy - canopy.min) as usize];
            for dx in -r..=r {
                for dz in -r..=r {
                    let corner = dx.abs() == r && dz.abs() == r && den != 0;
                    if corner && (num == den || ctx.rng.next_u32() % den < num) {
                        continue;
                    }
                    let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                    if ctx.proxy.takes_leaf(q) {
                        ctx.out.push(Attempt {
                            pos: q,
                            block: canopy.leaf,
                            feature: index as u32,
                            write: Write::Leaf,
                        });
                        ctx.proxy.put(q, canopy.leaf, true);
                    }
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
            let here = grid[at];
            let tree = || match &self.features[a.feature as usize] {
                Feature::Tree(t) => t,
                _ => unreachable!("a tree block comes from a tree"),
            };
            match a.write {
                Write::Log => {
                    if here == BLOCKS.air
                        || tree().may_replace.contains(&state::name(here))
                        || is_replaceable_default(here)
                    {
                        grid[at] = a.block;
                    }
                    continue;
                }
                Write::Leaf => {
                    if here == BLOCKS.air || is_replaceable_default(here) {
                        grid[at] = a.block;
                    }
                    continue;
                }
                Write::Base => {
                    if tree().may_grow_on.contains(&state::name(here)) {
                        grid[at] = a.block;
                    }
                    continue;
                }
                Write::Plant => {}
            }
            let below = grid[grid_index(lx, y - 1, lz)];
            match &self.features[a.feature as usize] {
                Feature::Mushroom { .. } => {
                    if here == BLOCKS.air && below != BLOCKS.air {
                        grid[at] = a.block;
                    }
                    continue;
                }
                _ if !is_flower_soil(state::short_name(below)) => continue,
                Feature::SingleBlock { may_replace, .. } => {
                    if may_replace.contains(&here) {
                        grid[at] = a.block;
                    }
                }
                Feature::DoublePlant {
                    upper, may_replace, ..
                } => {
                    let above = grid_index(lx, y + 1, lz);
                    if may_replace.contains(&here) && grid[above] == BLOCKS.air {
                        grid[at] = a.block;
                        grid[above] = *upper;
                    }
                }
                Feature::PlainsFlower { .. } | Feature::FlowerBed { .. } if here == BLOCKS.air => {
                    grid[at] = a.block;
                }
                _ => {}
            }
        }
    }
}

/// What the features of a rule share: the feature generator, the world of the origin chunk, the attempts, and the
/// biome the rule runs for.
struct Context<'a, 'b> {
    rng: &'a mut BedrockRandom,
    proxy: &'a mut Proxy<'b>,
    out: &'a mut Vec<Attempt>,
    biome: u16,
}

/// `min + nextInt(max - min)` when the range holds more than one value (ELF `0xd298400`).
fn draw_range(rng: &mut BedrockRandom, min: i32, max: i32) -> i32 {
    if min < max - 1 {
        min + rng.next_int(max - min)
    } else {
        min
    }
}

/// Room for a trunk of `height` at `p` (ELF `0xd398050`): the block below is one the tree grows on, and the blocks
/// from `p` to `height + 1` above are air or blocks it may replace, alone at the base, in a 3×3 above, in a 5×5
/// from `height - 1`.
fn fits(tree: &Tree, p: [i32; 3], height: i32, proxy: &Proxy) -> bool {
    if !(MIN_Y < p[1] && p[1] + height < MAX_Y) {
        return false;
    }
    if !proxy.grows_on([p[0], p[1] - 1, p[2]], &tree.may_grow_on) {
        return false;
    }
    for y in p[1]..=p[1] + height + 1 {
        let r = if y >= p[1] + height - 1 {
            2
        } else {
            i32::from(y != p[1])
        };
        for dx in -r..=r {
            for dz in -r..=r {
                let q = [p[0] + dx, y, p[2] + dz];
                if !proxy.passable(q, &tree.may_replace, &tree.may_grow_through) {
                    return false;
                }
            }
        }
    }
    true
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
fn collect_kinds(features: &[Feature], index: usize, kinds: &mut [bool; 4]) {
    match &features[index] {
        Feature::Scatter { feature, .. } => collect_kinds(features, *feature, kinds),
        Feature::Aggregate { features: f, .. } => {
            for &i in f {
                collect_kinds(features, i, kinds);
            }
        }
        Feature::FlowerBed { .. } => kinds[DecorKind::Flowers as usize] = true,
        Feature::LegacyTrees { .. } => kinds[DecorKind::Trees as usize] = true,
        Feature::Tree(_) | Feature::Mushroom { .. } | Feature::Unported => {}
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

    /// The birch forest takes its trees and wildflowers from the rules, the forest keeps the old trees, and the
    /// beehive chance of the Molang expression is resolved per biome.
    #[test]
    fn birch_forest_rules_cover_trees_and_wildflowers() {
        let names: Vec<String> = [
            "minecraft:birch_forest",
            "minecraft:forest",
            "minecraft:plains",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers("minecraft:birch_forest", DecorKind::Trees));
        assert!(decor.covers("minecraft:birch_forest", DecorKind::Flowers));
        assert!(!decor.covers("minecraft:forest", DecorKind::Trees));
        let beehive = decor
            .features
            .iter()
            .find_map(|f| match f {
                Feature::Scatter {
                    chance: Some(Chance::Percent(p)),
                    ..
                } if p.iter().any(|&v| v != p[0]) => Some(p.clone()),
                _ => None,
            })
            .expect("optional_beehive_feature");
        assert_eq!(beehive, vec![0.035, 0.035, 5.0]);
    }

    /// The first birch of chunk (-79, 34) of seed 4817747595384169343 stands at (-1251, 552) on BDS 1.26.70.3: one
    /// draw for the short path of `LegacyTreeFeature`, one for the count, then z and x.
    #[test]
    fn birch_forest_first_tree_draws_like_bds() {
        let seeds = ChunkSeeds::new(4_817_747_595_384_169_343);
        let hash = fnv1_64("minecraft:birch_forest_surface_trees_feature") as u32;
        let mut r = BedrockRandom::new(rule_seed(seeds.at(-79, 34), hash));
        assert_ne!(r.next_int(10), 0);
        r.next_int(10);
        let z = 34 * 16 + r.next_int(14) + 1;
        let x = -79 * 16 + r.next_int(14) + 1;
        assert_eq!((x, z), (-1251, 552));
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
