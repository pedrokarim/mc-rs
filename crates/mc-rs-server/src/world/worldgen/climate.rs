//! Phase B — moteur de climat multi-noise 6D.
//!
//! Porté de `Climate.ts` (deepslate), lui-même fidèle au `Climate` vanilla.
//! Espace de paramètres à 7 dimensions : 6 climat (temperature, humidity,
//! continentalness, erosion, depth, weirdness) + `offset`. Chaque biome est
//! défini par un `ParamPoint` (intervalles) ; le placement retient le biome de
//! `fittness` minimale au point cible.
//!
//! La recherche utilise un arbre spatial (`RNode`, split médian) en
//! branch-and-bound : résultat exact (identique à une recherche linéaire), mais
//! en O(log n) au lieu de O(7595) — indispensable vu le nombre d'échantillons
//! de biome par chunk.
//!
//! Le `Sampler` mappe les fonctions du router comme vanilla : humidity ←
//! `vegetation`, continentalness ← `continents`, weirdness ← `ridges`. Les
//! valeurs sont échantillonnées aux coordonnées de bloc `(qx<<2, qy<<2, qz<<2)`
//! (le climat est résolu par quart de bloc / cellule 4×4×4).

use std::sync::Arc;

use serde_json::Value;

use super::data;
use super::density::{Df, NoiseRouter};

#[inline]
fn sq(x: f64) -> f64 {
    x * x
}

/// Intervalle de paramètre climatique `[min, max]`.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub min: f64,
    pub max: f64,
}

impl Param {
    pub fn point(v: f64) -> Self {
        Param { min: v, max: v }
    }

    pub fn range(min: f64, max: f64) -> Self {
        Param { min, max }
    }

    /// Distance vanilla d'un intervalle à une valeur ponctuelle.
    #[inline]
    fn distance_to(&self, v: f64) -> f64 {
        let diff_max = v - self.max;
        let diff_min = self.min - v;
        if diff_max > 0.0 {
            diff_max
        } else {
            diff_min.max(0.0)
        }
    }
}

/// Point de définition d'un biome dans l'espace climatique 7D.
#[derive(Clone, Copy, Debug)]
pub struct ParamPoint {
    pub temperature: Param,
    pub humidity: Param,
    pub continentalness: Param,
    pub erosion: Param,
    pub depth: Param,
    pub weirdness: Param,
    pub offset: f64,
}

impl ParamPoint {
    /// Les 7 dimensions (offset en `Param` ponctuel).
    fn space(&self) -> [Param; 7] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            Param::point(self.offset),
        ]
    }
}

/// Point cible échantillonné (valeurs ponctuelles).
#[derive(Clone, Copy, Debug)]
pub struct TargetPoint {
    pub temperature: f64,
    pub humidity: f64,
    pub continentalness: f64,
    pub erosion: f64,
    pub depth: f64,
    pub weirdness: f64,
    pub offset: f64,
}

impl TargetPoint {
    #[inline]
    fn to_array(self) -> [f64; 7] {
        [
            self.temperature,
            self.humidity,
            self.continentalness,
            self.erosion,
            self.depth,
            self.weirdness,
            self.offset,
        ]
    }
}

/// Distance (au carré, métrique vanilla) d'un espace 7D à un point.
#[inline]
fn space_distance(space: &[Param; 7], v: &[f64; 7]) -> f64 {
    let mut s = 0.0;
    for i in 0..7 {
        s += sq(space[i].distance_to(v[i]));
    }
    s
}

#[inline]
fn center(space: &[Param; 7], d: usize) -> f64 {
    (space[d].min + space[d].max) * 0.5
}

fn union_space<T: Copy>(nodes: &[RNode<T>]) -> [Param; 7] {
    let mut sp = [Param {
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
    }; 7];
    for n in nodes {
        let ns = n.space();
        for i in 0..7 {
            sp[i].min = sp[i].min.min(ns[i].min);
            sp[i].max = sp[i].max.max(ns[i].max);
        }
    }
    sp
}

/// Enfants d'un nœud au plus : feuilles d'un petit groupe, ou deux sous-arbres.
const MAX_CHILDREN: usize = 6;

