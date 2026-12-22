//! Centralized logging initialization.
//!
//! Inspired by PocketMine-MP `MainLogger` + `MainLoggerThread` :
//! - Sortie simultanée stdout + fichier, chacune pouvant être coupée
//! - ANSI coloré configurable côté stdout
//! - Rotation configurable (daily / hourly / minutely / never) + limite d'archives
//! - Writers fichier et stdout non-bloquants (un thread dédié chacun, `tracing-appender`)
//! - Format de ligne : `HH:MM:SS.mmm  LEVEL  target: message`
//! - Niveau par défaut via config ; `RUST_LOG` env var prend toujours le dessus

use std::fmt as stdfmt;
use std::path::Path;
use std::time::Duration;

use tokio::sync::broadcast;
use tracing::field::Visit;
use tracing_appender::non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer, Registry};

use crate::config::LoggingSection;

/// Horloge locale formatée `HH:MM:SS.mmm` (comme PMMP `MainLogger`).
struct LocalClock;

impl FormatTime for LocalClock {
    fn format_time(&self, w: &mut Writer<'_>) -> std::fmt::Result {
        write!(w, "{}", chrono::Local::now().format("%H:%M:%S%.3f"))
    }
}

/// Garde à garder vivante pendant toute la durée du process : son `Drop` vide les writers non-bloquants et ferme
/// le fichier.
#[must_use = "The LogGuard must stay alive for the entire process lifetime; drop flushes pending logs."]
pub struct LogGuard {
    file_worker: Option<WorkerGuard>,
    stdout_worker: Option<WorkerGuard>,
}

/// Longest wait for the last lines of stdout when the process stops.
const STDOUT_FLUSH_LIMIT: Duration = Duration::from_secs(2);

impl Drop for LogGuard {
    fn drop(&mut self) {
        drop(self.file_worker.take());
        let Some(worker) = self.stdout_worker.take() else {
            return;
        };
        // On another thread: when its queue is full, the guard itself prints on stdout, and an output that nobody reads
        // would hold the end of the process.
        let (done, finished) = std::sync::mpsc::channel();
        let released = std::thread::Builder::new().spawn(move || {
            drop(worker);
            let _ = done.send(());
        });
        if released.is_ok() {
            let _ = finished.recv_timeout(STDOUT_FLUSH_LIMIT);
        }
    }
}

/// Writer that hands its lines to a thread of its own. A host that redirects stdout without reading it blocks the write
/// once the pipe is full; the main loop logs, so it must never wait there. A full queue drops lines.
fn background_writer<W: std::io::Write + Send + 'static>(out: W) -> (NonBlocking, WorkerGuard) {
    NonBlockingBuilder::default()
        .thread_name("stdout-log")
        .finish(out)
}

fn stdout_layer<S>(writer: NonBlocking, ansi: bool) -> Box<dyn Layer<S> + Send + Sync>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    fmt::layer()
        .with_writer(writer)
        .with_ansi(ansi)
        .with_timer(LocalClock)
        .with_target(true)
        .with_level(true)
        .boxed()
}

fn parse_rotation(value: &str) -> Rotation {
    match value.to_ascii_lowercase().as_str() {
        "minutely" => Rotation::MINUTELY,
        "hourly" => Rotation::HOURLY,
        "daily" => Rotation::DAILY,
        "never" => Rotation::NEVER,
        _ => Rotation::DAILY,
    }
}

