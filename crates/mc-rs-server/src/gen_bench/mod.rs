//! `/genbench` : mesure de la génération et de l'envoi des chunks pendant qu'un joueur explore.
//!
//! Le joueur lance la mesure, un compte à rebours de trois secondes s'affiche, puis il avance. Pendant la
//! mesure, la barre d'action montre le chrono, les chunks dans sa zone de vue, le débit de chunks reçus et
//! générés, la file des workers et la distance parcourue. Un relevé est pris tous les deux ticks de jeu
//! (0,1 s), le même qui s'affiche à l'écran : à l'arrêt, les relevés et leur résumé sont écrits en JSON, avec
//! une page HTML de courbes ([`report`]), dans `genbench/` du dossier d'exécution. Le JSON suffit à refaire
//! l'affichage au montage d'une vidéo, image par image.
//!
//! Une seule mesure à la fois, sur tout le serveur. Les chunks générés comptent toutes les dimensions et tous
//! les joueurs : pour une mesure propre, le joueur mesuré est seul.

mod report;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::SetTitle;
use tracing::{info, warn};

use crate::connection::Connection;
use crate::world::chunk_cache::generation_totals;

pub use report::list_reports;
use report::{Report, Sample};

/// Ticks de jeu par seconde.
const GAME_TICKS_PER_SECOND: u64 = 20;

/// Ticks de jeu entre deux relevés, et entre deux mises à jour de la barre d'action : 0,1 s.
const SAMPLE_EVERY_TICKS: u64 = 2;

/// Relevés couverts par la fenêtre des débits affichés (chunks par seconde) : une seconde.
const RATE_WINDOW_SAMPLES: usize = (GAME_TICKS_PER_SECOND / SAMPLE_EVERY_TICKS) as usize;

/// Compte à rebours avant le départ du chrono, en ticks de jeu.
const COUNTDOWN_TICKS: u64 = 3 * GAME_TICKS_PER_SECOND;

/// Vitesse de vol maximale acceptée, en multiple de celle du jeu.
pub const MAX_FLY_SPEED: f32 = 50.0;

/// Ce que `/genbench start` fixe pour la mesure.
pub struct StartOptions {
    pub addr: SocketAddr,
    pub player: String,
    /// Arrêt automatique après cette durée ; sans durée, la mesure dure jusqu'à `/genbench stop`.
    pub duration: Option<Duration>,
    /// Multiplicateur de la vitesse de vol pendant la mesure (1 : vitesse du jeu).
    pub fly_speed: f32,
    pub world: String,
}

enum Phase {
    /// Ticks restants avant le départ ; le premier tick pose la vitesse de vol.
    Countdown {
        ticks_left: u64,
        armed: bool,
    },
    Running,
}

/// Valeurs relevées au départ du chrono, soustraites de chaque relevé.
struct Baseline {
    streamed: u64,
    generated: u64,
    generation: Duration,
}