/// Nœud d'un arbre de recherche spatial (équiv. `RTree` vanilla, mais split
/// médian sur la dimension la plus large). La recherche branch-and-bound donne
/// exactement le même résultat que la recherche linéaire (borne inférieure
/// admissible : la distance à la boîte englobante ≤ distance à tout point dedans).
enum RNode<T: Copy> {
    Leaf {
        space: [Param; 7],
        value: T,
        /// Place de la feuille dans `BiomeParameters::leaves`.
        leaf: usize,
    },
    Sub {
        space: [Param; 7],
        children: Vec<RNode<T>>,
    },
}

impl<T: Copy> RNode<T> {
    #[inline]
    fn space(&self) -> &[Param; 7] {
        match self {
            RNode::Leaf { space, .. } | RNode::Sub { space, .. } => space,
        }
    }

    fn build(mut nodes: Vec<RNode<T>>) -> RNode<T> {
        if nodes.len() <= MAX_CHILDREN {
            let space = union_space(&nodes);
            return RNode::Sub {
                space,
                children: nodes,
            };
        }
        // Dimension de plus grand étalement des centres.
        let mut best_dim = 0;
        let mut best_spread = f64::NEG_INFINITY;
        for d in 0..7 {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for n in &nodes {
                let c = center(n.space(), d);
                lo = lo.min(c);
                hi = hi.max(c);
            }
            if hi - lo > best_spread {
                best_spread = hi - lo;
                best_dim = d;
            }
        }
        nodes.sort_by(|a, b| {
            center(a.space(), best_dim)
                .partial_cmp(&center(b.space(), best_dim))
                .unwrap()
        });
        let right = nodes.split_off(nodes.len() / 2);
        let children = vec![RNode::build(nodes), RNode::build(right)];
        let space = union_space(&children);
        RNode::Sub { space, children }
    }

    /// Visite le nœud, à la distance `d` (< `best.distance`, ≤ `best.bound`) du point.
    fn visit(&self, d: f64, v: &[f64; 7], best: &mut Best<T>) {
        match self {
            RNode::Leaf { value, leaf, .. } => {
                best.distance = d;
                best.value = *value;
                best.leaf = *leaf;
            }
            RNode::Sub { children, .. } => {
                // Visite les enfants du plus proche au plus lointain (élagage). Tri par insertion, stable comme
                // `sort_by` : à distance égale, l'ordre de construction, donc le même biome. Sans allocation, la
                // recherche est appelée des centaines de fois par chunk.
                let mut order = [(0.0f64, 0usize); MAX_CHILDREN];
                for (i, c) in children.iter().enumerate() {
                    let entry = (space_distance(c.space(), v), i);
                    let mut j = i;
                    while j > 0 && order[j - 1].0 > entry.0 {
                        order[j] = order[j - 1];
                        j -= 1;
                    }
                    order[j] = entry;
                }
                for &(lb, i) in &order[..children.len()] {
                    if lb >= best.distance || lb > best.bound {
                        break;
                    }
                    children[i].visit(lb, v, best);
                }
            }
        }
    }
}

/// Meilleure feuille trouvée pendant une recherche.
struct Best<T> {
    distance: f64,
    value: T,
    leaf: usize,
    /// Distance du point à la feuille trouvée par la recherche précédente : la feuille cherchée en est au plus
    /// à cette distance, un sous-arbre plus lointain est écarté.
    bound: f64,
}

thread_local! {
    /// Arbre (adresse) et feuille de la dernière recherche du thread. Deux points voisins tombent souvent sur
    /// la même feuille : sa distance borne la recherche suivante (`lastResult` de `Climate.RTree` vanilla).
    static LAST_LEAF: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, usize::MAX)) };
}

/// Liste de paramètres biome → identifiant, indexée par un arbre spatial.
pub struct BiomeParameters<T: Copy> {
    root: RNode<T>,
    first: T,
    /// Espace de chaque feuille, par `leaf`.
    leaves: Vec<[Param; 7]>,
}

impl<T: Copy> BiomeParameters<T> {
    pub fn new(entries: Vec<(ParamPoint, T)>) -> Self {
        assert!(
            !entries.is_empty(),
            "au moins un biome requis dans la param list"
        );
        let first = entries[0].1;
        let spaces: Vec<[Param; 7]> = entries.iter().map(|(p, _)| p.space()).collect();
        let leaves: Vec<RNode<T>> = entries
            .into_iter()
            .enumerate()
            .map(|(leaf, (p, value))| RNode::Leaf {
                space: p.space(),
                value,
                leaf,
            })
            .collect();
        BiomeParameters {
            root: RNode::build(leaves),
            first,
            leaves: spaces,
        }
    }

