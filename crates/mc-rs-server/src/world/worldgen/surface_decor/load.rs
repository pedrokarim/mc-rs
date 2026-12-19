//! Loading of the surface rules: the JSON of `data/worldgen/bedrock/surface_decor.json` as serde reads it, then
//! turned into the rules and features the placement runs.

use std::collections::HashMap;

use serde::Deserialize;

use super::*;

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

impl SurfaceDecor {
    /// Loads the rules; `biome_names` is the Java biome table of mc-rs (`minecraft:plains`, …).
    pub(in super::super) fn load(biome_names: &[String]) -> Self {
        let raw: RawDecor = super::super::data::json_value("bedrock", "surface_decor")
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
}
