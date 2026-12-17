//! Passe souterraine de Bedrock (`underground_pass`) : minerais, granite, diorite, andésite, tuf, gravier
//! et argile des grottes luxuriantes, posés comme BDS 1.26.
//!
//! Les règles (`feature_rules` des packs vanilla de BDS) et leurs filons (`minecraft:ore_feature`) sont lus
//! dans `data/worldgen/bedrock/underground_pass.json`, produit par `scripts/dev/build_underground_pass.py`.
//! Fonctions de BDS portées (Linux 1.26.52.3, adresses ELF) :
//!
//! - décoration d'un chunk (`OverworldGeneratorMultinoise`, `0x5181650`) : les biomes du chunk sont
//!   relevés sous-chunk par sous-chunk, de bas en haut (`0xc9fcfe0`), puis chaque biome passe ses règles
//!   de la passe, dans l'ordre de sa liste (`0xc7550b0`) ;
//! - placement d'une règle (`0xc7544e0`) : graine `s ^ (h + (s << 6) + (s >> 2) + 0x9e3779b9)` sur 32 bits,
//!   `s` la graine du chunk et `h` les 32 bits faibles du FNV-1 64 de l'identifiant de la règle. Un
//!   MT19937 tire la probabilité, puis les positions (`ScatterParams`, `0xc81dab0`, `0xc81f230`) ; un second,
//!   de même graine, est passé au filon et sert à toutes ses itérations. Si le chunk a plusieurs biomes, une
//!   position n'est gardée que si le biome à cet endroit est celui qui passe ;
//! - filon (`OreFeature::place`, `0xd2f38d0`).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use serde::Deserialize;

use super::bedrock_random::{BedrockRandom, ChunkSeeds};
use super::noise_chunk::{grid_index, MAX_Y, MIN_Y};
use crate::world::block_registry::BLOCKS;

/// Sous-chunks d'une colonne de l'overworld.
pub(super) const SUB_CHUNKS: usize = ((MAX_Y - MIN_Y) / 16) as usize;

/// Biomes d'un chunk, par sous-chunk puis par cellule 4×4 de colonnes (`[sous-chunk][x / 4][z / 4]`),
/// en index de la table des biomes de mc-rs.
pub(super) type ChunkBiomes = [[[u16; 4]; 4]; SUB_CHUNKS];

#[derive(Deserialize)]
struct RawPass {
    rules: Vec<RawRule>,
}

#[derive(Deserialize)]
struct RawRule {
    id: String,
    iterations: i32,
    scatter_chance: Option<(u32, u32)>,
    coordinate_eval_order: String,
    x: (String, i32, i32),
    y: (String, i32, i32),
    z: (String, i32, i32),
    count: i32,
    discard_chance_on_air_exposure: f32,
    replace_rules: Vec<RawReplace>,
    biomes: Vec<String>,
}

#[derive(Deserialize)]
struct RawReplace {
    places_block: String,
    may_replace: Vec<String>,
}

#[derive(Clone, Copy)]
pub(super) enum Distribution {
    /// `lo + nextInt(hi - lo)`, borne haute exclue.
    Uniform,
    /// Somme de deux tirages uniformes, borne haute incluse.
    Triangle,
}

#[derive(Clone, Copy)]
pub(super) struct Coordinate {
    distribution: Distribution,
    lo: i32,
    hi: i32,
}

impl Coordinate {
    pub(super) fn parse((name, lo, hi): &(String, i32, i32)) -> Self {
        let distribution = match name.as_str() {
            "uniform" => Distribution::Uniform,
            "triangle" => Distribution::Triangle,
            other => panic!("distribution de règle souterraine non gérée : {other}"),
        };
        Self {
            distribution,
            lo: *lo,
            hi: *hi,
        }
    }

    /// Tirage d'une coordonnée (`0xc81f230`).
    pub(super) fn sample(&self, r: &mut BedrockRandom) -> i32 {
        let range = self.hi - self.lo;
        match self.distribution {
            Distribution::Uniform => {
                if range > 0 {
                    self.lo + r.next_int(range)
                } else {
                    self.lo
                }
            }
            Distribution::Triangle => triangle(r, self.lo, self.hi),
        }
    }

    /// Plus petite et plus grande valeur possibles.
    pub(super) fn span(&self) -> (i32, i32) {
        match self.distribution {
            Distribution::Uniform => (self.lo, (self.hi - 1).max(self.lo)),
            Distribution::Triangle => (self.lo, self.hi.max(self.lo)),
        }
    }
}