/// Initialise le sous-système de logs à partir de la section `[logging]` de
/// `server.toml`.
///
/// - `RUST_LOG` (env var) prend le dessus sur `cfg.level` si définie.
/// - `cfg.stdout = false` coupe totalement la sortie console.
/// - `cfg.file   = false` désactive l'écriture sur disque.
/// - `cfg.rotation = "never"` produit un seul fichier `server.log` sans date.
///
/// À appeler **une seule fois** en tout début de `main()`, *après* avoir chargé
/// la config (voir `ServerConfig::load`), *avant* toute autre initialisation.
/// `console` : console interactive du terminal ; quand elle est en place, le journal du terminal passe
/// par elle au lieu d'être écrit directement sur la sortie standard.
pub fn init(
    cfg: &LoggingSection,
    webui_log_tx: Option<broadcast::Sender<mc_rs_webui::LogLine>>,
    console: Option<&mc_rs_console::ConsoleHandle>,
) -> LogGuard {
    let mut filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&cfg.level));
    let source = std::env::var("RUST_LOG").unwrap_or_else(|_| cfg.level.clone());
    // Bibliothèques WebRTC de NetherNet : réduites aux erreurs, sauf si le filtre les nomme.
    if !mc_rs_nethernet::LOG_TARGETS
        .iter()
        .any(|target| source.contains(target))
    {
        for target in mc_rs_nethernet::LOG_TARGETS {
            if let Ok(directive) = format!("{target}=error").parse() {
                filter = filter.add_directive(directive);
            }
        }
    }

    let interactive = console.filter(|c| c.is_interactive());
    let console_layer = interactive
        .filter(|_| cfg.stdout)
        .map(|c| c.tracing_layer().boxed());
    let (stdout_layer, stdout_worker) = (cfg.stdout && interactive.is_none())
        .then(|| {
            let (writer, guard) = background_writer(std::io::stdout());
            (stdout_layer(writer, cfg.ansi), guard)
        })
        .unzip();

    let (file_layer, file_worker) = if cfg.file {
        let dir = Path::new(&cfg.directory);
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!(
                "warning: failed to create log directory {}: {e}",
                dir.display()
            );
        }

        let rotation = parse_rotation(&cfg.rotation);
        let mut builder = RollingFileAppender::builder()
            .rotation(rotation)
            .filename_prefix("server")
            .filename_suffix("log");
        if cfg.max_files > 0 {
            builder = builder.max_log_files(cfg.max_files);
        }
        let appender = builder
            .build(dir)
            .expect("failed to initialize rolling file log appender");

        let (writer, guard) = tracing_appender::non_blocking(appender);
        let layer = fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_timer(LocalClock)
            .with_target(true)
            .with_level(true)
            .boxed();
        (Some(layer), Some(guard))
    } else {
        (None, None)
    };

    let webui_layer = webui_log_tx.map(|tx| WebUiBroadcastLayer { tx }.boxed());

    Registry::default()
        .with(filter)
        .with(stdout_layer)
        .with(console_layer)
        .with(file_layer)
        .with(webui_layer)
        .init();

    LogGuard {
        file_worker,
        stdout_worker,
    }
}

/// Layer tracing qui sérialise chaque `Event` en `mc_rs_webui::LogLine` et
/// push dans un `broadcast::Sender`. Non-bloquant : si le channel est full
/// (aucun receiver ou lag), la ligne est silencieusement droppée — priorité à
/// ne pas freiner la main loop pour un panel admin.
struct WebUiBroadcastLayer {
    tx: broadcast::Sender<mc_rs_webui::LogLine>,
}

struct MessageVisitor {
    message: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn stdfmt::Debug) {
        if field.name() == "message" {
            use std::fmt::Write;
            let _ = write!(&mut self.message, "{:?}", value);
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        }
    }
}

impl<S: tracing::Subscriber> Layer<S> for WebUiBroadcastLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let mut visitor = MessageVisitor {
            message: String::new(),
        };
        event.record(&mut visitor);
        let meta = event.metadata();
        let line = mc_rs_webui::LogLine {
            ts: chrono::Local::now().format("%H:%M:%S%.3f").to_string(),
            level: meta.level().to_string(),
            target: meta.target().to_string(),
            message: visitor.message,
        };
        // send renvoie Err uniquement si aucun receiver — on ignore.
        let _ = self.tx.send(line);
    }
}

