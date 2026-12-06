//! Cadence des ticks serveur (100 par seconde, un tick de jeu tous les cinq).
//!
//! Port de la cadence de PMMP `Server::tickProcessor` : l'échéance du tick suivant avance d'une période à chaque
//! tick (`nextTick += TARGET_SECONDS_PER_TICK`), un tick en retard est rattrapé au tour suivant, et un retard de
//! plus d'une seconde est abandonné (`nextTick = tickTime`).
//!
//! L'ancienne boucle attendait `tokio::time::interval(10 ms)` en `MissedTickBehavior::Skip`. Sous Windows, le
//! minuteur de tokio ne se réveille qu'à la résolution du système (15,6 ms par défaut) : un tick sur trois environ
//! tombait, sans qu'aucun tick soit lent. Mesuré le 2026-12-04 : 64 ticks serveur par seconde au repos, soit 12,8
//! ticks de jeu au lieu de 20. Ici, un thread dédié dort avec `std::thread::sleep` (minuteur haute résolution de
//! Windows depuis Rust 1.75) et compte les ticks dus ; la boucle principale les exécute un par un.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Notify;

/// Ticks serveur par tick de jeu (100 TPS serveur, 20 TPS de jeu).
pub const SERVER_TICKS_PER_GAME_TICK: u64 = 5;

/// Retard au-delà duquel les ticks manqués sont abandonnés (PMMP : une seconde).
const MAX_LAG: Duration = Duration::from_secs(1);

/// Échéancier des ticks : avance d'une période par tick, se remet à l'heure après une seconde de retard.
#[derive(Debug, Clone)]
pub struct Schedule {
    next: Instant,
    period: Duration,
}

impl Schedule {
    pub fn new(start: Instant, period: Duration) -> Self {
        Self {
            next: start,
            period,
        }
    }

    /// Prochaine échéance.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// Nombre de ticks dus à `now` (0 si l'échéance n'est pas atteinte) ; l'échéancier avance d'autant. Renvoie
    /// aussi le nombre de ticks abandonnés quand le retard dépasse une seconde.
    pub fn take_due(&mut self, now: Instant) -> (u32, u32) {
        if now < self.next {
            return (0, 0);
        }
        let late = now - self.next;
        if late > MAX_LAG {
            // PMMP : `if(($this->nextTick - $tickTime) < -1) $this->nextTick = $tickTime;` — un tick, puis la
            // cadence reprend à partir de maintenant.
            let dropped = (late.as_nanos() / self.period.as_nanos()) as u32;
            self.next = now + self.period;
            return (1, dropped);
        }
        let due = (late.as_nanos() / self.period.as_nanos()) as u32 + 1;
        self.next += self.period * due;
        (due, 0)
    }
}

/// Ticks dus ajoutés à ceux que la boucle n'a pas encore exécutés (`pending`), sans dépasser `max_pending` (une
/// seconde de retard) ; le reste est abandonné.
fn admitted(pending: u32, due: u32, max_pending: u32) -> u32 {
    due.min(max_pending.saturating_sub(pending))
}

/// Horloge partagée entre le thread qui compte les ticks et la boucle principale.
pub struct TickClock {
    pending: Arc<AtomicU32>,
    notify: Arc<Notify>,
    dropped: Arc<AtomicU32>,
}

impl TickClock {
    /// Lance le thread de cadence, un tick toutes les `period`.
    pub fn start(period: Duration) -> Self {
        let pending = Arc::new(AtomicU32::new(0));
        let notify = Arc::new(Notify::new());
        let dropped = Arc::new(AtomicU32::new(0));
        let (p, n, d) = (
            Arc::clone(&pending),
            Arc::clone(&notify),
            Arc::clone(&dropped),
        );
        let max_pending = (MAX_LAG.as_nanos() / period.as_nanos().max(1)) as u32;
        std::thread::Builder::new()
            .name("tick-clock".into())
            .spawn(move || {
                let mut schedule = Schedule::new(Instant::now() + period, period);
                loop {
                    let now = Instant::now();
                    if now < schedule.next() {
                        std::thread::sleep(schedule.next() - now);
                        continue;
                    }
                    let (due, skipped) = schedule.take_due(Instant::now());
                    // Les ticks que la boucle n'a pas encore exécutés comptent dans le retard : au-delà d'une
                    // seconde, ils sont abandonnés comme chez PMMP.
                    let added = admitted(p.load(Ordering::Acquire), due, max_pending);
                    p.fetch_add(added, Ordering::AcqRel);
                    d.fetch_add(skipped + (due - added), Ordering::Relaxed);
                    n.notify_one();
                    if Arc::strong_count(&p) == 1 {
                        return; // horloge détruite
                    }
                }
            })
            .expect("thread de cadence des ticks");
        Self {
            pending,
            notify,
            dropped,
        }
    }