/// Distribution `triangle` de `ScatterParams` (`0xc81f230`, cas 6) sur `[lo, hi]`, bornes comprises :
/// `lo + nextInt(demi-étendue + 1) + nextInt(étendue - demi-étendue + 1)`. Les règles du Nether écrites
/// `gaussian` suivent la même formule (mesuré sur les racines carmin de BDS).
pub(crate) fn triangle(r: &mut BedrockRandom, lo: i32, hi: i32) -> i32 {
    let range = hi - lo;
    let half = range / 2;
    let a = if half + 1 > 0 {
        r.next_int(half + 1)
    } else {
        0
    };
    let b = if range - half + 1 > 0 {
        r.next_int(range - half + 1)
    } else {
        0
    };
    lo + a + b
}

struct ReplaceRule {
    places: u32,
    may_replace: Vec<&'static str>,
}

struct Rule {
    /// 32 bits faibles du FNV-1 64 de l'identifiant complet (`HashedString` de BDS).
    hash: u32,
    iterations: i32,
    scatter_chance: Option<(u32, u32)>,
    /// Axes dans l'ordre d'évaluation (0 = x, 1 = y, 2 = z).
    order: [usize; 3],
    coords: [Coordinate; 3],
    count: i32,
    discard: f32,
    replace: Vec<ReplaceRule>,
    /// Biome accepté, par index de la table des biomes de mc-rs.
    biomes: Vec<bool>,
    /// Décalage en blocs, depuis le coin du chunk d'origine, des blocs que la règle peut toucher.
    reach_x: (i32, i32),
    reach_z: (i32, i32),
    /// Décalage en blocs, depuis la position tirée, des blocs que peut toucher un filon (x et z).
    spread: (i32, i32),
}

impl Rule {
    /// La règle tire-t-elle au hasard l'abandon de chaque bloc qui touche l'air ?
    fn draws_per_block(&self) -> bool {
        self.discard > 0.0 && self.discard < 1.0
    }
}

/// Règles de la passe, dans l'ordre où BDS les range dans la liste de chaque biome.
pub(super) struct UndergroundPass {
    rules: Vec<Rule>,
}

/// FNV-1 64 bits (`HashedString` de Bedrock).
pub(crate) fn fnv1_64(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        h.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(b)
    })
}

/// Graine d'une règle dans un chunk (`0xc7544e0`).
pub(crate) fn rule_seed(chunk_seed: u32, rule_hash: u32) -> u32 {
    let s = chunk_seed;
    s ^ rule_hash
        .wrapping_add(s << 6)
        .wrapping_add(s >> 2)
        .wrapping_add(0x9e37_79b9)
}

impl UndergroundPass {
    /// Charge la passe ; `biome_names` est la table des biomes Java de mc-rs (`minecraft:plains`, …).
    pub(super) fn load(biome_names: &[String]) -> Self {
        let raw: RawPass = super::data::json_value("bedrock", "underground_pass")
            .and_then(|v| serde_json::from_value(v).ok())
            .expect("data/worldgen/bedrock/underground_pass.json valide");
        let rules = raw
            .rules
            .iter()
            .map(|r| {
                let order = r.coordinate_eval_order.as_bytes();
                assert_eq!(order.len(), 3, "ordre d'évaluation invalide : {}", r.id);
                let axis = |c: u8| match c {
                    b'x' => 0,
                    b'y' => 1,
                    b'z' => 2,
                    _ => panic!("ordre d'évaluation invalide : {}", r.id),
                };
                let coords = [
                    Coordinate::parse(&r.x),
                    Coordinate::parse(&r.y),
                    Coordinate::parse(&r.z),
                ];
                // Rayon maximal d'une sphère : ((sin + 1) · r · count / 16 + 1) / 2 avec sin et r ≤ 1 ;
                // les extrémités du filon sont à ±count / 8 du centre, décalé de 8 blocs.
                let half_len = r.count as f32 * 0.125;
                let radius = (r.count as f32 / 8.0 + 1.0) * 0.5;
                let spread = (
                    (8.0 - half_len - radius).floor() as i32 - 1,
                    (8.0 + half_len + radius).ceil() as i32 + 1,
                );
                let reach = |c: &Coordinate| {
                    let (lo, hi) = c.span();
                    (lo + spread.0, hi + spread.1)
                };
                Rule {
                    hash: fnv1_64(&r.id) as u32,
                    iterations: r.iterations,
                    scatter_chance: r.scatter_chance,
                    order: [axis(order[0]), axis(order[1]), axis(order[2])],
                    reach_x: reach(&coords[0]),
                    reach_z: reach(&coords[2]),
                    spread,
                    coords,
                    count: r.count,
                    discard: r.discard_chance_on_air_exposure,
                    replace: r
                        .replace_rules
                        .iter()
                        .map(|rr| ReplaceRule {
                            places: block_id(&rr.places_block),
                            may_replace: rr
                                .may_replace
                                .iter()
                                .map(|n| block_name(n, &r.id))
                                .collect(),
                        })
                        .collect(),
                    biomes: biome_names.iter().map(|n| r.biomes.contains(n)).collect(),
                }
            })
            .collect();
        Self { rules }
    }

