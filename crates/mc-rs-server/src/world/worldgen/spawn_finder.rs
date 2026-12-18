//! World spawn column of a new world: the climate search of the multi-noise generator.
//!
//! BDS 1.26.70.3 writes a new world's spawn as `(x, 32767, z)` in `level.dat` when it creates the world, before any
//! player, and picks the height when a player arrives. The column comes from the search of Java's
//! `Climate.SpawnFinder`: rings of 512 blocks up to 2048 around the origin, then rings of 32 blocks up to 512 around
//! the best point, each point scored by its climate distance to the spawn targets plus a penalty that grows with the
//! distance to the origin. Two differences with Java, measured on 70 seeds (`spawn_column_matches_bds`): the origin
//! stays only if its climate fits a spawn target exactly, otherwise the rings choose; and the penalty is `d² / 64`
//! where Java has `10⁸ × (d² / 2500²)²`.

use super::climate::ClimateSampler;
use super::density::NoiseRouter;

/// Climate value quantized as Java does (`Climate.quantizeCoord`): the float times 10000, truncated.
fn quantize(v: f64) -> i64 {
    (v as f32 * 10000.0) as i64
}

/// Quantized interval of a spawn target parameter.
#[derive(Clone, Copy)]
struct Span {
    min: i64,
    max: i64,
}

impl Span {
    fn new(min: f32, max: f32) -> Self {
        Span {
            min: (min * 10000.0) as i64,
            max: (max * 10000.0) as i64,
        }
    }

    /// `Climate.Parameter.distance`.
    fn distance(self, v: i64) -> i64 {
        let above = v - self.max;
        let below = self.min - v;
        if above > 0 {
            above
        } else {
            below.max(0)
        }
    }
}

/// The two spawn targets of the overworld (`OverworldBiomeBuilder.spawnTarget`): any temperature, humidity and
/// erosion, inland continentalness, depth 0, and a weirdness away from the rivers on either side.
fn spawn_targets() -> [[Span; 6]; 2] {
    let full = Span::new(-1.0, 1.0);
    let inland = Span::new(-0.11, 1.0);
    let surface = Span::new(0.0, 0.0);
    [
        [full, full, inland, full, surface, Span::new(-1.0, -0.16)],
        [full, full, inland, full, surface, Span::new(0.16, 1.0)],
    ]
}

/// Climate distance of column `(x, z)` to the nearest spawn target, sampled at y = 0 with the depth forced to 0, as
/// in `getSpawnPositionAndFitness`.
fn climate_distance(sampler: &ClimateSampler, targets: &[[Span; 6]; 2], x: i32, z: i32) -> i64 {
    let t = sampler.sample(x >> 2, 0, z >> 2);
    let values = [
        quantize(t.temperature),
        quantize(t.humidity),
        quantize(t.continentalness),
        quantize(t.erosion),
        0,
        quantize(t.weirdness),
    ];
    targets
        .iter()
        .map(|spans| {
            spans
                .iter()
                .zip(values)
                .map(|(span, v)| span.distance(v).pow(2))
                .sum::<i64>()
        })
        .min()
        .unwrap_or(i64::MAX)
}

/// Score of a column: its climate distance plus the distance penalty `d² / 64`.
fn fitness(sampler: &ClimateSampler, targets: &[[Span; 6]; 2], x: i32, z: i32) -> i64 {
    let d2 = (x as i64).pow(2) + (z as i64).pow(2);
    climate_distance(sampler, targets, x, z) + d2 / 64
}

/// Column `(x, z)` of the world spawn of a new world.
pub fn find_spawn_column(router: &NoiseRouter) -> (i32, i32) {
    let sampler = ClimateSampler::from_router(router);
    let targets = spawn_targets();
    if climate_distance(&sampler, &targets, 0, 0) == 0 {
        return (0, 0);
    }
    let mut best = ((0, 0), i64::MAX);
    for (max, step) in [(2048.0f32, 512.0f32), (512.0, 32.0)] {
        let (cx, cz) = best.0;
        let mut angle = 0.0f32;
        let mut radius = step;
        while radius <= max {
            let x = cx + ((angle as f64).sin() * radius as f64) as i32;
            let z = cz + ((angle as f64).cos() * radius as f64) as i32;
            let score = fitness(&sampler, &targets, x, z);
            if score < best.1 {
                best = ((x, z), score);
            }
            angle += step / radius;
            if angle as f64 > std::f64::consts::TAU {
                angle = 0.0;
                radius += step;
            }
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::density;

    /// Spawn columns of BDS 1.26.70.3 on new worlds: 60 seeds read in `level.dat` of worlds created by BDS alone,
    /// 10 from `StartGame` at the bench. Seeds 57 and 73 differ (`shortcut:` in `find_spawn_column`'s callers).
    const BDS_COLUMNS: [(u64, i32, i32); 70] = [
        (40, -44, 113),
        (41, 5, -161),
        (42, -31, 6),
        (43, 0, 0),
        (44, -498, -116),
        (45, 0, 0),
        (46, 40, 2),
        (47, 0, 0),
        (48, -44, 22),
        (49, 138, -144),
        (50, 52, 18),
        (51, -13, 20),
        (52, 0, 0),
        (53, 0, 0),
        (54, -137, -136),
        (55, 4, -7),
        (56, 0, 0),
        (57, -340, -466),
        (58, 1, -32),
        (59, -61, 19),
        (60, 0, 0),
        (61, 0, 0),
        (62, 0, 0),
        (63, -81, 277),
        (64, 0, 0),
        (65, 1, -32),
        (66, 4, -7),
        (67, 0, 0),
        (68, -471, 326),
        (69, 0, 0),
        (70, -28, 33),
        (71, 0, 0),
        (72, -23, 36),
        (73, -1134, 142),
        (74, 12, 41),
        (75, 135, -193),
        (76, 135, 2),
        (77, 0, 0),
        (78, 0, 0),
        (79, 23, -33),
        (2356064425258417221, 55, -219),
        (3306906422018949273, 0, 0),
        (6368248133177167415, 0, 0),
        (7761568686074522602, -71, -15),
        (6013930923205721641, -28, 48),
        (4888754783560498592, 0, 0),
        (7750843388603982575, 0, 0),
        (7156954537061977051, 0, 0),
        (2297105310323561332, 0, 0),
        (478261842605716053, -232, -43),
        (1446698121926109755, 97, 765),
        (3429188471858335990, 0, 0),
        (8009995536676743330, 0, 0),
        (3511871918638589352, -515, -54),
        (940547825265273192, 0, 0),
        (2299669992623165253, -83, -41),
        (6743979432309650329, 162, 2),
        (3764529034759477922, -76, -59),
        (1679351558469068829, -72, -280),
        (8000897964641197089, 0, 0),
        (4817747595384169343, 0, 0),
        (1, 163, 170),
        (7, 221, 540),
        (12, -13, -38),
        (21, -251, 157),
        (32, -361, -317),
        (2, -31, 6),
        (2026, 0, 0),
        (987654321, 0, 0),
        (12345, 103, -28),
    ];

    #[test]
    fn spawn_column_matches_bds() {
        let mut wrong = Vec::new();
        for (seed, x, z) in BDS_COLUMNS {
            let found = find_spawn_column(&density::build_overworld(seed));
            if found != (x, z) {
                wrong.push((seed, (x, z), found));
            }
        }
        let seeds: Vec<u64> = wrong.iter().map(|w| w.0).collect();
        assert_eq!(seeds, [57, 73], "{wrong:?}");
    }
}
