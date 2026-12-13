//! Interpréteur de density functions vanilla 1.18+.
//!
//! Parse l'arbre JSON (`noise_router.final_density` + `density_function/*`),
//! instancie les bruits seedés comme `RandomState` vanilla (deriver positionnel
//! + `fromHashOf`), et l'évalue en chaque point. Densité > 0 = solide.
//!
//! Le blending inter-chunks est simplifié (monde neuf) : `blend_alpha`→1,
//! `blend_offset`→0, `blend_density`→identité. `cache_all_in_cell` est transparent. Un nœud
//! `interpolated` est évalué directement, sauf dans [`Df::compute_in_cell`] : il y rend la valeur
//! interpolée entre les coins de sa cellule par l'échantillonnage du chunk (`noise_chunk.rs`), comme
//! `NoiseChunk.NoiseInterpolator` de vanilla ; le reste de l'arbre est calculé à chaque bloc.
//!
//! `flat_cache` et `cache_2d` gardent, par thread, la dernière valeur calculée en une colonne `(x, z)`, et
//! `cache_once` la dernière en un point, comme `Cache2D` et `CacheOnce` de vanilla : les bruits 2D du terrain
//! (continents, érosion, crêtes, splines de hauteur) ne sont plus recalculés pour chacune des 49 hauteurs d'une
//! colonne de coins.
//! Vanilla calcule `flat_cache` à y = 0 sur la grille des quarts ; ici, il est calculé à la première hauteur
//! demandée, ce qui revient au même pour ses arguments, qui ne dépendent pas de y.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::blended_noise::BlendedNoise;
use super::data;
use super::perlin::NormalNoise;
use super::rng::{PositionalRandomFactory, XoroshiroRandom};
use super::spline::{Spline, SplinePoint, SplineValue};

/// Prochaine case libre des caches de `Df::Cache` (une par nœud, tous routeurs confondus).
static NEXT_CACHE_SLOT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Position et valeur gardées par case ; `None` tant que la case n'a rien calculé sur ce thread.
type CacheEntry = Option<((i32, i32, i32), f64)>;