    /// Pose dans `grid` (chunk `(cx, cz)`) les blocs de la passe venus de ce chunk et des chunks voisins dont
    /// les filons débordent jusqu'ici. `biomes_of` donne les biomes de n'importe quel chunk.
    pub(super) fn place(
        &self,
        grid: &mut [u32],
        seed: u64,
        cx: i32,
        cz: i32,
        biomes_of: &dyn Fn(i32, i32) -> Arc<ChunkBiomes>,
    ) {
        let seeds = ChunkSeeds::new(seed);
        let min_x = self.rules.iter().map(|r| r.reach_x.0).min().unwrap_or(0);
        let max_x = self.rules.iter().map(|r| r.reach_x.1).max().unwrap_or(0);
        let min_z = self.rules.iter().map(|r| r.reach_z.0).min().unwrap_or(0);
        let max_z = self.rules.iter().map(|r| r.reach_z.1).max().unwrap_or(0);
        let target = Target {
            x0: cx * 16,
            z0: cz * 16,
        };
        // shortcut: BDS décore les chunks dans l'ordre où ils se chargent et le premier filon posé garde la
        // place ; ici les chunks d'origine passent du nord-ouest au sud-est, à revoir si un ordre de
        // chargement de BDS se laisse reproduire.
        for oz in (cz * 16 - max_z).div_euclid(16)..=(cz * 16 + 15 - min_z).div_euclid(16) {
            for ox in (cx * 16 - max_x).div_euclid(16)..=(cx * 16 + 15 - min_x).div_euclid(16) {
                let reachable: Vec<bool> = self
                    .rules
                    .iter()
                    .map(|r| {
                        ox * 16 + r.reach_x.0 <= target.x0 + 15
                            && ox * 16 + r.reach_x.1 >= target.x0
                            && oz * 16 + r.reach_z.0 <= target.z0 + 15
                            && oz * 16 + r.reach_z.1 >= target.z0
                    })
                    .collect();
                if !reachable.contains(&true) {
                    continue;
                }
                let biomes = biomes_of(ox, oz);
                self.decorate(
                    grid,
                    &target,
                    seed,
                    seeds.at(ox, oz),
                    ox,
                    oz,
                    &biomes,
                    &reachable,
                );
            }
        }
    }

    /// Passe d'un chunk d'origine : ses biomes de bas en haut, puis les règles de chacun.
    #[allow(clippy::too_many_arguments)]
    fn decorate(
        &self,
        grid: &mut [u32],
        target: &Target,
        seed: u64,
        chunk_seed: u32,
        ox: i32,
        oz: i32,
        biomes: &ChunkBiomes,
        reachable: &[bool],
    ) {
        // shortcut: dans un sous-chunk, BDS suit l'ordre de la palette de biomes, ici l'ordre des cellules
        // (x puis z) ; à revoir si deux biomes nouveaux d'un même sous-chunk changent un résultat.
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
        for &biome in &unique {
            for (index, (rule, _)) in
                self.rules
                    .iter()
                    .zip(reachable)
                    .enumerate()
                    .filter(|(_, (r, &ok))| {
                        ok && r.biomes.get(biome as usize).copied().unwrap_or(false)
                    })
            {
                let check = (!single).then_some((biomes, biome));
                let plan = rule_plan(seed, rule, index, chunk_seed, ox, oz, check);
                place_rule(grid, target, rule, &plan);
            }
        }
    }
}

/// Chunk où l'on écrit.
struct Target {
    x0: i32,
    z0: i32,
}

impl Target {
    /// Index du bloc dans la grille du chunk, s'il y est.
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let (lx, lz) = (x - self.x0, z - self.z0);
        ((0..16).contains(&lx) && (0..16).contains(&lz) && (MIN_Y..MAX_Y).contains(&y))
            .then(|| grid_index(lx as usize, y, lz as usize))
    }
}

/// Tirages d'une règle dans un chunk d'origine : ils ne dépendent pas du chunk où l'on écrit, que les 25 chunks
/// voisins rejouent. Gardés, ils évitent à chacun deux générateurs neufs et le calcul des filons.
struct RulePlan {
    /// Graine des deux générateurs de la règle (positions, puis filons).
    seed: u32,
    /// Positions de départ des filons, dans l'ordre des tirages.
    positions: Vec<(i32, i32, i32)>,
    /// Filon de chaque position, quand la règle ne tire rien par bloc (sinon les tirages des blocs dépendent du
    /// terrain du chunk en cours, et les filons sont recalculés à chaque fois).
    blobs: Option<Vec<Option<OreBlob>>>,
}

/// Clé d'un plan : graine du monde, chunk d'origine, règle, biome qui passe (`u16::MAX` si le chunk n'en a
/// qu'un).
type PlanKey = (u64, i32, i32, usize, u16);

