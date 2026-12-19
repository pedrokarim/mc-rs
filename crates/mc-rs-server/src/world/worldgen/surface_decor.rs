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
    z_first: bool,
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

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawFeature {
    Scatter {
        iterations: i32,
        chance: Option<RawChance>,
        order: String,
        x: Vec<serde_json::Value>,
        y: Vec<serde_json::Value>,
        z: Vec<serde_json::Value>,
        feature: String,
    },
    Sequence {
        features: Vec<String>,
    },
    SingleBlock {
        block: String,
        #[serde(default)]
        states: HashMap<String, serde_json::Value>,
        may_replace: Vec<String>,
        #[serde(default)]
        not_on: Vec<String>,
        attach: Option<RawAttach>,
    },
    Search {
        from: [i32; 3],
        to: [i32; 3],
        required: i32,
        feature: String,
    },
    Weighted {
        features: Vec<(String, f32)>,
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
    Tree(Box<RawTree>),
    LegacyTrees {
        count: f32,
        selector: String,
        trees: Vec<String>,
    },
    Mushroom {
        block: String,
    },
    ForestFoliage {
        offset: i32,
        points: i32,
        tries: i32,
        plants: Vec<String>,
    },
    SwampFoliage {
        seagrass: String,
        trees: Vec<String>,
    },
    Seagrass {
        block: String,
        chance: f32,
    },
    HugeMushroom {},
    BerryBush {
        block: String,
        tries: i32,
    },
    DeadBush {
        block: String,
        tries: i32,
    },
    Melon {
        block: String,
        tries: i32,
    },
    Vines {
        block: String,
    },
    ForestRock {
        block: String,
        radius: i32,
    },
    Bamboo {
        block: String,
        ground: Vec<String>,
    },
    PodzolArea {
        block: String,
        replaces: Vec<String>,
    },
}

/// `may_attach_to` of a `single_block_feature`: blocks each side must touch, by side name.
#[derive(Deserialize)]
struct RawAttach {
    min_sides: i32,
    sides: HashMap<String, Vec<String>>,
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
    base_cluster: Option<RawBaseCluster>,
    trunk: RawTrunk,
    canopy: Option<RawCanopy>,
}

#[derive(Deserialize)]
struct RawBaseCluster {
    may_replace: Vec<String>,
    count: i32,
    radius: i32,
}

#[derive(Deserialize)]
struct RawMegaBranches {
    length: i32,
    slope: f32,
    interval: (i32, i32),
    altitude: (f32, f32),
    canopy: RawMegaCanopy,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawTrunk {
    Simple {
        height: (i32, i32),
        #[serde(default)]
        modifier: Option<(i32, i32)>,
        block: String,
        decoration: Option<RawDecoration>,
    },
    Fallen {
        length: (i32, i32),
        block: String,
        log_decoration: Option<String>,
        decoration: Option<RawDecoration>,
    },
    Mega {
        width: i32,
        base: i32,
        intervals: Vec<i32>,
        block: String,
        decoration: Option<RawDecoration>,
        branches: Option<RawMegaBranches>,
    },
    Acacia {
        base: i32,
        intervals: Vec<i32>,
        block: String,
        lean_height: (i32, i32),
        lean_steps: (i32, i32),
        branch_chance: f32,
        branch_length: (i32, i32),
        branch_position: (i32, i32),
        branch_canopy: RawAcaciaCanopy,
    },
    Fancy {
        base: i32,
        variance: i32,
        scale: f32,
        width: i32,
        block: String,
        slope: f32,
        density: f32,
        min_altitude: f32,
        width_scale: f32,
        foliage_altitude: f32,
    },
}

#[derive(Deserialize)]
struct RawAcaciaCanopy {
    size: i32,
    leaf: String,
    simplify: bool,
}

#[derive(Deserialize)]
struct RawDecoration {
    block: String,
    chance: RawDecorationChance,
    steps: (i32, i32),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawDecorationChance {
    Percent(f32),
    Ratio((u32, u32)),
}

#[derive(Deserialize)]
struct RawMegaCanopy {
    height: (i32, i32),
    base_radius: i32,
    core_width: Option<i32>,
    simplify: bool,
    leaf: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawCanopy {
    Simple {
        offset: (i32, i32),
        variation: Vec<(u32, u32)>,
        leaf: String,
        min_width: i32,
        slope: (i32, i32),
        decoration: Option<RawDecoration>,
    },
    Pine {
        height: (i32, i32),
        base_radius: i32,
        leaf: String,
    },
    Spruce {
        lower: (i32, i32),
        upper: (i32, i32),
        radius: (i32, i32),
        leaf: String,
    },
    Acacia(RawAcaciaCanopy),
    Mega(RawMegaCanopy),
    MegaPine {
        height: (i32, i32),
        base_radius: i32,
        step: f32,
        core_width: Option<i32>,
        leaf: String,
    },
    Fancy {
        height: i32,
        radius: i32,
        leaf: String,
    },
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
                            RawChance::Percent { default, biomes } => Chance::Percent {
                                by_biome: biome_names
                                    .iter()
                                    .map(|b| biomes.get(b).copied().unwrap_or(*default))
                                    .collect(),
                                without_source: *default,
                            },
                        }),
                        order: [axis(o[0]), axis(o[1]), axis(o[2])],
                        coords: [
                            Coord::parse(x, name),
                            Coord::parse(y, name),
                            Coord::parse(z, name),
                        ],
                        feature: index[feature.as_str()],
                    }
                }
                RawFeature::SingleBlock {
                    block: b,
                    states,
                    may_replace,
                    not_on,
                    attach,
                } => {
                    let id = states.iter().fold(block(b), |id, (key, value)| {
                        match value {
                            serde_json::Value::Bool(v) => state::with_bool(id, key, *v),
                            serde_json::Value::Number(v) => {
                                state::with_int(id, key, v.as_i64().unwrap_or_default() as i32)
                            }
                            serde_json::Value::String(v) => state::with_str(id, key, v),
                            _ => None,
                        }
                        .unwrap_or_else(|| panic!("state {key} of {b} in {name}"))
                    });
                    match attach {
                        None => Feature::SingleBlock {
                            block: id,
                            may_replace: blocks(may_replace),
                            not_on: blocks(not_on),
                        },
                        Some(a) => {
                            assert!(
                                may_replace.is_empty(),
                                "may_replace of attached block {name}"
                            );
                            let side = |s: &str| a.sides.get(s).map(|list| block_names(list));
                            let facing = state::with_int(id, "direction", 0).map(|_| {
                                [2, 0, 1, 3]
                                    .map(|d| state::with_int(id, "direction", d).unwrap_or(id))
                            });
                            Feature::Attached(Box::new(Attached {
                                block: id,
                                facing,
                                top: side("top"),
                                bottom: side("bottom"),
                                sides: [side("north"), side("south"), side("west"), side("east")],
                                min_sides: a.min_sides,
                            }))
                        }
                    }
                }
                RawFeature::Search {
                    from,
                    to,
                    required,
                    feature,
                } => {
                    // A search that needs more than one success keeps the blocks of the first ones only when the
                    // count is reached; mc-rs writes them at once.
                    assert_eq!(*required, 1, "required_successes of {name}");
                    assert_eq!((from[0], from[2]), (to[0], to[2]), "search axis of {name}");
                    Feature::Search {
                        from: *from,
                        to: to[1],
                        feature: index[feature.as_str()],
                    }
                }
                RawFeature::Weighted { features } => Feature::Weighted {
                    features: features
                        .iter()
                        .map(|(f, w)| (index[f.as_str()], *w))
                        .collect(),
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
                RawFeature::LegacyFlower { kind, tries } => Feature::LegacyFlower {
                    kind: match kind.as_str() {
                        "plains" => FlowerKind::Plains,
                        "flower_forest" => FlowerKind::FlowerForest,
                        "overworld" => FlowerKind::Overworld,
                        "swamp" => FlowerKind::Swamp,
                        other => panic!("unsupported legacy flower kind {other} in {name}"),
                    },
                    tries: *tries,
                },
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
                RawFeature::Sequence { features } => Feature::Sequence {
                    features: features.iter().map(|f| index[f.as_str()]).collect(),
                },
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
                    let logs = |b: &str| {
                        let log = block(b);
                        let axis = |a: &str| {
                            state::with_str(log, "pillar_axis", a)
                                .unwrap_or_else(|| panic!("pillar_axis of {b}"))
                        };
                        [axis("y"), axis("x"), axis("z")]
                    };
                    let decoration = |d: &Option<RawDecoration>| {
                        d.as_ref().map(|d| {
                            let base = block(&d.block);
                            // Vine bits facing the log (BDS forest: a log east of the vine gives 8, south 1, north
                            // 4, west 2), for vines at x − 1, x + 1, z − 1, z + 1.
                            let bits = |v: i32| {
                                state::with_int(base, "vine_direction_bits", v).unwrap_or_else(
                                    || panic!("trunk decoration {} of {name}", d.block),
                                )
                            };
                            Decoration {
                                chance: match d.chance {
                                    RawDecorationChance::Percent(p) => DecorationChance::Percent(p),
                                    RawDecorationChance::Ratio((n, d)) => {
                                        DecorationChance::Ratio(n, d)
                                    }
                                },
                                states: [bits(8), bits(2), bits(1), bits(4)],
                                steps: d.steps,
                            }
                        })
                    };
                    let leaf = |b: &str| {
                        let id = block(b);
                        let id = state::with_bool(id, "persistent_bit", false).unwrap_or(id);
                        state::with_bool(id, "update_bit", false).unwrap_or(id)
                    };
                    let mega = |c: &RawMegaCanopy| MegaCanopy {
                        height: c.height,
                        base_radius: c.base_radius,
                        core_width: c.core_width,
                        simplify: c.simplify,
                        leaf: leaf(&c.leaf),
                    };
                    let acacia = |c: &RawAcaciaCanopy| AcaciaCanopy {
                        size: c.size,
                        leaf: leaf(&c.leaf),
                        simplify: c.simplify,
                    };
                    let trunk = match &t.trunk {
                        RawTrunk::Simple {
                            height,
                            modifier,
                            block: b,
                            decoration: d,
                        } => Trunk::Simple {
                            min: height.0,
                            max: height.1,
                            modifier: *modifier,
                            log: block(b),
                            decoration: decoration(d),
                        },
                        RawTrunk::Fallen {
                            length,
                            block: b,
                            log_decoration,
                            decoration: d,
                        } => Trunk::Fallen {
                            min: length.0,
                            max: length.1,
                            logs: logs(b),
                            log_decoration: log_decoration.as_ref().map(|d| index[d.as_str()]),
                            decoration: decoration(d),
                        },
                        RawTrunk::Fancy {
                            base,
                            variance,
                            scale,
                            width,
                            block: b,
                            slope,
                            density,
                            min_altitude,
                            width_scale,
                            foliage_altitude,
                        } => Trunk::Fancy(Box::new(FancyTrunk {
                            base: *base,
                            variance: *variance,
                            width: *width,
                            scale: *scale,
                            slope: *slope,
                            density: *density,
                            min_altitude: *min_altitude,
                            foliage_altitude: *foliage_altitude,
                            width_scale: *width_scale,
                            logs: logs(b),
                        })),
                        RawTrunk::Mega {
                            width,
                            base,
                            intervals,
                            block: b,
                            decoration: d,
                            branches,
                        } => Trunk::Mega(Box::new(MegaTrunk {
                            width: *width,
                            base: *base,
                            intervals: intervals.clone(),
                            log: block(b),
                            decoration: decoration(d),
                            branches: branches.as_ref().map(|br| MegaBranches {
                                length: br.length,
                                slope: br.slope,
                                interval: br.interval,
                                altitude: br.altitude,
                                canopy: mega(&br.canopy),
                            }),
                        })),
                        RawTrunk::Acacia {
                            base,
                            intervals,
                            block: b,
                            lean_height,
                            lean_steps,
                            branch_chance,
                            branch_length,
                            branch_position,
                            branch_canopy,
                        } => Trunk::Acacia(Box::new(AcaciaTrunk {
                            base: *base,
                            intervals: intervals.clone(),
                            log: block(b),
                            lean_height: *lean_height,
                            lean_steps: *lean_steps,
                            branch_chance: *branch_chance,
                            branch_length: *branch_length,
                            branch_position: *branch_position,
                            branch_canopy: acacia(branch_canopy),
                        })),
                    };
                    Feature::Tree(Box::new(Tree {
                        may_grow_on: block_names(&t.may_grow_on),
                        may_replace: block_names(&t.may_replace),
                        may_grow_through: block_names(&t.may_grow_through),
                        base: block(&t.base_block[0]),
                        base_cluster: t.base_cluster.as_ref().map(|c| BaseCluster {
                            may_replace: block_names(&c.may_replace),
                            count: c.count,
                            radius: c.radius,
                        }),
                        trunk,
                        canopy: t.canopy.as_ref().map(|c| match c {
                            RawCanopy::Simple {
                                offset,
                                variation,
                                leaf: l,
                                min_width,
                                slope,
                                decoration: d,
                            } => Canopy::Simple {
                                min: offset.0,
                                max: offset.1,
                                variation: variation.clone(),
                                leaf: leaf(l),
                                min_width: *min_width,
                                slope: *slope,
                                decoration: decoration(d),
                            },
                            RawCanopy::Pine {
                                height,
                                base_radius,
                                leaf: l,
                            } => Canopy::Pine {
                                min: height.0,
                                max: height.1,
                                base_radius: *base_radius,
                                leaf: leaf(l),
                            },
                            RawCanopy::Spruce {
                                lower,
                                upper,
                                radius,
                                leaf: l,
                            } => Canopy::Spruce {
                                lower: *lower,
                                upper: *upper,
                                radius: *radius,
                                leaf: leaf(l),
                            },
                            RawCanopy::Acacia(c) => Canopy::Acacia(acacia(c)),
                            RawCanopy::Mega(c) => Canopy::Mega(mega(c)),
                            RawCanopy::MegaPine {
                                height,
                                base_radius,
                                step,
                                core_width,
                                leaf: l,
                            } => Canopy::MegaPine {
                                height: *height,
                                base_radius: *base_radius,
                                step: *step,
                                core_width: *core_width,
                                leaf: leaf(l),
                            },
                            RawCanopy::Fancy {
                                height,
                                radius,
                                leaf: l,
                            } => Canopy::Fancy {
                                height: *height,
                                radius: *radius,
                                leaf: leaf(l),
                            },
                        }),
                    }))
                }
                RawFeature::LegacyTrees {
                    count,
                    selector,
                    trees,
                } => Feature::LegacyTrees {
                    count: *count,
                    selector: match selector.as_str() {
                        "first" => Selector::First,
                        "forest" => Selector::Forest,
                        "one_in_three" => Selector::OneInThree,
                        "mega_taiga" => Selector::MegaTaiga,
                        "redwood_taiga" => Selector::RedwoodTaiga,
                        "four_in_five" => Selector::FourInFive,
                        "jungle" => Selector::Jungle,
                        "bamboo_jungle" => Selector::BambooJungle,
                        "jungle_edge" => Selector::JungleEdge,
                        other => panic!("unknown tree selector {other} of {name}"),
                    },
                    trees: trees.iter().map(|f| index[f.as_str()]).collect(),
                },
                RawFeature::Mushroom { block: b } => Feature::Mushroom { block: block(b) },
                RawFeature::SwampFoliage { seagrass, trees } => Feature::SwampFoliage {
                    seagrass: index[seagrass.as_str()],
                    trees: match trees.as_slice() {
                        [a, b] => [index[a.as_str()], index[b.as_str()]],
                        _ => panic!("two trees of {name}"),
                    },
                },
                RawFeature::Seagrass { block: b, chance } => Feature::Seagrass {
                    states: ["default", "double_bot", "double_top"].map(|kind| {
                        state::with_str(block(b), "sea_grass_type", kind)
                            .unwrap_or_else(|| panic!("{kind} seagrass of {name}"))
                    }),
                    chance: *chance,
                },
                RawFeature::HugeMushroom {} => Feature::HugeMushroom,
                RawFeature::Melon { block: b, tries } => Feature::Melon {
                    block: block(b),
                    tries: *tries,
                },
                RawFeature::Vines { block: b } => Feature::Vines { block: block(b) },
                RawFeature::Bamboo { block: b, ground } => {
                    let stalk = state::with_str(block(b), "bamboo_stalk_thickness", "thick")
                        .unwrap_or_else(|| panic!("thick {b} of {name}"));
                    let leaves = |size| {
                        state::with_str(stalk, "bamboo_leaf_size", size)
                            .unwrap_or_else(|| panic!("{size} {b} of {name}"))
                    };
                    Feature::Bamboo {
                        stalk,
                        large: leaves("large_leaves"),
                        small: leaves("small_leaves"),
                        ground: blocks(ground),
                    }
                }
                RawFeature::PodzolArea { block: b, replaces } => Feature::PodzolArea {
                    block: block(b),
                    replaces: blocks(replaces),
                },
                RawFeature::ForestRock { block: b, radius } => Feature::ForestRock {
                    block: block(b),
                    radius: *radius,
                },
                RawFeature::DeadBush { block: b, tries } => Feature::DeadBush {
                    block: block(b),
                    tries: *tries,
                },
                RawFeature::BerryBush { block: b, tries } => Feature::BerryBush {
                    states: std::array::from_fn(|growth| {
                        state::with_int(block(b), "growth", growth as i32)
                            .unwrap_or_else(|| panic!("growth {growth} of {b} in {name}"))
                    }),
                    tries: *tries,
                },
                RawFeature::ForestFoliage {
                    offset,
                    points,
                    tries,
                    plants,
                } => Feature::ForestFoliage {
                    offset: *offset,
                    points: *points,
                    tries: *tries,
                    plants: plants
                        .iter()
                        .map(|b| {
                            let half = |upper| {
                                state::with_bool(block(b), "upper_block_bit", upper)
                                    .unwrap_or_else(|| panic!("halves of {b} in {name}"))
                            };
                            (half(false), half(true))
                        })
                        .collect(),
                },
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
                z_first: r.z_first,
                feature: index[r.feature.as_str()],
                biomes: biome_names.iter().map(|n| r.biomes.contains(n)).collect(),
            })
            .collect();
        let mut covered: HashMap<String, [bool; 5]> = HashMap::new();
        for (raw_rule, rule) in raw.rules.iter().zip(&rules) {
            let mut kinds = [false; 5];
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

    /// Tree loop of `LegacyTreeFeature` (ELF `0x51d3d30`): for each of the `n` trees, the selector draws first, then
    /// z, then x.
    fn legacy_tree_loop(
        &self,
        n: i32,
        selector: Selector,
        trees: &[usize],
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let mut placed = false;
        for _ in 0..n {
            let tree = match selector {
                Selector::First => trees[0],
                Selector::Forest if ctx.rng.next_int(5) == 0 => trees[0],
                Selector::Forest if ctx.rng.next_int(10) == 0 => trees[1],
                Selector::Forest => trees[2],
                Selector::OneInThree if ctx.rng.next_int(3) == 0 => trees[0],
                Selector::OneInThree => trees[1],
                Selector::FourInFive if ctx.rng.next_int(5) > 0 => trees[0],
                Selector::FourInFive => trees[1],
                Selector::Jungle if ctx.rng.next_int(10) == 0 => trees[0],
                Selector::Jungle if ctx.rng.next_int(2) == 0 => trees[1],
                Selector::Jungle if ctx.rng.next_int(3) == 0 => trees[2],
                Selector::Jungle => trees[3],
                Selector::BambooJungle if ctx.rng.next_int(20) == 0 => trees[0],
                Selector::BambooJungle if ctx.rng.next_int(20) < 3 => trees[1],
                Selector::BambooJungle if ctx.rng.next_int(10) < 7 => trees[2],
                Selector::BambooJungle => trees[3],
                Selector::JungleEdge if ctx.rng.next_int(10) == 0 => trees[0],
                Selector::JungleEdge if ctx.rng.next_int(2) == 0 => trees[1],
                Selector::JungleEdge => trees[2],
                Selector::Swamp if ctx.rng.next_int(20) == 0 => trees[0],
                Selector::Swamp => trees[1],
                Selector::MegaTaiga if ctx.rng.next_int(3) == 0 => {
                    if ctx.rng.next_int(13) == 0 {
                        trees[0]
                    } else {
                        trees[1]
                    }
                }
                Selector::MegaTaiga if ctx.rng.next_int(3) == 0 => trees[2],
                Selector::MegaTaiga => trees[3],
                Selector::RedwoodTaiga if ctx.rng.next_int(3) == 0 => trees[0],
                Selector::RedwoodTaiga if ctx.rng.next_int(3) == 0 => trees[1],
                Selector::RedwoodTaiga => trees[2],
            };
            let z = p[2] + ctx.rng.next_int(14) + 1;
            let x = p[0] + ctx.rng.next_int(14) + 1;
            let y = ctx.proxy.tree_height(x, z);
            placed |= self.run_feature(tree, [x, y, z], ctx);
        }
        placed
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
            Trunk::Simple {
                min,
                max,
                modifier,
                log,
                decoration,
            } => {
                let height = draw_range(ctx.rng, *min, *max);
                if !fits(tree, p, height, ctx.proxy) {
                    return false;
                }
                let height = height + modifier.map_or(0, |(a, b)| draw_range(ctx.rng, a, b));
                for dy in 0..height {
                    let q = [p[0], p[1] + dy, p[2]];
                    if ctx.proxy.replaceable(q, &tree.may_replace) {
                        push(ctx, q, *log, Write::Log);
                        if let Some(d) = decoration {
                            self.decorate(index, d, q, [true; 4], 0, ctx);
                        }
                    }
                }
                push(ctx, [p[0], p[1] - 1, p[2]], tree.base, Write::Base);
                let top = [p[0], p[1] + height, p[2]];
                if let Some(canopy) = &tree.canopy {
                    self.place_canopy(index, tree, canopy, top, ctx);
                }
                *ctx.given = Some(top);
                true
            }
            Trunk::Fallen {
                min,
                max,
                logs,
                log_decoration,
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
                        if let Some(d) = log_decoration {
                            self.run_feature(*d, q, ctx);
                        }
                    }
                }
                // The stump, decorated like a standing trunk (ELF `0xd2d39f0`, decoration at `+0xe0`).
                if ctx.proxy.replaceable(p, &tree.may_replace) {
                    push(ctx, p, logs[0], Write::Log);
                    if let Some(d) = decoration {
                        self.decorate(index, d, p, [true; 4], 0, ctx);
                    }
                }
                push(ctx, [p[0], p[1] - 1, p[2]], tree.base, Write::Base);
                true
            }
            Trunk::Acacia(acacia) => self.place_acacia(index, tree, acacia, p, ctx),
            Trunk::Mega(mega) => self.place_mega(index, tree, mega, p, ctx),
            Trunk::Fancy(fancy) => self.place_fancy(index, tree, fancy, p, ctx),
        }
    }

    /// `AcaciaTreeTrunk::placeTrunk` (ELF `0xd2d0ae0`). The trunk leans `lean_steps` blocks toward a direction drawn
    /// with `nextInt(4)` from `lean_height` blocks under its top, its canopy sits on the last log, then a branch grows
    /// from `branch_position` blocks under the lean toward a second direction, when it differs from the first.
    fn place_acacia(
        &self,
        index: usize,
        tree: &Tree,
        acacia: &AcaciaTrunk,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        // x and z steps of the four directions (ELF `0x1adfed0` and `0x1adfee0`).
        const DX: [i32; 4] = [0, -1, 0, 1];
        const DZ: [i32; 4] = [1, 0, -1, 0];
        let mut height = acacia.base;
        for &interval in &acacia.intervals {
            height += ctx.rng.next_int(interval);
        }
        if !fits(tree, p, height, ctx.proxy) {
            return false;
        }
        let log_at = |ctx: &mut Context, q: [i32; 3], write: Write| {
            ctx.out.push(Attempt {
                pos: q,
                block: if write == Write::Base {
                    tree.base
                } else {
                    acacia.log
                },
                feature: index as u32,
                write,
            });
            if write != Write::Base {
                ctx.proxy.put(q, acacia.log, true);
            }
        };
        log_at(ctx, [p[0], p[1] - 1, p[2]], Write::Base);
        let dir = ctx.rng.next_int(4) as usize;
        let lean_height = draw_range(ctx.rng, acacia.lean_height.0, acacia.lean_height.1);
        let mut steps = draw_range(ctx.rng, acacia.lean_steps.0, acacia.lean_steps.1);
        let lean_start = height - lean_height;
        let (mut x, mut z) = (p[0], p[2]);
        let mut top = None;
        for i in 0..height {
            if i >= lean_start && steps > 0 {
                x += DX[dir];
                z += DZ[dir];
                steps -= 1;
            }
            let q = [x, p[1] + i, z];
            if ctx.proxy.replaceable(q, &tree.may_replace) {
                log_at(ctx, q, Write::Log);
                top = Some(q);
            }
        }
        // shortcut: with no log placed BDS puts the canopy at the origin of the world; skipped here, to revisit if a
        // measured acacia shows leaves without a trunk.
        if let (Some(top), Some(Canopy::Acacia(canopy))) = (top, &tree.canopy) {
            self.place_acacia_canopy(index, tree, canopy, top, ctx);
        }
        let branch = ctx.rng.next_int(4) as usize;
        if branch == dir {
            return true;
        }
        let chance = acacia.branch_chance;
        if chance < 100.0 && !(chance > 0.0 && ctx.rng.next_float() * 100.0 < chance) {
            return true;
        }
        let position = draw_range(ctx.rng, acacia.branch_position.0, acacia.branch_position.1);
        let mut length = draw_range(ctx.rng, acacia.branch_length.0, acacia.branch_length.1);
        let mut i = lean_start - position;
        if i >= height || length <= 0 {
            return true;
        }
        let (mut x, mut z) = (p[0], p[2]);
        let mut last = None;
        loop {
            if i >= 1 {
                x += DX[branch];
                z += DZ[branch];
                let q = [x, p[1] + i, z];
                if ctx.proxy.replaceable(q, &tree.may_replace) {
                    log_at(ctx, q, Write::Log);
                    last = Some(q[1]);
                }
            }
            if i + 1 >= height || length < 2 {
                break;
            }
            length -= 1;
            i += 1;
        }
        if let Some(y) = last {
            self.place_acacia_canopy(index, tree, &acacia.branch_canopy, [x, y, z], ctx);
        }
        true
    }

    /// `MegaTreeTrunk::placeTrunk` (ELF `0xd2d9a00`). After the volume check, the canopy on top of the trunk, then the
    /// branches from the top down, then the logs: a full layer at the foot, decorated layers on their outer sides,
    /// and the last log alone on the first column; the base blocks last.
    fn place_mega(
        &self,
        index: usize,
        tree: &Tree,
        mega: &MegaTrunk,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let mut height = mega.base;
        for &interval in &mega.intervals {
            height += ctx.rng.next_int(interval);
        }
        if !(MIN_Y < p[1] && p[1] + height < MAX_Y)
            || !ctx
                .proxy
                .grows_on([p[0], p[1] - 1, p[2]], &tree.may_grow_on)
        {
            return false;
        }
        // The volume: radius `max(|width − 1|, 1)` at the foot, `width` above, up to two blocks over the top.
        for dy in 0..height + 2 {
            let r = if dy == 0 {
                (mega.width - 1).abs().max(1)
            } else {
                mega.width
            };
            for dx in -r..=r {
                for dz in -r..=r {
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    if !ctx
                        .proxy
                        .passable(q, &tree.may_replace, &tree.may_grow_through)
                    {
                        return false;
                    }
                }
            }
        }
        let log_at = |ctx: &mut Context, q: [i32; 3]| {
            ctx.out.push(Attempt {
                pos: q,
                block: mega.log,
                feature: index as u32,
                write: Write::Log,
            });
            ctx.proxy.put(q, mega.log, true);
        };
        let top = [p[0], p[1] + height, p[2]];
        match &tree.canopy {
            Some(Canopy::Mega(canopy)) => {
                self.place_mega_canopy(index, tree, canopy, top, mega.width, ctx)
            }
            Some(Canopy::MegaPine {
                height: (min, max),
                base_radius,
                step,
                core_width,
                leaf,
            }) => {
                let (min, max, base_radius, step, leaf) = (*min, *max, *base_radius, *step, *leaf);
                let layers = draw_range(ctx.rng, min, max);
                let core = core_width.unwrap_or(mega.width);
                let mut previous = 0;
                for y in top[1] - layers..=top[1] {
                    let depth = top[1] - y;
                    let r = (depth as f32 / layers as f32 * step).floor() as i32 + base_radius;
                    let wider = depth > 0 && r == previous && y & 1 == 0;
                    let center = [top[0], y, top[2]];
                    self.mega_layer(
                        index,
                        tree,
                        center,
                        r + wider as i32,
                        core,
                        false,
                        leaf,
                        ctx,
                    );
                    previous = r;
                }
            }
            _ => {}
        }
        if let Some(branches) = &mega.branches {
            let h = height as f32;
            let floor = p[1] + (branches.altitude.0 * h) as i32;
            let mut y = p[1] + (branches.altitude.1 * h) as i32
                - draw_range(ctx.rng, branches.interval.0, branches.interval.1);
            while floor < y {
                let f = ctx.rng.next_float();
                let angle = (f * std::f32::consts::PI + f * std::f32::consts::PI) * 10430.378;
                let (cos, sin) = (sin_table((angle + 16384.0) as i32), sin_table(angle as i32));
                let base_y =
                    ((y - 1) as f32 - (branches.length - 1) as f32 * branches.slope) as i32 as f32;
                let mut end = [p[0] + 1, y, p[2] + 1];
                for i in 0..branches.length {
                    let i = i as f32;
                    end = [
                        (cos * i + 1.5) as i32 + p[0],
                        (i * branches.slope + base_y) as i32,
                        (sin * i + 1.5) as i32 + p[2],
                    ];
                    log_at(ctx, end);
                }
                let at = [end[0], y, end[2]];
                self.place_mega_canopy(index, tree, &branches.canopy, at, 1, ctx);
                y -= draw_range(ctx.rng, branches.interval.0, branches.interval.1);
            }
        }
        let w = mega.width;
        for dx in 0..w {
            for dz in 0..w {
                let q = [p[0] + dx, p[1], p[2] + dz];
                if ctx.proxy.replaceable(q, &tree.may_replace) {
                    log_at(ctx, q);
                }
            }
        }
        for dy in 1..height - 1 {
            for dx in 0..w {
                for dz in 0..w {
                    let q = [p[0] + dx, p[1] + dy, p[2] + dz];
                    if ctx.proxy.replaceable(q, &tree.may_replace) {
                        log_at(ctx, q);
                        if let Some(d) = &mega.decoration {
                            let sides = [dx == 0, dx == w - 1, dz == 0, dz == w - 1];
                            self.decorate(index, d, q, sides, 0, ctx);
                        }
                    }
                }
            }
        }
        let q = [p[0], p[1] + height - 1, p[2]];
        if ctx.proxy.replaceable(q, &tree.may_replace) {
            log_at(ctx, q);
        }
        for dx in 0..w {
            for dz in 0..w {
                ctx.out.push(Attempt {
                    pos: [p[0] + dx, p[1] - 1, p[2] + dz],
                    block: tree.base,
                    feature: index as u32,
                    write: Write::Base,
                });
            }
        }
        if let Some(cluster) = &tree.base_cluster {
            let r = cluster.radius;
            let disc = |ctx: &mut Context, cx: i32, cz: i32| {
                for dx in -r..=r {
                    for dz in -r..=r {
                        if dx.abs() != r || dz.abs() != r {
                            ctx.out.push(Attempt {
                                pos: [cx + dx, p[1], cz + dz],
                                block: tree.base,
                                feature: index as u32,
                                write: Write::Cluster,
                            });
                        }
                    }
                }
            };
            for (cx, cz) in [(-1, -1), (w, -1), (-1, w), (w, w)] {
                disc(ctx, p[0] + cx, p[2] + cz);
            }
            for _ in 0..cluster.count {
                let n = ctx.rng.next_int(64);
                let (i, j) = (n % 8, n / 8);
                if i == 0 || i == 7 || j == 0 || j == 7 {
                    disc(ctx, p[0] + i - 3, p[2] + j - 3);
                }
            }
        }
        true
    }

    /// One rock of `ForestRockFeature` (ELF `0x4987380`) at `q`: three balls of `block` (see `Feature::ForestRock`).
    fn forest_rock(&self, index: usize, block: u32, r: i32, mut q: [i32; 3], ctx: &mut Context) {
        // shortcut: the list of blocks that stop the walk (ELF `0xf60d690`) is filled at start-up and not read; the
        // walk stops on the noise, where the origin is, which leaves the rocks of BDS that sink through a gravel bed;
        // to revisit with that list.
        for _ in 0..3 {
            let e: [i32; 3] = std::array::from_fn(|_| r + ctx.rng.next_int(2));
            let f = (e[0] + e[1] + e[2]) as f32 * 0.333 + 0.5;
            for dx in -e[0]..=e[0] {
                for dy in -e[1]..=e[1] {
                    for dz in -e[2]..=e[2] {
                        if ((dx * dx + dy * dy + dz * dz) as f32) <= f * f {
                            let at = [q[0] + dx, q[1] + dy, q[2] + dz];
                            ctx.out.push(Attempt {
                                pos: at,
                                block,
                                feature: index as u32,
                                write: Write::Overwrite,
                            });
                            ctx.proxy.put(at, block, false);
                        }
                    }
                }
            }
            q[0] += ctx.rng.next_int(2 * r + 2) - r - 1;
            q[1] -= ctx.rng.next_int(2);
            q[2] += ctx.rng.next_int(2 * r + 2) - r - 1;
        }
    }

    /// `MegaTreeCanopy::placeCanopy` (ELF `0xd2d9880`) on `top`, for a trunk `width` wide.
    fn place_mega_canopy(
        &self,
        index: usize,
        tree: &Tree,
        canopy: &MegaCanopy,
        top: [i32; 3],
        width: i32,
        ctx: &mut Context,
    ) {
        let height = draw_range(ctx.rng, canopy.height.0, canopy.height.1);
        let core = canopy.core_width.unwrap_or(width);
        for i in 0..height {
            let r = canopy.core_width.unwrap_or(0) / 2 + canopy.base_radius + height - 1 - i;
            let center = [top[0], top[1] - height + 1 + i, top[2]];
            self.mega_layer(
                index,
                tree,
                center,
                r,
                core,
                canopy.simplify,
                canopy.leaf,
                ctx,
            );
        }
    }

    /// One layer of `MegaTreeCanopy` (ELF `0xd299860`) at `center`: the disc `dx² + dz² ≤ r²`, widened unless
    /// `simplify` by the same disc from the other corners of a `core` wide square.
    #[allow(clippy::too_many_arguments)]
    fn mega_layer(
        &self,
        index: usize,
        tree: &Tree,
        center: [i32; 3],
        r: i32,
        core: i32,
        simplify: bool,
        leaf: u32,
        ctx: &mut Context,
    ) {
        for dx in -r..core + r {
            for dz in -r..core + r {
                let disc = |a: i32, b: i32| a * a + b * b <= r * r;
                let inside = disc(dx, dz)
                    || (!simplify
                        && (disc(dx - 1, dz - 1) || disc(dx, dz - 1) || disc(dx - 1, dz)));
                let q = [center[0] + dx, center[1], center[2] + dz];
                if inside && ctx.proxy.replaceable(q, &tree.may_replace) {
                    ctx.out.push(Attempt {
                        pos: q,
                        block: leaf,
                        feature: index as u32,
                        write: Write::Leaf,
                    });
                    ctx.proxy.put(q, leaf, true);
                }
            }
        }
    }

    /// `AcaciaTreeCanopy::placeCanopy` (ELF `0xd2d0440`).
    fn place_acacia_canopy(
        &self,
        index: usize,
        tree: &Tree,
        canopy: &AcaciaCanopy,
        top: [i32; 3],
        ctx: &mut Context,
    ) {
        let mut cells = Vec::new();
        // The upper square: radius `max(size, 1) - 1` when simplified, otherwise `max(size, 2) - 2` and four leaves
        // `max(size, 1) - 1` blocks away.
        let r = if canopy.simplify {
            canopy.size.max(1) - 1
        } else {
            canopy.size.max(2) - 2
        };
        for dx in -r..=r {
            for dz in -r..=r {
                cells.push([top[0] + dx, top[1] + 1, top[2] + dz]);
            }
        }
        if !canopy.simplify {
            let far = canopy.size.max(1) - 1;
            cells.push([top[0] + far, top[1] + 1, top[2]]);
            cells.push([top[0] - far, top[1] + 1, top[2]]);
            cells.push([top[0], top[1] + 1, top[2] + far]);
            cells.push([top[0], top[1] + 1, top[2] - far]);
        }
        let size = canopy.size;
        for dx in -size..=size {
            for dz in -size..=size {
                if dx.abs() != size || dz.abs() != size {
                    cells.push([top[0] + dx, top[1], top[2] + dz]);
                }
            }
        }
        for q in cells {
            if ctx.proxy.replaceable(q, &tree.may_replace) {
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

    /// `FancyTreeTrunk::place` (ELF `0xd2d4490`), the old branched tree of Java: the height (`base +
    /// nextInt(variance)`, ELF `0xd2d5750`) is cut where the column above the origin is blocked; each layer from
    /// `height - 4` down to `foliage_altitude × height` draws two floats per branch (length, then angle), whatever the
    /// checks of the branch give. Then the foliage of each node, the trunk and the branches.
    fn place_fancy(
        &self,
        index: usize,
        tree: &Tree,
        f: &FancyTrunk,
        p: [i32; 3],
        ctx: &mut Context,
    ) -> bool {
        let mut h = f.base
            + if f.variance > 0 {
                ctx.rng.next_int(f.variance)
            } else {
                0
            };
        if !(MIN_Y < p[1] && p[1] + h < MAX_Y)
            || !ctx
                .proxy
                .grows_on([p[0], p[1] - 1, p[2]], &tree.may_grow_on)
        {
            return false;
        }
        let passable = |proxy: &Proxy, q: [i32; 3]| {
            proxy.passable(q, &tree.may_replace, &tree.may_grow_through)
        };
        if let Some(blocked) = (0..h).find(|&i| !passable(ctx.proxy, [p[0], p[1] + i, p[2]])) {
            if blocked <= f.base {
                return false;
            }
            h = blocked;
        }
        let hf = h as f32;
        let trunk_height = ((f.scale * hf) as i32).min(h - 1);
        let ratio = f.density * hf / (f.variance + 1) as f32;
        let branches = ((ratio * ratio + 1.382) as i32).max(1);
        let leaf_distance = (f.variance + 1) / 3;
        let top = p[1] + trunk_height;
        // Foliage nodes and the height where their branch leaves the trunk.
        let mut nodes = vec![([p[0], p[1] + h - leaf_distance, p[2]], top)];
        let half = hf * 0.5;
        for k in (0..=h - leaf_distance).rev() {
            if f.foliage_altitude * hf > k as f32 {
                continue;
            }
            let off = half - k as f32;
            let size = if off == 0.0 {
                half
            } else if off.abs() < half {
                (half * half - off * off).sqrt()
            } else {
                0.0
            } * 0.5;
            for _ in 0..branches {
                let length = ctx.rng.next_float();
                let angle = ctx.rng.next_float();
                let angle = (angle + angle) * std::f32::consts::PI * 10_430.378;
                let length = (length + 0.328) * f.width_scale * size;
                let bx = (sin_table(angle as i32) * length + 0.5) as i32 + p[0];
                let bz = (length * sin_table((angle + 16_384.0) as i32) + 0.5) as i32 + p[2];
                let by = p[1] + k - 1;
                if (0..=leaf_distance).any(|i| !passable(ctx.proxy, [bx, by + i, bz])) {
                    continue;
                }
                let (ddx, ddz) = (p[0] - bx, p[2] - bz);
                let reach = (((ddx * ddx + ddz * ddz) as f64).sqrt() as i32) as f32;
                let base = by as f32 - reach * f.slope;
                let base = if top as f32 > base { base as i32 } else { top };
                let start = [p[0], base, p[2]];
                if line(start, [bx, by, bz]).any(|q| !passable(ctx.proxy, q)) {
                    continue;
                }
                nodes.push(([bx, by, bz], base));
            }
        }
        let push = |ctx: &mut Context, pos: [i32; 3], block: u32, write: Write| {
            ctx.out.push(Attempt {
                pos,
                block,
                feature: index as u32,
                write,
            });
            ctx.proxy.put(pos, block, true);
        };
        if let Some(Canopy::Fancy {
            height,
            radius,
            leaf,
        }) = &tree.canopy
        {
            for (node, _) in &nodes {
                for i in 0..*height {
                    let r = if i == 0 {
                        radius - 1
                    } else {
                        radius - i32::from(i == height - 1)
                    };
                    let rr = (r * r) as f32;
                    for dx in -r..=r {
                        for dz in -r..=r {
                            let (ax, az) = (dx.abs() as f32 + 0.5, dz.abs() as f32 + 0.5);
                            let q = [node[0] + dx, node[1] + i, node[2] + dz];
                            if az * az + ax * ax <= rr
                                && ctx.proxy.replaceable(q, &tree.may_replace)
                            {
                                push(ctx, q, *leaf, Write::Leaf);
                            }
                        }
                    }
                }
            }
        }
        for i in 0..f.width {
            for j in 0..f.width {
                for y in p[1]..=top {
                    push(ctx, [p[0] + i, y, p[2] + j], f.logs[0], Write::Log);
                }
            }
        }
        // Branches above `min_altitude × height`; a log lies along the axis where it moved most from the trunk.
        for (node, base) in &nodes {
            let start = [p[0], *base, p[2]];
            if start == *node || ((base - p[1]) as f32) < f.min_altitude * hf {
                continue;
            }
            for q in line(start, *node) {
                let (ox, oz) = ((q[0] - start[0]).abs(), (q[2] - start[2]).abs());
                let log = match (ox, oz) {
                    (0, 0) => f.logs[0],
                    _ if ox < oz => f.logs[2],
                    _ => f.logs[1],
                };
                push(ctx, q, log, Write::Log);
            }
        }
        ctx.out.push(Attempt {
            pos: [p[0], p[1] - 1, p[2]],
            block: tree.base,
            feature: index as u32,
            write: Write::Base,
        });
        true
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

    /// `trunk_decoration` beside the log at `q` (ELF `0xd399270`): for x − 1, x + 1, z − 1 and z + 1, the chance
    /// (no draw at 100 or more), then the block where the side is air. Leaves placed later cover it, as on BDS where
    /// the vines of an oak stay only below its canopy.
    ///
    /// `extra` blocks hang below the steps: 1 for a canopy, whose free vines are five blocks long on BDS 1.26.70.3
    /// with `num_steps` 4 (125 of 132 in a swamp, 168 of 199 in a jungle) where the 1.26.52.3 code (ELF `0xd299070`)
    /// places four; 0 for a trunk, whose vines (`num_steps` 1) hang one block (710 free jungle vines of one block
    /// against 318 of two).
    fn decorate(
        &self,
        index: usize,
        d: &Decoration,
        q: [i32; 3],
        sides: [bool; 4],
        extra: i32,
        ctx: &mut Context,
    ) {
        const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
        if let DecorationChance::Ratio(_, 0) = d.chance {
            return;
        }
        for (side, (dx, dz)) in SIDES.iter().enumerate() {
            if !sides[side] {
                continue;
            }
            let passes = match d.chance {
                DecorationChance::Percent(p) => {
                    p >= 100.0 || (p > 0.0 && ctx.rng.next_float() * 100.0 < p)
                }
                DecorationChance::Ratio(num, den) => num == den || ctx.rng.next_u32() % den < num,
            };
            let mut at = [q[0] + dx, q[1], q[2] + dz];
            if !passes || !ctx.proxy.air(at) {
                continue;
            }
            let (min, max) = d.steps;
            let mut steps = min;
            if max != min && min <= max {
                steps += ctx.rng.next_int(max - min + 1);
            }
            steps += extra;
            while steps > 0 {
                ctx.out.push(Attempt {
                    pos: at,
                    block: d.states[side],
                    feature: index as u32,
                    write: Write::Beside,
                });
                ctx.proxy.put(at, d.states[side], false);
                at[1] -= 1;
                if !ctx.proxy.air(at) {
                    break;
                }
                steps -= 1;
            }
        }
    }

    /// `SimpleTreeCanopy::place` (ELF `0xd2dd1b0`), the canopy of a simple trunk whose top log is under `top`: layers
    /// from `top + min` to `top + max`, of radius `min_width + trunc(max × rise / run) − trunc(dy × rise / run)`; a
    /// corner draws its variation chance of its layer and is left out when `nextInt(den) < num` (always when
    /// `num == den`, without a draw). The canopy decoration then hangs its block beside the leaves, layer by layer
    /// from the lowest.
    fn place_canopy(
        &self,
        index: usize,
        tree: &Tree,
        canopy: &Canopy,
        top: [i32; 3],
        ctx: &mut Context,
    ) {
        let leaf_at = |ctx: &mut Context, q: [i32; 3], leaf: u32| {
            ctx.out.push(Attempt {
                pos: q,
                block: leaf,
                feature: index as u32,
                write: Write::Leaf,
            });
            ctx.proxy.put(q, leaf, true);
        };
        // A square ring of radius `r` without its corners (all of it when `r` is 0).
        let ring = |r: i32| {
            (-r..=r).flat_map(move |dx| {
                (-r..=r)
                    .filter(move |dz| r == 0 || dx.abs() != r || dz.abs() != r)
                    .map(move |dz| (dx, dz))
            })
        };
        let (min, max, variation, leaf, min_width, slope, decoration) = match canopy {
            Canopy::Simple {
                min,
                max,
                variation,
                leaf,
                min_width,
                slope,
                decoration,
            } => (min, max, variation, leaf, min_width, slope, decoration),
            Canopy::Pine {
                min,
                max,
                base_radius,
                leaf,
            } => {
                let height = draw_range(ctx.rng, *min, *max);
                let max_radius = base_radius + ctx.rng.next_int(height + 1);
                let mut r = 0;
                for dy in (1 - height..=1).rev() {
                    for (dx, dz) in ring(r) {
                        let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                        if ctx.proxy.replaceable(q, &tree.may_replace) {
                            leaf_at(ctx, q, *leaf);
                        }
                    }
                    let grown = if r >= max_radius { r } else { r + 1 };
                    r = if r >= 1 && dy == 2 - height {
                        r - 1
                    } else {
                        grown
                    };
                }
                return;
            }
            Canopy::Spruce {
                lower,
                upper,
                radius,
                leaf,
            } => {
                // The foot: down from the top to the first block standing on one of `may_grow_on`.
                let mut foot = top[1];
                while !ctx
                    .proxy
                    .grows_on([top[0], foot - 1, top[2]], &tree.may_grow_on)
                {
                    if foot <= MIN_Y {
                        return;
                    }
                    foot -= 1;
                }
                let lower = draw_range(ctx.rng, lower.0, lower.1);
                let upper = draw_range(ctx.rng, upper.0, upper.1);
                let max_radius = draw_range(ctx.rng, radius.0, radius.1);
                // The first radius and cap come from the width of the `max_radius` range (`nextInt(2)` and 1 for the
                // spruce, like Java).
                let mut r = ctx.rng.next_int(radius.1 - radius.0);
                let mut cap = radius.1 - radius.0 - 1;
                let mut floor = 0;
                for y in (foot + lower..=top[1] + upper).rev() {
                    for (dx, dz) in ring(r) {
                        let q = [top[0] + dx, y, top[2] + dz];
                        if ctx.proxy.takes_leaf(q) {
                            leaf_at(ctx, q, *leaf);
                        }
                    }
                    if r >= cap {
                        r = floor;
                        floor = 1;
                        cap = (cap + 1).min(max_radius);
                    } else {
                        r += 1;
                    }
                }
                return;
            }
            Canopy::Fancy { .. }
            | Canopy::Acacia(_)
            | Canopy::Mega(_)
            | Canopy::MegaPine { .. } => {
                unreachable!("fancy, acacia and mega canopies go with their own trunks")
            }
        };
        // The slope is an integer `+0x18` and a float `+0x14` of `SimpleTreeCanopy`, 1 and 0.5 on a birch of BDS (rise 1,
        // run 2) and 1 and 1 on the jungle bush (rise 1, run 1): read as the rise and the inverse of the run, the
        // other reading giving the same values while every rise of the pack is 1.
        let (rise, run) = (slope.0, 1.0 / slope.1 as f32);
        let radius = |dy: i32| {
            *min_width + ((*max * rise) as f32 * run) as i32 - ((rise * dy) as f32 * run) as i32
        };
        for dy in *min..=*max {
            let r = radius(dy);
            let (num, den) = variation[(dy - min) as usize];
            for dx in -r..=r {
                for dz in -r..=r {
                    let corner = dx.abs() == r && dz.abs() == r && den != 0;
                    if corner && (num == den || ctx.rng.next_u32() % den < num) {
                        continue;
                    }
                    let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                    if ctx.proxy.takes_leaf(q) {
                        leaf_at(ctx, q, *leaf);
                    }
                }
            }
        }
        // `canopy_decoration`: from the lowest layer up, beside each leaf of this canopy's block.
        let Some(d) = decoration else {
            return;
        };
        let name = state::name(*leaf);
        for dy in *min..=*max {
            let r = *min_width + (((*max - dy) * rise) as f32 * run) as i32;
            for dx in -r..=r {
                for dz in -r..=r {
                    let q = [top[0] + dx, top[1] + dy, top[2] + dz];
                    if ctx
                        .proxy
                        .placed
                        .get(&q)
                        .is_some_and(|b| state::name(b.block) == name)
                    {
                        self.decorate(index, d, q, [true; 4], 1, ctx);
                    }
                }
            }
        }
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
        assert!(decor.covers("minecraft:forest", DecorKind::Grass));
        assert!(decor.covers("minecraft:forest", DecorKind::Flowers));
        assert!(!decor.covers("minecraft:desert", DecorKind::Bush));
    }

    /// The birch forest and the forest take their trees from the rules, the birch forest its wildflowers too, and the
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
        assert!(decor.covers("minecraft:forest", DecorKind::Trees));
        assert!(decor.covers("minecraft:plains", DecorKind::Trees));
        let beehive = decor
            .features
            .iter()
            .find_map(|f| match f {
                Feature::Scatter {
                    chance: Some(Chance::Percent { by_biome: p, .. }),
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

    /// First tree of the forest rule in chunk (-20, -2) of seed 4817747595384169343: the selector draws `nextInt(5)`
    /// then `nextInt(10)` (oak), and the oak stands at (-318, -23) as on BDS.
    #[test]
    fn forest_first_tree_draws_like_bds() {
        let seeds = ChunkSeeds::new(4_817_747_595_384_169_343);
        let hash = fnv1_64("minecraft:forest_surface_trees_feature") as u32;
        let mut r = BedrockRandom::new(rule_seed(seeds.at(-20, -2), hash));
        assert_ne!(r.next_int(10), 0);
        r.next_int(10);
        assert_eq!((r.next_int(5), r.next_int(10)), (1, 4));
        let z = -2 * 16 + r.next_int(14) + 1;
        let x = -20 * 16 + r.next_int(14) + 1;
        assert_eq!((x, z), (-318, -23));
    }

    /// The lines of the fancy oak truncate their offsets toward zero: -1.33 + 0.5 stays at 0.
    /// An acacia draws its height (two intervals), its lean direction, height and steps, then a branch direction, and
    /// the branch position and length only when that direction differs from the lean.
    #[test]
    fn acacia_draws_its_branch_only_off_the_lean() {
        let names = ["minecraft:savanna", "minecraft:savanna_plateau"].map(String::from);
        let decor = SurfaceDecor::load(&names);
        for biome in &names {
            assert!(decor.covers(biome, DecorKind::Trees), "{biome}");
        }
        let acacia = decor
            .features
            .iter()
            .position(|f| matches!(f, Feature::Tree(t) if matches!(t.trunk, Trunk::Acacia(_))))
            .expect("acacia");
        let top_of = |_: i32, _: i32| 70;
        let mut branches = [0; 2];
        for seed in 0..20 {
            let mut rng = BedrockRandom::new(seed);
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            assert!(decor.run_feature(
                acacia,
                [8, 71, 8],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            ));
            assert!(out.iter().any(|a| a.write == Write::Leaf));
            let mut replay = BedrockRandom::new(seed);
            replay.next_u32();
            replay.next_u32();
            let lean = replay.next_int(4);
            replay.next_u32();
            replay.next_u32();
            let branch = replay.next_int(4) != lean;
            branches[usize::from(branch)] += 1;
            let next = rng.next_u32();
            let mut fresh = BedrockRandom::new(seed);
            let draws = (0..).find(|_| fresh.next_u32() == next);
            assert_eq!(draws, Some(if branch { 8 } else { 6 }), "seed {seed}");
        }
        assert!(branches[0] > 0 && branches[1] > 0, "{branches:?}");
    }

    /// On a BDS 1.26.70.3 jungle the cocoa of a jungle tree goes to (0, 1), (1, 0), (2, 0), (0, −1) of the trunk, in
    /// that order, and a mega jungle tree has its first column one log higher than the three others (29 and 28).
    #[test]
    fn jungle_cocoa_grid_and_mega_trunk_follow_bds() {
        let names = ["minecraft:jungle".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        let lower = decor
            .features
            .iter()
            .find_map(|f| match f {
                Feature::Scatter {
                    iterations: 4,
                    order,
                    coords,
                    ..
                } if matches!(coords[0], Coord::Grid { .. }) => Some((order, coords)),
                _ => None,
            })
            .expect("cocoa scatter");
        let mut rng = BedrockRandom::new(0);
        let cells: Vec<_> = (0..4u32)
            .map(|i| {
                let mut d = [0; 3];
                let mut grid = 3 - i;
                for &axis in lower.0 {
                    d[axis] = lower.1[axis].sample(&mut rng, &mut grid);
                }
                (d[0], d[2])
            })
            .collect();
        assert_eq!(cells, [(0, 1), (1, 0), (2, 0), (0, -1)]);

        let mega = decor
            .features
            .iter()
            .position(|f| {
                matches!(f, Feature::Tree(t) if matches!(&t.trunk, Trunk::Mega(m)
                    if state::name(m.log) == "minecraft:jungle_log"))
            })
            .expect("mega jungle tree");
        let top_of = |_: i32, _: i32| 70;
        for seed in 0..10 {
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            assert!(decor.run_feature(
                mega,
                [8, 71, 8],
                &mut Context {
                    rng: &mut BedrockRandom::new(seed),
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            ));
            let mut replay = BedrockRandom::new(seed);
            let height = 10 + replay.next_int(3) + replay.next_int(20);
            let column = |x: i32, z: i32| {
                (71..71 + height)
                    .filter(|&y| {
                        proxy
                            .placed
                            .get(&[x, y, z])
                            .is_some_and(|b| state::name(b.block) == "minecraft:jungle_log")
                    })
                    .count() as i32
            };
            assert_eq!(column(8, 8), height, "seed {seed}");
            for (x, z) in [(9, 8), (8, 9), (9, 9)] {
                assert_eq!(column(x, z), height - 1, "seed {seed}");
            }
        }
    }

    /// The savanna places the flower of kind 2: a dandelion when `nextInt(3)` is 0, otherwise a poppy (BDS 1.26.70.3
    /// savanna: 19 dandelions and 33 poppies).
    #[test]
    fn overworld_flower_draws_one_in_three() {
        let names = ["minecraft:savanna".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Flowers));
        assert!(decor.covers(&names[0], DecorKind::Grass));
        let flower = decor
            .features
            .iter()
            .position(|f| {
                matches!(
                    f,
                    Feature::LegacyFlower {
                        kind: FlowerKind::Overworld,
                        ..
                    }
                )
            })
            .expect("overworld flower");
        let top_of = |_: i32, _: i32| 70;
        for seed in 0..20 {
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            assert!(decor.run_feature(
                flower,
                [0, 71, 0],
                &mut Context {
                    rng: &mut BedrockRandom::new(seed),
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            ));
            let expected = match BedrockRandom::new(seed).next_int(3) {
                0 => "minecraft:dandelion",
                _ => "minecraft:poppy",
            };
            assert_eq!(
                state::name(proxy.placed[&[0, 71, 0]].block),
                expected,
                "seed {seed}"
            );
        }
    }

    /// Taiga plants: a berry bush takes air over the grass with a growth of `nextInt(8)`; a mushroom in the open
    /// stays out, one under a canopy that shades its thirteen columns grows; a dead bush draws its offsets around the
    /// block under the ground, so only a draw of `y` at +2 reaches the air above it.
    #[test]
    fn taiga_plants_follow_bds() {
        let names = [
            "minecraft:taiga".to_string(),
            "minecraft:old_growth_spruce_taiga".to_string(),
        ];
        let decor = SurfaceDecor::load(&names);
        for name in &names {
            assert!(decor.covers(name, DecorKind::Grass));
        }
        let find = |pred: &dyn Fn(&Feature) -> bool| decor.features.iter().position(pred).unwrap();
        let berry = find(&|f| matches!(f, Feature::BerryBush { tries: 1, .. }));
        let mushroom = find(&|f| matches!(f, Feature::Mushroom { .. }));
        let dead_bush = find(&|f| matches!(f, Feature::DeadBush { tries: 4, .. }));
        let top_of = |_: i32, _: i32| 70;
        let run = |feature: usize, seed: u32, placed: HashMap<[i32; 3], Placed>| {
            let mut proxy = Proxy {
                top_of: &top_of,
                placed,
            };
            let mut out = Vec::new();
            decor.run_feature(
                feature,
                [0, 71, 0],
                &mut Context {
                    rng: &mut BedrockRandom::new(seed),
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            );
            out
        };
        for seed in 0..20 {
            let out = run(berry, seed, HashMap::new());
            let growth = BedrockRandom::new(seed).next_int(8);
            assert_eq!(out.len(), 1, "seed {seed}");
            assert_eq!(
                state::get_int(out[0].block, "growth"),
                Some(growth),
                "seed {seed}"
            );
        }
        assert!(run(mushroom, 0, HashMap::new()).is_empty());
        let leaf = BLOCKS.get("minecraft:spruce_leaves");
        let canopy: HashMap<[i32; 3], Placed> = MUSHROOM_SHADE
            .iter()
            .map(|&(dx, dz)| {
                (
                    [dx, 76, dz],
                    Placed {
                        block: leaf,
                        tree: true,
                    },
                )
            })
            .collect();
        assert_eq!(run(mushroom, 0, canopy).len(), 1);
        for seed in 0..40 {
            let mut rng = BedrockRandom::new(seed);
            let mut expected = 0;
            for _ in 0..4 {
                let mut offset =
                    |mask: u32| (rng.next_u32() & mask) as i32 - (rng.next_u32() & mask) as i32;
                let (_, dy, _) = (offset(7), offset(3), offset(7));
                expected += usize::from(dy == 2);
            }
            let out = run(dead_bush, seed, HashMap::new());
            assert_eq!(out.len(), expected, "seed {seed}");
            assert!(out.iter().all(|a| a.pos[1] == 71), "seed {seed}");
        }
    }

    /// A jungle melon goes on grass, over air or over the grass of the earlier rules, at an offset drawn in z, y,
    /// then x around the origin; the jungle rules place the grass, so the old melons of mc-rs stop there.
    #[test]
    fn jungle_melon_follows_bds() {
        let names = ["minecraft:jungle".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Grass));
        let melon = decor
            .features
            .iter()
            .position(|f| matches!(f, Feature::Melon { tries: 64, .. }))
            .expect("melon");
        let top_of = |_: i32, _: i32| 70;
        let grass = BLOCKS.get("minecraft:short_grass");
        for seed in 0..10 {
            let mut placed = HashMap::new();
            for x in -8..=8 {
                for z in -8..=8 {
                    placed.insert(
                        [x, 71, z],
                        Placed {
                            block: grass,
                            tree: false,
                        },
                    );
                }
            }
            let mut proxy = Proxy {
                top_of: &top_of,
                placed,
            };
            let mut out = Vec::new();
            decor.run_feature(
                melon,
                [0, 71, 0],
                &mut Context {
                    rng: &mut BedrockRandom::new(seed),
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            );
            let mut rng = BedrockRandom::new(seed);
            let mut expected = Vec::new();
            for _ in 0..64 {
                let mut offset =
                    |mask: u32| (rng.next_u32() & mask) as i32 - (rng.next_u32() & mask) as i32;
                let (dz, dy, dx) = (offset(7), offset(3), offset(7));
                let q = [dx, 71 + dy, dz];
                if dy == 0 && !expected.contains(&q) {
                    expected.push(q);
                }
            }
            let got: Vec<[i32; 3]> = out.iter().map(|a| a.pos).collect();
            assert_eq!(got, expected, "seed {seed}");
        }
    }

    /// A mega pine of the old growth pine taiga: a 2 × 2 trunk whose top layer is the 2 × 2 core, the four podzol
    /// discs at its corners without their own corners, and the three balls of a forest rock on flat ground.
    #[test]
    fn mega_taiga_trees_and_rocks_follow_bds() {
        let names = ["minecraft:old_growth_pine_taiga".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        let find = |pred: &dyn Fn(&Feature) -> bool| decor.features.iter().position(pred).unwrap();
        let pine = find(
            &|f| matches!(f, Feature::Tree(t) if matches!(t.canopy, Some(Canopy::MegaPine { .. }))),
        );
        let rock = find(&|f| matches!(f, Feature::ForestRock { .. }));
        let top_of = |_: i32, _: i32| 70;
        let run = |feature: usize, seed: u32| {
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            let mut rng = BedrockRandom::new(seed);
            decor.run_feature(
                feature,
                [0, 71, 0],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            );
            out
        };
        let out = run(pine, 1);
        let logs: Vec<_> = out
            .iter()
            .filter(|a| matches!(a.write, Write::Log))
            .collect();
        assert!(logs
            .iter()
            .all(|a| (0..2).contains(&a.pos[0]) && (0..2).contains(&a.pos[2])));
        let top = logs.iter().map(|a| a.pos[1]).max().unwrap() + 1;
        let crown: Vec<_> = out
            .iter()
            .filter(|a| matches!(a.write, Write::Leaf) && a.pos[1] == top)
            .map(|a| (a.pos[0], a.pos[2]))
            .collect();
        assert_eq!(crown, [(0, 0), (0, 1), (1, 0), (1, 1)]);
        let discs: Vec<_> = out
            .iter()
            .filter(|a| matches!(a.write, Write::Cluster))
            .map(|a| (a.pos[0], a.pos[2]))
            .collect();
        assert!(discs.len() >= 4 * 21);
        for (k, (cx, cz)) in [(-1, -1), (2, -1), (-1, 2), (2, 2)].into_iter().enumerate() {
            let disc = &discs[k * 21..(k + 1) * 21];
            assert!(disc.contains(&(cx, cz)) && disc.contains(&(cx + 2, cz + 1)));
            assert!(!disc.contains(&(cx + 2, cz + 2)) && !disc.contains(&(cx - 2, cz - 2)));
        }
        let rocks = run(rock, 3);
        assert!(rocks
            .iter()
            .all(|a| matches!(a.write, Write::Overwrite) && a.pos[1] >= 68 && a.pos[1] <= 72));
    }

    /// A bamboo of the bamboo jungle: a thick stalk on the ground whose last block holds small leaves and the two above
    /// it large ones, and the podzol disc one block under the position, of radius 1 to 4.
    #[test]
    fn bamboo_jungle_follows_bds() {
        let names = ["minecraft:bamboo_jungle".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        let find = |pred: &dyn Fn(&Feature) -> bool| decor.features.iter().position(pred).unwrap();
        let bamboo = find(&|f| matches!(f, Feature::Bamboo { .. }));
        let podzol = find(&|f| matches!(f, Feature::PodzolArea { .. }));
        let top_of = |_: i32, _: i32| 70;
        let run = |feature: usize, seed: u32| {
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            let mut rng = BedrockRandom::new(seed);
            let ok = decor.run_feature(
                feature,
                [0, 71, 0],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            );
            assert!(ok);
            out
        };
        let Feature::Bamboo {
            stalk,
            large,
            small,
            ..
        } = decor.features[bamboo]
        else {
            unreachable!()
        };
        let out = run(bamboo, 5);
        // At x = z = 0 the hash is 0: `nextInt(8) + 5` blocks, then the leaves.
        let stalks = out.len() - 3;
        assert!((5..13).contains(&stalks));
        assert!(matches!(out[0].write, Write::Plant));
        assert!(out[..stalks]
            .iter()
            .enumerate()
            .all(|(i, a)| a.pos == [0, 71 + i as i32, 0] && a.block == stalk));
        let top = 71 + stalks as i32;
        let leaves: Vec<_> = out[stalks..].iter().map(|a| (a.pos[1], a.block)).collect();
        assert_eq!(leaves, [(top, large), (top - 1, large), (top - 2, small)]);
        let disc = run(podzol, 7);
        assert!(disc
            .iter()
            .all(|a| matches!(a.write, Write::Convert) && a.pos[1] == 70));
        assert!([5, 13, 29, 49].contains(&disc.len()));
    }

    /// The jungle edge runs its own trees, two a chunk through the selector of case 9, and its rare melons.
    #[test]
    fn jungle_edge_follows_bds() {
        let names = ["minecraft:sparse_jungle".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        assert!(decor.features.iter().any(|f| matches!(
            f,
            Feature::LegacyTrees {
                selector: Selector::JungleEdge,
                trees,
                ..
            } if trees.len() == 3
        )));
        assert!(decor
            .features
            .iter()
            .any(|f| matches!(f, Feature::Melon { .. })));
    }

    /// The windswept savanna runs its own trees, two a chunk with the selector of the savanna, and its grass.
    #[test]
    fn windswept_savanna_follows_bds() {
        let names = ["minecraft:windswept_savanna".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        assert!(decor.covers(&names[0], DecorKind::Grass));
        assert!(decor.features.iter().any(|f| matches!(
            f,
            Feature::LegacyTrees {
                count,
                selector: Selector::FourInFive,
                ..
            } if *count == 2.0
        )));
    }

    /// The grove runs its pines and spruces: three pine tries and ten tries of the spruce, one in three.
    #[test]
    fn grove_trees_follow_bds() {
        let names = ["minecraft:grove".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        let tries: Vec<i32> = decor
            .rules
            .iter()
            .filter(|r| {
                matches!(
                    decor.features[r.feature],
                    Feature::Tree(_) | Feature::Scatter { .. }
                )
            })
            .filter(|r| r.pass == 2)
            .map(|r| r.iterations.at(0, 0))
            .collect();
        assert!(tries.contains(&3) && tries.contains(&10));
    }

    /// The jungle vines walk up from y 64 and take the first face that holds them, south before east, without a
    /// draw while the column is air.
    #[test]
    fn jungle_vines_follow_bds() {
        let names = ["minecraft:jungle".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Vines));
        let vines = decor
            .features
            .iter()
            .position(|f| matches!(f, Feature::Vines { .. }))
            .unwrap();
        let top_of = |_: i32, _: i32| 60;
        let mut proxy = Proxy {
            top_of: &top_of,
            placed: HashMap::new(),
        };
        for y in 61..=80 {
            proxy.put([1, y, 0], BLOCKS.get("minecraft:jungle_log"), true);
        }
        proxy.put([0, 70, 1], BLOCKS.get("minecraft:jungle_leaves"), true);
        let mut out = Vec::new();
        let mut rng = BedrockRandom::new(7);
        decor.run_feature(
            vines,
            [0, 71, 0],
            &mut Context {
                rng: &mut rng,
                proxy: &mut proxy,
                out: &mut out,
                biome: 0,
                source_set: &mut true,
                given: &mut None,
            },
        );
        assert_eq!(rng.next_u32(), BedrockRandom::new(7).next_u32());
        let bits: Vec<_> = out
            .iter()
            .map(|a| (a.pos[1], state::get_int(a.block, "vine_direction_bits")))
            .collect();
        let expect: Vec<_> = (64..=80)
            .map(|y| (y, Some(if y == 70 { 1 } else { 8 })))
            .collect();
        assert_eq!(bits, expect);
        assert!(out.iter().all(|a| a.pos[0] == 0 && a.pos[2] == 0));
    }

    /// The swamp flower is the blue orchid, without a draw; the swamp seagrass scatter reads the height of each
    /// column it draws, and a column under the sea level takes the seagrass.
    #[test]
    fn swamp_plants_follow_bds() {
        let names = ["minecraft:swamp".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Grass));
        assert!(decor.covers(&names[0], DecorKind::Flowers));
        let find = |pred: &dyn Fn(&Feature) -> bool| decor.features.iter().position(pred).unwrap();
        let orchid = find(&|f| {
            matches!(
                f,
                Feature::LegacyFlower {
                    kind: FlowerKind::Swamp,
                    ..
                }
            )
        });
        let seagrass = find(
            &|f| matches!(f, Feature::Scatter { coords, .. } if matches!(coords[1], Coord::Heightmap)),
        );
        let top_of = |x: i32, _: i32| if x < 0 { 58 } else { 70 };
        let run = |feature: usize, seed: u32| {
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            let mut rng = BedrockRandom::new(seed);
            decor.run_feature(
                feature,
                [0, 71, 0],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            );
            out
        };
        let out = run(orchid, 0);
        assert_eq!(state::name(out[0].block), "minecraft:blue_orchid");
        let out = run(seagrass, 0);
        assert!(!out.is_empty());
        assert!(out
            .iter()
            .all(|a| a.pos[0] < 0 && a.pos[1] >= 59 && a.pos[1] <= 60));
    }

    /// The swamp chunk 52,98 of seed 4817747595384169343 grows its two BDS 1.26.70.3 trees, of six logs, at (3, 7) and
    /// (14, 7) after its ten seagrass tries on dry ground; the vines under their canopies hang five blocks at most.
    /// Under water, the seagrass goes on the ground: single at `nextFloat() >= 0.6`, tall otherwise.
    #[test]
    fn swamp_foliage_follows_bds() {
        let names = ["minecraft:swamp".to_string()];
        let decor = SurfaceDecor::load(&names);
        assert!(decor.covers(&names[0], DecorKind::Trees));
        let foliage = decor
            .features
            .iter()
            .position(|f| matches!(f, Feature::SwampFoliage { .. }))
            .expect("swamp foliage");
        let hash = fnv1_64("minecraft:swamp_surface_swamp_foliage_feature") as u32;
        let seed = rule_seed(ChunkSeeds::new(4817747595384169343).at(52, 98), hash);
        let top_of = |_: i32, _: i32| 63;
        let mut proxy = Proxy {
            top_of: &top_of,
            placed: HashMap::new(),
        };
        let mut out = Vec::new();
        assert!(decor.run_feature(
            foliage,
            [52 * 16, 64, 98 * 16],
            &mut Context {
                rng: &mut BedrockRandom::new(seed),
                proxy: &mut proxy,
                out: &mut out,
                biome: 0,
                source_set: &mut true,
                given: &mut None,
            },
        ));
        let named = |p: [i32; 3], name: &str| {
            proxy
                .placed
                .get(&p)
                .is_some_and(|b| state::name(b.block) == name)
        };
        let mut trunks: Vec<_> = (0..16)
            .flat_map(|x| (0..16).map(move |z| (x, z)))
            .filter_map(|(x, z)| {
                let (wx, wz) = (52 * 16 + x, 98 * 16 + z);
                let logs = (64..80)
                    .filter(|&y| named([wx, y, wz], "minecraft:oak_log"))
                    .count();
                (logs > 0).then_some((x, z, logs))
            })
            .collect();
        trunks.sort();
        assert_eq!(trunks, [(3, 7, 6), (14, 7, 6)]);
        let vines: Vec<_> = proxy
            .placed
            .keys()
            .filter(|&&p| {
                named(p, "minecraft:vine") && !named([p[0], p[1] + 1, p[2]], "minecraft:vine")
            })
            .map(|&p| {
                (0..)
                    .take_while(|dy| named([p[0], p[1] - dy, p[2]], "minecraft:vine"))
                    .count()
            })
            .collect();
        assert_eq!(vines.iter().max(), Some(&5));

        let seagrass = decor
            .features
            .iter()
            .position(|f| matches!(f, Feature::Seagrass { .. }))
            .expect("seagrass");
        let Feature::Seagrass { states, .. } = &decor.features[seagrass] else {
            unreachable!()
        };
        for (ground, seed) in [(59, 0..20), (70, 0..1)]
            .into_iter()
            .flat_map(|(g, s)| s.map(move |s| (g, s)))
        {
            let top_of = |_: i32, _: i32| ground;
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            let mut rng = BedrockRandom::new(seed);
            decor.run_feature(
                seagrass,
                [0, 120, 0],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            );
            let mut replay = BedrockRandom::new(seed);
            let expected: &[u32] = match ground {
                59 if replay.next_float() >= 0.6 => &states[..1],
                59 => &states[1..],
                _ => &[],
            };
            let got: Vec<u32> = (60..63)
                .filter_map(|y| proxy.placed.get(&[0, y, 0]).map(|b| b.block))
                .collect();
            assert_eq!(got, expected, "seed {seed}");
            for _ in 0..4 {
                replay.next_u32();
            }
            assert_eq!(rng.next_u32(), replay.next_u32(), "draws of seed {seed}");
        }
    }

    /// On a BDS 1.26.70.3 taiga a pine takes 3 draws (trunk, canopy height, radius) and a spruce 8: the fallen tree and
    /// vine chances, the trunk, its modifier, then the two offsets, the radius and the first ring of its canopy.
    #[test]
    fn pine_and_spruce_draw_like_bds() {
        let names = [
            "minecraft:taiga",
            "minecraft:snowy_taiga",
            "minecraft:snowy_plains",
        ]
        .map(String::from);
        let decor = SurfaceDecor::load(&names);
        for biome in &names {
            assert!(decor.covers(biome, DecorKind::Trees), "{biome}");
        }
        let find = |pine: bool| {
            decor
                .features
                .iter()
                .position(|f| match f {
                    Feature::Tree(t) => match (&t.canopy, &t.trunk) {
                        (Some(Canopy::Pine { .. }), _) => pine,
                        (
                            Some(Canopy::Spruce { .. }),
                            Trunk::Simple {
                                decoration: None, ..
                            },
                        ) => !pine,
                        _ => false,
                    },
                    _ => false,
                })
                .expect("pine and spruce")
        };
        let top_of = |_: i32, _: i32| 70;
        let draws = |feature: usize, seed: u32| {
            let mut rng = BedrockRandom::new(seed);
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            assert!(decor.run_feature(
                feature,
                [8, 71, 8],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut true,
                    given: &mut None,
                },
            ));
            let next = rng.next_u32();
            let mut fresh = BedrockRandom::new(seed);
            (0..).find(|_| fresh.next_u32() == next)
        };
        for seed in 0..10 {
            assert_eq!(draws(find(true), seed), Some(3));
            assert_eq!(draws(find(false), seed), Some(6));
        }
    }

    /// On BDS 1.26.70.3 the first oak of a flower forest chunk draws 13 times and the next ones 14: the chance of
    /// `optional_beehive_feature` finds no biome tag, and draws nothing, until a scatter has run in the pass.
    #[test]
    fn beehive_chance_waits_for_a_scatter_of_the_pass() {
        let decor = SurfaceDecor::load(&["minecraft:flower_forest".to_string()]);
        let chance = decor
            .features
            .iter()
            .position(|f| {
                matches!(
                    f,
                    Feature::Scatter {
                        chance: Some(Chance::Percent { by_biome, .. }),
                        ..
                    } if by_biome[0] == 3.0
                )
            })
            .expect("optional_beehive_feature");
        let top_of = |_: i32, _: i32| 70;
        let draws = |seed: u32, source_set: bool| {
            let mut rng = BedrockRandom::new(seed);
            let mut set = source_set;
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            let placed = decor.run_feature(
                chance,
                [8, 71, 8],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut set,
                    given: &mut None,
                },
            );
            assert!(set, "a scatter sets the block source of the pass");
            let next = rng.next_u32();
            let mut fresh = BedrockRandom::new(seed);
            (0..)
                .find(|_| fresh.next_u32() == next)
                .map(|n| (n, placed))
        };
        // Seed 1 draws a float above 3 % (no nest, no search).
        assert_eq!(draws(1, false), Some((0, false)));
        assert_eq!(draws(1, true), Some((1, false)));
    }

    #[test]
    fn beehive_hangs_under_the_first_leaves_beside_the_trunk() {
        let decor = SurfaceDecor::load(&["minecraft:plains".to_string()]);
        let search = decor
            .features
            .iter()
            .position(|f| matches!(f, Feature::Search { .. }))
            .expect("beehive_search_feature");
        let with_hive = decor
            .features
            .iter()
            .position(
                |f| matches!(f, Feature::Aggregate { features, .. } if features.contains(&search)),
            )
            .expect("oak_tree_with_beehive_feature");
        let top_of = |_: i32, _: i32| 70;
        let mut nests = 0;
        for seed in 0..20 {
            let mut rng = BedrockRandom::new(seed);
            let mut proxy = Proxy {
                top_of: &top_of,
                placed: HashMap::new(),
            };
            let mut out = Vec::new();
            let placed = decor.run_feature(
                with_hive,
                [8, 71, 8],
                &mut Context {
                    rng: &mut rng,
                    proxy: &mut proxy,
                    out: &mut out,
                    biome: 0,
                    source_set: &mut false,
                    given: &mut None,
                },
            );
            if !placed {
                continue;
            }
            let nest = out
                .iter()
                .find(|a| a.write == Write::Attached)
                .expect("a nest");
            assert_eq!(state::short_name(nest.block), "bee_nest");
            let [x, y, z] = nest.pos;
            // East, south or west of the trunk, right under the lowest leaf of its column, like the 60 nests BDS
            // 1.26.70.3 placed with `/place feature`.
            assert!([[9, 8], [8, 9], [7, 8]].contains(&[x, z]));
            let leaf = |y: i32| {
                proxy
                    .placed
                    .get(&[x, y, z])
                    .is_some_and(|b| state::short_name(b.block).ends_with("leaves"))
            };
            assert!(leaf(y + 1));
            assert!((71..=y).all(|y| !leaf(y)));
            nests += 1;
        }
        assert!(nests > 10, "{nests} trees placed");
    }

    #[test]
    fn fancy_lines_truncate_toward_zero() {
        let blocks: Vec<_> = line([0, 0, 0], [3, 1, -2]).collect();
        assert_eq!(blocks, [[0, 0, 0], [1, 0, 0], [2, 1, 0], [3, 1, -1]]);
        assert!((sin_table(16_384) - 1.0).abs() < 1e-6);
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