thread_local! {
    static CACHE_SLOTS: std::cell::RefCell<Vec<CacheEntry>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn cache_get(slot: usize, key: (i32, i32, i32)) -> Option<f64> {
    CACHE_SLOTS.with(|c| match c.borrow().get(slot) {
        Some(Some((k, v))) if *k == key => Some(*v),
        _ => None,
    })
}

fn cache_put(slot: usize, key: (i32, i32, i32), value: f64) {
    CACHE_SLOTS.with(|c| {
        let mut slots = c.borrow_mut();
        if slots.len() <= slot {
            slots.resize(slot + 1, None);
        }
        slots[slot] = Some((key, value));
    });
}

#[derive(Clone, Copy)]
pub enum UnaryOp {
    Abs,
    Square,
    Cube,
    HalfNegative,
    QuarterNegative,
    Squeeze,
    /// `invert` : 1 / v (vanilla `DensityFunctions.Mapped.Type.INVERT`).
    Invert,
}

#[derive(Clone, Copy)]
pub enum Rarity {
    Type1,
    Type2,
}

impl Rarity {
    #[inline]
    fn apply(self, v: f64) -> f64 {
        match self {
            Rarity::Type1 => {
                if v < -0.5 {
                    0.75
                } else if v < 0.0 {
                    1.0
                } else if v < 0.5 {
                    1.5
                } else {
                    2.0
                }
            }
            Rarity::Type2 => {
                if v < -0.75 {
                    0.5
                } else if v < -0.5 {
                    0.75
                } else if v < 0.5 {
                    1.0
                } else if v < 0.75 {
                    2.0
                } else {
                    3.0
                }
            }
        }
    }
}

/// Arbre de density function évaluable.
pub enum Df {
    Const(f64),
    Ref(Arc<Df>),
    Noise {
        noise: Arc<NormalNoise>,
        xz_scale: f64,
        y_scale: f64,
    },
    ShiftedNoise {
        noise: Arc<NormalNoise>,
        shift_x: Arc<Df>,
        shift_y: Arc<Df>,
        shift_z: Arc<Df>,
        xz_scale: f64,
        y_scale: f64,
    },
    ShiftA(Arc<NormalNoise>),
    ShiftB(Arc<NormalNoise>),
    WeirdScaledSampler {
        input: Arc<Df>,
        noise: Arc<NormalNoise>,
        rarity: Rarity,
    },
    Blended(Arc<BlendedNoise>),
    YClampedGradient {
        from_y: f64,
        to_y: f64,
        from_value: f64,
        to_value: f64,
    },
    Add(Arc<Df>, Arc<Df>),
    Mul(Arc<Df>, Arc<Df>),
    /// `min`, avec la plus petite valeur possible du second argument : comme vanilla, il n'est pas calculé quand
    /// le premier est déjà en dessous.
    Min(Arc<Df>, Arc<Df>, f64),
    /// `max`, avec la plus grande valeur possible du second argument.
    Max(Arc<Df>, Arc<Df>, f64),
    Unary(UnaryOp, Arc<Df>),
    Clamp {
        input: Arc<Df>,
        min: f64,
        max: f64,
    },
    RangeChoice {
        input: Arc<Df>,
        min_inclusive: f64,
        max_exclusive: f64,
        when_in_range: Arc<Df>,
        when_out_of_range: Arc<Df>,
    },
    Spline(Arc<Spline>),
    /// `cache_all_in_cell` : transparent (l'argument est évalué directement).
    Marker(Arc<Df>),
    /// `interpolated` : valeur numéro `slot` de [`Df::compute_in_cell`], sinon l'argument évalué directement.
    Interpolated {
        input: Arc<Df>,
        slot: usize,
    },
    /// `flat_cache`, `cache_2d` (`column`) et `cache_once` : dernière valeur par thread, dans la case `slot`.
    Cache {
        input: Arc<Df>,
        slot: usize,
        column: bool,
    },
    /// Plus haute cellule de `density` positive sous `upper_bound` (`preliminary_surface_level`).
    FindTopSurface {
        density: Arc<Df>,
        upper_bound: Arc<Df>,
        lower_bound: i32,
        cell_height: i32,
    },
}

impl Df {
    /// Valeur au bloc `(x, y, z)`, les nœuds `interpolated` rendant `cell_values[slot]` (valeurs
    /// interpolées dans la cellule du bloc, dans l'ordre de [`NoiseRouter::interpolated`]).
    pub fn compute_in_cell(&self, x: i32, y: i32, z: i32, cell_values: &[f64]) -> f64 {
        self.eval(x, y, z, Some(cell_values))
    }

    pub fn compute(&self, x: i32, y: i32, z: i32) -> f64 {
        self.eval(x, y, z, None)
    }

    /// Bornes de la valeur dans une cellule où chaque nœud `interpolated` reste dans `ranges[slot]`
    /// (interpolation entre les coins : entre leur minimum et leur maximum). Un nœud qui dépend de la position
    /// (bruit, gradient, spline) rend des bornes infinies : la cellule est alors calculée bloc par bloc.
    pub fn bounds_in_cell(&self, ranges: &[(f64, f64)]) -> (f64, f64) {
        self.bounds(Some(ranges))
    }

    /// Bornes de la valeur en tout point, à la manière de `minValue` et `maxValue` de vanilla.
    pub fn value_bounds(&self) -> (f64, f64) {
        self.bounds(None)
    }

    /// Bornes de la valeur ; avec `ranges`, dans une cellule (voir [`Self::bounds_in_cell`]), sinon partout (un
    /// nœud `interpolated` rend alors les bornes de son argument, entre lesquelles restent ses coins).
    fn bounds(&self, ranges: Option<&[(f64, f64)]>) -> (f64, f64) {
        const ANY: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);
        let finite = |(lo, hi): (f64, f64)| lo.is_finite() && hi.is_finite();
        match self {
            Df::Const(c) => (*c, *c),
            Df::Ref(d) | Df::Marker(d) | Df::Cache { input: d, .. } => d.bounds(ranges),
            Df::Interpolated { input, slot } => match ranges {
                Some(ranges) => ranges[*slot],
                None => input.bounds(None),
            },
            Df::Noise { noise, .. } | Df::ShiftedNoise { noise, .. } => {
                (-noise.max_value(), noise.max_value())
            }
            Df::ShiftA(noise) | Df::ShiftB(noise) => {
                (-4.0 * noise.max_value(), 4.0 * noise.max_value())
            }
            Df::WeirdScaledSampler { noise, rarity, .. } => {
                let largest = match rarity {
                    Rarity::Type1 => 2.0,
                    Rarity::Type2 => 3.0,
                };
                (0.0, largest * noise.max_value())
            }
            Df::YClampedGradient {
                from_value,
                to_value,
                ..
            } => (from_value.min(*to_value), from_value.max(*to_value)),
            Df::Add(a, b) => {
                let (a, b) = (a.bounds(ranges), b.bounds(ranges));
                (a.0 + b.0, a.1 + b.1)
            }
            Df::Mul(a, b) => {
                let (a, b) = (a.bounds(ranges), b.bounds(ranges));
                if !finite(a) || !finite(b) {
                    return ANY;
                }
                let p = [a.0 * b.0, a.0 * b.1, a.1 * b.0, a.1 * b.1];
                (
                    p.iter().copied().fold(f64::INFINITY, f64::min),
                    p.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                )
            }
            Df::Min(a, b, _) => {
                let (a, b) = (a.bounds(ranges), b.bounds(ranges));
                (a.0.min(b.0), a.1.min(b.1))
            }
            Df::Max(a, b, _) => {
                let (a, b) = (a.bounds(ranges), b.bounds(ranges));
                (a.0.max(b.0), a.1.max(b.1))
            }
            Df::Unary(op, a) => {
                let (lo, hi) = a.bounds(ranges);
                match op {
                    UnaryOp::Abs | UnaryOp::Square => {
                        let (al, ah) = (lo.abs(), hi.abs());
                        let top = al.max(ah);
                        let bottom = if lo <= 0.0 && hi >= 0.0 {
                            0.0
                        } else {
                            al.min(ah)
                        };
                        match op {
                            UnaryOp::Abs => (bottom, top),
                            _ => (bottom * bottom, top * top),
                        }
                    }
                    // Fonctions croissantes : bornes des bornes.
                    UnaryOp::Cube => (lo * lo * lo, hi * hi * hi),
                    UnaryOp::HalfNegative | UnaryOp::QuarterNegative => {
                        let k = if matches!(op, UnaryOp::HalfNegative) {
                            0.5
                        } else {
                            0.25
                        };
                        let f = |v: f64| if v > 0.0 { v } else { v * k };
                        (f(lo), f(hi))
                    }
                    UnaryOp::Squeeze => {
                        let f = |v: f64| {
                            let c = v.clamp(-1.0, 1.0);
                            c / 2.0 - c * c * c / 24.0
                        };
                        (f(lo), f(hi))
                    }
                    UnaryOp::Invert => ANY,
                }
            }
            Df::Clamp { input, min, max } => {
                let (lo, hi) = input.bounds(ranges);
                (lo.clamp(*min, *max), hi.clamp(*min, *max))
            }
            Df::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let (lo, hi) = input.bounds(ranges);
                if lo >= *min_inclusive && hi < *max_exclusive {
                    when_in_range.bounds(ranges)
                } else if hi < *min_inclusive || lo >= *max_exclusive {
                    when_out_of_range.bounds(ranges)
                } else {
                    let (a, b) = (
                        when_in_range.bounds(ranges),
                        when_out_of_range.bounds(ranges),
                    );
                    (a.0.min(b.0), a.1.max(b.1))
                }
            }
            _ => ANY,
        }
    }

    /// Évaluation commune : `cell` porte les valeurs des nœuds `interpolated`, qui sont sinon calculés.
    fn eval(&self, x: i32, y: i32, z: i32, cell: Option<&[f64]>) -> f64 {
        match self {
            Df::Const(c) => *c,
            Df::Ref(d) | Df::Marker(d) => d.eval(x, y, z, cell),
            Df::Interpolated { input, slot } => match cell {
                Some(values) => values[*slot],
                None => input.eval(x, y, z, cell),
            },
            Df::Cache {
                input,
                slot,
                column,
            } => {
                let key = (x, if *column { 0 } else { y }, z);
                if let Some(v) = cache_get(*slot, key) {
                    return v;
                }
                let v = input.eval(x, y, z, cell);
                cache_put(*slot, key, v);
                v
            }
            Df::Noise {
                noise,
                xz_scale,
                y_scale,
            } => noise.get_value(x as f64 * xz_scale, y as f64 * y_scale, z as f64 * xz_scale),
            Df::ShiftedNoise {
                noise,
                shift_x,
                shift_y,
                shift_z,
                xz_scale,
                y_scale,
            } => {
                let xx = x as f64 * xz_scale + shift_x.compute(x, y, z);
                let yy = y as f64 * y_scale + shift_y.compute(x, y, z);
                let zz = z as f64 * xz_scale + shift_z.compute(x, y, z);
                noise.get_value(xx, yy, zz)
            }
            Df::ShiftA(noise) => noise.get_value(x as f64 * 0.25, 0.0, z as f64 * 0.25) * 4.0,
            Df::ShiftB(noise) => noise.get_value(z as f64 * 0.25, x as f64 * 0.25, 0.0) * 4.0,
            Df::WeirdScaledSampler {
                input,
                noise,
                rarity,
            } => {
                let r = rarity.apply(input.eval(x, y, z, cell));
                r * noise
                    .get_value(x as f64 / r, y as f64 / r, z as f64 / r)
                    .abs()
            }
            Df::Blended(b) => b.compute(x, y, z),
            Df::YClampedGradient {
                from_y,
                to_y,
                from_value,
                to_value,
            } => {
                let t = (y as f64 - from_y) / (to_y - from_y);
                clamped_lerp(*from_value, *to_value, t)
            }
            Df::Add(a, b) => a.eval(x, y, z, cell) + b.eval(x, y, z, cell),
            Df::Mul(a, b) => {
                let av = a.eval(x, y, z, cell);
                // Court-circuit vanilla : si le premier facteur est nul, le
                // produit l'est (évite d'évaluer un bruit coûteux).
                if av == 0.0 {
                    0.0
                } else {
                    av * b.eval(x, y, z, cell)
                }
            }
            Df::Min(a, b, b_min) => {
                let av = a.eval(x, y, z, cell);
                // Comme vanilla, b n'est calculé que s'il peut être plus petit.
                if av < *b_min {
                    av
                } else {
                    av.min(b.eval(x, y, z, cell))
                }
            }
            Df::Max(a, b, b_max) => {
                let av = a.eval(x, y, z, cell);
                if av > *b_max {
                    av
                } else {
                    av.max(b.eval(x, y, z, cell))
                }
            }
            Df::Unary(op, a) => {
                let v = a.eval(x, y, z, cell);
                match op {
                    UnaryOp::Abs => v.abs(),
                    UnaryOp::Square => v * v,
                    UnaryOp::Cube => v * v * v,
                    UnaryOp::HalfNegative => {
                        if v > 0.0 {
                            v
                        } else {
                            v * 0.5
                        }
                    }
                    UnaryOp::QuarterNegative => {
                        if v > 0.0 {
                            v
                        } else {
                            v * 0.25
                        }
                    }
                    UnaryOp::Squeeze => {
                        let c = v.clamp(-1.0, 1.0);
                        c / 2.0 - c * c * c / 24.0
                    }
                    UnaryOp::Invert => 1.0 / v,
                }
            }
            Df::FindTopSurface {
                density,
                upper_bound,
                lower_bound,
                cell_height,
            } => {
                // Vanilla `DensityFunctions.FindTopSurface` : descend de cellule en cellule depuis la borne
                // haute (arrondie à la cellule) jusqu'au premier point de densité positive.
                let top = (upper_bound.compute(x, y, z) / *cell_height as f64).floor() as i32
                    * cell_height;
                if top <= *lower_bound {
                    return *lower_bound as f64;
                }
                let mut block_y = top;
                while block_y >= *lower_bound {
                    if density.compute(x, block_y, z) > 0.0 {
                        return block_y as f64;
                    }
                    block_y -= cell_height;
                }
                *lower_bound as f64
            }
            Df::Clamp { input, min, max } => input.eval(x, y, z, cell).clamp(*min, *max),
            Df::RangeChoice {
                input,
                min_inclusive,
                max_exclusive,
                when_in_range,
                when_out_of_range,
            } => {
                let v = input.eval(x, y, z, cell);
                if v >= *min_inclusive && v < *max_exclusive {
                    when_in_range.eval(x, y, z, cell)
                } else {
                    when_out_of_range.eval(x, y, z, cell)
                }
            }
            Df::Spline(s) => s.apply(x, y, z),
        }
    }
}