/// Plans des règles des chunks d'origine récents : une vue de distance 16 et son bord en demandent environ
/// 1 200 chunks d'origine, une quinzaine de règles chacun ; un plan pèse de quelques centaines d'octets à
/// quelques dizaines de Ko (filons du tuf et de la diorite).
static PLANS: LazyLock<Mutex<super::fifo_cache::FifoCache<PlanKey, Arc<RulePlan>>>> =
    LazyLock::new(|| Mutex::new(super::fifo_cache::FifoCache::new(8192)));

/// Plan de la règle numéro `index` dans le chunk d'origine `(ox, oz)` (`0xc7544e0`) ; `check` = biomes du chunk et
/// biome qui passe, quand le chunk en a plusieurs.
#[allow(clippy::too_many_arguments)]
fn rule_plan(
    seed: u64,
    rule: &Rule,
    index: usize,
    chunk_seed: u32,
    ox: i32,
    oz: i32,
    check: Option<(&ChunkBiomes, u16)>,
) -> Arc<RulePlan> {
    let key = (seed, ox, oz, index, check.map_or(u16::MAX, |(_, b)| b));
    if let Some(plan) = PLANS.lock().unwrap().get(&key) {
        return plan.clone();
    }
    let plan = Arc::new(new_rule_plan(rule, chunk_seed, ox, oz, check));
    PLANS.lock().unwrap().insert(key, plan.clone());
    plan
}

fn new_rule_plan(
    rule: &Rule,
    chunk_seed: u32,
    ox: i32,
    oz: i32,
    check: Option<(&ChunkBiomes, u16)>,
) -> RulePlan {
    let seed = rule_seed(chunk_seed, rule.hash);
    let mut plan = RulePlan {
        seed,
        positions: Vec::new(),
        blobs: None,
    };
    let mut scatter = BedrockRandom::new(seed);
    if let Some((num, den)) = rule.scatter_chance {
        if num != den && scatter.next_u32() % den >= num {
            return plan;
        }
    }
    if rule.iterations <= 0 {
        return plan;
    }
    plan.positions.reserve(rule.iterations as usize);
    for _ in 0..rule.iterations {
        let mut pos = [0i32; 3];
        for &axis in &rule.order {
            pos[axis] = rule.coords[axis].sample(&mut scatter);
        }
        let (px, py, pz) = (ox * 16 + pos[0], pos[1], oz * 16 + pos[2]);
        if let Some((biomes, biome)) = check {
            // shortcut: hors de la hauteur du monde, BDS lit un biome par défaut non identifié ; la position
            // est écartée ici, à revoir si des filons de diamant manquent au fond du monde.
            let inside = (MIN_Y..MAX_Y).contains(&py)
                && (0..16).contains(&pos[0])
                && (0..16).contains(&pos[2]);
            if !inside {
                continue;
            }
            let sub = ((py - MIN_Y) >> 4) as usize;
            if biomes[sub][(pos[0] >> 2) as usize][(pos[2] >> 2) as usize] != biome {
                continue;
            }
        }
        plan.positions.push((px, py, pz));
    }
    if !rule.draws_per_block() {
        // Sans tirage par bloc, le générateur des filons ne sert qu'à leur forme : tous les filons se calculent
        // d'avance, dans l'ordre.
        let mut feature = BedrockRandom::new(seed);
        plan.blobs = Some(
            plan.positions
                .iter()
                .map(|&pos| OreBlob::new(&mut feature, rule.count, pos, (MIN_Y, MAX_Y - 1)))
                .collect(),
        );
    }
    plan
}

/// Pose dans le chunk en cours les filons d'une règle d'un chunk d'origine ([`RulePlan`]).
fn place_rule(grid: &mut [u32], target: &Target, rule: &Rule, plan: &RulePlan) {
    if let Some(blobs) = &plan.blobs {
        for blob in blobs.iter().flatten() {
            place_blob(grid, target, rule, None, blob);
        }
        return;
    }
    // Le générateur du filon ne sert qu'aux filons qui suivent : après le dernier filon qui peut toucher le
    // chunk en cours, rien ne change ici.
    let touches = |&(px, _, pz): &(i32, i32, i32)| {
        px + rule.spread.0 <= target.x0 + 15
            && px + rule.spread.1 >= target.x0
            && pz + rule.spread.0 <= target.z0 + 15
            && pz + rule.spread.1 >= target.z0
    };
    let Some(last) = plan.positions.iter().rposition(touches) else {
        return;
    };
    let mut feature = BedrockRandom::new(plan.seed);
    for &pos in &plan.positions[..=last] {
        place_ore(grid, target, rule, &mut feature, pos);
    }
}

/// Table de sinus de `mce::Math` (65 536 valeurs sur un tour).
static SIN_TABLE: LazyLock<Box<[f32]>> = LazyLock::new(|| {
    (0..65_536)
        .map(|i| (f64::from(i) * std::f64::consts::TAU / 65_536.0).sin() as f32)
        .collect()
});

