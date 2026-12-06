//! Passe des biomes du Nether de BDS (`0x5163db0`, `bedrock_server` Linux 1.26.52.3) : features des forêts
//! carmin et biscornue.
//!
//! Un chunk source n'a qu'un biome pour cette passe, celui de son coin bas (`0xc9e2ed0`), et joue les règles
//! de ce biome (`feature_rules` de `definitions/` et des packs vanilla) comme la passe souterraine de
//! l'overworld ([`super::worldgen::ore_features`]) : graine de la règle tirée de celle du chunk et de
//! l'identifiant de la règle, un MT pour les positions (`x`, `z`, `y` uniformes), un second de même graine
//! pour la feature, partagé par toutes les positions. Sans contrôle du biome position par position.
//!
//! Features portées :
//!
//! - `minecraft:scatter_feature` (`0xd2fd4e0`) de `minecraft:single_block_feature` (`0xd30bc80`) :
//!   champignons, racines et pousses. Positions écrites `gaussian` dans les définitions, tirées comme
//!   `triangle` (`0xc81f230`, cas 6 : mesuré sur les racines carmin de BDS, qu'elle explique toutes), évaluées
//!   z, y puis x ; chaque bloc tire son choix pondéré (`nextInt(1)`), puis doit pouvoir être posé (sol de
//!   champignon dessous) sur de l'air ;
//! - `HugeFungusFeature` (`0xd2e7040`) : champignon géant carmin ou biscornu ;
//! - `WeepingVinesClusterFeature` (`0x4de7b20`) et la colonne de lianes (`0xce61df0`) ;
//! - `TwistingVinesClusterFeature` (`0x49c6c50`).

use std::sync::LazyLock;

use super::block_registry::BLOCKS;
use super::block_state_lookup::with_states;
use super::dimension_grid::DimArea;
use super::nether_biomes::{BASALT_DELTAS, CRIMSON_FOREST, SOULSAND_VALLEY, WARPED_FOREST};
use super::nether_terrain::HEIGHT;
use super::worldgen::bedrock_random::BedrockRandom;
use super::worldgen::ore_features::{fnv1_64, rule_seed, triangle, OreBlob};
use super::worldgen::structures::template::{self, Rotation, BLOCK_TABLE};
use crate::block::facing::Facing;
use crate::block::physics;

struct Blocks {
    netherrack: u32,
    lava: u32,
    flowing_lava: u32,
    fire: u32,
    soul_fire: u32,
    crimson_nylium: u32,
    warped_nylium: u32,
    soul_soil: u32,
    crimson_stem: u32,
    warped_stem: u32,
    nether_wart_block: u32,
    warped_wart_block: u32,
    shroomlight: u32,
    crimson_fungus: u32,
    warped_fungus: u32,
    crimson_roots: u32,
    warped_roots: u32,
    nether_sprouts: u32,
    soul_sand: u32,
    basalt: u32,
    blackstone: u32,
    magma: u32,
    brown_mushroom: u32,
    red_mushroom: u32,
    /// `weeping_vines` par âge (0 à 25).
    weeping_vines: Vec<u32>,
    /// `twisting_vines` par âge (0 à 25).
    twisting_vines: Vec<u32>,
    /// Blocs de terre de la liste `0xf70e180` (sol des champignons hors du Nether).
    dirt_like: Vec<u32>,
}

static B: LazyLock<Blocks> = LazyLock::new(|| {
    let ages = |name: &str, state: &str| -> Vec<u32> {
        let base = BLOCKS.get(name);
        (0..=25)
            .map(|age| with_states(base, &[(state, &age.to_string())]).unwrap_or(base))
            .collect()
    };
    Blocks {
        netherrack: BLOCKS.get("minecraft:netherrack"),
        lava: BLOCKS.lava,
        flowing_lava: BLOCKS.get("minecraft:flowing_lava"),
        fire: BLOCKS.get("minecraft:fire"),
        soul_fire: BLOCKS.get("minecraft:soul_fire"),
        crimson_nylium: BLOCKS.get("minecraft:crimson_nylium"),
        warped_nylium: BLOCKS.get("minecraft:warped_nylium"),
        soul_soil: BLOCKS.get("minecraft:soul_soil"),
        crimson_stem: BLOCKS.get("minecraft:crimson_stem"),
        warped_stem: BLOCKS.get("minecraft:warped_stem"),
        nether_wart_block: BLOCKS.get("minecraft:nether_wart_block"),
        warped_wart_block: BLOCKS.get("minecraft:warped_wart_block"),
        shroomlight: BLOCKS.get("minecraft:shroomlight"),
        crimson_fungus: BLOCKS.get("minecraft:crimson_fungus"),
        warped_fungus: BLOCKS.get("minecraft:warped_fungus"),
        crimson_roots: BLOCKS.get("minecraft:crimson_roots"),
        warped_roots: BLOCKS.get("minecraft:warped_roots"),
        nether_sprouts: BLOCKS.get("minecraft:nether_sprouts"),
        soul_sand: BLOCKS.get("minecraft:soul_sand"),
        basalt: BLOCKS.get("minecraft:basalt"),
        blackstone: BLOCKS.get("minecraft:blackstone"),
        magma: BLOCKS.get("minecraft:magma"),
        brown_mushroom: BLOCKS.get("minecraft:brown_mushroom"),
        red_mushroom: BLOCKS.get("minecraft:red_mushroom"),
        weeping_vines: ages("minecraft:weeping_vines", "weeping_vines_age"),
        twisting_vines: ages("minecraft:twisting_vines", "twisting_vines_age"),
        // Neuf des onze entrées de la liste, retrouvées par le hash de leur nom ; les deux autres
        // (probablement la terre et la boue) n'existent pas dans le Nether.
        dirt_like: [
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:podzol",
            "minecraft:coarse_dirt",
            "minecraft:mycelium",
            "minecraft:dirt_with_roots",
            "minecraft:moss_block",
            "minecraft:pale_moss_block",
            "minecraft:muddy_mangrove_roots",
            "minecraft:farmland",
        ]
        .iter()
        .map(|name| BLOCKS.get(name))
        .collect(),
    }
});

