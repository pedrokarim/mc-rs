//! Rapport d'une mesure `/genbench` : un JSON (contexte, résumé, relevés à 0,1 s) et une page HTML de
//! courbes, écrits dans `genbench/` du dossier d'exécution du serveur.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{StartOptions, RATE_WINDOW_SAMPLES};

/// Dossier des rapports, relatif au dossier d'exécution (`run/`).
const REPORT_DIR: &str = "genbench";

/// Version du format du JSON, à monter si un champ change de sens.
const FORMAT_VERSION: u32 = 1;

/// Un relevé, compté depuis le départ du chrono.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sample {
    /// Secondes depuis le départ.
    pub t: f64,
    /// Chunks envoyés au joueur.
    pub sent: u64,
    /// Chunks générés par le serveur, toutes dimensions.
    pub generated: u64,
    /// Temps de génération cumulé de ces chunks, tous workers confondus, en millisecondes.
    pub generation_ms: f64,
    /// Chunks déjà envoyés dans le disque de vue autour du joueur.
    pub in_view: u32,
    /// Taille de ce disque.
    pub view_total: u32,
    /// Chunks confiés aux workers et pas encore prêts, dans la dimension du joueur.
    pub queue: u32,
    /// Chemin parcouru à l'horizontale, en blocs.
    pub distance: f64,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub duration_s: f64,
    pub chunks_sent: u64,
    pub chunks_sent_per_s: f64,
    /// Meilleur débit sur une fenêtre d'une seconde.
    pub chunks_sent_per_s_peak: f64,
    pub chunks_generated: u64,
    pub chunks_generated_per_s: f64,
    pub chunks_generated_per_s_peak: f64,
    /// Temps moyen de génération d'un chunk sur un worker, lumière comprise.
    pub generation_ms_per_chunk: f64,
    /// Part de la zone de vue chargée au dernier relevé, en %.
    pub view_loaded_final_pct: f64,
    /// Moyenne de cette part sur tous les relevés, en %.
    pub view_loaded_mean_pct: f64,
    pub distance_blocks: f64,
    pub speed_blocks_per_s: f64,
}

#[derive(Debug, Serialize)]
struct World {
    name: String,
    generator: String,
    dimension: i32,
    seed: u64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    format: u32,
    server: String,
    minecraft: String,
    protocol: i32,
    started_at: String,
    player: String,
    world: World,
    view_distance: i32,
    fly_speed_multiplier: f32,
    duration_limit_s: Option<f64>,
    generation_threads: usize,
    cpu_threads: usize,
    summary: Summary,
    samples: Vec<Sample>,
}

/// Les deux fichiers d'un rapport.
pub struct ReportPaths {
    pub json: PathBuf,
    pub html: PathBuf,
}

/// Fichiers du rapport d'une mesure partie à `started_at`.
pub fn paths(started_at: &chrono::DateTime<chrono::Local>) -> ReportPaths {
    let stem = format!("genbench-{}", started_at.format("%Y-%m-%d_%H-%M-%S"));
    let dir = Path::new(REPORT_DIR);
    ReportPaths {
        json: dir.join(format!("{stem}.json")),
        html: dir.join(format!("{stem}.html")),
    }
}

impl Report {
    pub fn new(
        options: &StartOptions,
        started_at: &chrono::DateTime<chrono::Local>,
        view_distance: i32,
        generator: &str,
        dimension: i32,
        seed: u64,
        samples: Vec<Sample>,
    ) -> Self {
        Self {
            format: FORMAT_VERSION,
            server: crate::commands::SERVER_VERSION.to_owned(),
            minecraft: mc_rs_proto::MINECRAFT_VERSION.to_owned(),
            protocol: mc_rs_proto::CURRENT_PROTOCOL,
            started_at: started_at.to_rfc3339(),
            player: options.player.clone(),
            world: World {
                name: options.world.clone(),
                generator: generator.to_owned(),
                dimension,
                seed,
            },
            view_distance,
            fly_speed_multiplier: options.fly_speed,
            duration_limit_s: options.duration.map(|d| d.as_secs_f64()),
            generation_threads: crate::world::chunk_workers::generation_threads(),
            cpu_threads: std::thread::available_parallelism().map_or(0, |n| n.get()),
            summary: summarize(&samples),
            samples,
        }
    }