/// Installe un hook de panic qui **persiste le crash de façon synchrone sur
/// disque** avant que le process ne meure.
///
/// Pourquoi pas `tracing::error!` seul : le writer fichier est
/// `tracing-appender::non_blocking` (thread worker + buffer). Lors d'un panic,
/// le process termine avant que le worker n'ait flushé son buffer → la ligne
/// panic n'atteint jamais le disque. Et `/launch` lance le serveur en
/// background sans redirection → stdout/stderr partent dans le vide.
///
/// Ce hook écrit donc **directement** (`std::fs`, append, flush explicite)
/// dans `<log_dir>/CRASH-<timestamp>.log` avec la backtrace complète, sans
/// dépendre d'aucun writer asynchrone. On garde aussi `tracing::error!` +
/// stdout/stderr pour les cas où ils sont disponibles (console attachée,
/// thread non fatal).
pub fn install_panic_hook(log_dir: impl Into<std::path::PathBuf>) {
    let log_dir = log_dir.into();
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic payload>".to_string()
        };
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());

        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>").to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let ts_file = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S");

        let dump = format!(
            "==== PANIC ====\n\
             time:     {ts}\n\
             thread:   {thread_name}\n\
             location: {location}\n\
             payload:  {payload}\n\
             --- backtrace ---\n{backtrace}\n\
             ================\n"
        );

        // 1) Écriture SYNCHRONE et directe sur disque — le seul canal fiable
        //    pendant un panic. On crée le dossier au cas où.
        let _ = std::fs::create_dir_all(&log_dir);
        let crash_path = log_dir.join(format!("CRASH-{ts_file}.log"));
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&crash_path)
        {
            use std::io::Write;
            let _ = f.write_all(dump.as_bytes());
            let _ = f.flush();
            let _ = f.sync_all();
        }

        // 2) Best-effort : tracing (peut être perdu si writer async) + console.
        // Le thread principal qui panique arrête le processus : le terminal est rendu avant d'y écrire.
        // Ailleurs (tâche tokio), le serveur continue et la console interactive garde le terminal :
        // le message passe par le journal, le détail reste dans le fichier CRASH.
        if thread_name == "main" {
            mc_rs_console::restore_terminal();
        }
        tracing::error!(target: "panic", "thread '{thread_name}' panicked at {location}: {payload}");
        if mc_rs_console::is_active() {
            return;
        }
        let _ = std::io::Write::write_all(&mut std::io::stderr(), dump.as_bytes());
        let _ = std::io::Write::flush(&mut std::io::stderr());
        let _ = std::io::Write::write_all(&mut std::io::stdout(), dump.as_bytes());
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::{mpsc, Arc, Mutex};
    use std::time::Instant;

    /// Output that nobody reads: the write waits until the sender of the channel goes away.
    struct Blocked(mpsc::Receiver<()>);

    impl Write for Blocked {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct Shared(Arc<Mutex<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Logs `lines` lines through the stdout layer, then gives its guard back.
    fn log_lines<W: Write + Send + 'static>(out: W, lines: usize) -> LogGuard {
        let (writer, guard) = background_writer(out);
        let subscriber = Registry::default().with(stdout_layer(writer, false));
        tracing::subscriber::with_default(subscriber, || {
            for i in 0..lines {
                tracing::info!("line {i}");
            }
        });
        LogGuard {
            file_worker: None,
            stdout_worker: Some(guard),
        }
    }

    #[test]
    fn a_blocked_output_holds_neither_the_logger_nor_the_stop() {
        let (unblock, wait) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let guard = log_lines(Blocked(wait), 1_000);
            done.send("logged").unwrap();
            let start = Instant::now();
            drop(guard);
            assert!(start.elapsed() <= STDOUT_FLUSH_LIMIT + Duration::from_secs(1));
            done.send("stopped").unwrap();
        });
        let limit = Duration::from_secs(10);
        assert_eq!(finished.recv_timeout(limit), Ok("logged"));
        assert_eq!(finished.recv_timeout(limit), Ok("stopped"));
        drop(unblock);
    }

    #[test]
    fn the_last_lines_are_written_before_the_stop() {
        let out = Shared::default();
        drop(log_lines(out.clone(), 500));
        let text = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
        assert_eq!(text.lines().count(), 500);
        assert!(text.trim_end().ends_with("line 499"), "{text}");
    }
}