impl Blocks {
    /// Sol accepté sous un champignon géant : les deux nyliums, le sol des âmes, puis la liste de terres.
    fn fungus_soil(&self, block: u32) -> bool {
        block == self.crimson_nylium
            || block == self.warped_nylium
            || block == self.soul_soil
            || self.dirt_like.contains(&block)
    }

    fn is_lava(&self, block: u32) -> bool {
        block == self.lava || block == self.flowing_lava
    }

    /// Bloc qu'une feature peut recouvrir (matériau remplaçable) : air, feu, liquides et plantes basses.
    fn replaceable(&self, block: u32) -> bool {
        block == BLOCKS.air
            || block == self.fire
            || block == self.soul_fire
            || self.is_lava(block)
            || block == self.crimson_roots
            || block == self.warped_roots
            || block == self.nether_sprouts
    }

    /// Bloc solide pour les deltas et les colonnes de basalte (matériau solide de BDS) : tout sauf l'air, les
    /// liquides, le feu et les plantes que la génération du Nether pose.
    fn solid(&self, block: u32) -> bool {
        !(self.replaceable(block)
            || block == self.crimson_fungus
            || block == self.warped_fungus
            || block == self.brown_mushroom
            || block == self.red_mushroom
            || self.weeping_vines.contains(&block)
            || self.twisting_vines.contains(&block))
    }

    /// Toit d'un amas de lianes pleureuses : netherrack ou bloc de verrues du Nether.
    fn weeping_roof(&self, block: u32) -> bool {
        block == self.netherrack || block == self.nether_wart_block
    }
}

#[derive(Clone, Copy)]
enum Feature {
    /// `scatter_feature` de `iterations` blocs `block` ; `survive` : `enforce_survivability_rules`.
    Scatter {
        iterations: i32,
        block: u32,
        survive: bool,
    },
    /// `HugeFungusFeature` ; `vines` : lianes pleureuses sous le chapeau (forme carmin).
    HugeFungus {
        stem: u32,
        hat: u32,
        decor: u32,
        vines: bool,
    },
    WeepingVines,
    TwistingVines,
    /// `ore_feature` de `count` sphères : `block` à la place de `replace`.
    Ore {
        count: i32,
        block: u32,
        replace: u32,
    },
    /// `minecraft:delta_feature` (`0x499d080`) : mare de lave bordée de magma.
    Delta,
    /// `minecraft:basalt_columns_feature` (`0x4985e50`).
    BasaltColumns,
    /// `minecraft:_basalt_pillar_feature` (`0x49864b0`).
    BasaltPillar,
    /// `minecraft:nether_fossil_feature` (`NetherFossilFeature::place`, `0x49bd240`).
    NetherFossil,
}

/// Règle d'une passe : `iterations` positions, `x` et `z` dans le chunk, `y` dans `[y_min, y_max[`,
/// tirées dans l'ordre `order` (`coordinate_eval_order` ; par défaut `xzy`, cas 1 de `0xc81f400`, mesuré sur
/// les 188 tiges de champignons géants de BDS).
struct Rule {
    /// 32 bits faibles du FNV-1 64 de l'identifiant de la règle.
    hash: u32,
    iterations: i32,
    y: (i32, i32),
    order: &'static [u8; 3],
    /// `scatter_chance` : la règle ne joue que si le premier tirage du générateur des positions, modulo le
    /// dénominateur, tombe sous le numérateur (même lecture que les filons de l'Overworld).
    chance: Option<(u32, u32)>,
    /// `iterations` écrit `Math.Random(lo, hi)` : évalué par Molang après la chance, avec le générateur du chunk
    /// (`ScatterParams::initMolangParams` lui passe l'`IRandom` de la passe), arrondi par `roundf`.
    random_iterations: Option<(f32, f32)>,
    feature: Feature,
}