    pub fn write(&self, paths: &ReportPaths) -> std::io::Result<()> {
        if let Some(dir) = paths.json.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&paths.json, json)?;
        std::fs::write(&paths.html, self.html())
    }

    /// Page HTML autonome : contexte, chiffres du résumé, débits et zone de vue au fil du temps.
    fn html(&self) -> String {
        let s = &self.summary;
        let sent_rates = rates(&self.samples, |x| x.sent as f64);
        let generated_rates = rates(&self.samples, |x| x.generated as f64);
        let loaded: Vec<(f64, f64)> = self.samples.iter().map(|x| (x.t, loaded_pct(x))).collect();
        let queue: Vec<(f64, f64)> = self
            .samples
            .iter()
            .map(|x| (x.t, f64::from(x.queue)))
            .collect();
        let figures = [
            (
                "Chunks sent",
                format!("{:.0}/s", s.chunks_sent_per_s),
                format!(
                    "{} in total, peak {:.0}/s",
                    thousands(s.chunks_sent),
                    s.chunks_sent_per_s_peak
                ),
            ),
            (
                "Chunks generated",
                format!("{:.0}/s", s.chunks_generated_per_s),
                format!(
                    "{} in total, peak {:.0}/s",
                    thousands(s.chunks_generated),
                    s.chunks_generated_per_s_peak
                ),
            ),
            (
                "Generation time",
                format!("{:.1} ms", s.generation_ms_per_chunk),
                format!("per chunk, on {} workers", self.generation_threads),
            ),
            (
                "View loaded",
                format!("{:.0}%", s.view_loaded_final_pct),
                format!("at the end, {:.0}% on average", s.view_loaded_mean_pct),
            ),
            (
                "Distance",
                format!("{} blocks", thousands(s.distance_blocks as u64)),
                format!("{:.0} blocks/s", s.speed_blocks_per_s),
            ),
        ];
        let mut tiles = String::new();
        for (label, value, detail) in figures {
            let _ = write!(
                tiles,
                "<div class=\"figure\"><p class=\"label\">{label}</p><p class=\"value\">{}</p><p class=\"detail\">{}</p></div>",
                escape(&value),
                escape(&detail)
            );
        }
        let context = format!(
            "{} · Minecraft {} · {} · seed {} · view distance {} · fly x{} · {} workers on {} CPU threads",
            self.server,
            self.minecraft,
            self.world.generator,
            self.world.seed,
            self.view_distance,
            trim_float(f64::from(self.fly_speed_multiplier)),
            self.generation_threads,
            self.cpu_threads,
        );
        let throughput = line_chart(
            "Chunks a second",
            &[
                ("sent to the player", "#1f4fd1", false, &sent_rates),
                ("generated", "#6b7280", true, &generated_rates),
            ],
            None,
        );
        let view = line_chart(
            "View loaded (%)",
            &[("chunks in view", "#1f4fd1", false, &loaded)],
            Some(100.0),
        );
        let queue_chart = line_chart(
            "Generation queue",
            &[("chunks waiting for a worker", "#6b7280", false, &queue)],
            None,
        );
        format!(
            r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>genbench {started}</title>
<style>
  :root {{ color-scheme: light; --ink: #111827; --muted: #6b7280; --line: #e5e7eb; --accent: #1f4fd1; }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; font: 15px/1.5 system-ui, -apple-system, "Segoe UI", sans-serif; color: var(--ink); background: #fafaf9; }}
  main {{ max-width: 1040px; margin: 0 auto; padding: 32px 20px 48px; }}
  h1 {{ margin: 0; font-size: 28px; letter-spacing: -0.01em; }}
  .context {{ margin: 6px 0 28px; color: var(--muted); overflow-wrap: anywhere; }}
  .figures {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(min(180px, 100%), 1fr)); gap: 12px; margin-bottom: 28px; }}
  .figure {{ min-width: 0; padding: 14px 16px; background: #fff; border: 1px solid var(--line); border-radius: 8px; }}
  .figure p {{ margin: 0; overflow-wrap: anywhere; }}
  .label {{ color: var(--muted); font-size: 13px; }}
  .value {{ font-size: 26px; font-weight: 650; color: var(--accent); font-variant-numeric: tabular-nums; }}
  .detail {{ color: var(--muted); font-size: 13px; }}
  section {{ margin-bottom: 24px; padding: 16px; background: #fff; border: 1px solid var(--line); border-radius: 8px; }}
  h2 {{ margin: 0 0 8px; font-size: 16px; }}
  .legend {{ display: flex; flex-wrap: wrap; gap: 16px; margin: 0 0 8px; color: var(--muted); font-size: 13px; }}
  .legend span::before {{ content: ""; display: inline-block; width: 14px; height: 3px; margin-right: 6px; vertical-align: middle; background: var(--c); }}
  .legend span.dashed::before {{ background: repeating-linear-gradient(90deg, var(--c) 0 4px, transparent 4px 7px); }}
  svg {{ display: block; width: 100%; height: auto; max-width: 100%; }}
  svg text {{ font: 14px system-ui, sans-serif; fill: var(--muted); }}
</style>
</head>
<body>
<main>
<h1>Chunk generation benchmark</h1>
<p class="context">{started} · {player} · {context}</p>
<div class="figures">{tiles}</div>
{throughput}
{view}
{queue_chart}
</main>
</body>
</html>
"#,
            started = escape(&readable_time(&self.started_at)),
            player = escape(&self.player),
            context = escape(&context),
        )
    }
}

/// Date RFC 3339 du JSON, à la seconde : `2026-12-10 18:13:05`.
fn readable_time(rfc3339: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|_| rfc3339.to_owned())
}

/// Le relevé `window` crans avant le dernier, `None` si la mesure est plus courte.
pub fn window_start(samples: &[Sample], window: usize) -> Option<&Sample> {
    samples
        .len()
        .checked_sub(window + 1)
        .and_then(|i| samples.get(i))
}

/// Débit d'une grandeur entre deux relevés, par seconde ; sans relevé de départ, depuis le départ du chrono.
pub fn rate(from: Option<&Sample>, to: &Sample, value: impl Fn(&Sample) -> f64) -> f64 {
    let (t0, v0) = from.map_or((0.0, 0.0), |s| (s.t, value(s)));
    let dt = to.t - t0;
    if dt <= 0.0 {
        0.0
    } else {
        (value(to) - v0) / dt
    }
}

/// Débit sur une seconde glissante à chaque relevé.
fn rates(samples: &[Sample], value: impl Fn(&Sample) -> f64 + Copy) -> Vec<(f64, f64)> {
    samples
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let from = i.checked_sub(RATE_WINDOW_SAMPLES).map(|j| &samples[j]);
            (s.t, rate(from, s, value))
        })
        .collect()
}