/// `mce::Math::sin` : l'angle converti en indice de table (`· 10430,378`).
pub(crate) fn mce_sin(a: f32) -> f32 {
    SIN_TABLE[((a * 10_430.378) as i32 & 0xffff) as usize]
}

/// `mce::Math::cos` : la même table décalée d'un quart de tour.
pub(crate) fn mce_cos(a: f32) -> f32 {
    SIN_TABLE[((a * 10_430.378 + 16_384.0) as i32 & 0xffff) as usize]
}

/// Sphère du filon : centre, rayon au carré, rayon.
#[derive(Clone, Copy)]
struct Sphere {
    x: f32,
    y: f32,
    z: f32,
    r2: f32,
    r: f32,
}

/// Bloc lu pendant la pose d'un filon : connu s'il est dans le chunk en cours.
enum Cell {
    Known(usize),
    Unknown,
}

/// Géométrie d'un filon de `OreFeature::place` (`0xd2f38d0`) : sphères le long d'un segment tiré au hasard,
/// et leur boîte. Tous les calculs en `f32`, dans l'ordre de BDS ; partagée par l'overworld et le Nether.
#[derive(Clone)]
pub(crate) struct OreBlob {
    spheres: Vec<Sphere>,
    /// Boîte des blocs à tester, coins compris (y borné à `[y_min, y_max]`).
    pub x0: i32,
    pub x1: i32,
    pub y0: i32,
    pub y1: i32,
    pub z0: i32,
    pub z1: i32,
}

impl OreBlob {
    /// Tirages consommés par [`Self::new`] : l'angle, les deux hauteurs d'extrémité, puis un par sphère.
    pub(crate) fn draws(count: i32) -> usize {
        3 + count.max(0) as usize
    }

    /// Tire le filon de `count` sphères posé depuis `(px, py, pz)` ; `None` s'il ne garde aucune sphère.
    pub(crate) fn new(
        r: &mut BedrockRandom,
        count: i32,
        (px, py, pz): (i32, i32, i32),
        (y_min, y_max): (i32, i32),
    ) -> Option<Self> {
        let countf = count as f32;
        let angle = r.next_float() * std::f32::consts::PI;
        let f = countf * 0.125;
        let dx = mce_sin(angle) * f;
        let dz = mce_cos(angle) * f;
        let x0 = dx + 8.0 + px as f32;
        let z0 = dz + 8.0 + pz as f32;
        let y0 = r.next_int(3) as f32 + -2.0 + py as f32;
        let x1 = (8.0 - dx) + px as f32;
        let z1 = pz as f32 + (8.0 - dz);
        let y1 = r.next_int(3) as f32 + -2.0 + py as f32;
        let (vx, vy, vz) = (x1 - x0, y1 - y0, z1 - z0);
        let inv = 1.0 / countf;
        let step = inv * std::f32::consts::PI;
        let mut spheres: Vec<Sphere> = Vec::with_capacity(count.max(0) as usize);
        for i in 0..count {
            let t = i as f32;
            let rr = r.next_float();
            let v = ((mce_sin(t * step) + 1.0) * rr * countf * 0.0625 + 1.0) * 0.5;
            let r2 = v * v;
            spheres.push(Sphere {
                x: inv * t * vx + x0,
                y: inv * t * vy + y0,
                z: vz * t * inv + z0,
                r2,
                r: r2.sqrt(),
            });
        }
        // Les sphères contenues dans une sphère suivante sont écartées (la réunion ne change pas).
        let kept: Vec<Sphere> = (0..spheres.len())
            .filter(|&i| {
                let a = spheres[i];
                !spheres[i + 1..].iter().any(|b| {
                    a.r <= b.r
                        && ((b.z - a.z) * (b.z - a.z)
                            + (b.x - a.x) * (b.x - a.x)
                            + (b.y - a.y) * (b.y - a.y))
                            .sqrt()
                            + a.r
                            < b.r
                })
            })
            .map(|i| spheres[i])
            .collect();
        if kept.is_empty() {
            return None;
        }
        let lo = |c: fn(&Sphere) -> f32| {
            kept.iter()
                .map(|s| (c(s) - s.r).floor() as i32)
                .min()
                .unwrap_or(0)
        };
        let hi = |c: fn(&Sphere) -> f32| {
            kept.iter()
                .map(|s| (c(s) + s.r).floor() as i32)
                .max()
                .unwrap_or(0)
        };
        Some(Self {
            x0: lo(|s| s.x),
            x1: hi(|s| s.x),
            y0: lo(|s| s.y).max(y_min),
            y1: hi(|s| s.y).min(y_max),
            z0: lo(|s| s.z),
            z1: hi(|s| s.z),
            spheres: kept,
        })
    }

    /// Le centre du bloc `(x, y, z)` est-il dans une sphère ?
    pub(crate) fn contains(&self, x: i32, y: i32, z: i32) -> bool {
        let (fx, fy, fz) = (x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5);
        self.spheres.iter().any(|s| {
            (fz - s.z) * (fz - s.z) + (fx - s.x) * (fx - s.x) + (fy - s.y) * (fy - s.y) < s.r2
        })
    }