fn rule(id: &str, iterations: i32, y: (i32, i32), feature: Feature) -> Rule {
    Rule {
        hash: fnv1_64(id) as u32,
        iterations,
        y,
        order: b"xzy",
        chance: None,
        random_iterations: None,
        feature,
    }
}

fn scatter(iterations: i32, block: u32, survive: bool) -> Feature {
    Feature::Scatter {
        iterations,
        block,
        survive,
    }
}

/// Règles de la forêt carmin, dans l'ordre de la liste du biome.
static CRIMSON: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let b = &*B;
    vec![
        rule(
            "minecraft:crimson_feature",
            24,
            (33, 120),
            scatter(24, b.crimson_fungus, false),
        ),
        rule(
            "minecraft:crimson_roots_feature",
            80,
            (0, 120),
            scatter(64, b.crimson_roots, false),
        ),
        rule(
            "minecraft:huge_crimson_fungus_feature",
            8,
            (0, 120),
            Feature::HugeFungus {
                stem: b.crimson_stem,
                hat: b.nether_wart_block,
                decor: b.shroomlight,
                vines: true,
            },
        ),
        rule(
            "minecraft:warped_fungus_crimson_feature",
            2,
            (33, 120),
            scatter(24, b.warped_fungus, false),
        ),
        rule(
            "minecraft:weeping_vines_cluster_feature",
            10,
            (0, 124),
            Feature::WeepingVines,
        ),
    ]
});

/// Règles de la forêt biscornue, dans l'ordre de la liste du biome.
static WARPED: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let b = &*B;
    vec![
        rule(
            "minecraft:huge_warped_fungus_feature",
            8,
            (0, 120),
            Feature::HugeFungus {
                stem: b.warped_stem,
                hat: b.warped_wart_block,
                decor: b.shroomlight,
                vines: false,
            },
        ),
        rule(
            "minecraft:nether_sprouts_feature_rules",
            128,
            (0, 120),
            scatter(64, b.nether_sprouts, true),
        ),
        rule(
            "minecraft:twisting_vines_cluster_feature",
            5,
            (0, 120),
            Feature::TwistingVines,
        ),
        rule(
            "minecraft:warped_fungus_feature",
            20,
            (33, 120),
            scatter(24, b.warped_fungus, false),
        ),
        rule(
            "minecraft:warped_roots_feature",
            32,
            (0, 120),
            scatter(64, b.warped_roots, false),
        ),
        rule(
            "minecraft:crimson_fungus_warped_feature",
            1,
            (33, 120),
            scatter(24, b.crimson_fungus, false),
        ),
        rule(
            "minecraft:crimson_roots_warped_feature",
            1,
            (0, 120),
            scatter(64, b.crimson_roots, false),
        ),
    ]
});

/// Règles des deltas de basalte (`definitions/feature_rules`, ordre alphabétique).
static BASALT: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        rule(
            "minecraft:basalt_columns_feature",
            5,
            (0, 124),
            Feature::BasaltColumns,
        ),
        rule("minecraft:delta_feature", 50, (0, 124), Feature::Delta),
    ]
});

/// Règles de la vallée des âmes : la passe souterraine (filons de sable des âmes) avant la passe de
/// surface.
static SOULSAND: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let b = &*B;
    vec![
        Rule {
            order: b"zyx",
            ..rule(
                "minecraft:nether_soul_sand_underground_feature_rules",
                12,
                (0, 32),
                Feature::Ore {
                    count: 12,
                    block: b.soul_sand,
                    replace: b.netherrack,
                },
            )
        },
        Rule {
            random_iterations: Some((10.0, 20.0)),
            ..rule(
                "minecraft:basalt_pillar_feature",
                10,
                (0, 124),
                Feature::BasaltPillar,
            )
        },
        rule(
            "minecraft:crimson_roots_soul_sand_valley_feature",
            1,
            (0, 120),
            scatter(64, b.crimson_roots, false),
        ),
        // Valeurs du pack `vanilla_1.21.90` (`feature_rules`, fichier livré dans `behavior_packs/` de BDS jusqu'à
        // 1.26.10.4) : une chance sur deux et `y` dans [32, 125[, pas les valeurs de `definitions/` (deux sur six,
        // [0, 124[) ; les six fossiles de la zone de mesure de BDS 1.26.66.1 suivent le pack.
        Rule {
            chance: Some((1, 2)),
            ..rule(
                "minecraft:soulsand_valley_fossil_surface_feature",
                1,
                (32, 125),
                Feature::NetherFossil,
            )
        },
    ]
});

/// Joue la passe des biomes du chunk source `(chunk_x, chunk_z)`, de graine `chunk_seed` et de biome
/// `biome`, dans le carré de chunks `area`.
/// `chunk_random` : le générateur de la passe, réinitialisé avec la graine du chunk, que les `iterations` écrites en
/// Molang consomment.
pub fn decorate(
    area: &mut DimArea,
    chunk_x: i32,
    chunk_z: i32,
    chunk_seed: u32,
    biome: u32,
    chunk_random: &mut BedrockRandom,
) {
    let rules: &[Rule] = match biome {
        CRIMSON_FOREST => &CRIMSON,
        WARPED_FOREST => &WARPED,
        BASALT_DELTAS => &BASALT,
        SOULSAND_VALLEY => &SOULSAND,
        _ => return,
    };
    for rule in rules {
        place_rule(
            area,
            rule,
            chunk_seed,
            chunk_random,
            chunk_x * 16,
            chunk_z * 16,
        );
    }
}

