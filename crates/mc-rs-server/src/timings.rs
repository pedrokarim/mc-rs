//! Mesures de la boucle principale : TPS réel, charge et temps de chaque phase du tick.
//!
//! Équivalent de PMMP `Server::tick` (`currentTPS`, `tickAverage`, `useAverage`, `getTickUsage`) et de ses
//! `TimingsHandler`, en plus léger : chaque phase du tick est chronométrée par un garde ([`phase`]) et
//! cumulée depuis la dernière remise à zéro (`/timings reset`). Le TPS est compté sur les ticks de jeu
//! réellement exécutés (20 par seconde visés), pas déduit de la durée d'un tick comme le fait PMMP : sous
//! Windows, l'ancienne boucle ne tenait que 64 ticks serveur par seconde sans qu'aucun tick soit lent.
//!
//! L'état est global (comme `Timings` de PMMP) pour que `/status`, `/timings` et le panneau web le lisent sans
//! passer par la boucle principale.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Ticks de jeu visés par seconde (PMMP `Server::TARGET_TICKS_PER_SECOND`).
pub const TARGET_GAME_TPS: f32 = 20.0;

/// Fenêtre de la moyenne du TPS (PMMP fait la moyenne des 20 derniers ticks ; ici une minute, plus stable).
const AVERAGE_WINDOW: Duration = Duration::from_secs(60);

/// Cumul d'une phase.
#[derive(Debug, Clone, Default)]
pub struct PhaseStats {
    pub total: Duration,
    pub calls: u64,
    pub max: Duration,
}

impl PhaseStats {
    fn record(&mut self, d: Duration) {
        self.total += d;
        self.calls += 1;
        self.max = self.max.max(d);
    }

    /// Durée moyenne d'un appel.
    pub fn average(&self) -> Duration {
        if self.calls == 0 {
            Duration::ZERO
        } else {
            self.total / self.calls as u32
        }
    }
}

/// État des mesures.
pub struct Timings {
    started: Instant,
    /// Phases dans l'ordre de leur premier passage.
    phases: Vec<(&'static str, PhaseStats)>,
    /// Instant de chaque tick de jeu de la dernière minute.
    game_ticks: VecDeque<Instant>,
    /// Durée de chaque travail de la boucle principale sur la dernière minute (instant de fin, durée).
    busy: VecDeque<(Instant, Duration)>,
    /// Ticks serveur sautés depuis le démarrage (retard de plus d'une seconde, PMMP `nextTick` remis à l'heure).
    pub skipped_server_ticks: u64,
    /// Ticks de jeu depuis le démarrage.
    pub total_game_ticks: u64,
    /// Début de la fenêtre des phases (dernière remise à zéro).
    phases_since: Instant,
    /// Durée de chaque tick serveur depuis la dernière remise à zéro, et s'il portait le tick de jeu.
    tick_samples: Vec<(Duration, bool)>,
    /// Plus long traitement des paquets reçus depuis la dernière remise à zéro : la boucle ne tique pas
    /// pendant ce temps.
    longest_receive: Duration,
    /// Chunks chargés hors des workers au début de la fenêtre (`chunk_cache::inline_loads`).
    inline_loads_since: u64,
    /// Chunks déchargés au début de la fenêtre (`chunk_cache::unloaded_chunks`).
    unloaded_since: u64,
}

/// Répartition des durées d'une suite de ticks.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TickDistribution {
    pub count: usize,
    pub mean: Duration,
    pub p50: Duration,
    pub p99: Duration,
    pub max: Duration,
}

impl TickDistribution {
    fn of(mut samples: Vec<Duration>) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        samples.sort_unstable();
        let count = samples.len();
        let rank = |q: f64| samples[((count as f64 * q).ceil() as usize).clamp(1, count) - 1];
        Self {
            count,
            mean: samples.iter().sum::<Duration>() / count as u32,
            p50: rank(0.50),
            p99: rank(0.99),
            max: samples[count - 1],
        }
    }

    fn line(&self, label: &str) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        format!(
            "{label} : {} ticks, moyenne {:.3} ms, p50 {:.3} ms, p99 {:.3} ms, max {:.2} ms",
            self.count,
            ms(self.mean),
            ms(self.p50),
            ms(self.p99),
            ms(self.max)
        )
    }
}