struct Session {
    options: StartOptions,
    phase: Phase,
    stop_requested: bool,
    /// Vitesse de vol du joueur avant la mesure, remise à l'arrêt.
    previous_fly_speed: f32,
    started_at: chrono::DateTime<chrono::Local>,
    baseline: Baseline,
    /// Ticks de jeu depuis le départ du chrono.
    ticks: u64,
    /// Chemin parcouru à l'horizontale, en blocs.
    distance: f64,
    last_position: [f32; 2],
    view_distance: i32,
    generator: String,
    dimension: i32,
    seed: u64,
    samples: Vec<Sample>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn session() -> std::sync::MutexGuard<'static, Option<Session>> {
    SESSION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Prépare une mesure : elle part au prochain tick de jeu du joueur, par le compte à rebours.
pub fn start(options: StartOptions) -> Result<(), String> {
    let mut guard = session();
    if let Some(running) = guard.as_ref() {
        return Err(format!(
            "A benchmark is already running for {}. Use /genbench stop first.",
            running.options.player
        ));
    }
    *guard = Some(Session {
        phase: Phase::Countdown {
            ticks_left: COUNTDOWN_TICKS,
            armed: false,
        },
        stop_requested: false,
        previous_fly_speed: 1.0,
        started_at: chrono::Local::now(),
        baseline: Baseline {
            streamed: 0,
            generated: 0,
            generation: Duration::ZERO,
        },
        ticks: 0,
        distance: 0.0,
        last_position: [0.0; 2],
        view_distance: 0,
        generator: String::new(),
        dimension: 0,
        seed: 0,
        samples: Vec::new(),
        options,
    });
    Ok(())
}

/// Demande l'arrêt : la mesure finit au prochain tick de jeu du joueur. Pendant le compte à rebours, elle
/// est annulée sans rapport.
pub fn stop() -> Result<String, String> {
    let mut guard = session();
    let Some(running) = guard.as_mut() else {
        return Err("No benchmark is running.".into());
    };
    running.stop_requested = true;
    Ok(match running.phase {
        Phase::Countdown { .. } => "Benchmark cancelled.".into(),
        Phase::Running => "Stopping the benchmark, writing the report...".into(),
    })
}

/// État de la mesure en cours, pour `/genbench status`.
pub fn status() -> Option<String> {
    let guard = session();
    let running = guard.as_ref()?;
    Some(match running.phase {
        Phase::Countdown { ticks_left, .. } => format!(
            "Benchmark for {} starts in {:.0} s.",
            running.options.player,
            ticks_left as f64 / GAME_TICKS_PER_SECOND as f64
        ),
        Phase::Running => {
            let last = running.samples.last();
            format!(
                "Benchmark for {}: {}, {} chunks sent, {} generated.",
                running.options.player,
                clock(running.ticks),
                last.map_or(0, |s| s.sent),
                last.map_or(0, |s| s.generated),
            )
        }
    })
}

/// Un tick de jeu du joueur `addr` : compte à rebours, relevé, barre d'action, fin de la mesure. Renvoie
/// les paquets à lui envoyer (encodés, pas encore chiffrés).
pub fn on_game_tick(addr: SocketAddr, conn: &mut Connection) -> Vec<Vec<u8>> {
    let mut guard = session();
    let Some(running) = guard.as_mut().filter(|s| s.options.addr == addr) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let done = match running.phase {
        Phase::Countdown { ticks_left, armed } => {
            if running.stop_requested {
                restore_fly_speed(running, conn, &mut out);
                *guard = None;
                return out;
            }
            countdown_tick(running, conn, ticks_left, armed, &mut out);
            false
        }
        Phase::Running => running_tick(running, conn, &mut out),
    };
    if done {
        if let Some(finished) = guard.take() {
            finish(finished, Some(conn), &mut out);
        }
    }
    out
}

/// Un tick du compte à rebours : vitesse de vol posée au premier, un chiffre par seconde, puis départ.
fn countdown_tick(
    running: &mut Session,
    conn: &mut Connection,
    ticks_left: u64,
    armed: bool,
    out: &mut Vec<Vec<u8>>,
) {
    if !armed {
        running.previous_fly_speed = conn.fly_speed_multiplier;
        set_fly_speed(conn, running.options.fly_speed, out);
        out.push(title_packet(conn, SetTitle::times(0, 25, 5)));
    }
    if ticks_left.is_multiple_of(GAME_TICKS_PER_SECOND) {
        let second = ticks_left / GAME_TICKS_PER_SECOND;
        out.push(title_packet(
            conn,
            SetTitle::simple(SetTitle::TYPE_TITLE, format!("§l§9{second}")),
        ));
    }
    let ticks_left = ticks_left - 1;
    running.phase = Phase::Countdown {
        ticks_left,
        armed: true,
    };
    if ticks_left == 0 {
        begin(running, conn);
        out.push(title_packet(
            conn,
            SetTitle::simple(SetTitle::TYPE_TITLE, "§l§aGO"),
        ));
    }
}

/// Un tick de mesure : distance, relevé et barre d'action ; vrai quand la mesure doit s'arrêter.
fn running_tick(running: &mut Session, conn: &Connection, out: &mut Vec<Vec<u8>>) -> bool {
    running.ticks += 1;
    let position = [conn.position[0], conn.position[2]];
    running.distance += f64::from(
        (position[0] - running.last_position[0]).hypot(position[1] - running.last_position[1]),
    );
    running.last_position = position;
    if running.ticks.is_multiple_of(SAMPLE_EVERY_TICKS) {
        let sample = take_sample(running, conn);
        running.samples.push(sample);
        out.push(title_packet(
            conn,
            SetTitle::simple(SetTitle::TYPE_ACTIONBAR, hud(running)),
        ));
    }
    let expired = running
        .options
        .duration
        .is_some_and(|limit| running.ticks >= duration_ticks(limit));
    expired || running.stop_requested
}

/// Durée en ticks de jeu.
fn duration_ticks(duration: Duration) -> u64 {
    duration.as_millis() as u64 * GAME_TICKS_PER_SECOND / 1000
}

/// Termine la mesure dont le joueur s'est déconnecté : le rapport est écrit avec les relevés déjà pris.
pub fn end_if_player_left(connections: &HashMap<SocketAddr, Connection>) {
    let mut guard = session();
    let left = guard
        .as_ref()
        .is_some_and(|s| !connections.contains_key(&s.options.addr));
    if left {
        if let Some(finished) = guard.take() {
            finish(finished, None, &mut Vec::new());
        }
    }
}

/// Départ du chrono : relève les compteurs de départ.
fn begin(running: &mut Session, conn: &Connection) {
    let (generated, generation) = generation_totals();
    let position = [conn.position[0], conn.position[2]];
    running.baseline = Baseline {
        streamed: conn.chunks_streamed,
        generated,
        generation,
    };
    running.last_position = position;
    running.started_at = chrono::Local::now();
    running.view_distance = conn.view_distance;
    if let Ok(cache) = conn.chunk_cache_handle().lock() {
        running.generator = cache.generator().to_owned();
        running.dimension = cache.dimension();
        running.seed = cache.seed();
    }
    running.phase = Phase::Running;
    info!(
        "[genbench] départ pour {} (distance de vue {}, vol x{})",
        running.options.player, running.view_distance, running.options.fly_speed
    );
}

fn take_sample(running: &Session, conn: &Connection) -> Sample {
    let (generated, generation) = generation_totals();
    let queue = conn
        .chunk_cache_handle()
        .lock()
        .map_or(0, |cache| cache.pending_requests());
    let (in_view, view_total) = view_coverage(conn);
    Sample {
        t: running.ticks as f64 / GAME_TICKS_PER_SECOND as f64,
        sent: conn.chunks_streamed - running.baseline.streamed,
        generated: generated - running.baseline.generated,
        generation_ms: (generation - running.baseline.generation).as_secs_f64() * 1000.0,
        in_view,
        view_total,
        queue: queue as u32,
        distance: running.distance,
        x: f64::from(conn.position[0]),
        z: f64::from(conn.position[2]),
    }
}

/// Chunks déjà envoyés dans le disque de vue autour du chunk où se trouve le joueur, et taille de ce disque
/// (même forme que `Connection::order_chunks`).
fn view_coverage(conn: &Connection) -> (u32, u32) {
    let r = conn.view_distance;
    let cx = (conn.position[0].floor() as i32) >> 4;
    let cz = (conn.position[2].floor() as i32) >> 4;
    let (mut in_view, mut total) = (0, 0);
    for dx in -r..=r {
        for dz in -r..=r {
            if dx * dx + dz * dz <= r * r {
                total += 1;
                if conn.sent_chunks.contains(&(cx + dx, cz + dz)) {
                    in_view += 1;
                }
            }
        }
    }
    (in_view, total)
}

/// Texte de la barre d'action : quatre lignes, chiffres en blanc, libellés en gris.
fn hud(running: &Session) -> String {
    let Some(last) = running.samples.last() else {
        return String::new();
    };
    let window = report::window_start(&running.samples, RATE_WINDOW_SAMPLES);
    let sent_rate = report::rate(window, last, |s| s.sent as f64);
    let generated_rate = report::rate(window, last, |s| s.generated as f64);
    let speed = report::rate(window, last, |s| s.distance);
    let limit = running
        .options
        .duration
        .map(|d| format!(" §8/ {}", clock(duration_ticks(d))))
        .unwrap_or_default();
    let ms_per_chunk = if last.generated > 0 {
        last.generation_ms / last.generated as f64
    } else {
        0.0
    };
    format!(
        "§l§9mc-rs genbench§r  §f{}{limit}  §8VD {} | fly x{}\n\
         §f{} §7chunks in view §8(§f{:.0}%§8)  §f{:.0} §7chunks/s\n\
         §7generated §f{} §8(§f{:.0}/s§8) §8| §f{:.1} §7ms/chunk §8| §7queue §f{}\n\
         §7distance §f{} §7blocks §8| §f{:.0} §7blocks/s",
        clock(running.ticks),
        running.view_distance,
        report::trim_float(f64::from(running.options.fly_speed)),
        report::thousands(u64::from(last.in_view)),
        f64::from(last.in_view) * 100.0 / f64::from(last.view_total.max(1)),
        sent_rate,
        report::thousands(last.generated),
        generated_rate,
        ms_per_chunk,
        last.queue,
        report::thousands(last.distance as u64),
        speed,
    )
}

/// `mm:ss.d` à partir d'un nombre de ticks de jeu.
fn clock(ticks: u64) -> String {
    let tenths = ticks * 10 / GAME_TICKS_PER_SECOND;
    format!(
        "{:02}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}

/// Fin de la mesure : vitesse de vol remise, rapport écrit dans un thread à part, résumé dans le chat.
fn finish(running: Session, conn: Option<&mut Connection>, out: &mut Vec<Vec<u8>>) {
    if let Some(conn) = conn {
        restore_fly_speed(&running, conn, out);
        if let Some(line) = summary_line(&running) {
            out.push(conn.encode_system_message(line));
        }
        if running.samples.is_empty() {
            return;
        }
        let paths = report::paths(&running.started_at);
        out.push(conn.encode_system_message(format!(
            "§7Report: §f{}§7 and §f{}",
            paths.json.display().to_string().replace('\\', "/"),
            paths.html.display().to_string().replace('\\', "/"),
        )));
    }
    if running.samples.is_empty() {
        return;
    }
    let report = Report::new(
        &running.options,
        &running.started_at,
        running.view_distance,
        &running.generator,
        running.dimension,
        running.seed,
        running.samples,
    );
    let paths = report::paths(&running.started_at);
    std::thread::spawn(move || match report.write(&paths) {
        Ok(()) => info!("[genbench] rapport écrit : {}", paths.json.display()),
        Err(e) => warn!("[genbench] rapport non écrit : {e}"),
    });
}

/// Résumé d'une ligne envoyé dans le chat à l'arrêt.
fn summary_line(running: &Session) -> Option<String> {
    let last = running.samples.last()?;
    let seconds = last.t.max(f64::EPSILON);
    Some(format!(
        "§9genbench§r §7finished: §f{:.1} s§7, §f{}§7 chunks sent (§f{:.0}/s§7), §f{}§7 generated (§f{:.1}§7 ms/chunk), §f{:.0}%§7 of the view loaded, §f{}§7 blocks travelled",
        last.t,
        report::thousands(last.sent),
        last.sent as f64 / seconds,
        report::thousands(last.generated),
        if last.generated > 0 { last.generation_ms / last.generated as f64 } else { 0.0 },
        f64::from(last.in_view) * 100.0 / f64::from(last.view_total.max(1)),
        report::thousands(last.distance as u64),
    ))
}

fn set_fly_speed(conn: &mut Connection, multiplier: f32, out: &mut Vec<Vec<u8>>) {
    if conn.fly_speed_multiplier == multiplier {
        return;
    }
    conn.fly_speed_multiplier = multiplier;
    let abilities = conn.abilities(conn.gamemode).encode();
    out.push(conn.encode_compressed_packet(packet_id::UPDATE_ABILITIES, &abilities));
}

fn restore_fly_speed(running: &Session, conn: &mut Connection, out: &mut Vec<Vec<u8>>) {
    set_fly_speed(conn, running.previous_fly_speed, out);
}

fn title_packet(conn: &Connection, title: SetTitle) -> Vec<u8> {
    conn.encode_compressed_packet(packet_id::SET_TITLE, &title.encode())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats_minutes_seconds_and_tenths() {
        assert_eq!(clock(0), "00:00.0");
        assert_eq!(clock(2), "00:00.1");
        assert_eq!(clock(20 * 75 + 8), "01:15.4");
    }
}