    /// Biome de `fittness` minimale au point cible (recherche exacte). La borne tirée de la recherche
    /// précédente n'écarte que des sous-arbres strictement plus lointains que le minimum : le résultat, à
    /// distance égale le premier dans l'ordre de visite, ne change pas.
    pub fn find(&self, t: &TargetPoint) -> T {
        let v = t.to_array();
        let tree = self as *const Self as usize;
        let (last_tree, last_leaf) = LAST_LEAF.get();
        // Toute feuille de l'arbre donne une borne juste, même si l'adresse a servi à un autre arbre avant.
        let bound = match self.leaves.get(last_leaf) {
            Some(space) if last_tree == tree => space_distance(space, &v),
            _ => f64::INFINITY,
        };
        let mut best = Best {
            distance: f64::MAX,
            value: self.first,
            leaf: usize::MAX,
            bound,
        };
        let d = space_distance(self.root.space(), &v);
        if d < best.distance && d <= best.bound {
            self.root.visit(d, &v, &mut best);
        }
        if best.leaf != usize::MAX {
            LAST_LEAF.set((tree, best.leaf));
        }
        best.value
    }
}

/// Param list overworld chargé : points de paramètres → index de biome, la
/// table des noms de biomes Java (`minecraft:plains`, …) et l'ID de biome
/// Bedrock correspondant (mapping autoritaire Geyser, validé vs `biomes.json`).
pub struct OverworldBiomes {
    pub params: BiomeParameters<u16>,
    pub names: Vec<String>,
    pub bedrock_ids: Vec<u32>,
}

fn read_param(v: &Value) -> Param {
    match v {
        Value::Number(n) => Param::point(n.as_f64().unwrap()),
        Value::Array(a) => Param::range(a[0].as_f64().unwrap(), a[1].as_f64().unwrap()),
        other => panic!("paramètre climat invalide: {other}"),
    }
}

/// Charge le param list multi-noise overworld résolu et vendoré
/// (`data/worldgen/biome_parameters/overworld.json`) : rapport `biome_parameters` du générateur de données du
/// serveur Java 26.4 (`--reports`), sorti le même jour que BDS 1.26.70.3 et qui place les mêmes biomes
/// (`dappled_forest`, `sulfur_caves`, `ice_caves`).
pub fn load_overworld() -> OverworldBiomes {
    load_biomes("overworld")
}

/// Charge un param list multi-noise vendoré (`biome_parameters/<id>.json`) — même
/// structure que l'overworld, réutilisable pour le Nether (`id = "nether"`).
pub fn load_biomes(id: &str) -> OverworldBiomes {
    let json = data::biome_parameters_json(id).unwrap_or_else(|| panic!("param list {id} vendoré"));
    let arr: Value = serde_json::from_str(json).expect("param list JSON valide");
    let arr = arr.as_array().expect("param list = tableau");

    let mut names: Vec<String> = Vec::new();
    let mut entries: Vec<(ParamPoint, u16)> = Vec::with_capacity(arr.len());
    for e in arr {
        let name = e["biome"].as_str().expect("biome name");
        let idx = match names.iter().position(|n| n == name) {
            Some(i) => i as u16,
            None => {
                names.push(name.to_string());
                (names.len() - 1) as u16
            }
        };
        let p = &e["parameters"];
        entries.push((
            ParamPoint {
                temperature: read_param(&p["temperature"]),
                humidity: read_param(&p["humidity"]),
                continentalness: read_param(&p["continentalness"]),
                erosion: read_param(&p["erosion"]),
                depth: read_param(&p["depth"]),
                weirdness: read_param(&p["weirdness"]),
                offset: p["offset"].as_f64().unwrap_or(0.0),
            },
            idx,
        ));
    }

    // Mapping nom Java → ID Bedrock (Geyser, validé vs biomes.json).
    let map_json =
        data::biome_parameters_json("java_to_bedrock").expect("mapping java_to_bedrock vendoré");
    let map: Value = serde_json::from_str(map_json).expect("mapping JSON valide");
    let bedrock_ids: Vec<u32> = names
        .iter()
        .map(|n| {
            map[n]
                .as_u64()
                .unwrap_or_else(|| panic!("biome sans ID Bedrock: {n}")) as u32
        })
        .collect();

    OverworldBiomes {
        params: BiomeParameters::new(entries),
        names,
        bedrock_ids,
    }
}