fn loaded_pct(sample: &Sample) -> f64 {
    f64::from(sample.in_view) * 100.0 / f64::from(sample.view_total.max(1))
}

fn summarize(samples: &[Sample]) -> Summary {
    let Some(last) = samples.last() else {
        return Summary {
            duration_s: 0.0,
            chunks_sent: 0,
            chunks_sent_per_s: 0.0,
            chunks_sent_per_s_peak: 0.0,
            chunks_generated: 0,
            chunks_generated_per_s: 0.0,
            chunks_generated_per_s_peak: 0.0,
            generation_ms_per_chunk: 0.0,
            view_loaded_final_pct: 0.0,
            view_loaded_mean_pct: 0.0,
            distance_blocks: 0.0,
            speed_blocks_per_s: 0.0,
        };
    };
    let peak = |value: fn(&Sample) -> f64| {
        rates(samples, value)
            .into_iter()
            .map(|(_, r)| r)
            .fold(0.0, f64::max)
    };
    let duration = last.t.max(f64::EPSILON);
    Summary {
        duration_s: last.t,
        chunks_sent: last.sent,
        chunks_sent_per_s: last.sent as f64 / duration,
        chunks_sent_per_s_peak: peak(|s| s.sent as f64),
        chunks_generated: last.generated,
        chunks_generated_per_s: last.generated as f64 / duration,
        chunks_generated_per_s_peak: peak(|s| s.generated as f64),
        generation_ms_per_chunk: if last.generated > 0 {
            last.generation_ms / last.generated as f64
        } else {
            0.0
        },
        view_loaded_final_pct: loaded_pct(last),
        view_loaded_mean_pct: samples.iter().map(loaded_pct).sum::<f64>() / samples.len() as f64,
        distance_blocks: last.distance,
        speed_blocks_per_s: last.distance / duration,
    }
}