#[inline]
fn clamped_lerp(a: f64, b: f64, t: f64) -> f64 {
    if t < 0.0 {
        a
    } else if t > 1.0 {
        b
    } else {
        a + t * (b - a)
    }
}

/// Construit les density functions en instanciant les bruits seedés.
struct Builder {
    seed: u64,
    deriver: PositionalRandomFactory,
    noise_cache: HashMap<String, Arc<NormalNoise>>,
    df_cache: HashMap<String, Arc<Df>>,
    blended: Option<Arc<BlendedNoise>>,
    /// Arguments des nœuds `interpolated` rencontrés, dans l'ordre de leurs numéros.
    interpolated: Vec<Arc<Df>>,
    /// Fonctions nommées dont l'arbre contient un nœud `interpolated`.
    interpolated_refs: std::collections::HashSet<String>,
    /// Le nœud en cours d'analyse contient-il un nœud `interpolated` ?
    saw_interpolated: bool,
}

impl Builder {
    fn noise(&mut self, id: &str) -> Arc<NormalNoise> {
        if let Some(n) = self.noise_cache.get(id) {
            return n.clone();
        }
        let params = data::noise_params(id).unwrap_or_else(|| panic!("bruit manquant: {id}"));
        let mut rng = self.deriver.from_hash_of(id);
        let n = Arc::new(NormalNoise::create(&mut rng, &params));
        self.noise_cache.insert(id.to_string(), n.clone());
        n
    }