/// Ticks serveur gardés au plus pour les répartitions : vingt minutes à 100 ticks par seconde.
const MAX_TICK_SAMPLES: usize = 120_000;

impl Timings {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            phases: Vec::new(),
            game_ticks: VecDeque::new(),
            busy: VecDeque::new(),
            skipped_server_ticks: 0,
            total_game_ticks: 0,
            phases_since: now,
            tick_samples: Vec::new(),
            longest_receive: Duration::ZERO,
            inline_loads_since: 0,
            unloaded_since: 0,
        }
    }

    fn record_phase(&mut self, name: &'static str, d: Duration) {
        if let Some((_, stats)) = self.phases.iter_mut().find(|(n, _)| *n == name) {
            stats.record(d);
        } else {
            let mut stats = PhaseStats::default();
            stats.record(d);
            self.phases.push((name, stats));
        }
    }

    /// Un tick de jeu vient d'être exécuté.
    pub fn on_game_tick(&mut self, now: Instant) {
        self.total_game_ticks += 1;
        self.game_ticks.push_back(now);
        while let Some(&first) = self.game_ticks.front() {
            if now.duration_since(first) > AVERAGE_WINDOW {
                self.game_ticks.pop_front();
            } else {
                break;
            }
        }
    }

    /// Un travail de la boucle principale (tick serveur ou paquets reçus) s'est terminé à `end` après `duration`.
    pub fn on_busy(&mut self, end: Instant, duration: Duration) {
        self.busy.push_back((end, duration));
        while let Some(&(first, _)) = self.busy.front() {
            if end.duration_since(first) > AVERAGE_WINDOW {
                self.busy.pop_front();
            } else {
                break;
            }
        }
    }

    /// Un tick serveur a duré `duration` ; `game_tick` : il portait aussi le tick de jeu.
    pub fn on_server_tick(&mut self, end: Instant, duration: Duration, game_tick: bool) {
        self.on_busy(end, duration);
        if self.tick_samples.len() < MAX_TICK_SAMPLES {
            self.tick_samples.push((duration, game_tick));
        }
    }

    /// Les paquets reçus ont occupé la boucle pendant `duration`.
    pub fn on_receive(&mut self, end: Instant, duration: Duration) {
        self.on_busy(end, duration);
        self.longest_receive = self.longest_receive.max(duration);
    }

    /// Répartition des ticks de jeu et des autres ticks serveur depuis la dernière remise à zéro.
    pub fn tick_distributions(&self) -> (TickDistribution, TickDistribution) {
        let pick = |game: bool| {
            self.tick_samples
                .iter()
                .filter(|(_, g)| *g == game)
                .map(|(d, _)| *d)
                .collect()
        };
        (
            TickDistribution::of(pick(true)),
            TickDistribution::of(pick(false)),
        )
    }

    /// Ticks de jeu par seconde sur les `window` dernières secondes : intervalles entre le premier tick de la
    /// fenêtre et maintenant (compter les ticks d'une fenêtre fixe donnerait 19 ou 21 selon la phase).
    fn tps_over(&self, window: Duration) -> f32 {
        let now = Instant::now();
        let mut in_window = self
            .game_ticks
            .iter()
            .rev()
            .take_while(|t| now.duration_since(**t) < window);
        let Some(_) = in_window.next() else {
            return 0.0;
        };
        let mut first = None;
        let mut count = 1;
        for t in in_window {
            first = Some(*t);
            count += 1;
        }
        match first {
            Some(first) => (count - 1) as f32 / now.duration_since(first).as_secs_f32(),
            None => 0.0,
        }
    }

    /// TPS de la dernière seconde (PMMP `getTicksPerSecond`).
    pub fn tps(&self) -> f32 {
        self.tps_over(Duration::from_secs(1))
    }

    /// TPS de la dernière minute (PMMP `getTicksPerSecondAverage`).
    pub fn tps_average(&self) -> f32 {
        self.tps_over(AVERAGE_WINDOW)
    }

    /// Part du temps passée à travailler sur la fenêtre (0 à 1, PMMP `getTickUsage`).
    fn usage_over(&self, window: Duration) -> f32 {
        let now = Instant::now();
        let span = window.min(now.duration_since(self.started));
        if span.is_zero() {
            return 0.0;
        }
        let busy: Duration = self
            .busy
            .iter()
            .rev()
            .take_while(|(t, _)| now.duration_since(*t) <= span)
            .map(|(_, d)| *d)
            .sum();
        (busy.as_secs_f32() / span.as_secs_f32()).min(1.0)
    }

    pub fn usage(&self) -> f32 {
        self.usage_over(Duration::from_secs(1))
    }

    pub fn usage_average(&self) -> f32 {
        self.usage_over(AVERAGE_WINDOW)
    }

    /// Durée de fonctionnement.
    pub fn uptime(&self) -> Duration {
        self.started.elapsed()
    }

    /// Phases cumulées depuis la dernière remise à zéro, et la durée de cette fenêtre.
    pub fn phases(&self) -> (&[(&'static str, PhaseStats)], Duration) {
        (&self.phases, self.phases_since.elapsed())
    }

    /// Remet les cumuls des phases à zéro (`/timings reset`).
    pub fn reset_phases(&mut self) {
        self.phases.clear();
        self.phases_since = Instant::now();
        self.tick_samples.clear();
        self.longest_receive = Duration::ZERO;
        self.inline_loads_since = crate::world::chunk_cache::inline_loads();
        self.unloaded_since = crate::world::chunk_cache::unloaded_chunks();
    }

    /// Lignes de TPS de `/status` (PMMP `StatusCommand` : durée de fonctionnement, TPS actuel et moyen avec la
    /// charge, en vert, orange sous 17, rouge sous 12).
    pub fn status_lines(&self) -> Vec<String> {
        let color = |tps: f32| {
            if tps < 12.0 {
                "§c"
            } else if tps < 17.0 {
                "§6"
            } else {
                "§a"
            }
        };
        let up = self.uptime().as_secs();
        let uptime = match up {
            s if s >= 86_400 => format!(
                "{} j {} h {} min {} s",
                s / 86_400,
                s % 86_400 / 3600,
                s % 3600 / 60,
                s % 60
            ),
            s if s >= 3600 => format!("{} h {} min {} s", s / 3600, s % 3600 / 60, s % 60),
            s if s >= 60 => format!("{} min {} s", s / 60, s % 60),
            s => format!("{s} s"),
        };
        let (tps, avg) = (self.tps(), self.tps_average());
        let mut lines = vec![
            format!("§6Fonctionne depuis : §c{uptime}"),
            format!(
                "§6TPS actuel : {}{tps:.2} ({:.1} %)",
                color(tps),
                self.usage() * 100.0
            ),
            format!(
                "§6TPS moyen (1 min) : {}{avg:.2} ({:.1} %)",
                color(avg),
                self.usage_average() * 100.0
            ),
        ];
        if self.skipped_server_ticks > 0 {
            lines.push(format!(
                "§6Ticks serveur abandonnés (retard de plus d'une seconde) : §c{}",
                self.skipped_server_ticks
            ));
        }
        lines
    }

    /// Lignes du rapport de `/timings` : une par phase, de la plus coûteuse à la moins coûteuse.
    pub fn report(&self) -> Vec<String> {
        let (phases, window) = self.phases();
        let window_s = window.as_secs_f32().max(0.001);
        let mut sorted: Vec<_> = phases.iter().collect();
        sorted.sort_by_key(|p| std::cmp::Reverse(p.1.total));
        let mut lines = vec![format!(
            "TPS {:.2} (moyenne sur 1 min {:.2}), charge {:.1} %, mesures sur {:.0} s",
            self.tps(),
            self.tps_average(),
            self.usage() * 100.0,
            window_s
        )];
        let (game, other) = self.tick_distributions();
        lines.push(game.line("Ticks de jeu"));
        lines.push(other.line("Autres ticks serveur"));
        lines.push(format!(
            "Plus long traitement des paquets reçus : {:.2} ms",
            self.longest_receive.as_secs_f64() * 1000.0
        ));
        lines.push(format!(
            "Chunks chargés hors des workers : {} ; chunks déchargés : {} ; sous-chunks refusés depuis le démarrage : {}",
            crate::world::chunk_cache::inline_loads().saturating_sub(self.inline_loads_since),
            crate::world::chunk_cache::unloaded_chunks().saturating_sub(self.unloaded_since),
            crate::connection::chunks::failed_sub_chunks()
        ));
        for (name, stats) in sorted {
            lines.push(format!(
                "{name} : {:.1} % du temps, {:.3} ms par appel, max {:.2} ms, {} appels",
                stats.total.as_secs_f32() * 100.0 / window_s,
                stats.average().as_secs_f64() * 1000.0,
                stats.max.as_secs_f64() * 1000.0,
                stats.calls
            ));
        }
        lines
    }
}

static TIMINGS: Mutex<Option<Timings>> = Mutex::new(None);

/// Accès aux mesures (créées au premier appel).
pub fn get() -> TimingsRef {
    let mut guard = TIMINGS.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(Timings::new());
    }
    TimingsRef(guard)
}