    /// Sphères qui peuvent contenir un bloc de la colonne `(x, z)`, avec leur distance horizontale au carré
    /// (calculée comme dans [`Self::contains`]), dans `out`. Une sphère écartée ici ne contient aucun bloc de la
    /// colonne : la somme en `f32` d'un terme positif ne descend pas sous la distance horizontale.
    pub(crate) fn column(&self, x: i32, z: i32, out: &mut Vec<(f32, f32, f32)>) {
        let (fx, fz) = (x as f32 + 0.5, z as f32 + 0.5);
        out.clear();
        out.extend(self.spheres.iter().filter_map(|s| {
            let horizontal = (fz - s.z) * (fz - s.z) + (fx - s.x) * (fx - s.x);
            (horizontal < s.r2).then_some((horizontal, s.y, s.r2))
        }));
    }

    /// Le centre du bloc de hauteur `y` est-il dans une des sphères de la colonne ([`Self::column`]) ? Même
    /// résultat que [`Self::contains`] pour ce bloc.
    pub(crate) fn column_contains(column: &[(f32, f32, f32)], y: i32) -> bool {
        let fy = y as f32 + 0.5;
        column
            .iter()
            .any(|&(horizontal, sy, r2)| horizontal + (fy - sy) * (fy - sy) < r2)
    }
}

/// `OreFeature::place` (`0xd2f38d0`) dans le chunk de l'overworld en cours.
fn place_ore(
    grid: &mut [u32],
    target: &Target,
    rule: &Rule,
    r: &mut BedrockRandom,
    pos: (i32, i32, i32),
) {
    let Some(blob) = OreBlob::new(r, rule.count, pos, (MIN_Y, MAX_Y - 1)) else {
        return;
    };
    place_blob(grid, target, rule, Some(r), &blob);
}

/// Blocs d'un filon : `r` tire les abandons par bloc des règles qui en ont ([`Rule::draws_per_block`]).
fn place_blob(
    grid: &mut [u32],
    target: &Target,
    rule: &Rule,
    mut r: Option<&mut BedrockRandom>,
    blob: &OreBlob,
) {
    let (bx0, bx1, by0, by1, bz0, bz1) = (blob.x0, blob.x1, blob.y0, blob.y1, blob.z0, blob.z1);
    let touches =
        bx1 >= target.x0 && bx0 <= target.x0 + 15 && bz1 >= target.z0 && bz0 <= target.z0 + 15;
    let draws = rule.draws_per_block();
    if !touches && !draws {
        // Aucun bloc à poser ici, et les tirages restants du générateur ne dépendent pas des blocs.
        return;
    }
    // Sans tirage par bloc, les blocs hors du chunk ne changent rien : la boîte est réduite au chunk (les
    // blocs gardent l'ordre x, z, y de BDS).
    let (bx0, bx1, bz0, bz1) = if draws {
        (bx0, bx1, bz0, bz1)
    } else {
        (
            bx0.max(target.x0),
            bx1.min(target.x0 + 15),
            bz0.max(target.z0),
            bz1.min(target.z0 + 15),
        )
    };
    let mut column = Vec::new();
    for x in bx0..=bx1 {
        for z in bz0..=bz1 {
            blob.column(x, z, &mut column);
            if column.is_empty() {
                continue;
            }
            for y in by0..=by1 {
                if !OreBlob::column_contains(&column, y) {
                    continue;
                }
                let cell = match target.index(x, y, z) {
                    Some(i) => Cell::Known(i),
                    None => Cell::Unknown,
                };
                replace_block(grid, target, rule, r.as_deref_mut(), cell, (x, y, z));
            }
        }
    }
}

/// Règles de remplacement d'un bloc du filon : la première qui accepte le bloc le remplace, sauf s'il touche
/// l'air et que la probabilité d'abandon le veut.
fn replace_block(
    grid: &mut [u32],
    target: &Target,
    rule: &Rule,
    mut r: Option<&mut BedrockRandom>,
    cell: Cell,
    (x, y, z): (i32, i32, i32),
) {
    let current = match cell {
        Cell::Known(i) => Some(grid[i]),
        // shortcut: les blocs hors du chunk en cours ne sont pas connus ici ; ils comptent comme de la
        // roche que la première règle accepte (un tirage d'abandon), à revoir si l'écart des filons à
        // probabilité d'abandon (charbon, or, diamant) vient de là.
        Cell::Unknown => None,
    };
    for rep in &rule.replace {
        let accepted = match current {
            Some(b) => {
                // Les noms viennent tous de la table des types de la palette (`block_name`) : comparer les
                // adresses suffit, sans comparer les chaînes à chaque bloc du filon.
                b != rep.places
                    && BLOCKS
                        .name_for(b)
                        .is_some_and(|name| rep.may_replace.iter().any(|&m| std::ptr::eq(m, name)))
            }
            None => true,
        };
        if !accepted {
            continue;
        }
        let d = rule.discard;
        let discard = d > 0.0
            && (d >= 1.0
                || r.as_deref_mut()
                    .expect("abandon tiré par bloc sans générateur")
                    .next_float()
                    < d);
        if discard && touches_air(grid, target, x, y, z) {
            continue;
        }
        if let Cell::Known(i) = cell {
            grid[i] = rep.places;
        }
        return;
    }
}

