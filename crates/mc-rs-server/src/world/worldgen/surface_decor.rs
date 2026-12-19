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
//! all chunks. Where a carver emptied the top of a column of the origin chunk, its ground is the block left under it
//! ([`CarvedColumn`]), read on the terrain of that chunk before its features, as the heightmap of BDS sees it: a tree
//! drawn there grows on the carved ground, or not at all over water, lava or stone. The blocks are then written in the
//! current chunk where its own grid allows them.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use serde::Deserialize;

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::fifo_cache::FifoCache;
use super::mushrooms::{Shape, MAX_RADIUS, SOIL};
use super::noise_chunk::{grid_index, MAX_Y, MIN_Y, SEA_LEVEL};
use super::ore_features::{fnv1_64, rule_seed, ChunkBiomes, Coordinate};
use crate::block::behavior::is_replaceable_default;
use crate::block::state;
use crate::block::support::is_flower_soil;
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::block_registry::BLOCKS;
use crate::world::legacy_noise::LegacySimplexNoise;

/// Passes in the order a chunk runs them.
const PASSES: [&str; 4] = [
    "first_pass",
    "before_surface_pass",
    "surface_pass",
    "after_surface_pass",
];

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
    /// `math.ceil((query.noise(originx / scale, originz / scale) + add) × factor)`, none below 0.
    NoiseCount {
        scale: f32,
        add: f32,
        factor: f32,
    },
}