/// Une règle dans le chunk source de coin `(x0, z0)` (`0xc7544e0`).
fn place_rule(
    area: &mut DimArea,
    rule: &Rule,
    chunk_seed: u32,
    chunk_random: &mut BedrockRandom,
    x0: i32,
    z0: i32,
) {
    let seed = rule_seed(chunk_seed, rule.hash);
    let mut scatter = BedrockRandom::new(seed);
    if let Some((num, den)) = rule.chance {
        if num != den && scatter.next_u32() % den >= num {
            return;
        }
    }
    let iterations = match rule.random_iterations {
        Some((lo, hi)) => (lo + (hi - lo) * chunk_random.next_float()).round() as i32,
        None => rule.iterations,
    };
    let positions: Vec<(i32, i32, i32)> = (0..iterations)
        .map(|_| {
            let (mut x, mut y, mut z) = (0, 0, 0);
            for axis in rule.order {
                match axis {
                    b'x' => x = scatter.next_int(16),
                    b'z' => z = scatter.next_int(16),
                    _ => y = rule.y.0 + scatter.next_int(rule.y.1 - rule.y.0),
                }
            }
            (x0 + x, y, z0 + z)
        })
        .collect();
    let mut r = BedrockRandom::new(seed);
    let b = &*B;
    for pos in positions {
        match rule.feature {
            Feature::Scatter {
                iterations,
                block,
                survive,
            } => scatter_blocks(area, b, &mut r, pos, iterations, block, survive),
            Feature::HugeFungus {
                stem,
                hat,
                decor,
                vines,
            } => huge_fungus(area, b, &mut r, pos, (stem, hat, decor), vines),
            Feature::WeepingVines => weeping_vines_cluster(area, b, &mut r, pos),
            Feature::TwistingVines => twisting_vines_cluster(area, b, &mut r, pos),
            Feature::Ore {
                count,
                block,
                replace,
            } => ore(area, &mut r, pos, count, block, replace),
            Feature::Delta => delta(area, b, &mut r, pos),
            Feature::BasaltColumns => basalt_columns(area, b, &mut r, pos),
            Feature::BasaltPillar => basalt_pillar(area, b, &mut r, pos),
            Feature::NetherFossil => nether_fossil(area, b, &mut r, pos),
        }
    }
}

/// `scatter_feature` des forêts : `iterations` positions autour de `pos` (z puis y puis x, ±8 en x et z,
/// ±4 en y), chacune passée à un `single_block_feature`.
fn scatter_blocks(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
    iterations: i32,
    block: u32,
    survive: bool,
) {
    for _ in 0..iterations {
        let dz = triangle(r, -8, 8);
        let dy = triangle(r, -4, 4);
        let dx = triangle(r, -8, 8);
        single_block(area, b, r, (x + dx, y + dy, z + dz), block, survive);
    }
}

/// `single_block_feature` (`0xd30bc80`) d'un bloc des forêts : le choix pondéré parmi un seul bloc tire
/// quand même `nextInt(1)` ; la règle de pose et celle de survie demandent un sol de champignon
/// dessous, puis le bloc ne remplace que l'air.
fn single_block(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
    block: u32,
    survive: bool,
) {
    r.next_int(1);
    // `enforce_survivability_rules` refait le même contrôle de sol que la règle de pose.
    let _ = survive;
    if !b.fungus_soil(area.get(x, y - 1, z)) {
        return;
    }
    if area.get(x, y, z) == BLOCKS.air {
        area.set(x, y, z, block);
    }
}

