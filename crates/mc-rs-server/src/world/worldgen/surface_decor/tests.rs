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