/// Verrou des mesures.
pub struct TimingsRef(MutexGuard<'static, Option<Timings>>);

impl std::ops::Deref for TimingsRef {
    type Target = Timings;
    fn deref(&self) -> &Timings {
        self.0.as_ref().expect("timings initialisés par get()")
    }
}

impl std::ops::DerefMut for TimingsRef {
    fn deref_mut(&mut self) -> &mut Timings {
        self.0.as_mut().expect("timings initialisés par get()")
    }
}

/// Chronomètre une phase jusqu'à sa destruction.
pub fn phase(name: &'static str) -> PhaseGuard {
    PhaseGuard {
        name,
        start: Instant::now(),
    }
}

pub struct PhaseGuard {
    name: &'static str,
    start: Instant,
}

impl Drop for PhaseGuard {
    fn drop(&mut self) {
        let d = self.start.elapsed();
        get().record_phase(self.name, d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_accumulate() {
        let mut t = Timings::new();
        t.record_phase("a", Duration::from_millis(2));
        t.record_phase("a", Duration::from_millis(4));
        t.record_phase("b", Duration::from_millis(1));
        let (phases, _) = t.phases();
        assert_eq!(phases.len(), 2);
        assert_eq!(phases[0].1.calls, 2);
        assert_eq!(phases[0].1.max, Duration::from_millis(4));
        assert_eq!(phases[0].1.average(), Duration::from_millis(3));
        t.reset_phases();
        assert!(t.phases().0.is_empty());
    }

    #[test]
    fn tick_distribution_ranks() {
        let samples: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        let d = TickDistribution::of(samples);
        assert_eq!(d.count, 100);
        assert_eq!(d.p50, Duration::from_millis(50));
        assert_eq!(d.p99, Duration::from_millis(99));
        assert_eq!(d.max, Duration::from_millis(100));
        assert_eq!(d.mean, Duration::from_micros(50_500));
        assert_eq!(
            TickDistribution::of(Vec::new()),
            TickDistribution::default()
        );
    }

    #[test]
    fn tps_counts_game_ticks_of_the_last_second() {
        let mut t = Timings::new();
        // Démarrage fictif deux secondes plus tôt, 20 ticks dans la dernière seconde.
        t.started = Instant::now() - Duration::from_secs(2);
        let now = Instant::now();
        for i in (0..20).rev() {
            t.on_game_tick(now - Duration::from_millis(50 * i));
        }
        let tps = t.tps();
        assert!((19.0..=20.0).contains(&tps), "tps = {tps}");
    }

    #[test]
    fn usage_is_busy_time_over_wall_time() {
        let mut t = Timings::new();
        t.started = Instant::now() - Duration::from_secs(2);
        let now = Instant::now();
        for i in (0..100).rev() {
            t.on_busy(
                now - Duration::from_millis(10 * i),
                Duration::from_millis(5),
            );
        }
        let usage = t.usage();
        assert!((0.45..=0.55).contains(&usage), "usage = {usage}");
    }
}