/// `HugeFungusFeature::place` (`0xd2e7040`) : hauteur `(nextInt(10) + 4)`, doublée une fois sur douze ;
/// descend (100 pas au plus) jusqu'à un sol de champignon, renonce sur de la lave ; tige pleine ou épaisse
/// (3 × 3 aux coins clairsemés, 6 %), puis chapeau de blocs de verrues avec décor (champilampe) et lianes.
fn huge_fungus(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
    (stem, hat, decor): (u32, u32, u32),
    vines: bool,
) {
    let base = r.next_int(10);
    let doubled = r.next_int(12) == 0;
    let height = (base + 4) << i32::from(doubled);
    if !(0 < y && y + height + 1 < HEIGHT) {
        return;
    }
    let mut y = y;
    let mut steps = 0;
    loop {
        if b.is_lava(area.get(x, y, z)) || b.is_lava(area.get(x, y - 1, z)) {
            return;
        }
        if b.fungus_soil(area.get(x, y - 1, z)) {
            break;
        }
        if steps == 100 {
            return;
        }
        y -= 1;
        if y <= 0 {
            return;
        }
        steps += 1;
    }

    let thick = f64::from(r.next_float()) < 0.06;
    let t = i32::from(thick);
    for dx in -t..=t {
        for dz in -t..=t {
            let corner = thick && dx.abs() == 1 && dz.abs() == 1;
            for dy in 0..height.max(1) {
                let (px, py, pz) = (x + dx, y + dy, z + dz);
                let block = area.get(px, py, pz);
                let free =
                    b.replaceable(block) || block == b.crimson_fungus || block == b.warped_fungus;
                if free && (!corner || r.next_float() < 0.1) {
                    area.set(px, py, pz, stem);
                }
            }
        }
    }

    let hat_height = (r.next_int(height / 3 + 1) + 5).min(height);
    if hat_height < 0 {
        return;
    }
    let start = height - hat_height;
    for k in start..=height {
        let r3 = r.next_int(3);
        let mut size = if k < height - r3 { 2 } else { 1 };
        if hat_height > 8 && k < start + 4 {
            size = 3;
        }
        let l = size + t;
        let py = y + k;
        for dx in -l..=l {
            for dz in -l..=l {
                let (px, pz) = (x + dx, z + dz);
                if !b.replaceable(area.get(px, py, pz)) {
                    continue;
                }
                let x_edge = dx.abs() == l;
                let z_edge = dz.abs() == l;
                let edge = x_edge || z_edge || k == height;
                if k < start + 3 {
                    // Bas du chapeau : seulement le pourtour, en gouttes sous les blocs déjà posés.
                    if !edge {
                        continue;
                    }
                    if area.get(px, py - 1, pz) == hat {
                        area.set(px, py, pz, hat);
                    } else if r.next_float() < 0.15 {
                        area.set(px, py, pz, hat);
                        if vines && r.next_int(11) == 0 {
                            hat_vines(area, b, r, (px, py, pz));
                        }
                    }
                    continue;
                }
                let roll = r.next_float();
                let (hat_chance, vine_bound) = if !edge {
                    // Intérieur : le décor d'abord.
                    if roll < 0.1 {
                        area.set(px, py, pz, decor);
                        continue;
                    }
                    if r.next_float() >= 0.2 {
                        continue;
                    }
                    (None, 10)
                } else if x_edge && z_edge {
                    (Some(0.7), 12)
                } else {
                    (Some(0.98), 14)
                };
                if let Some(chance) = hat_chance {
                    if roll >= chance {
                        if r.next_float() < 0.02 {
                            area.set(px, py, pz, decor);
                        }
                        continue;
                    }
                }
                area.set(px, py, pz, hat);
                if vines && r.next_int(vine_bound) == 0 {
                    hat_vines(area, b, r, (px, py, pz));
                }
            }
        }
    }
}

/// Lianes sous un bloc du chapeau carmin, si la case du dessous est de l'air : longueur
/// `nextInt(5)`, doublée une fois sur six, ramenée à 1 une fois sur cinq ; âges 23 et 24.
fn hat_vines(area: &mut DimArea, b: &Blocks, r: &mut BedrockRandom, (x, y, z): (i32, i32, i32)) {
    if area.get(x, y - 1, z) != BLOCKS.air {
        return;
    }
    let base = r.next_int(5);
    let doubled = r.next_int(6) == 0;
    let single = r.next_int(5) == 0;
    let length = if single {
        1
    } else {
        base << i32::from(doubled)
    };
    weeping_vines_column(area, b, r, (x, y - 1, z), length, (23, 25));
}

/// Colonne de lianes pleureuses vers le bas (`0xce61df0`) : jusqu'à `length + 1` blocs dans l'air, chacun
/// d'un âge tiré dans `[min, max[`, arrêtée au premier bloc non vide dessous.
fn weeping_vines_column(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
    length: i32,
    (min_age, max_age): (i32, i32),
) {
    let mut y = y;
    for i in 0..=length {
        if area.get(x, y, z) == BLOCKS.air {
            let age = if min_age < max_age {
                min_age + r.next_int(max_age - min_age)
            } else {
                min_age
            };
            area.set(x, y, z, b.weeping_vines[age as usize]);
            if i == length || area.get(x, y - 1, z) != BLOCKS.air {
                return;
            }
        }
        y -= 1;
    }
}