/// Courbes d'un graphique : libellé, couleur, en tirets, points (temps, valeur).
type Series<'a> = (&'a str, &'a str, bool, &'a [(f64, f64)]);

/// Graphique en lignes, en SVG, axe du temps en secondes ; `y_max` fixe le haut de l'axe (sinon le
/// maximum des données, arrondi).
fn line_chart(title: &str, series: &[Series<'_>], y_max: Option<f64>) -> String {
    const W: f64 = 960.0;
    const H: f64 = 260.0;
    const LEFT: f64 = 52.0;
    const RIGHT: f64 = 16.0;
    const TOP: f64 = 12.0;
    const BOTTOM: f64 = 30.0;
    let t_max = series
        .iter()
        .flat_map(|s| s.3.iter().map(|p| p.0))
        .fold(0.0, f64::max)
        .max(1.0);
    let data_max = series
        .iter()
        .flat_map(|s| s.3.iter().map(|p| p.1))
        .fold(0.0, f64::max);
    let y_top = y_max.unwrap_or_else(|| nice_ceiling(data_max));
    let x = |t: f64| LEFT + t / t_max * (W - LEFT - RIGHT);
    let y = |v: f64| TOP + (1.0 - v / y_top) * (H - TOP - BOTTOM);

    let mut svg = format!(
        "<svg viewBox=\"0 0 {W} {H}\" role=\"img\" aria-label=\"{}\">",
        escape(title)
    );
    // Graduations rondes : un pas de 1, 2 ou 5 × 10ⁿ, cinq intervalles au plus.
    let y_step = nice_ceiling(y_top / 5.0);
    let mut v = 0.0;
    while v <= y_top + 1e-9 {
        let _ = write!(
            svg,
            "<line x1=\"{LEFT}\" x2=\"{}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"#e5e7eb\"/><text x=\"{}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            W - RIGHT,
            LEFT - 8.0,
            y(v) + 4.0,
            thousands(v.round() as u64),
            y = y(v),
        );
        v += y_step;
    }
    let step = nice_ceiling(t_max / 8.0).max(1.0);
    let mut t = 0.0;
    while t <= t_max + 1e-9 {
        let _ = write!(
            svg,
            "<text x=\"{:.1}\" y=\"{}\" text-anchor=\"middle\">{}s</text>",
            x(t),
            H - 8.0,
            trim_float(t)
        );
        t += step;
    }
    for (_, color, dashed, points) in series {
        let path: Vec<String> = points
            .iter()
            .map(|&(t, v)| format!("{:.1},{:.1}", x(t), y(v.min(y_top))))
            .collect();
        let _ = write!(
            svg,
            "<polyline fill=\"none\" stroke=\"{color}\" stroke-width=\"2\" stroke-linejoin=\"round\"{} points=\"{}\"/>",
            if *dashed { " stroke-dasharray=\"5 4\"" } else { "" },
            path.join(" ")
        );
    }
    svg.push_str("</svg>");

    let mut legend = String::new();
    for (label, color, dashed, _) in series {
        let _ = write!(
            legend,
            "<span{} style=\"--c: {color}\">{}</span>",
            if *dashed { " class=\"dashed\"" } else { "" },
            escape(label)
        );
    }
    format!(
        "<section><h2>{}</h2><p class=\"legend\">{legend}</p>{svg}</section>",
        escape(title)
    )
}

/// Plus petit 1, 2 ou 5 × 10ⁿ supérieur ou égal à `v` (au moins 1).
fn nice_ceiling(v: f64) -> f64 {
    if v <= 1.0 {
        return 1.0;
    }
    let magnitude = 10f64.powf(v.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * magnitude)
        .find(|&c| c >= v)
        .unwrap_or(10.0 * magnitude)
}

/// Entier avec séparateur des milliers à l'anglaise : `3,419`.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Nombre sans décimales inutiles : `5`, `2.5`.
pub fn trim_float(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Ce que `/genbench list` lit d'un rapport.
#[derive(Deserialize)]
struct ListedReport {
    player: String,
    view_distance: i32,
    fly_speed_multiplier: f32,
    summary: Summary,
}

/// Une ligne par rapport de `genbench/`, du plus récent au plus ancien, `limit` au plus.
pub fn list_reports(limit: usize) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(REPORT_DIR) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    // Le nom porte la date du départ : l'ordre des noms est celui des mesures.
    files.sort();
    files.reverse();
    files
        .into_iter()
        .take(limit)
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            let r: ListedReport = serde_json::from_str(&text).ok()?;
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let s = r.summary;
            Some(format!(
                "§f{name}§7: {} · {:.1} s · VD {} · fly x{} · §f{:.0}§7 chunks/s sent · §f{:.0}§7/s generated · {:.1} ms/chunk · {:.0}% of the view",
                r.player,
                s.duration_s,
                r.view_distance,
                trim_float(f64::from(r.fly_speed_multiplier)),
                s.chunks_sent_per_s,
                s.chunks_generated_per_s,
                s.generation_ms_per_chunk,
                s.view_loaded_final_pct,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: f64, sent: u64) -> Sample {
        Sample {
            t,
            sent,
            generated: sent * 2,
            generation_ms: sent as f64 * 10.0,
            in_view: 50,
            view_total: 100,
            queue: 0,
            distance: t * 10.0,
            x: 0.0,
            z: 0.0,
        }
    }

    #[test]
    fn thousands_groups_digits() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(3419), "3,419");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn trim_float_drops_useless_decimals() {
        assert_eq!(trim_float(5.0), "5");
        assert_eq!(trim_float(2.5), "2.5");
        assert_eq!(trim_float(0.25), "0.25");
    }

    #[test]
    fn nice_ceiling_rounds_up_to_1_2_5() {
        assert_eq!(nice_ceiling(0.3), 1.0);
        assert_eq!(nice_ceiling(3.0), 5.0);
        assert_eq!(nice_ceiling(120.0), 200.0);
        assert_eq!(nice_ceiling(500.0), 500.0);
    }

    #[test]
    fn rate_without_start_counts_from_zero() {
        let last = sample(2.0, 100);
        assert_eq!(rate(None, &last, |s| s.sent as f64), 50.0);
        let first = sample(1.0, 40);
        assert_eq!(rate(Some(&first), &last, |s| s.sent as f64), 60.0);
    }

    #[test]
    fn summary_reports_totals_peak_and_coverage() {
        // 0,1 s par relevé, 10 chunks par relevé puis 30 sur la dernière seconde.
        let mut samples: Vec<Sample> = (1..=10).map(|i| sample(i as f64 / 10.0, i * 10)).collect();
        samples.extend((11..=20).map(|i| sample(i as f64 / 10.0, 100 + (i - 10) * 30)));
        let s = summarize(&samples);
        assert_eq!(s.chunks_sent, 400);
        assert!((s.chunks_sent_per_s - 200.0).abs() < 1e-9);
        assert!((s.chunks_sent_per_s_peak - 300.0).abs() < 1e-9);
        assert_eq!(s.chunks_generated, 800);
        assert!((s.generation_ms_per_chunk - 5.0).abs() < 1e-9);
        assert!((s.view_loaded_final_pct - 50.0).abs() < 1e-9);
        assert!((s.speed_blocks_per_s - 10.0).abs() < 1e-9);
    }
}