/// Échantillonneur climatique : les 6 fonctions de densité du router.
pub struct ClimateSampler {
    temperature: Arc<Df>,
    humidity: Arc<Df>,
    continentalness: Arc<Df>,
    erosion: Arc<Df>,
    depth: Arc<Df>,
    weirdness: Arc<Df>,
}

impl ClimateSampler {
    pub fn from_router(r: &NoiseRouter) -> Self {
        ClimateSampler {
            temperature: r.temperature.clone(),
            humidity: r.vegetation.clone(),
            continentalness: r.continents.clone(),
            erosion: r.erosion.clone(),
            depth: r.depth.clone(),
            weirdness: r.ridges.clone(),
        }
    }

    /// Échantillonne le climat à une position en quarts de bloc (cellule 4×4×4).
    pub fn sample(&self, qx: i32, qy: i32, qz: i32) -> TargetPoint {
        let (bx, by, bz) = (qx << 2, qy << 2, qz << 2);
        TargetPoint {
            temperature: self.temperature.compute(bx, by, bz),
            humidity: self.humidity.compute(bx, by, bz),
            continentalness: self.continentalness.compute(bx, by, bz),
            erosion: self.erosion.compute(bx, by, bz),
            depth: self.depth.compute(bx, by, bz),
            weirdness: self.weirdness.compute(bx, by, bz),
            offset: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::density;

    /// Recherche d'avant (enfants triés par `sort_by` dans un `Vec`), pour comparer.
    fn sorted_search<T: Copy>(node: &RNode<T>, v: &[f64; 7], best: &mut f64, best_val: &mut T) {
        let d = space_distance(node.space(), v);
        if d >= *best {
            return;
        }
        match node {
            RNode::Leaf { value, .. } => {
                *best = d;
                *best_val = *value;
            }
            RNode::Sub { children, .. } => {
                let mut order: Vec<(f64, &RNode<T>)> = children
                    .iter()
                    .map(|c| (space_distance(c.space(), v), c))
                    .collect();
                order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                for (lb, c) in order {
                    if lb >= *best {
                        break;
                    }
                    sorted_search(c, v, best, best_val);
                }
            }
        }
    }

    /// La recherche sans allocation rend le même biome que la recherche d'avant, sur des points tirés au hasard
    /// et sur des points de la grille (égalités de distance).
    #[test]
    fn find_matches_sorted_search() {
        let biomes = load_overworld();
        let mut rng = crate::world::worldgen::bedrock_random::BedrockRandom::new(7);
        let mut value = |grid: bool| {
            let x = rng.next_float() as f64 * 4.0 - 2.0;
            if grid {
                (x * 4.0).round() / 4.0
            } else {
                x
            }
        };
        for i in 0..200_000 {
            let grid = i % 2 == 0;
            let t = TargetPoint {
                temperature: value(grid),
                humidity: value(grid),
                continentalness: value(grid),
                erosion: value(grid),
                depth: value(grid),
                weirdness: value(grid),
                offset: 0.0,
            };
            let mut best = f64::MAX;
            let mut expected = biomes.params.first;
            sorted_search(&biomes.params.root, &t.to_array(), &mut best, &mut expected);
            assert_eq!(biomes.params.find(&t), expected, "{t:?}");
        }
    }

    #[test]
    fn find_picks_nearest() {
        let cold = ParamPoint {
            temperature: Param::point(-0.9),
            humidity: Param::point(0.0),
            continentalness: Param::point(0.0),
            erosion: Param::point(0.0),
            depth: Param::point(0.0),
            weirdness: Param::point(0.0),
            offset: 0.0,
        };
        let warm = ParamPoint {
            temperature: Param::point(0.9),
            ..cold
        };
        let params = BiomeParameters::new(vec![(cold, 1u32), (warm, 2u32)]);

        let hot_target = TargetPoint {
            temperature: 0.8,
            humidity: 0.0,
            continentalness: 0.0,
            erosion: 0.0,
            depth: 0.0,
            weirdness: 0.0,
            offset: 0.0,
        };
        assert_eq!(params.find(&hot_target), 2);

        let cold_target = TargetPoint {
            temperature: -0.7,
            ..hot_target
        };
        assert_eq!(params.find(&cold_target), 1);
    }

    #[test]
    fn loads_overworld_param_list() {
        let ow = load_overworld();
        // Java 26.4 : 57 biomes distincts, 7595 points de paramètres.
        assert_eq!(ow.names.len(), 57, "nombre de biomes inattendu");
        // find renvoie un index valide pour une cible donnée.
        let target = TargetPoint {
            temperature: 0.0,
            humidity: 0.0,
            continentalness: 0.3,
            erosion: 0.0,
            depth: 0.0,
            weirdness: 0.0,
            offset: 0.0,
        };
        let idx = ow.params.find(&target);
        assert!((idx as usize) < ow.names.len());
        assert!(ow.names[idx as usize].starts_with("minecraft:"));
    }

    #[test]
    fn produces_varied_biomes_over_area() {
        let router = density::build_overworld(42);
        let sampler = ClimateSampler::from_router(&router);
        let ow = load_overworld();
        let mut seen = std::collections::HashSet::new();
        // Grille large de cellules climat (quart de bloc), surface ~y64.
        for qx in (-200i32..=200).step_by(20) {
            for qz in (-200i32..=200).step_by(20) {
                let t = sampler.sample(qx, 16, qz);
                let idx = ow.params.find(&t);
                seen.insert(ow.bedrock_ids[idx as usize]);
            }
        }
        assert!(
            seen.len() >= 3,
            "trop peu de biomes distincts sur la zone: {}",
            seen.len()
        );
    }

    #[test]
    fn sampler_returns_finite_values() {
        let router = density::build_overworld(42);
        let sampler = ClimateSampler::from_router(&router);
        // Quelques cellules réparties.
        for &(qx, qy, qz) in &[(0, 16, 0), (10, 20, -5), (-30, 8, 30)] {
            let t = sampler.sample(qx, qy, qz);
            for v in [
                t.temperature,
                t.humidity,
                t.continentalness,
                t.erosion,
                t.depth,
                t.weirdness,
            ] {
                assert!(v.is_finite(), "valeur climat non finie: {v}");
                assert!((-10.0..=10.0).contains(&v), "valeur climat aberrante: {v}");
            }
        }
    }

    /// Climat de la seed 4817747595384169343 comparé à deepslate 0.26.0 (algorithme Java, mêmes données
    /// `data/worldgen`, `scripts/dev/deepslate_biomes.mjs`), qui retrouve 97 % des colonnes de biomes envoyées
    /// par BDS 1.26.52.3 pour cette seed (`.reference/bds/comparisons/biomes-seed-4817747595384169343/`).
    #[test]
    fn climate_matches_deepslate_reference() {
        let router = density::build_overworld(4817747595384169343);
        let s = ClimateSampler::from_router(&router);
        let cases: [((i32, i32, i32), [f64; 6]); 4] = [
            (
                (0, 64, 0),
                [
                    0.24121906954988775,
                    -0.3257770531611619,
                    0.11220765987859957,
                    0.24870194443844812,
                    0.02759755402803421,
                    -0.4756049801474585,
                ],
            ),
            (
                (100, 64, 200),
                [
                    0.20013969009778537,
                    -0.0799287864769489,
                    0.28501585524340417,
                    0.2773049092858279,
                    -0.019512709230184555,
                    -0.0835534063765904,
                ],
            ),
            (
                (1000, 64, -500),
                [
                    0.360956366464493,
                    0.008406931758951706,
                    0.08395525626902946,
                    0.014747025131320592,
                    0.17820872366428375,
                    -0.5145413846705459,
                ],
            ),
            (
                (-3000, 0, 7000),
                [
                    -0.1825570012899824,
                    0.011949172124735915,
                    -0.2256034733646918,
                    -0.039680549860187625,
                    0.3762499764561653,
                    0.22583658604487805,
                ],
            ),
        ];
        // Tolérance : `depth` passe par les splines, calculées en f32 comme vanilla (`spline.rs`) ; deepslate
        // n'arrondit pas aux mêmes endroits, d'où des écarts de l'ordre de 1e-8 (précision du f32).
        for ((x, y, z), want) in cases {
            let got = [
                &s.temperature,
                &s.humidity,
                &s.continentalness,
                &s.erosion,
                &s.depth,
                &s.weirdness,
            ]
            .map(|f| f.compute(x, y, z));
            for (i, (g, w)) in got.iter().zip(want).enumerate() {
                assert!(
                    (g - w).abs() < 1e-7,
                    "({x}, {y}, {z}) dimension {i} : {g} au lieu de {w}"
                );
            }
        }
    }
}