/// `WeepingVinesClusterFeature::place` (`0x4de7b20`) : sous un plafond de netherrack ou de verrues, un
/// bloc de verrues, 200 essais d'en accrocher d'autres (une seule face contre ce plafond), puis 100
/// essais de colonnes de lianes.
fn weeping_vines_cluster(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
) {
    if area.get(x, y, z) != BLOCKS.air || !b.weeping_roof(area.get(x, y + 1, z)) {
        return;
    }
    area.set(x, y, z, b.nether_wart_block);
    for _ in 0..200 {
        let dx = r.next_int(12);
        let dy = r.next_int(7);
        let dz = r.next_int(12);
        let (px, py, pz) = (x + dx - 6, y + dy - 5, z + dz - 6);
        if area.get(px, py, pz) != BLOCKS.air {
            continue;
        }
        let touching = [
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
            (-1, 0, 0),
            (1, 0, 0),
        ]
        .iter()
        .filter(|(ox, oy, oz)| b.weeping_roof(area.get(px + ox, py + oy, pz + oz)))
        .count();
        if touching == 1 {
            area.set(px, py, pz, b.nether_wart_block);
        }
    }
    for _ in 0..100 {
        let dx = r.next_int(16);
        let dy = r.next_int(9);
        let dz = r.next_int(16);
        let (px, py, pz) = (x - 8 + dx, y - 8 + dy, z - 8 + dz);
        if area.get(px, py, pz) != BLOCKS.air || !b.weeping_roof(area.get(px, py + 1, pz)) {
            continue;
        }
        let length = vine_length(r);
        weeping_vines_column(area, b, r, (px, py, pz), length, (17, 25));
    }
}

/// Longueur d'une colonne de lianes d'amas : `nextInt(7) + 1`, doublée une fois sur six, ramenée à 1 une
/// fois sur cinq.
fn vine_length(r: &mut BedrockRandom) -> i32 {
    let base = r.next_int(7) + 1;
    let doubled = r.next_int(6) == 0;
    let single = r.next_int(5) == 0;
    if single {
        1
    } else {
        base << i32::from(doubled)
    }
}

/// `TwistingVinesClusterFeature::place` (`0x49c6c50`) : 100 essais autour de `pos` (x et z décalés de
/// `a % 10 - b % 10 - 5` en tirages bruts, y de `nextInt(5) - 4`) ; sur de la netherrack, du nylium ou des
/// verrues biscornus, une colonne de lianes vers le haut, chaque bloc d'âge `nextInt(25)`.
fn twisting_vines_cluster(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
) {
    for _ in 0..100 {
        let a = r.next_u32();
        let c = r.next_u32();
        let dx = (a % 10) as i32 - (c % 10) as i32;
        let a = r.next_u32();
        let c = r.next_u32();
        let dz = (a % 10) as i32 - (c % 10) as i32;
        let dy = r.next_int(5);
        let (px, mut py, pz) = (x + dx - 5, y + dy - 4, z + dz - 5);
        if area.get(px, py, pz) != BLOCKS.air {
            continue;
        }
        let below = area.get(px, py - 1, pz);
        if below != b.netherrack && below != b.warped_nylium && below != b.warped_wart_block {
            continue;
        }
        let length = vine_length(r);
        for i in 0..=length {
            if area.get(px, py, pz) == BLOCKS.air {
                let age = r.next_int(25);
                area.set(px, py, pz, b.twisting_vines[age as usize]);
                if i == length || area.get(px, py + 1, pz) != BLOCKS.air {
                    break;
                }
            }
            py += 1;
        }
    }
}

/// `OreFeature::place` d'une règle : le filon tiré depuis `pos` remplace les blocs `replace`.
fn ore(
    area: &mut DimArea,
    r: &mut BedrockRandom,
    pos: (i32, i32, i32),
    count: i32,
    block: u32,
    replace: u32,
) {
    let Some(blob) = OreBlob::new(r, count, pos, (0, HEIGHT - 1)) else {
        return;
    };
    for x in blob.x0..=blob.x1 {
        for z in blob.z0..=blob.z1 {
            for y in blob.y0..=blob.y1 {
                if blob.contains(x, y, z) && area.get(x, y, z) == replace {
                    area.set(x, y, z, block);
                }
            }
        }
    }
}

/// `DeltaFeature::place` (`0x499d080`) : depuis `pos`, monte (départ solide) ou descend jusqu'à une case
/// d'air posée sur un bloc solide qui n'est ni du bedrock ni de la lave. Bordure de magma si
/// `nextFloat() < 0,9` et si les deux décalages `nextInt(3)` qui suivent sont non nuls ; demi-tailles
/// `nextInt(4) + 3` en x puis en z ; parcours x puis z du losange : chaque case dégagée (pas de lave, air
/// au-dessus, autre chose que de l'air dessous et sur les quatre côtés) reçoit le magma, puis la case
/// décalée, si elle est dégagée, la lave.
fn delta(area: &mut DimArea, b: &Blocks, r: &mut BedrockRandom, (x, y, z): (i32, i32, i32)) {
    let step = if b.solid(area.get(x, y, z)) { 1 } else { -1 };
    let mut y = y;
    if y <= 1 {
        return;
    }
    loop {
        if y >= HEIGHT {
            return;
        }
        let below = area.get(x, y - 1, z);
        if area.get(x, y, z) == BLOCKS.air
            && below != BLOCKS.bedrock
            && b.solid(below)
            && below != b.lava
        {
            break;
        }
        y += step;
        if y < 2 {
            return;
        }
    }
    let rim_roll = r.next_float() < 0.9;
    let (rim_x, rim_z) = if rim_roll {
        (r.next_int(3), r.next_int(3))
    } else {
        (0, 0)
    };
    let rim = rim_roll && rim_x != 0 && rim_z != 0;
    let size_x = r.next_int(4) + 3;
    let size_z = r.next_int(4) + 3;
    let max = size_x.max(size_z);
    let clear = |area: &DimArea, px: i32, pz: i32| {
        area.get(px, y, pz) != b.lava
            && area.get(px, y + 1, pz) == BLOCKS.air
            && [(0, -1, 0), (0, 0, -1), (0, 0, 1), (1, 0, 0), (-1, 0, 0)]
                .iter()
                .all(|(ox, oy, oz)| area.get(px + ox, y + oy, pz + oz) != BLOCKS.air)
    };
    for dx in -size_x..=size_x {
        for dz in -size_z..=size_z {
            if dx.abs() + dz.abs() > max {
                continue;
            }
            let (px, pz) = (x + dx, z + dz);
            if !clear(area, px, pz) {
                continue;
            }
            if rim {
                area.set(px, y, pz, b.magma);
            }
            let (qx, qz) = (px + rim_x, pz + rim_z);
            if clear(area, qx, qz) {
                area.set(qx, y, qz, b.lava);
            }
        }
    }
}