    /// Résout une référence par id (avec partage de sous-arbre). Une fonction nommée est souvent lue plusieurs
    /// fois au même point (`sloped_cheese` par le `range_choice` puis par sa branche, `entrances` par les deux
    /// branches) : sauf si son arbre contient un nœud `interpolated`, dont la valeur dépend de l'appel
    /// (coins ou bloc), elle passe par une case `cache_once`, qui ne change aucune valeur.
    fn reference(&mut self, id: &str) -> Arc<Df> {
        if let Some(d) = self.df_cache.get(id) {
            self.saw_interpolated |= self.interpolated_refs.contains(id);
            return d.clone();
        }
        let json = data::density_function_json(id)
            .unwrap_or_else(|| panic!("density function manquante: {id}"));
        let v: Value = serde_json::from_str(json).expect("DF JSON valide");
        let outer = std::mem::replace(&mut self.saw_interpolated, false);
        let parsed = Arc::new(self.parse(&v));
        let df = if self.saw_interpolated {
            self.interpolated_refs.insert(id.to_string());
            parsed
        } else if matches!(*parsed, Df::Const(_) | Df::Cache { .. }) {
            parsed
        } else {
            Arc::new(Df::Cache {
                input: parsed,
                slot: NEXT_CACHE_SLOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                column: false,
            })
        };
        self.saw_interpolated |= outer;
        self.df_cache.insert(id.to_string(), df.clone());
        df
    }