impl Iterations {
    /// Iterations in the chunk whose north-west corner is `(x0, z0)`.
    fn at(self, x0: i32, z0: i32) -> i32 {
        match self {
            Iterations::Constant(n) => n,
            Iterations::NoiseCount { scale, add, factor } => {
                let noise = query_noise(x0 as f32 / scale, z0 as f32 / scale);
                (((noise + add) * factor).ceil() as i32).max(0)
            }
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

/// Chance of a scatter feature (`ScatterParams`, ELF `0xc81dab0`).
enum Chance {
    /// Iterations when `num == den`, or when `nextInt(den) < num`.
    Ratio(u32, u32),
    /// Percentage by biome index: iterations at 100 or more, none at 0 or less, otherwise when
    /// `nextFloat() * 100 < percent`. `without_source` is the value of the expression when no biome tag answers: the
    /// one the scatters of a pass read until one of them has run (see `Context::source_set`).
    Percent {
        by_biome: Vec<f32>,
        without_source: f32,
    },
}

/// When an `aggregate_feature` stops (ELF `0xd4100e0`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum EarlyOut {
    None,
    FirstSuccess,
    FirstFailure,
}

/// `VanillaTreeFeature` (ELF `0xd2e8de0`) with a simple, fallen or fancy trunk and a simple or fancy canopy.
struct Tree {
    /// Block names, whatever their states.
    may_grow_on: Vec<&'static str>,
    may_replace: Vec<&'static str>,
    /// Blocks the trunk volume may hold besides `may_replace`: a BDS 1.26.70.3 birch forest has a birch with a grass
    /// block in the ring of radius 1 around its trunk, and 158 trunks out of 169 at their place with this list, 138
    /// without.
    may_grow_through: Vec<&'static str>,
    base: u32,
    base_cluster: Option<BaseCluster>,
    trunk: Trunk,
    canopy: Option<Canopy>,
}

/// `base_cluster` of a tree (ELF `0xd298920`, after the trunk): discs of `radius` without their corners, one at each
/// corner of the trunk, then `count` draws of `nextInt(64)` that keep a disc on the border of the 8 × 8 square around
/// it. Each block of a disc goes down its column from two above the foot of the trunk to three below
/// (`0xd298db0`, `Write::Cluster`).
struct BaseCluster {
    may_replace: Vec<&'static str>,
    count: i32,
    radius: i32,
}

enum Trunk {
    /// `SimpleTreeTrunk` (ELF `0xd297980`), height `min + nextInt(max - min)` (`0xd298400`). The `height_modifier`
    /// of the spruce, drawn the same way once the volume of the drawn height has been checked, adds to the logs.
    Simple {
        min: i32,
        max: i32,
        modifier: Option<(i32, i32)>,
        log: u32,
        decoration: Option<Decoration>,
    },
    /// `FallenTreeTrunk` (ELF `0xd2d39f0`), length drawn like the simple trunk (`0xd2d40c0`). `logs` holds the log
    /// along y, x and z.
    Fallen {
        min: i32,
        max: i32,
        logs: [u32; 3],
        log_decoration: Option<usize>,
        decoration: Option<Decoration>,
    },
    /// `AcaciaTreeTrunk` (ELF `0xd2d0ae0`): the leaning trunk of the acacia and its branch.
    Acacia(Box<AcaciaTrunk>),
    /// `MegaTreeTrunk` (ELF `0xd2d9a00`): the trunk of `width × width` logs of the mega jungle tree and its branches.
    Mega(Box<MegaTrunk>),
    /// `FancyTreeTrunk` (ELF `0xd2d4490`): the branched trunk of the fancy oak.
    Fancy(Box<FancyTrunk>),
}

/// `AcaciaTreeTrunk` with a width of 1, diagonal growth and the default lean length (none of the pack sets them
/// otherwise).
struct AcaciaTrunk {
    /// Height `base + nextInt(i)` for each interval `i` (ELF `0xd2d1d40`).
    base: i32,
    intervals: Vec<i32>,
    log: u32,
    lean_height: (i32, i32),
    lean_steps: (i32, i32),
    /// Percentage chance of the branch, drawn with `nextFloat()` below 100.
    branch_chance: f32,
    branch_length: (i32, i32),
    branch_position: (i32, i32),
    branch_canopy: AcaciaCanopy,
}

/// `MegaTreeTrunk` (ELF `0xd2d9a00`).
struct MegaTrunk {
    width: i32,
    /// Height `base + nextInt(i)` for each interval `i` (ELF `0xd2daab0`).
    base: i32,
    intervals: Vec<i32>,
    log: u32,
    decoration: Option<Decoration>,
    branches: Option<MegaBranches>,
}

struct MegaBranches {
    length: i32,
    slope: f32,
    interval: (i32, i32),
    /// Lowest and highest branch, as fractions of the height.
    altitude: (f32, f32),
    canopy: MegaCanopy,
}

/// `MegaTreeCanopy` (ELF `0xd2d9880`): `height` layers up to the top, the lowest the widest, of radius
/// `core_width / 2 + base_radius + n` with `n` from `height − 1` down to 0 (ELF `0xd299860`). A simplified layer is
/// the disc `dx² + dz² ≤ r²`; otherwise the square of the core is widened by that disc from each of its four corners.
/// A leaf goes on a block of `may_replace`.
#[derive(Clone, Copy)]
struct MegaCanopy {
    height: (i32, i32),
    base_radius: i32,
    /// Width of the core, otherwise the width the trunk gives (1 for a branch).
    core_width: Option<i32>,
    simplify: bool,
    leaf: u32,
}

/// `AcaciaTreeCanopy` (ELF `0xd2d0440`), without a draw: a 3 × 3 square one block above `top` (with four more
/// leaves two blocks away from the centre unless `simplify`), then the square of radius `size` at `top` without its
/// corners. A leaf goes on a block of `may_replace`.
#[derive(Clone, Copy)]
struct AcaciaCanopy {
    size: i32,
    leaf: u32,
    simplify: bool,
}

/// `FancyTreeTrunk`, in the order of its fields (`+0x8` base to `+0x24` foliage altitude, width scale at `+0xd0`).
struct FancyTrunk {
    base: i32,
    variance: i32,
    width: i32,
    scale: f32,
    slope: f32,
    density: f32,
    min_altitude: f32,
    foliage_altitude: f32,
    width_scale: f32,
    /// Log along y, x and z.
    logs: [u32; 3],
}

/// `trunk_decoration` and `canopy_decoration` (ELF `0xd299270`): a block beside a log or a leaf, its state per side,
/// then `steps` blocks down while the blocks below are air (ELF `0xd299070`).
struct Decoration {
    chance: DecorationChance,
    /// States facing the log, for the sides x − 1, x + 1, z − 1, z + 1 in the order BDS draws them.
    states: [u32; 4],
    /// Blocks hung down, `min + nextInt(max − min + 1)` when the range holds more than one value.
    steps: (i32, i32),
}

/// Chance of a decoration per side.
enum DecorationChance {
    /// Percentage drawn with `nextFloat()` below 100.
    Percent(f32),
    /// `num` in `den`, drawn with `next_u32() % den` unless `num == den`.
    Ratio(u32, u32),
}

enum Canopy {
    /// `SimpleTreeCanopy` (ELF `0xd2dd1b0`).
    Simple {
        min: i32,
        max: i32,
        variation: Vec<(u32, u32)>,
        leaf: u32,
        min_width: i32,
        /// `canopy_slope`, rise over run.
        slope: (i32, i32),
        decoration: Option<Decoration>,
    },
    /// `PineTreeCanopy` (ELF `0xd2dab10`), the pine foliage of Java: `height + 1` layers from one block above the top
    /// log down, rings growing by one up to `base_radius + nextInt(height + 1)`, one smaller on the second to last
    /// layer. A leaf goes where the block is one of `may_replace`.
    Pine {
        min: i32,
        max: i32,
        base_radius: i32,
        leaf: u32,
    },
    /// `SpruceTreeCanopy` (ELF `0xd298430`), the spruce foliage of Java: layers from `upper` above the top log down to
    /// `lower` above the foot of the trunk, rings growing up to a cap that rises by one each time they fall back.
    Spruce {
        lower: (i32, i32),
        upper: (i32, i32),
        radius: (i32, i32),
        leaf: u32,
    },
    Acacia(AcaciaCanopy),
    Mega(MegaCanopy),
    /// `MegaPineTreeCanopy` (ELF `0xd2d9670`): `height` layers (`min + nextInt(max - min)`) up to the top, each the
    /// layer of `MegaTreeCanopy` (ELF `0xd299860`, not simplified) of radius `floor(depth / height × step) +
    /// base_radius`, with `depth` the layers left above it, plus one where the radius stays that of the layer below
    /// on an even `y` (not on the top layer).
    MegaPine {
        height: (i32, i32),
        base_radius: i32,
        step: f32,
        core_width: Option<i32>,
        leaf: u32,
    },
    /// `FancyTreeCanopy` (ELF `0xd2d40f0`): `height` discs (ELF `0xd2d4250`) above each foliage node.
    Fancy {
        height: i32,
        radius: i32,
        leaf: u32,
    },
}

enum Feature {
    Scatter {
        iterations: i32,
        chance: Option<Chance>,
        /// Axes in evaluation order (0 = x, 1 = y, 2 = z).
        order: [usize; 3],
        coords: [Coord; 3],
        feature: usize,
    },
    /// `SequenceFeature`: each feature at the position the one before it gives (a tree gives its canopy position),
    /// until one fails.
    Sequence {
        features: Vec<usize>,
    },
    SingleBlock {
        block: u32,
        may_replace: Vec<u32>,
        /// `may_not_attach_to.bottom`: blocks the plant may not stand on.
        not_on: Vec<u32>,
    },
    /// `SingleBlockFeature` with `may_attach_to` (ELF `0xd30bc80`), placed on air.
    Attached(Box<Attached>),
    /// `SearchFeature` (ELF `0xd305930`) along `+y`: the feature at each height from `from` to `to`, until it
    /// succeeds.
    Search {
        from: [i32; 3],
        to: i32,
        feature: usize,
    },
    /// `WeightedRandomFeature` (ELF `0xd325480`): `nextInt` of the sum of the weights, then the feature whose
    /// cumulative weight passes it.
    Weighted {
        features: Vec<(usize, f32)>,
    },
    DoublePlant {
        lower: u32,
        upper: u32,
        may_replace: Vec<u32>,
    },
    /// `LegacyFlowerFeature` (ELF `0x51d18f0`), the flower chosen by `kind`.
    LegacyFlower {
        kind: FlowerKind,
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
    /// `LegacyTreeFeature` (ELF `0x51d7b00`).
    LegacyTrees {
        count: f32,
        selector: Selector,
        trees: Vec<usize>,
    },
    /// `MushroomFeature` (ELF `0x49b9020`), one try.
    Mushroom {
        block: u32,
    },
    /// `LegacyForestFoliageFeature` (ELF `0x51d1e10`): `nextInt(5) + offset` rounds of a double plant of `plants`
    /// (lower and upper halves) drawn by `nextInt(len)`, each tried around `points` points of the chunk.
    ForestFoliage {
        offset: i32,
        points: i32,
        tries: i32,
        plants: Vec<(u32, u32)>,
    },
    /// `LegacySwampFoliageFeature` (ELF `0x51d39d0`): ten tries of `seagrass`, then the tree loop of
    /// `LegacyTreeFeature` with the swamp selector over `trees` (huge mushroom, swamp tree).
    SwampFoliage {
        seagrass: usize,
        trees: [usize; 2],
    },
    /// `SeagrassFeature` (ELF `0x49c2550`) with one iteration: `states` are the single seagrass, then the lower and
    /// upper halves of the tall one.
    Seagrass {
        states: [u32; 3],
        chance: f32,
    },
    /// `HugeMushroomFeature` (ELF `0xd2e7e20`), shape and room as in `mushrooms.rs`.
    HugeMushroom,
    /// `SweetBerryBushFeature` (ELF `0x498f7d0`): `tries` positions from the origin, each taking a bush of growth
    /// `nextInt(8)` where it is air over a grass block, then drawing the next offset in x, z, then y.
    BerryBush {
        /// The eight growths.
        states: [u32; 8],
        tries: i32,
    },
    /// `DeadBushFeature` (ELF `0x499c930`): from the origin, down while the block is air or leaves, which stops one
    /// block under the first other one; then `tries` times an offset drawn in z, y, then x around that point, taking
    /// the bush where it is air on a ground that holds it.
    DeadBush {
        block: u32,
        tries: i32,
    },
    /// `MelonFeature` (ELF `0x51d8410`): `tries` times an offset drawn in z, y, then x around the origin, taking a
    /// melon where the block may hold it over a grass block.
    Melon {
        block: u32,
        tries: i32,
    },
    /// `VinesFeature` (ELF `0x49eb9f0`): from y 64 up, a block of the column moves it by `(a & 3) − (b & 3)` in x,
    /// then in z (four draws); air takes a vine on the first face that holds it, south, north, east then west.
    /// `block` is the vine without direction bits.
    Vines {
        block: u32,
    },
    /// `LegacyForestRockFeature` (ELF `0x51d2470`): `nextInt(3)` rocks, each at `nextInt(16)` in z then in x from the
    /// origin, on the heightmap of its column. A rock is `ForestRockFeature` (ELF `0x4987380`), the block blob of
    /// Java: from there down to the first block of a list under it, then three balls of `block`, each of extents `radius + nextInt(2)` in x, y then z, filled where
    /// the squared distance is at most `((ex + ey + ez) × 0.333 + 0.5)²`, whatever the block there; each ball moves
    /// the next by `nextInt(2 × radius + 2) − radius − 1` in x, `−nextInt(2)` in y, then the same as x in z.
    ForestRock {
        block: u32,
        radius: i32,
    },
    /// `BambooFeature` (ELF `0x49856c0`): on air over a block of `ground`, a thick stalk of `nextInt(8 + h % 5) + 5`
    /// blocks, `h` the high byte of a hash of the column, up to the first block that is not air; when it rose three
    /// blocks or more, the block above it and the one below take large leaves, the next one small leaves.
    Bamboo {
        stalk: u32,
        large: u32,
        small: u32,
        ground: Vec<u32>,
    },
    /// `PodzolAreaFeature` (ELF `0x49c0ea0`): a disc of radius `nextInt(4) + 1` one block under the position, where
    /// `block` replaces the blocks of `replaces`.
    PodzolArea {
        block: u32,
        replaces: Vec<u32>,
    },
}

/// A block that must touch others: names each side accepts (`None` when the side is free), and how many of the four
/// horizontal sides must match.
struct Attached {
    block: u32,
    /// States of a block with a `direction` (the cocoa) facing the side it hangs on, for the sides north, south,
    /// west, east: on BDS 1.26.70.3 every cocoa faces its jungle log (0 when the log is south of it, 1 west, 2
    /// north).
    facing: Option<[u32; 4]>,
    top: Option<Vec<&'static str>>,
    bottom: Option<Vec<&'static str>>,
    /// North (z − 1), south (z + 1), west (x − 1), east (x + 1).
    sides: [Option<Vec<&'static str>>; 4],
    min_sides: i32,
}

/// A coordinate of a `scatter_feature` (ELF `0xc839b20`).
enum Coord {
    Drawn(Coordinate),
    /// `fixed_grid`: `(min + offset + i × step) % size`, where `i` starts as the iterations left and each grid axis
    /// passes `(i × step + offset) / size` to the next one (C remainder: a negative `min` gives a negative value only
    /// while `offset + i × step` is below `-min`).
    Grid {
        min: i32,
        size: i32,
        step: i32,
        offset: i32,
    },
    /// `query.heightmap` of the column the other axes give, without a draw (read on the noise, as for the rules).
    Heightmap,
}

impl Coord {
    fn parse(raw: &[serde_json::Value], name: &str) -> Self {
        let int = |i: usize| {
            raw.get(i)
                .and_then(|v| v.as_i64())
                .unwrap_or_else(|| panic!("coordinate {raw:?} of {name}")) as i32
        };
        match raw.first().and_then(|v| v.as_str()) {
            Some("heightmap") => Coord::Heightmap,
            Some("fixed_grid") => Coord::Grid {
                min: int(1),
                size: int(2) - int(1) + 1,
                step: int(3),
                offset: int(4),
            },
            Some(distribution) => Coord::Drawn(Coordinate::parse(&(
                distribution.to_string(),
                int(1),
                int(2),
            ))),
            None => panic!("coordinate {raw:?} of {name}"),
        }
    }

    fn sample(&self, rng: &mut BedrockRandom, index: &mut u32) -> i32 {
        match *self {
            Coord::Drawn(ref c) => c.sample(rng),
            Coord::Grid {
                min,
                size,
                step,
                offset,
            } => {
                let stepped = (*index as i32).wrapping_mul(step);
                *index = (stepped.wrapping_add(offset) as u32) / size as u32;
                (min + offset + stepped) % size
            }
            // The scatter reads the heightmap itself, after the other axes.
            Coord::Heightmap => 0,
        }
    }
}

/// Flower choice of a `LegacyFlowerFeature` (ELF `0xd2d6c50`, by kind).
#[derive(Clone, Copy)]
enum FlowerKind {
    /// Kind 0: by the noise at `(x / 48, z / 48)`, without a draw.
    FlowerForest,
    /// Kind 2: a dandelion when `nextInt(3)` is 0, otherwise a poppy.
    Overworld,
    /// Kind 3.
    Plains,
    /// Kind 4: the block of ELF `0xf60dbd0` in the 1.26.52.3 code, without a draw; its two references come just
    /// before the string `minecraft:blue_orchid` in the block registration, as those of the dandelion before its name.
    Swamp,
}

/// Tree choice of a `LegacyTreeFeature` (the `std::function` its constructor builds per type, ELF `0x51d3ea0`).
#[derive(Clone, Copy)]
enum Selector {
    /// The first tree, without a draw (birch forest, ELF `0x51ea650`).
    First,
    /// `nextInt(5) == 0` gives the first tree, otherwise `nextInt(10) == 0` the second, otherwise the third (forest,
    /// ELF `0x51eabe0`).
    Forest,
    /// `nextInt(3) == 0` gives the first tree, otherwise the second (plains, ELF `0x51eb170`; taiga, ELF
    /// `0x51eb4d0`).
    OneInThree,
    /// `nextInt(5) > 0` gives the first tree, otherwise the second (savanna, ELF `0x51eb290`).
    FourInFive,
    /// `nextInt(10) == 0` gives the first tree, otherwise `nextInt(2) == 0` the second, otherwise `nextInt(3) == 0`
    /// the third, otherwise the fourth (jungle, ELF `0x51eae00`).
    Jungle,
    /// `nextInt(20) == 0` gives the first tree, otherwise the second (swamp, ELF `0x51ea2f0`).
    Swamp,
    /// `nextInt(20) == 0` gives the first tree, otherwise `nextInt(20) < 3` the second, otherwise `nextInt(10) < 7`
    /// the third, otherwise the fourth (bamboo jungle, ELF `0x51ea500`).
    BambooJungle,
    /// `nextInt(10) == 0` gives the first tree, otherwise `nextInt(2) == 0` the second, otherwise the third (jungle
    /// edge, ELF `0x51eaf50`).
    JungleEdge,
    /// When `nextInt(3) == 0`, `nextInt(13) == 0` gives the first tree, otherwise the second; otherwise
    /// `nextInt(3) == 0` the third, otherwise the fourth (old growth pine taiga, ELF `0x51eb5f0`).
    MegaTaiga,
    /// `nextInt(3) == 0` gives the first tree, otherwise `nextInt(3) == 0` the second, otherwise the third (old
    /// growth spruce taiga, ELF `0x51eb750`).
    RedwoodTaiga,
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
    /// A block beside a trunk (vine), over air.
    Beside,
    /// The block under a trunk, over the blocks its tree may grow on.
    Base,
    /// A block that touches others (bee nest), over air.
    Attached,
    /// A plant that grows in water (seagrass), over a water source.
    Water,
    /// A block put whatever is there (the forest rocks).
    Overwrite,
    /// A block of a bamboo stalk above the first one, over a bamboo.
    Stalk,
    /// A block over the blocks its feature replaces (`Feature::PodzolArea`).
    Convert,
    /// A block of a podzol disc (`BaseCluster`): the first block of `may_replace` from two above `pos` to three
    /// below, unless the block is already there.
    Cluster,
}

struct Rule {
    /// Low 32 bits of the FNV-1 64 of the identifier (`HashedString` of BDS).
    hash: u32,
    pass: usize,
    iterations: Iterations,
    scatter_chance: Option<(u32, u32)>,
    x: Coordinate,
    z: Coordinate,
    /// `coordinate_eval_order` draws z before x (`zxy`).
    z_first: bool,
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
    /// Vines of `decoration::decorate_vines`.
    Vines,
}

/// The surface vegetation rules.
pub(super) struct SurfaceDecor {
    rules: Vec<Rule>,
    features: Vec<Feature>,
    /// Kinds of old decoration each biome no longer needs (`[grass, flowers, bush, trees]`), by biome name.
    covered: HashMap<String, [bool; 5]>,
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

/// A column of a chunk whose top block of the noise a carver emptied: the highest block left under it.
#[derive(Clone, Copy)]
pub(super) struct CarvedColumn {
    /// Column in the chunk, `x * 16 + z`.
    pub(super) column: u8,
    pub(super) top: i32,
    pub(super) block: u32,
}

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
    // shortcut: on a BDS 1.26.70.3 jungle (50 tries a chunk) 167 trunks stand where mc-rs grows 296, half of the first
    // tries of a chunk failing on clear ground; a heightmap that sees the leaves of the chunk gives 253 trunks but
    // fewer at their column (41 against 60). Trees of the north and west neighbouring plans that stop a trunk bring
    // the jungle down from 31.3 to 14.2 percent of tree cells at their block; to revisit with the order in which BDS
    // decorates a chunk and its neighbours.
    fn tree_height(&self, x: i32, z: i32) -> i32 {
        (self.top_of)(x, z) + 1
    }

    // shortcut: the top block of the noise is taken as one the tree may grow on; stone of the slopes and sand differ,
    // to revisit when the surface blocks of the neighbouring chunks are known before their decoration.
    // shortcut: a tree never grows on ground under water, where the swamp tree of BDS (`can_be_submerged`) starts
    // its trunk up to two blocks down in the water; none of the 47 swamp trunks of the measured BDS area stands in
    // water, to revisit with a swamp that has shallow water between its trees.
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

    /// Whether `p` holds leaves a tree placed.
    fn leaves(&self, p: [i32; 3]) -> bool {
        self.placed
            .get(&p)
            .is_some_and(|b| b.tree && state::short_name(b.block).ends_with("leaves"))
    }

    /// Whether `p` holds a log a tree placed.
    fn log(&self, p: [i32; 3]) -> bool {
        self.placed
            .get(&p)
            .is_some_and(|b| b.tree && state::short_name(b.block).ends_with("_log"))
    }

    /// Shade test of `MushroomFeature` (ELF `0x49ec660`): `p` is under the light heightmap of its column, or a block
    /// that is not see-through stands in the ten above it. The leaves count (the eight brown mushrooms of a BDS
    /// 1.26.70.3 taiga all pass with them, none without).
    // shortcut: the heightmap is the noise and the blocks are the trees of the origin chunk, without those of its
    // neighbours, and a tree block higher than ten above counts as the heightmap does; with the trees of the north
    // and west neighbouring plans, 3 brown mushrooms of a BDS 1.26.70.3 taiga out of 8 are at their block (2
    // without); to revisit with the order in which BDS decorates a chunk and its neighbours.
    fn shaded(&self, p: [i32; 3]) -> bool {
        (self.top_of)(p[0], p[2]) > p[1]
            || (p[1] + 1..p[1] + 40)
                .any(|y| self.placed.get(&[p[0], y, p[2]]).is_some_and(|b| b.tree))
    }

    /// Whether a vine hangs on the side of `p`: the noise, or a log or leaves a tree placed (on a BDS 1.26.70.3
    /// jungle, 2 897 vines hang on leaves, 1 143 on logs and 141 on grass blocks).
    // shortcut: the trees of the neighbouring origin chunks are not in the proxy; with those of the north and west
    // plans, 1312 jungle vines of BDS 1.26.70.3 out of 6035 are at their block (1311 without), the gap coming from
    // the jungle trees that differ; to revisit with the order in which BDS decorates a chunk and its neighbours.
    fn holds_vine(&self, p: [i32; 3]) -> bool {
        match self.placed.get(&p) {
            Some(b) => {
                let name = state::short_name(b.block);
                b.tree && (name.ends_with("_log") || name.ends_with("leaves"))
            }
            None => p[1] <= (self.top_of)(p[0], p[2]),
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
    /// Whether the rules place this kind of plant in `biome`, so that the old decoration must not.
    pub(super) fn covers(&self, biome: &str, kind: DecorKind) -> bool {
        self.covered.get(biome).is_some_and(|c| c[kind as usize])
    }

    /// Places in `grid` (chunk `(cx, cz)`) the vegetation of this chunk and of its neighbours. `biomes_of` gives the
    /// biomes of any chunk, `top_of` the highest solid block of the noise at any world column, `carved_of` the carved
    /// columns of any chunk. Returns the block entities of the blocks placed (bee nests).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place(
        &self,
        grid: &mut [u32],
        seed: u64,
        cx: i32,
        cz: i32,
        biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
        top_of: &dyn Fn(i32, i32) -> i32,
        carved_of: &dyn Fn(i32, i32) -> Arc<[CarvedColumn]>,
    ) -> Vec<BlockEntity> {
        let seeds = ChunkSeeds::new(seed);
        let mut entities = Vec::new();
        // shortcut: BDS decorates the chunks in the order they load and the first plant keeps its block; here the
        // origin chunks go from north-west to south-east, to revisit if a load order of BDS can be reproduced.
        for oz in cz - 1..=cz + 1 {
            for ox in cx - 1..=cx + 1 {
                let plan = self.plan(seed, &seeds, ox, oz, biomes_of, top_of, carved_of);
                self.write(grid, cx, cz, &plan, &mut entities);
            }
        }
        entities
    }

    #[allow(clippy::too_many_arguments)]
    fn plan(
        &self,
        seed: u64,
        seeds: &ChunkSeeds,
        ox: i32,
        oz: i32,
        biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
        top_of: &dyn Fn(i32, i32) -> i32,
        carved_of: &dyn Fn(i32, i32) -> Arc<[CarvedColumn]>,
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
        // The carved columns of the origin chunk only: a column of a neighbour would read its terrain, and the plan
        // must not depend on the chunk that computes it. The block left on top is a placed block, so that the soil a
        // tree asks for is checked against it.
        let carved = carved_of(ox, oz);
        let mut placed = HashMap::new();
        let mut carved_tops = [i32::MIN; 256];
        for c in carved.iter() {
            carved_tops[c.column as usize] = c.top;
            let p = [
                ox * 16 + (c.column >> 4) as i32,
                c.top,
                oz * 16 + (c.column & 15) as i32,
            ];
            placed.insert(
                p,
                Placed {
                    block: c.block,
                    tree: false,
                },
            );
        }
        let top = |x: i32, z: i32| -> i32 {
            if !carved.is_empty() && x >> 4 == ox && z >> 4 == oz {
                let carved_top = carved_tops[((x & 15) * 16 + (z & 15)) as usize];
                if carved_top != i32::MIN {
                    return carved_top;
                }
            }
            top_of(x, z)
        };
        let mut proxy = Proxy {
            top_of: &top,
            placed,
        };
        let mut out = Vec::new();
        for pass in 0..PASSES.len() {
            // The Molang parameters of a pass, made once per chunk and pass (ELF `0xc7544e0`).
            let mut source_set = false;
            for &biome in &unique {
                for rule in self.rules.iter().filter(|r| {
                    r.pass == pass && r.biomes.get(biome as usize).copied().unwrap_or(false)
                }) {
                    let check = (!single).then_some((&*biomes, biome));
                    let mut world = World {
                        proxy: &mut proxy,
                        out: &mut out,
                        source_set: &mut source_set,
                    };
                    self.run_rule(rule, chunk_seed, ox, oz, biome, check, &mut world);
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
        world: &mut World,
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
            // x comes before z unless the evaluation order puts z first; the height reads the column they give.
            let (lx, lz) = if rule.z_first {
                let lz = rule.z.sample(&mut scatter);
                (rule.x.sample(&mut scatter), lz)
            } else {
                let lx = rule.x.sample(&mut scatter);
                (lx, rule.z.sample(&mut scatter))
            };
            let (x, z) = (ox * 16 + lx, oz * 16 + lz);
            // shortcut: `query.heightmap` is read on the noise, without the trees and structures BDS has placed by
            // then; to revisit when the trees are at their BDS places.
            let y = (world.proxy.top_of)(x, z) + 1;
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
                proxy: world.proxy,
                out: world.out,
                biome,
                source_set: world.source_set,
                given: &mut None,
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
                    Some(Chance::Percent {
                        by_biome,
                        without_source,
                    }) => {
                        let percent = if *ctx.source_set {
                            by_biome[ctx.biome as usize]
                        } else {
                            *without_source
                        };
                        percent >= 100.0
                            || (percent > 0.0 && ctx.rng.next_float() * 100.0 < percent)
                    }
                };
                *ctx.source_set = true;
                let mut placed = false;
                for i in 0..if passes { *iterations } else { 0 } {
                    let mut d = [0i32; 3];
                    // The grid counter counts the iterations down: on BDS 1.26.70.3 the cocoa of a jungle tree goes
                    // to (0, 1), (1, 0), (2, 0), (0, −1) in that order (both layers of a tree whose draws all match).
                    let mut grid = (*iterations - 1 - i) as u32;
                    for &axis in order {
                        d[axis] = match coords[axis] {
                            // shortcut: the noise top ignores the carvers, so the 2 seagrass BDS grows in a carved
                            // pond of the measured swamp are missed (its 9 others stand where the surface of mc-rs
                            // differs); to revisit when the rules can read the carved terrain of the neighbours.
                            Coord::Heightmap => {
                                (ctx.proxy.top_of)(p[0] + d[0], p[2] + d[2]) + 1 - p[axis]
                            }
                            ref c => c.sample(ctx.rng, &mut grid),
                        };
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
            Feature::Attached(a) => {
                // The block list draws first, then the sides are checked. Without `may_replace`, the block takes air or
                // a plant placed before it: on BDS 1.26.70.3 a cocoa replaces the vine its jungle tree hung beside the
                // trunk.
                ctx.rng.next_u32();
                if !ctx.proxy.takes_leaf(p) || !attaches(a, p, ctx.proxy) {
                    return false;
                }
                // shortcut: a cocoa beside two logs takes the first side in the order north, south, west, east;
                // to measure when such a cocoa shows on BDS.
                let block = match a.facing {
                    Some(states) => (0..4)
                        .find(|&i| attached_side(a, p, i, ctx.proxy))
                        .map_or(a.block, |i| states[i]),
                    None => a.block,
                };
                ctx.out.push(attempt(p, block, Write::Attached));
                ctx.proxy.put(p, block, true);
                true
            }
            Feature::Sequence { features } => {
                let mut q = p;
                for &f in features {
                    *ctx.given = None;
                    if !self.run_feature(f, q, ctx) {
                        return false;
                    }
                    q = ctx.given.take().unwrap_or(q);
                }
                true
            }
            Feature::Search { from, to, feature } => (from[1]..=*to).any(|dy| {
                let q = [p[0] + from[0], p[1] + dy, p[2] + from[2]];
                self.run_feature(*feature, q, ctx)
            }),
            Feature::Weighted { features } => {
                let total = features.iter().fold(0, |t, (_, w)| (t as f32 + w) as i32);
                let mut pick = if total == 0 {
                    0
                } else {
                    ctx.rng.next_int(total)
                };
                for &(f, w) in features {
                    pick = (pick as f32 - w) as i32;
                    if pick < 0 {
                        return self.run_feature(f, p, ctx);
                    }
                }
                false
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
            Feature::ForestFoliage {
                offset,
                points,
                tries,
                plants,
            } => {
                let mut placed = false;
                for _ in 0..ctx.rng.next_int(5) + offset {
                    let plant = plants[ctx.rng.next_int(plants.len() as i32) as usize];
                    for _ in 0..*points {
                        // x then z in the origin chunk, then y below the heightmap plus 32.
                        let x = p[0] + ctx.rng.next_int(16);
                        let z = p[2] + ctx.rng.next_int(16);
                        let height = ctx.proxy.tree_height(x, z) + 32;
                        if height > 0 {
                            let y = ctx.rng.next_int(height);
                            placed |= self.double_plant_patch(index, plant, [x, y, z], *tries, ctx);
                        }
                    }
                }
                placed
            }
            Feature::LegacyFlower { kind, tries } => {
                if !ctx.proxy.air(p) {
                    return false;
                }
                let flower = match kind {
                    FlowerKind::Plains => plains_flower(ctx.rng, p),
                    FlowerKind::FlowerForest => flower_forest_flower(p),
                    FlowerKind::Overworld if ctx.rng.next_int(3) == 0 => {
                        BLOCKS.get("minecraft:dandelion")
                    }
                    FlowerKind::Overworld => BLOCKS.get("minecraft:poppy"),
                    FlowerKind::Swamp => BLOCKS.get("minecraft:blue_orchid"),
                };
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
            Feature::LegacyTrees {
                count,
                selector,
                trees,
            } => {
                let n = if ctx.rng.next_int(10) == 0 {
                    (count * ctx.rng.next_float()) as i32
                } else if *count >= 1.0 {
                    ctx.rng.next_int(10).max(7) + *count as i32 - 7
                } else {
                    i32::from(ctx.rng.next_float() < *count)
                };
                self.legacy_tree_loop(n, *selector, trees, p, ctx)
            }
            Feature::SwampFoliage { seagrass, trees } => {
                let n = if ctx.rng.next_int(10) == 0 {
                    (2.0 * ctx.rng.next_float()) as i32
                } else {
                    ctx.rng.next_int(10).max(7) - 5
                };
                for _ in 0..10 {
                    let x = p[0] + ctx.rng.next_int(16);
                    let z = p[2] + ctx.rng.next_int(16);
                    self.run_feature(*seagrass, [x, p[1] + 54, z], ctx);
                }
                self.legacy_tree_loop(n, Selector::Swamp, trees, p, ctx)
            }
            Feature::Seagrass { states, chance } => {
                // Down to the first solid block of the column, then up to its first water or air block. Water there
                // that stands on the ground draws `nextFloat()`: the seagrass at `chance` or more, otherwise the tall
                // seagrass when the block above is water too. The seagrass of a biome colder than 0.15 needs water
                // above it, which no biome of these rules is.
                let ground = (ctx.proxy.top_of)(p[0], p[2]);
                let q = [p[0], ground + 1, p[2]];
                let covered = (q[1]..p[1]).any(|y| {
                    ctx.proxy
                        .placed
                        .get(&[p[0], y, p[2]])
                        .is_some_and(|b| b.tree || y == q[1])
                });
                let mut placed = false;
                if q[1] < SEA_LEVEL && !covered {
                    let blocks: &[u32] = if ctx.rng.next_float() >= *chance {
                        &states[..1]
                    } else if q[1] + 1 < SEA_LEVEL {
                        &states[1..]
                    } else {
                        &[]
                    };
                    for (dy, &block) in blocks.iter().enumerate() {
                        let at = [q[0], q[1] + dy as i32, q[2]];
                        ctx.out.push(attempt(at, block, Write::Water));
                        ctx.proxy.put(at, block, false);
                        placed = true;
                    }
                }
                // Four draws move the next iteration, drawn after the last one too.
                for _ in 0..4 {
                    ctx.rng.next_u32();
                }
                placed
            }
            Feature::BerryBush { states, tries } => {
                let mut q = p;
                let mut placed = false;
                for _ in 0..*tries {
                    let below = [q[0], q[1] - 1, q[2]];
                    if ctx.proxy.air(q) && ctx.proxy.grows_on(below, &["minecraft:grass_block"]) {
                        let block = states[ctx.rng.next_int(8) as usize];
                        ctx.out.push(attempt(q, block, Write::Plant));
                        ctx.proxy.put(q, block, false);
                        placed = true;
                    }
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dx = offset(7);
                    let dz = offset(7);
                    let dy = offset(3);
                    q = [p[0] + dx, p[1] + dy, p[2] + dz];
                }
                placed
            }
            Feature::Bamboo {
                stalk,
                large,
                small,
                ..
            } => {
                if !ctx.proxy.air(p) || !ctx.proxy.on_ground(p) {
                    return false;
                }
                let mut h =
                    (p[2] as u32).wrapping_mul(0x6ebfff5) ^ (p[0] as u32).wrapping_mul(0x2fc20f);
                h = h.wrapping_mul(0x285b825).wrapping_add(0xb).wrapping_mul(h);
                let count = ctx.rng.next_int(8 + ((h >> 24) % 5) as i32) + 5;
                let mut q = p;
                for i in 0..count {
                    if !ctx.proxy.air(q) {
                        break;
                    }
                    let write = if i == 0 { Write::Plant } else { Write::Stalk };
                    ctx.out.push(attempt(q, *stalk, write));
                    ctx.proxy.put(q, *stalk, false);
                    q[1] += 1;
                }
                if q[1] - p[1] >= 3 {
                    for (dy, block) in [(0, *large), (-1, *large), (-2, *small)] {
                        let at = [q[0], q[1] + dy, q[2]];
                        ctx.out.push(attempt(at, block, Write::Stalk));
                        ctx.proxy.put(at, block, false);
                    }
                }
                true
            }
            Feature::PodzolArea { block, .. } => {
                let r = ctx.rng.next_int(4) + 1;
                for x in -r..=r {
                    for z in -r..=r {
                        if x * x + z * z <= r * r {
                            let at = [p[0] + x, p[1] - 1, p[2] + z];
                            ctx.out.push(attempt(at, *block, Write::Convert));
                        }
                    }
                }
                true
            }
            Feature::ForestRock { block, radius } => {
                let r = *radius;
                for _ in 0..ctx.rng.next_int(3) {
                    let dz = ctx.rng.next_int(16);
                    let dx = ctx.rng.next_int(16);
                    let (x, z) = (p[0] + dx, p[2] + dz);
                    let q = [x, (ctx.proxy.top_of)(x, z) + 1, z];
                    self.forest_rock(index, *block, r, q, ctx);
                }
                true
            }
            Feature::Vines { block } => {
                // The 1.26.52.3 code walks up to the highest block of the chunks around the column; above the blocks
                // the proxy knows, the walk only meets air and draws nothing.
                let top = ctx
                    .proxy
                    .placed
                    .keys()
                    .map(|q| q[1])
                    .max()
                    .unwrap_or(0)
                    .max((ctx.proxy.top_of)(p[0], p[2]));
                let mut q = [p[0], 64, p[2]];
                let mut placed = false;
                while q[1] <= top {
                    if ctx.proxy.air(q) {
                        let face = VINE_FACES.iter().find(|(_, [dx, dz])| {
                            ctx.proxy.holds_vine([q[0] + dx, q[1], q[2] + dz])
                        });
                        if let Some(&(bits, _)) = face {
                            let vine = state::with_int(*block, "vine_direction_bits", bits)
                                .expect("vine_direction_bits");
                            ctx.out.push(attempt(q, vine, Write::Beside));
                            ctx.proxy.put(q, vine, false);
                            placed = true;
                        }
                    } else {
                        for axis in [0, 2] {
                            let a = ctx.rng.next_u32() & 3;
                            let b = ctx.rng.next_u32() & 3;
                            q[axis] += a as i32 - b as i32;
                        }
                    }
                    q[1] += 1;
                }
                placed
            }
            Feature::Melon { block, tries } => {
                let mut placed = false;
                for _ in 0..*tries {
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    let below = [q[0], q[1] - 1, q[2]];
                    if ctx.proxy.replaceable(q, &MELON_REPLACES)
                        && ctx.proxy.grows_on(below, &["minecraft:grass_block"])
                    {
                        ctx.out.push(attempt(q, *block, Write::Plant));
                        ctx.proxy.put(q, *block, false);
                        placed = true;
                    }
                }
                placed
            }
            Feature::DeadBush { block, tries } => {
                let mut base = p;
                while base[1] > MIN_Y && (ctx.proxy.air(base) || ctx.proxy.leaves(base)) {
                    base[1] -= 1;
                }
                base[1] -= 1;
                let mut placed = false;
                for _ in 0..*tries {
                    let mut offset = |mask: u32| {
                        let a = ctx.rng.next_u32() & mask;
                        let b = ctx.rng.next_u32() & mask;
                        a as i32 - b as i32
                    };
                    let dz = offset(7);
                    let dy = offset(3);
                    let dx = offset(7);
                    let q = [base[0] + dx, base[1] + dy, base[2] + dz];
                    if ctx.proxy.air(q) && ctx.proxy.on_ground(q) {
                        ctx.out.push(attempt(q, *block, Write::Plant));
                        ctx.proxy.put(q, *block, false);
                        placed = true;
                    }
                }
                placed
            }
            Feature::HugeMushroom => {
                let shape = Shape::draw(ctx.rng);
                let proxy = &*ctx.proxy;
                let room = |q: [i32; 3]| match proxy.placed.get(&q) {
                    Some(b) => state::name(b.block).ends_with("_leaves"),
                    None => proxy.air(q),
                };
                let fits = p[1] > MIN_Y
                    && p[1] + shape.height + 1 < MAX_Y
                    && proxy.grows_on([p[0], p[1] - 1, p[2]], &SOIL)
                    && (0..=shape.height + 1).all(|dy| {
                        let r = if dy > 3 { MAX_RADIUS } else { 0 };
                        (-r..=r)
                            .all(|dx| (-r..=r).all(|dz| room([p[0] + dx, p[1] + dy, p[2] + dz])))
                    });
                if fits {
                    shape.blocks(p, |q, block| {
                        ctx.out.push(attempt(q, block, Write::Leaf));
                        ctx.proxy.put(q, block, true);
                    });
                }
                fits
            }
            Feature::Mushroom { block } => {
                let below = [p[0], p[1] - 1, p[2]];
                let ok = ctx.proxy.air(p)
                    && ctx.proxy.holds(below)
                    && (ctx.proxy.log(below)
                        || MUSHROOM_SHADE
                            .iter()
                            .all(|&(dx, dz)| ctx.proxy.shaded([p[0] + dx, p[1], p[2] + dz])));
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
        }
    }

    /// `DoublePlantFeature::place` with a given plant (ELF `0x49a1160`): nothing when `p` is more than 4 blocks above
    /// the height of the chunks within 7 blocks, otherwise `tries` tries at `p` moved by `(u32 & 7) - (u32 & 7)` on z,
    /// `(u32 & 3) - (u32 & 3)` on y and the same as z on x, drawn in that order; a try places the plant on air whose
    /// block above is air too.
    fn double_plant_patch(
        &self,
        index: usize,
        (lower, upper): (u32, u32),
        p: [i32; 3],
        tries: i32,
        ctx: &mut Context,
    ) -> bool {
        // shortcut: the height BDS keeps per chunk (`LevelChunk + 0xfd8`) is taken as the highest column of the noise
        // plus 10: on the BDS 1.26.70.3 forests, 8 to 12 give 19 double flowers out of 19 and 15 out of 17 at their
        // block, 0 gives 19 and 5, no test 19 (with 10 more) and 15; to read in `LevelChunk` when a mountain forest
        // differs.
        let mut top = MIN_Y;
        for cx in (p[0] - 7) >> 4..=(p[0] + 7) >> 4 {
            for cz in (p[2] - 7) >> 4..=(p[2] + 7) >> 4 {
                for lx in 0..16 {
                    for lz in 0..16 {
                        top = top.max(ctx.proxy.tree_height(cx * 16 + lx, cz * 16 + lz) + 10);
                    }
                }
            }
        }
        if top < p[1] - 4 {
            return false;
        }
        let mut placed = false;
        for _ in 0..tries {
            let mut offset = |mask: u32| {
                let a = ctx.rng.next_u32() & mask;
                let b = ctx.rng.next_u32() & mask;
                a as i32 - b as i32
            };
            let dz = offset(7);
            let dy = offset(3);
            let dx = offset(7);
            let q = [p[0] + dx, p[1] + dy, p[2] + dz];
            let up = [q[0], q[1] + 1, q[2]];
            if ctx.proxy.on_ground(q) && ctx.proxy.air(q) && ctx.proxy.air(up) {
                ctx.out.push(Attempt {
                    pos: q,
                    block: lower,
                    feature: index as u32,
                    write: Write::Plant,
                });
                ctx.proxy.put(q, lower, false);
                ctx.proxy.put(up, upper, false);
                placed = true;
            }
        }
        placed
    }

    /// Writes in the chunk `(cx, cz)` the attempts of a plan that fall in it and that its grid allows.
    fn write(
        &self,
        grid: &mut [u32],
        cx: i32,
        cz: i32,
        plan: &[Attempt],
        entities: &mut Vec<BlockEntity>,
    ) {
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
                Write::Beside => {
                    if here == BLOCKS.air {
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
                Write::Overwrite => {
                    grid[at] = a.block;
                    continue;
                }
                Write::Stalk => {
                    if state::short_name(grid[grid_index(lx, y - 1, lz)]) == "bamboo" {
                        grid[at] = a.block;
                    }
                    continue;
                }
                Write::Convert => {
                    if let Feature::PodzolArea { replaces, .. } = &self.features[a.feature as usize]
                    {
                        if replaces.contains(&here) {
                            grid[at] = a.block;
                        }
                    }
                    continue;
                }
                Write::Cluster => {
                    let cluster = tree().base_cluster.as_ref().expect("a cluster block");
                    for dy in [2, 1, 0, -1, -2, -3] {
                        if !(MIN_Y < y + dy && y + dy < MAX_Y - 1) {
                            continue;
                        }
                        let at = grid_index(lx, y + dy, lz);
                        if grid[at] == a.block {
                            break;
                        }
                        if cluster.may_replace.contains(&state::name(grid[at])) {
                            grid[at] = a.block;
                            break;
                        }
                    }
                    continue;
                }
                Write::Attached => {
                    if here == BLOCKS.air || is_replaceable_default(here) {
                        grid[at] = a.block;
                        if let Some(be) = block_entity(a.block, [a.pos[0], y, a.pos[2]]) {
                            entities.push(be);
                        }
                    }
                    continue;
                }
                Write::Water => {
                    if here == BLOCKS.water {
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
                Feature::Bamboo { ground, .. } => {
                    if here == BLOCKS.air && ground.contains(&below) {
                        grid[at] = a.block;
                    }
                    continue;
                }
                _ if !is_flower_soil(state::short_name(below)) => continue,
                Feature::SingleBlock {
                    may_replace,
                    not_on,
                    ..
                } => {
                    if may_replace.contains(&here) && !not_on.contains(&below) {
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
                Feature::ForestFoliage { plants, .. } => {
                    let above = grid_index(lx, y + 1, lz);
                    let upper = plants.iter().find(|(l, _)| *l == a.block).map(|(_, u)| *u);
                    if let Some(upper) = upper {
                        if here == BLOCKS.air && grid[above] == BLOCKS.air {
                            grid[at] = a.block;
                            grid[above] = upper;
                        }
                    }
                }
                Feature::LegacyFlower { .. } | Feature::FlowerBed { .. } if here == BLOCKS.air => {
                    grid[at] = a.block;
                }
                Feature::Melon { .. }
                    if MELON_REPLACES.contains(&state::name(here))
                        && below == BLOCKS.grass_block =>
                {
                    grid[at] = a.block;
                }
                Feature::DeadBush { .. } if here == BLOCKS.air => {
                    grid[at] = a.block;
                }
                Feature::BerryBush { .. } if here == BLOCKS.air && below == BLOCKS.grass_block => {
                    grid[at] = a.block;
                }
                _ => {}
            }
        }
    }
}

/// Columns the shade test of `MushroomFeature` checks around its position (ELF `0x49b9020`): the position, its four
/// neighbours, the four diagonals, then the four columns two blocks away.
// shortcut: the two block lists that skip the shade test are not read; a BDS 1.26.70.3 birch forest has its two
// mushrooms on fallen logs in the open, so a log skips it here, to revisit with the mycelium and the podzol of the
// mega taigas and the mushroom fields.
const MUSHROOM_SHADE: [(i32, i32); 13] = [
    (0, 0),
    (0, -1),
    (1, 0),
    (0, 1),
    (-1, 0),
    (1, -1),
    (-1, -1),
    (1, 1),
    (-1, 1),
    (0, -2),
    (2, 0),
    (0, 2),
    (-2, 0),
];

/// Faces `VinesFeature` tries, in its order (2 to 5), as the direction bits of the vine and the offset of the block
/// that holds it: the face is that of the holding block, opposite the vine (tables at ELF `0x1491886` and
/// `0x1adfef8` of the 1.26.52.3 code).
const VINE_FACES: [(i32, [i32; 2]); 4] = [(1, [0, 1]), (4, [0, -1]), (8, [1, 0]), (2, [-1, 0])];

/// Blocks a melon takes the place of: air and the grass and ferns of the earlier rules. With the melon rule after the
/// grass of the jungle, 35 of the 52 melons of a BDS 1.26.70.3 jungle are at their block this way, 26 on air only.
const MELON_REPLACES: [&str; 3] = ["minecraft:air", "minecraft:short_grass", "minecraft:fern"];

/// What the rules of a pass share in the origin chunk.
struct World<'a, 'b> {
    proxy: &'a mut Proxy<'b>,
    out: &'a mut Vec<Attempt>,
    source_set: &'a mut bool,
}

/// What the features of a rule share: the feature generator, the world of the origin chunk, the attempts, and the
/// biome the rule runs for.
struct Context<'a, 'b> {
    rng: &'a mut BedrockRandom,
    proxy: &'a mut Proxy<'b>,
    out: &'a mut Vec<Attempt>,
    biome: u16,
    /// Whether the Molang parameters of the pass hold the block source. A `scatter_feature` (ELF `0xd2fd4e0`) copies
    /// them, then sets their block source, then evaluates its chance on the copy: until one has run in the pass, a
    /// `query.has_biome_tag` finds no biome. The first oak of a flower forest chunk thus draws no beehive chance on
    /// BDS 1.26.70.3 (13 draws, 14 for the next ones), while the birch and the plains oak run the scatter of their
    /// fallen tree first.
    source_set: &'a mut bool,
    /// Position the last tree gives (its canopy position), read by `Feature::Sequence`.
    given: &'a mut Option<[i32; 3]>,
}

/// `min + nextInt(max - min)` when the range holds more than one value (ELF `0xd298400`).
fn draw_range(rng: &mut BedrockRandom, min: i32, max: i32) -> i32 {
    if min < max - 1 {
        min + rng.next_int(max - min)
    } else {
        min
    }
}

/// `mce::Math::sin` of BDS: a table of 65 536 sines over a turn.
fn sin_table(i: i32) -> f32 {
    (f64::from(i & 0xffff) * std::f64::consts::PI * 2.0 / 65_536.0).sin() as f32
}

/// Blocks of the line `from` → `to` of `FancyTreeTrunk`: as many steps as the largest difference, each offset
/// `(int)(i × d / steps + 0.5)` (truncated toward zero, as BDS does).
fn line(from: [i32; 3], to: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let steps = d.iter().map(|v| v.abs()).max().unwrap_or(0);
    let unit = d.map(|v| {
        if steps == 0 {
            0.0
        } else {
            v as f32 / steps as f32
        }
    });
    (0..=steps).map(move |i| {
        let at = |a: usize| from[a] + (i as f32 * unit[a] + 0.5) as i32;
        [at(0), at(1), at(2)]
    })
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

/// Flower of the flower forest (ELF `0xd2d6c50`, kind 0): `(noise(x / 48, z / 48) + 1) / 2`, kept within 0 and
/// 0.9999, picks one of eleven flowers. BDS fills the table at start-up; its order is read on the flowers of a BDS
/// 1.26.70.3 flower forest, each slot holding one flower only (558 flowers; slot 0, six poppies).
fn flower_forest_flower(p: [i32; 3]) -> u32 {
    static FLOWERS: LazyLock<[u32; 11]> = LazyLock::new(|| {
        [
            "poppy",
            "poppy",
            "allium",
            "azure_bluet",
            "red_tulip",
            "orange_tulip",
            "white_tulip",
            "pink_tulip",
            "oxeye_daisy",
            "cornflower",
            "lily_of_the_valley",
        ]
        .map(|n| BLOCKS.get(&format!("minecraft:{n}")))
    });
    let v = (query_noise(p[0] as f32 / 48.0, p[2] as f32 / 48.0) + 1.0) * 0.5;
    let v = if v > 0.9999 { 0.9999 } else { v.max(0.0) };
    FLOWERS[(v * FLOWERS.len() as f32) as usize]
}

/// Marks in `kinds` the plants a feature and the features it calls place.
/// Whether a block at `p` touches what `a` asks: the top and the bottom when listed, and `min_sides` of the four
/// horizontal sides (ELF `0xd30bc80`). A side lists block names; `minecraft:air` matches air.
/// Whether side `i` (north, south, west, east) of `p` holds a block `a` hangs on.
fn attached_side(a: &Attached, p: [i32; 3], i: usize, proxy: &Proxy) -> bool {
    let [x, y, z] = p;
    let q = [[x, y, z - 1], [x, y, z + 1], [x - 1, y, z], [x + 1, y, z]][i];
    a.sides[i]
        .as_ref()
        .is_some_and(|names| match proxy.placed.get(&q) {
            Some(b) => names.contains(&state::name(b.block)),
            None => proxy.air(q) && names.contains(&"minecraft:air"),
        })
}

fn attaches(a: &Attached, p: [i32; 3], proxy: &Proxy) -> bool {
    let matches = |q: [i32; 3], names: &[&str]| match proxy.placed.get(&q) {
        Some(b) => names.contains(&state::name(b.block)),
        None => proxy.air(q) && names.contains(&"minecraft:air"),
    };
    let [x, y, z] = p;
    if a.top.as_ref().is_some_and(|t| !matches([x, y + 1, z], t))
        || a.bottom
            .as_ref()
            .is_some_and(|b| !matches([x, y - 1, z], b))
    {
        return false;
    }
    let around = [[x, y, z - 1], [x, y, z + 1], [x - 1, y, z], [x + 1, y, z]];
    let touching = around
        .iter()
        .zip(&a.sides)
        .filter(|(q, side)| side.as_ref().is_some_and(|names| matches(**q, names)))
        .count();
    touching as i32 >= a.min_sides
}

/// Block entity of a block the rules place: a bee nest gets a `Beehive`, saved by BDS 1.26.70.3 as
/// `ShouldSpawnBees: 0` once its bees are out.
// shortcut: the two or three bees BDS puts out of each nest it places (measured with `/place feature`) are not spawned,
// to revisit with the bees of the generated nests.
fn block_entity(block: u32, pos: [i32; 3]) -> Option<BlockEntity> {
    (state::short_name(block) == "bee_nest").then(|| {
        let mut be = BlockEntity::new(BlockEntityKind::Beehive, pos);
        be.extra_nbt
            .insert("ShouldSpawnBees".into(), mc_rs_nbt::NbtTag::Byte(0));
        be
    })
}

fn collect_kinds(features: &[Feature], index: usize, kinds: &mut [bool; 5]) {
    match &features[index] {
        Feature::Scatter { feature, .. } => collect_kinds(features, *feature, kinds),
        Feature::Aggregate { features: f, .. } | Feature::Sequence { features: f } => {
            for &i in f {
                collect_kinds(features, i, kinds);
            }
        }
        Feature::FlowerBed { .. } => kinds[DecorKind::Flowers as usize] = true,
        Feature::LegacyTrees { .. } | Feature::SwampFoliage { .. } | Feature::Tree(_) => {
            kinds[DecorKind::Trees as usize] = true
        }
        Feature::Search { feature, .. } => collect_kinds(features, *feature, kinds),
        Feature::Weighted { features: f } => {
            for &(i, _) in f {
                collect_kinds(features, i, kinds);
            }
        }
        Feature::Attached(_)
        | Feature::Mushroom { .. }
        | Feature::ForestFoliage { .. }
        | Feature::Seagrass { .. }
        | Feature::HugeMushroom
        | Feature::BerryBush { .. }
        | Feature::DeadBush { .. }
        | Feature::Melon { .. } => {}
        Feature::Vines { .. } => kinds[DecorKind::Vines as usize] = true,
        Feature::ForestRock { .. } | Feature::Bamboo { .. } | Feature::PodzolArea { .. } => {}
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
        Feature::LegacyFlower { .. } => kinds[DecorKind::Flowers as usize] = true,
    }
}

/// The rules and features read from their JSON file.
mod load;

/// Trees: trunks, canopies and their decorations.
mod trees;

#[cfg(test)]
mod tests;