/// `BasaltColumnsFeature::place` (`0x4985e50`) : depuis `pos`, descend jusqu'à une case non solide sur un
/// bloc solide. Colonnes larges (`nextFloat() >= 0,3` : portée 2, hauteur `nextInt(6) + 5`) ou étroites
/// (portée 1, hauteur `nextInt(4) + 1`) ; puis 50 essais à ±5 ou 15 à ±8 (`nextFloat() < 0,9`). Un essai à la
/// distance `d` (de Manhattan) de `pos`, si `d` est plus petit que la hauteur, tire un rayon
/// `nextInt(portée) + portée` et parcourt le carré : la première case dont la recherche (vers le haut depuis
/// un bloc solide, vers le bas sinon, autant de pas que sa distance au centre de l'essai) trouve une case non
/// solide posée sur du basalte ou de la blackstone reçoit une colonne de basalte, arrêtée au bedrock, et
/// l'essai s'arrête là, comme dans BDS.
fn basalt_columns(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
) {
    let mut y = y;
    loop {
        if y <= 0 || y >= HEIGHT {
            return;
        }
        if !b.solid(area.get(x, y, z)) && b.solid(area.get(x, y - 1, z)) {
            break;
        }
        y -= 1;
    }
    let wide = r.next_float() >= 0.3;
    let reach = 1 + i32::from(wide);
    let height = r.next_int(if wide { 6 } else { 4 }) + if wide { 5 } else { 1 };
    let (count, range, offset) = if r.next_float() < 0.9 {
        (50, 11, -5)
    } else {
        (15, 17, -8)
    };
    for _ in 0..count {
        let cx = x + offset + r.next_int(range);
        let cz = z + offset + r.next_int(range);
        let distance = (cx - x).abs() + (cz - z).abs();
        let left = height - distance;
        if left == 0 || distance > height {
            continue;
        }
        let radius = r.next_int(reach) + reach;
        'square: for ox in -radius..=radius {
            for oz in -radius..=radius {
                let (px, pz) = (cx + ox, cz + oz);
                let d = ox.abs() + oz.abs();
                let step = if b.solid(area.get(px, y, pz)) { 1 } else { -1 };
                let mut py = y;
                let mut budget = d;
                while py > 0 && py < HEIGHT && budget >= 1 {
                    if !b.solid(area.get(px, py, pz)) && b.solid(area.get(px, py - 1, pz)) {
                        let below = area.get(px, py - 1, pz);
                        if below != b.basalt && below != b.blackstone {
                            break;
                        }
                        let mut k = left - d / 2;
                        while k >= 0 && py < HEIGHT && area.get(px, py, pz) != BLOCKS.bedrock {
                            area.set(px, py, pz, b.basalt);
                            py += 1;
                            k -= 1;
                        }
                        break 'square;
                    }
                    py += step;
                    budget -= 1;
                }
            }
        }
    }
}