    fn arg(&mut self, map: &serde_json::Map<String, Value>, key: &str) -> Arc<Df> {
        Arc::new(self.parse(&map[key]))
    }

    fn parse(&mut self, v: &Value) -> Df {
        match v {
            Value::Number(n) => Df::Const(n.as_f64().unwrap()),
            Value::String(s) => Df::Ref(self.reference(s)),
            Value::Object(map) => {
                let t = map
                    .get("type")
                    .and_then(Value::as_str)
                    .expect("noeud DF sans type");
                self.parse_typed(t, map)
            }
            other => panic!("noeud DF invalide: {other}"),
        }
    }

    fn parse_typed(&mut self, t: &str, map: &serde_json::Map<String, Value>) -> Df {
        let f = |k: &str| map[k].as_f64().unwrap();
        match t {
            "minecraft:constant" => Df::Const(f("argument")),
            "minecraft:blend_alpha" => Df::Const(1.0),
            "minecraft:blend_offset" => Df::Const(0.0),
            "minecraft:blend_density" => Df::Ref(self.arg(map, "argument")),
            "minecraft:flat_cache" | "minecraft:cache_2d" | "minecraft:cache_once" => Df::Cache {
                input: self.arg(map, "argument"),
                slot: NEXT_CACHE_SLOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                column: t != "minecraft:cache_once",
            },
            "minecraft:cache_all_in_cell" => Df::Marker(self.arg(map, "argument")),
            "minecraft:interpolated" => {
                let input = self.arg(map, "argument");
                self.saw_interpolated = true;
                self.interpolated.push(input.clone());
                Df::Interpolated {
                    input,
                    slot: self.interpolated.len() - 1,
                }
            }
            "minecraft:noise" => {
                let noise = self.noise(map["noise"].as_str().unwrap());
                Df::Noise {
                    noise,
                    xz_scale: f("xz_scale"),
                    y_scale: f("y_scale"),
                }
            }
            "minecraft:shifted_noise" => {
                let noise = self.noise(map["noise"].as_str().unwrap());
                Df::ShiftedNoise {
                    noise,
                    shift_x: self.arg(map, "shift_x"),
                    shift_y: self.arg(map, "shift_y"),
                    shift_z: self.arg(map, "shift_z"),
                    xz_scale: f("xz_scale"),
                    y_scale: f("y_scale"),
                }
            }
            "minecraft:shift_a" => Df::ShiftA(self.noise(map["argument"].as_str().unwrap())),
            "minecraft:shift_b" => Df::ShiftB(self.noise(map["argument"].as_str().unwrap())),
            "minecraft:shift" => {
                // shift = shift_a + shift_b combinés ; non utilisé en overworld
                // (présent pour complétude). On le traite comme shift_a.
                Df::ShiftA(self.noise(map["argument"].as_str().unwrap()))
            }
            "minecraft:weird_scaled_sampler" => {
                let noise = self.noise(map["noise"].as_str().unwrap());
                let rarity = match map["rarity_value_mapper"].as_str().unwrap() {
                    "type_1" => Rarity::Type1,
                    "type_2" => Rarity::Type2,
                    other => panic!("rarity inconnu: {other}"),
                };
                Df::WeirdScaledSampler {
                    input: self.arg(map, "input"),
                    noise,
                    rarity,
                }
            }
            "minecraft:old_blended_noise" => {
                if self.blended.is_none() {
                    let mut rng = self.deriver.from_hash_of("minecraft:terrain");
                    let b = Arc::new(BlendedNoise::new(
                        &mut rng,
                        f("xz_scale"),
                        f("y_scale"),
                        f("xz_factor"),
                        f("y_factor"),
                        f("smear_scale_multiplier"),
                    ));
                    self.blended = Some(b);
                }
                Df::Blended(self.blended.as_ref().unwrap().clone())
            }
            "minecraft:y_clamped_gradient" => Df::YClampedGradient {
                from_y: f("from_y"),
                to_y: f("to_y"),
                from_value: f("from_value"),
                to_value: f("to_value"),
            },
            "minecraft:add" => Df::Add(self.arg(map, "argument1"), self.arg(map, "argument2")),
            "minecraft:mul" => Df::Mul(self.arg(map, "argument1"), self.arg(map, "argument2")),
            "minecraft:min" => {
                let a = self.arg(map, "argument1");
                let b = self.arg(map, "argument2");
                let b_min = b.value_bounds().0;
                Df::Min(a, b, b_min)
            }
            "minecraft:max" => {
                let a = self.arg(map, "argument1");
                let b = self.arg(map, "argument2");
                let b_max = b.value_bounds().1;
                Df::Max(a, b, b_max)
            }
            "minecraft:abs" => Df::Unary(UnaryOp::Abs, self.arg(map, "argument")),
            "minecraft:square" => Df::Unary(UnaryOp::Square, self.arg(map, "argument")),
            "minecraft:cube" => Df::Unary(UnaryOp::Cube, self.arg(map, "argument")),
            "minecraft:half_negative" => {
                Df::Unary(UnaryOp::HalfNegative, self.arg(map, "argument"))
            }
            "minecraft:quarter_negative" => {
                Df::Unary(UnaryOp::QuarterNegative, self.arg(map, "argument"))
            }
            "minecraft:squeeze" => Df::Unary(UnaryOp::Squeeze, self.arg(map, "argument")),
            "minecraft:invert" => Df::Unary(UnaryOp::Invert, self.arg(map, "argument")),
            "minecraft:find_top_surface" => Df::FindTopSurface {
                density: self.arg(map, "density"),
                upper_bound: self.arg(map, "upper_bound"),
                lower_bound: map["lower_bound"].as_i64().expect("lower_bound entier") as i32,
                cell_height: map["cell_height"].as_i64().expect("cell_height entier") as i32,
            },
            "minecraft:clamp" => Df::Clamp {
                input: self.arg(map, "input"),
                min: f("min"),
                max: f("max"),
            },
            "minecraft:range_choice" => Df::RangeChoice {
                input: self.arg(map, "input"),
                min_inclusive: f("min_inclusive"),
                max_exclusive: f("max_exclusive"),
                when_in_range: self.arg(map, "when_in_range"),
                when_out_of_range: self.arg(map, "when_out_of_range"),
            },
            "minecraft:spline" => match &map["spline"] {
                Value::Number(n) => Df::Const(n.as_f64().unwrap()),
                obj => Df::Spline(Arc::new(self.parse_spline(obj))),
            },
            other => panic!("type de density function non géré: {other}"),
        }
    }