    /// Attend qu'un tick soit dû et le consomme.
    pub async fn tick(&self) {
        loop {
            let mut current = self.pending.load(Ordering::Acquire);
            while current > 0 {
                match self.pending.compare_exchange(
                    current,
                    current - 1,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => return,
                    Err(actual) => current = actual,
                }
            }
            self.notify.notified().await;
        }
    }

    /// Ticks abandonnés depuis le dernier appel (retard de plus d'une seconde).
    pub fn take_dropped(&self) -> u32 {
        self.dropped.swap(0, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Duration = Duration::from_millis(10);

    #[test]
    fn nothing_due_before_deadline() {
        let t0 = Instant::now();
        let mut s = Schedule::new(t0 + P, P);
        assert_eq!(s.take_due(t0), (0, 0));
    }

    #[test]
    fn late_ticks_are_caught_up() {
        let t0 = Instant::now();
        let mut s = Schedule::new(t0, P);
        // Réveil 15,6 ms après l'échéance (résolution du minuteur de Windows) : deux ticks dus.
        assert_eq!(s.take_due(t0 + Duration::from_micros(15_600)), (2, 0));
        assert_eq!(s.next(), t0 + 2 * P);
        // Sur une seconde de réveils à 15,6 ms, 100 ticks au total.
        let mut total = 2;
        let mut now = t0 + Duration::from_micros(15_600);
        while now < t0 + Duration::from_millis(995) {
            now += Duration::from_micros(15_600);
            total += s.take_due(now).0;
        }
        assert!((99..=101).contains(&total), "total = {total}");
    }

    #[test]
    fn lag_over_one_second_is_dropped() {
        let t0 = Instant::now();
        let mut s = Schedule::new(t0, P);
        let (due, dropped) = s.take_due(t0 + Duration::from_millis(1500));
        assert_eq!(due, 1);
        assert_eq!(dropped, 150);
        assert_eq!(s.next(), t0 + Duration::from_millis(1510));
    }

    #[test]
    fn backlog_is_capped_at_one_second() {
        // 100 ticks d'une seconde en attente au plus : au-delà, les ticks dus sont abandonnés.
        assert_eq!(admitted(0, 3, 100), 3);
        assert_eq!(admitted(98, 3, 100), 2);
        assert_eq!(admitted(100, 3, 100), 0);
        assert_eq!(admitted(120, 3, 100), 0);
    }

    #[test]
    fn schedule_never_owes_more_than_elapsed_periods() {
        // Réveils irréguliers (de 0,1 à 40 ms) : le total dû ne dépasse jamais le nombre de périodes écoulées
        // depuis le départ, et ne prend jamais plus d'une période de retard.
        let t0 = Instant::now();
        let mut s = Schedule::new(t0 + P, P);
        let mut now = t0;
        let mut total = 0u64;
        let mut step = 100u64;
        for _ in 0..2000 {
            step = (step * 7919 + 13) % 40_000 + 100;
            now += Duration::from_micros(step);
            total += u64::from(s.take_due(now).0);
            let periods = ((now - t0).as_nanos() / P.as_nanos()) as u64;
            assert!(total <= periods, "total {total} > {periods} périodes");
            assert!(total + 1 >= periods, "total {total}, {periods} périodes");
        }
    }

    /// Partie temps réel : l'horloge ne livre jamais plus de ticks que de périodes écoulées, quelle que soit la
    /// charge de la machine. Le nombre minimal dépend du temps processeur que reçoit le thread de cadence : il est
    /// vérifié par `clock_delivers_about_100_ticks_per_second`, à lancer seul.
    #[tokio::test]
    async fn clock_never_delivers_ahead_of_time() {
        let start = Instant::now();
        let clock = TickClock::start(P);
        let mut ticks: u128 = 0;
        while start.elapsed() < Duration::from_millis(300) {
            clock.tick().await;
            ticks += 1;
            let periods = start.elapsed().as_nanos() / P.as_nanos();
            assert!(
                ticks <= periods,
                "{ticks} ticks livrés pour {periods} périodes"
            );
        }
        assert!(ticks > 0);
    }

    /// Cadence réelle, sensible à la charge de la machine (un test qui compile en parallèle suffit à la faire
    /// tomber) : `cargo test -p mc-rs-server -- --ignored clock_delivers`.
    #[tokio::test]
    #[ignore]
    async fn clock_delivers_about_100_ticks_per_second() {
        let clock = TickClock::start(P);
        let start = Instant::now();
        let mut ticks = 0;
        while start.elapsed() < Duration::from_millis(500) {
            clock.tick().await;
            ticks += 1;
        }
        assert!((45..=51).contains(&ticks), "ticks = {ticks}");
    }
}