/// `BasaltPillarFeature` de BDS (`0x49864b0`), lue dans le binaire Linux 1.26.52.3, différente de celle de
/// Java : l'essai part d'une case d'air sous un plafond de netherrack, de sable ou de sol des âmes. Quatre
/// chances (une par côté : x - 1, x + 1, z - 1, z + 1) sont tirées, puis la colonne descend tant que la case est
/// de l'air, en posant le basalte et, de chaque côté, un bloc accroché (case d'air sous un bloc) avec la
/// chance `0,87 + 0,08 × tirage`. Au sol, les quatre voisins du bas de la colonne reçoivent un basalte au-dessus
/// d'eux s'ils ne sont pas de l'air, puis un disque de 7 × 7 : une case est retenue si `nextInt(10)` n'est pas
/// sous `|dx × dz|`, et descend d'au plus trois cases pour se poser sur un bloc. Avant chaque pas de la colonne,
/// BDS tire un flottant qu'il compare à 100 : toujours vrai, mais le tirage compte.
fn basalt_pillar(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
) {
    let air = |area: &DimArea, x: i32, y: i32, z: i32| area.get(x, y, z) == BLOCKS.air;
    if !air(area, x, y, z) {
        return;
    }
    let ceiling = area.get(x, y + 1, z);
    if ceiling != b.netherrack && ceiling != b.soul_sand && ceiling != b.soul_soil {
        return;
    }
    let mut chances = [
        r.next_float(),
        r.next_float(),
        r.next_float(),
        r.next_float(),
    ];
    const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
    let mut py = y;
    r.next_float();
    if !air(area, x, py + 1, z) {
        for c in &mut chances {
            *c = *c * 0.08 + 0.87;
        }
        area.set(x, py, z, b.basalt);
        loop {
            for (i, (dx, dz)) in SIDES.iter().enumerate() {
                let f = r.next_float();
                if chances[i] > f
                    && air(area, x + dx, py, z + dz)
                    && !air(area, x + dx, py + 1, z + dz)
                {
                    area.set(x + dx, py, z + dz, b.basalt);
                }
            }
            py -= 1;
            r.next_float();
            if !air(area, x, py, z) || air(area, x, py + 1, z) {
                break;
            }
            area.set(x, py, z, b.basalt);
        }
    }
    for (dx, dz) in SIDES {
        if !air(area, x + dx, py, z + dz) {
            area.set(x + dx, py + 1, z + dz, b.basalt);
        }
    }
    for i in -3i32..=3 {
        for j in -3i32..=3 {
            let d = (i * j).abs();
            if r.next_int(10) < d {
                continue;
            }
            let (px, pz) = (x + i, z + j);
            let mut qy = py;
            for _ in 0..3 {
                if !air(area, px, qy - 1, pz) {
                    area.set(px, qy, pz, b.basalt);
                    break;
                }
                qy -= 1;
            }
        }
    }
}

/// `NetherFossilFeature::place` (`0x49bd240` de BDS 1.26.52.3 Linux). Tirages : la rotation (`nextInt(4)`, quarts
/// de tour horaires), puis le gabarit (`nextInt(14)` dans la table `nether_fossils/fossil_1` à `fossil_14`, dans
/// cet ordre). La feature descend ensuite d'un bloc à la fois depuis `y - 1` et pose le gabarit, tourné autour
/// de `pos`, un bloc au-dessus du premier niveau où les quatre coins de l'emprise ont de l'air à `y + hauteur - 1`
/// et un appui à `y`. Elle renonce au plancher du monde, quand le gabarit dépasserait le plafond, ou dès qu'un
/// coin du niveau essayé est de la lave (matériau 6, drapeau `+0x38` faux à l'enregistrement).
fn nether_fossil(
    area: &mut DimArea,
    b: &Blocks,
    r: &mut BedrockRandom,
    (x, y, z): (i32, i32, i32),
) {
    let rot = Rotation::from_quarters(r.next_int(4) as usize);
    let index = r.next_int(14) + 1;
    let Some(t) = template::get(&format!("nether_fossils/fossil_{index}")) else {
        return;
    };
    let (sx, sy, sz) = t.size;
    let corners = [(0, 0), (sx - 1, 0), (0, sz - 1), (sx - 1, sz - 1)].map(|(lx, lz)| {
        let (dx, dz) = rot.apply(lx, lz);
        (x + dx, z + dz)
    });
    // Appui : BDS demande au bloc s'il porte sur sa face du haut (`0xc6cbc50`), puis accepte la liste de
    // l'enregistrement, réduite au sable des âmes. mc-rs lit la face pleine de la table des appuis (PMMP).
    let supports =
        |block: u32| block == b.soul_sand || physics::support(block, Facing::Up).is_full();
    let mut y = y;
    loop {
        y -= 1;
        if y <= 0 || HEIGHT <= sy + 1 + y {
            return;
        }
        if corners
            .iter()
            .any(|&(cx, cz)| b.is_lava(area.get(cx, y, cz)))
        {
            return;
        }
        if corners.iter().all(|&(cx, cz)| {
            area.get(cx, y + sy - 1, cz) == BLOCKS.air && supports(area.get(cx, y, cz))
        }) {
            break;
        }
    }
    for block in &t.blocks {
        let id = BLOCK_TABLE.block(block.state, rot, false);
        if id == BLOCKS.air {
            continue;
        }
        let (lx, ly, lz) = block.pos;
        let (dx, dz) = rot.apply(lx, lz);
        area.set(x + dx, y + 1 + ly, z + dz, id);
    }
    // shortcut: le ghast desséché que la feature peut poser sur le sol des âmes de l'emprise (un `nextFloat`
    // contre 0,5, derrière des drapeaux de fonctionnalité) n'est pas posé ; les sept fossiles de la zone de
    // mesure de BDS 1.26.66.1 n'en ont aucun, à reprendre si un monde de BDS en montre un
}