    fn parse_spline(&mut self, v: &Value) -> Spline {
        let map = v.as_object().expect("spline objet");
        let coordinate = Arc::new(self.parse(&map["coordinate"]));
        let points = map["points"]
            .as_array()
            .expect("points spline")
            .iter()
            .map(|p| {
                let pm = p.as_object().unwrap();
                SplinePoint {
                    location: pm["location"].as_f64().unwrap(),
                    derivative: pm["derivative"].as_f64().unwrap(),
                    value: self.parse_spline_value(&pm["value"]),
                }
            })
            .collect();
        Spline { coordinate, points }
    }

    fn parse_spline_value(&mut self, v: &Value) -> SplineValue {
        match v {
            Value::Number(n) => SplineValue::Const(n.as_f64().unwrap()),
            obj => SplineValue::Spline(Box::new(self.parse_spline(obj))),
        }
    }
}

/// Router de bruit overworld : terrain + les 6 fonctions climat utilisées par
/// le placement des biomes multi-noise (Phase B). Cloner partage les `Arc<Df>`.
#[derive(Clone)]
pub struct NoiseRouter {
    pub final_density: Arc<Df>,
    /// Arguments des nœuds `interpolated` de `final_density`, à échantillonner aux coins des cellules.
    pub interpolated: Arc<[Arc<Df>]>,
    pub temperature: Arc<Df>,
    pub vegetation: Arc<Df>,
    pub continents: Arc<Df>,
    pub erosion: Arc<Df>,
    pub depth: Arc<Df>,
    pub ridges: Arc<Df>,
    // Stages aquifère (Phase D).
    pub barrier: Arc<Df>,
    pub fluid_level_floodedness: Arc<Df>,
    pub fluid_level_spread: Arc<Df>,
    pub lava: Arc<Df>,
    /// Surface préliminaire (`find_top_surface` sur une densité sans grottes) : hauteur du terrain que
    /// l'aquifère utilise pour décider des niveaux d'eau (vanilla `NoiseChunk.preliminarySurfaceLevel`).
    pub preliminary_surface_level: Arc<Df>,
}