/// Un des six voisins est-il de l'air ?
fn touches_air(grid: &[u32], target: &Target, x: i32, y: i32, z: i32) -> bool {
    // shortcut: un voisin hors du chunk en cours compte comme plein, à revoir avec l'écart en bordure de chunk.
    [
        (x, y - 1, z),
        (x, y + 1, z),
        (x, y, z - 1),
        (x, y, z + 1),
        (x - 1, y, z),
        (x + 1, y, z),
    ]
    .iter()
    .any(|&(nx, ny, nz)| {
        target
            .index(nx, ny, nz)
            .is_some_and(|i| grid[i] == BLOCKS.air)
    })
}

/// Identifiant d'exécution de l'état par défaut d'un bloc.
fn block_id(name: &str) -> u32 {
    let id = BLOCKS.get(name);
    assert!(
        id != BLOCKS.air || name == "minecraft:air",
        "bloc inconnu dans la passe souterraine : {name}"
    );
    id
}

/// Nom de bloc de la palette, sous sa forme `&'static str`.
fn block_name(name: &str, rule: &str) -> &'static str {
    BLOCKS
        .name_for(block_id(name))
        .unwrap_or_else(|| panic!("bloc inconnu dans {rule} : {name}"))
}

/// Cache des biomes par chunk (clé `(cx, cz)`), pour les chunks voisins dont les filons débordent.
type BiomeCache = (u64, HashMap<(i32, i32), Arc<ChunkBiomes>>);
static BIOME_CACHE: LazyLock<Mutex<BiomeCache>> = LazyLock::new(|| Mutex::new((0, HashMap::new())));