/// Construit le router overworld pour une seed donnée (équiv. `RandomState`).
pub fn build_overworld(seed: u64) -> NoiseRouter {
    let settings: Value = serde_json::from_str(
        data::noise_settings_json("minecraft:overworld").expect("overworld settings"),
    )
    .expect("settings JSON valide");
    let router = &settings["noise_router"];

    let deriver = XoroshiroRandom::from_seed(seed).fork_positional();
    let mut builder = Builder {
        seed,
        deriver,
        noise_cache: HashMap::new(),
        df_cache: HashMap::new(),
        blended: None,
        interpolated: Vec::new(),
        interpolated_refs: Default::default(),
        saw_interpolated: false,
    };

    let final_density = Arc::new(builder.parse(&router["final_density"]));
    let interpolated: Arc<[Arc<Df>]> = builder.interpolated.clone().into();
    let mut stage = |key: &str| Arc::new(builder.parse(&router[key]));
    NoiseRouter {
        final_density,
        interpolated,
        temperature: stage("temperature"),
        vegetation: stage("vegetation"),
        continents: stage("continents"),
        erosion: stage("erosion"),
        depth: stage("depth"),
        ridges: stage("ridges"),
        barrier: stage("barrier"),
        fluid_level_floodedness: stage("fluid_level_floodedness"),
        fluid_level_spread: stage("fluid_level_spread"),
        lava: stage("lava"),
        preliminary_surface_level: stage("preliminary_surface_level"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_overworld_router() {
        // Ne doit pas paniquer : tout l'arbre final_density parse et instancie.
        let _ = build_overworld(42);
    }

    #[test]
    fn density_solid_below_air_above() {
        let router = build_overworld(42);
        let fd = &router.final_density;
        // Très profond → solide (densité > 0).
        let deep = fd.compute(0, -60, 0);
        // Très haut → air (densité < 0).
        let high = fd.compute(0, 300, 0);
        assert!(
            deep > 0.0,
            "le sous-sol profond devrait être solide: {deep}"
        );
        assert!(high < 0.0, "le ciel devrait être de l'air: {high}");
    }

    #[test]
    fn surface_crossing_in_reasonable_range() {
        let router = build_overworld(42);
        let fd = &router.final_density;
        // Cherche le plus haut Y solide sur la colonne (0,0).
        let mut surface = None;
        for y in (-64..=320).rev() {
            if fd.compute(0, y, 0) > 0.0 {
                surface = Some(y);
                break;
            }
        }
        let s = surface.expect("une surface solide doit exister");
        assert!(
            (-64..=200).contains(&s),
            "surface hors plage plausible: y={s}"
        );
    }

    #[test]
    fn deterministic_same_seed() {
        let a = build_overworld(7);
        let b = build_overworld(7);
        for &(x, y, z) in &[(0, 0, 0), (13, 70, -4), (100, 120, 100)] {
            assert_eq!(
                a.final_density.compute(x, y, z),
                b.final_density.compute(x, y, z)
            );
        }
    }
}