/// Biomes d'un chunk : lus dans le cache, sinon calculés par `compute` et gardés.
pub(super) fn cached_biomes(
    seed: u64,
    cx: i32,
    cz: i32,
    compute: impl FnOnce() -> ChunkBiomes,
) -> Arc<ChunkBiomes> {
    {
        let cache = BIOME_CACHE.lock().unwrap();
        if cache.0 == seed {
            if let Some(b) = cache.1.get(&(cx, cz)) {
                return b.clone();
            }
        }
    }
    let biomes = Arc::new(compute());
    let mut cache = BIOME_CACHE.lock().unwrap();
    if cache.0 != seed {
        cache.0 = seed;
        cache.1.clear();
    }
    // Borne mémoire : c'est un cache de calcul, pas une source de vérité.
    if cache.1.len() > 16_384 {
        cache.1.clear();
    }
    cache.1.insert((cx, cz), biomes.clone());
    biomes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La recherche par colonne donne les mêmes blocs que `contains`, et `draws` compte les tirages de `new`.
    #[test]
    fn column_search_matches_contains() {
        let mut column = Vec::new();
        for seed in 0..200u32 {
            let count = [3, 9, 17, 33, 64][seed as usize % 5];
            let mut r = BedrockRandom::new(seed);
            let mut copy = r.clone();
            let Some(blob) = OreBlob::new(&mut r, count, (0, 0, 0), (MIN_Y, MAX_Y - 1)) else {
                continue;
            };
            copy.skip(OreBlob::draws(count));
            assert_eq!(copy.next_u32(), r.next_u32(), "tirages de la forme");
            for x in blob.x0 - 1..=blob.x1 + 1 {
                for z in blob.z0 - 1..=blob.z1 + 1 {
                    blob.column(x, z, &mut column);
                    for y in blob.y0 - 1..=blob.y1 + 1 {
                        assert_eq!(
                            OreBlob::column_contains(&column, y),
                            blob.contains(x, y, z),
                            "({x}, {y}, {z}), graine {seed}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hashed_string_matches_bds() {
        // `HashedString("air")` relevé dans `OreFeature::place`.
        assert_eq!(fnv1_64("air"), 0xd8dc_c518_6baf_a55b);
    }

    #[test]
    fn pass_loads_with_known_blocks() {
        let names: Vec<String> = ["minecraft:plains", "minecraft:lush_caves"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let pass = UndergroundPass::load(&names);
        assert!(pass.rules.len() >= 20);
        // L'argile n'est posée que dans les grottes luxuriantes.
        let clay = pass
            .rules
            .iter()
            .find(|r| r.hash == fnv1_64("minecraft:lush_caves_underground_clay_ore_feature") as u32)
            .expect("règle de l'argile");
        assert_eq!(clay.biomes, vec![false, true]);
    }

    /// Premier filon de gravier du chunk (3, -2) pour la graine des relevés de BDS : graines, position et
    /// nombre de blocs comparés au modèle qui retrouve les filons de gravier de BDS.
    #[test]
    fn first_gravel_blob_matches_model() {
        let names = vec!["minecraft:plains".to_string()];
        let pass = UndergroundPass::load(&names);
        let rule = pass
            .rules
            .iter()
            .find(|r| {
                r.hash == fnv1_64("minecraft:overworld_underground_gravel_ore_feature") as u32
            })
            .expect("règle du gravier");
        let chunk_seed = ChunkSeeds::new(4_817_747_595_384_169_343).at(3, -2);
        assert_eq!(chunk_seed, 0x8407_e68a);
        let seed = rule_seed(chunk_seed, rule.hash);
        assert_eq!(seed, 0x5af5_74c1);
        let mut scatter = BedrockRandom::new(seed);
        let mut pos = [0i32; 3];
        for &axis in &rule.order {
            pos[axis] = rule.coords[axis].sample(&mut scatter);
        }
        assert_eq!((3 * 16 + pos[0], pos[1], -2 * 16 + pos[2]), (60, 303, -19));
        let mut grid = vec![BLOCKS.stone; 384 * 256];
        let target = Target { x0: 64, z0: -16 };
        place_ore(
            &mut grid,
            &target,
            rule,
            &mut BedrockRandom::new(seed),
            (60, 303, -19),
        );
        assert_eq!(grid.iter().filter(|&&b| b == BLOCKS.gravel).count(), 120);
    }

    /// Blocs de chunks entiers pour la comparaison avec BDS, lancé à la demande :
    /// `MCRS_DUMP_SEED=<graine> MCRS_DUMP_CHUNKS="cx,cz …" MCRS_DUMP_OUT=<fichier> cargo test --release
    /// -p mc-rs-server --bin mc-rs-server dump_full_chunks -- --ignored`. Le fichier commence par une ligne
    /// JSON (`{"palette": [noms], "chunks": ["cx,cz", …]}`), suivie pour chaque chunk de 384 × 16 × 16 index
    /// de palette en `u16` petit-boutiste, rangés `[y + 64][x][z]`.
    #[test]
    #[ignore]
    fn dump_full_chunks() {
        use std::io::Write;
        let seed: u64 = std::env::var("MCRS_DUMP_SEED")
            .expect("MCRS_DUMP_SEED")
            .parse()
            .unwrap();
        let chunks = std::env::var("MCRS_DUMP_CHUNKS").expect("MCRS_DUMP_CHUNKS");
        let out = std::env::var("MCRS_DUMP_OUT").expect("MCRS_DUMP_OUT");
        let mut palette: Vec<u32> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        let mut body: Vec<u8> = Vec::new();
        let start = std::time::Instant::now();
        for key in chunks.split_whitespace() {
            let (cx, cz) = key.split_once(',').unwrap();
            let (cx, cz): (i32, i32) = (cx.parse().unwrap(), cz.parse().unwrap());
            let (grid, ..) = super::super::noise_chunk::generate_chunk_grid(cx, cz, seed);
            for &b in grid.iter() {
                let i = palette.iter().position(|&p| p == b).unwrap_or_else(|| {
                    palette.push(b);
                    palette.len() - 1
                });
                body.extend_from_slice(&(i as u16).to_le_bytes());
            }
            keys.push(key.to_string());
        }
        eprintln!("{} chunks en {:?}", keys.len(), start.elapsed());
        let names: Vec<&str> = palette
            .iter()
            .map(|&b| BLOCKS.name_for(b).unwrap_or("?"))
            .collect();
        let mut file = std::fs::File::create(out).unwrap();
        let header = serde_json::json!({ "palette": names, "chunks": keys });
        writeln!(file, "{header}").unwrap();
        file.write_all(&body).unwrap();
    }

    /// Coût de la passe souterraine seule, lancé à la demande : `cargo test --release -p mc-rs-server --bin
    /// mc-rs-server time_underground_pass -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn time_underground_pass() {
        let names: Vec<String> = super::super::climate::load_overworld().names;
        let pass = UndergroundPass::load(&names);
        let biomes: Arc<ChunkBiomes> = Arc::new([[[0u16; 4]; 4]; SUB_CHUNKS]);
        let mut grid = vec![BLOCKS.stone; 384 * 256];
        let start = std::time::Instant::now();
        let n = 200;
        for i in 0..n {
            pass.place(&mut grid, 4_817_747_595_384_169_343, i, -i, &|_, _| {
                biomes.clone()
            });
        }
        eprintln!(
            "passe souterraine : {:?} par chunk",
            start.elapsed() / n as u32
        );
    }
}
