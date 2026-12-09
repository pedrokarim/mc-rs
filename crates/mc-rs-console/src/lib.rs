//! Console de serveur pour le terminal : journal qui défile, zone de saisie avec complétion et aide
//! en ligne, barre d'état, logo au démarrage. Conception : `dev-docs/41-CONSOLE-INTERACTIVE.md`.
//!
//! La crate ignore tout du serveur qu'elle affiche. Le serveur :
//! - démarre la console avec [`Console::start`], en lui donnant de quoi exécuter une ligne et
//!   réagir à Ctrl+C ;
//! - lui envoie son journal ([`ConsoleHandle::log`], ou la couche [`ConsoleHandle::tracing_layer`]) ;
//! - décrit ses commandes ([`ConsoleHandle::set_commands`]) et donne son état par [`ConsoleHost`].
//!
//! Hors d'un terminal (redirection, service, conteneur sans pseudo-terminal), ou en mode
//! [`ConsoleMode::Plain`], la console lit l'entrée ligne par ligne et écrit le journal tel quel,
//! sans aucune séquence de contrôle.

mod completion;
mod editor;
mod format;
mod history;
mod inline;
#[cfg(feature = "tracing")]
mod layer;
mod plain;
mod spec;
mod text;

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub use completion::{complete, Candidate, Completion, Hint, HintPart};
#[cfg(feature = "tracing")]
pub use layer::ConsoleLayer;
pub use spec::{CommandSpec, ParamKind, ParamSpec};

/// Lignes de journal en attente d'affichage. Au-delà, les suivantes sont comptées puis signalées
/// (elles restent dans le fichier de journal du serveur) : le serveur n'attend jamais le terminal.
const LOG_QUEUE: usize = 8192;

/// Choix de l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConsoleMode {
    /// Interactive dans un terminal, ligne par ligne sinon.
    #[default]
    Auto,
    /// Interactive ; ligne par ligne si le terminal ne le permet pas (raison dans
    /// [`ConsoleHandle::fallback_reason`]).
    Interactive,
    /// Ligne par ligne, comme une console classique.
    Plain,
}

impl ConsoleMode {
    /// `auto`, `interactive` ou `plain`.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "interactive" => Some(Self::Interactive),
            "plain" => Some(Self::Plain),
            _ => None,
        }
    }
}

/// Informations affichées à côté du logo ; la première ligne est le titre.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Banner {
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ConsoleOptions {
    pub mode: ConsoleMode,
    /// Logo et informations au démarrage de la console interactive ; `None` : rien.
    pub banner: Option<Banner>,
    /// Fichier de l'historique des commandes ; `None` : historique en mémoire seulement.
    pub history_file: Option<PathBuf>,
    /// Couleurs (la variable `NO_COLOR` les coupe quoi qu'il arrive).
    pub color: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Une entrée du journal.
#[derive(Debug, Clone)]
pub struct LogRecord {
    pub time: chrono::DateTime<chrono::Local>,
    pub level: Level,
    /// Module émetteur, affiché pour tout ce qui n'est pas INFO.
    pub target: String,
    pub message: String,
}

/// Teinte d'un morceau de la barre d'état.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Normal,
    Good,
    Warn,
    Bad,
    Muted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusItem {
    pub text: String,
    pub tone: Tone,
}

impl StatusItem {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// Ce que la console demande au serveur, depuis son propre thread.
pub trait ConsoleHost: Send + 'static {
    /// Morceaux de la barre d'état ; `None` : garder les précédents (état momentanément illisible).
    fn status(&self) -> Option<Vec<StatusItem>>;

    /// Valeurs du moment pour un paramètre (joueurs connectés pour une cible…) ; `None` : celles
    /// de la description de la commande.
    fn suggest(&self, _kind: &ParamKind) -> Option<Vec<String>> {
        None
    }
}

pub(crate) enum Control {
    Commands(Vec<CommandSpec>),
    Host(Box<dyn ConsoleHost>),
    Shutdown(Sender<()>),
}

pub(crate) struct Shared {
    interactive: bool,
    color: bool,
    /// Le thread de la console tourne et possède le terminal.
    running: AtomicBool,
    dropped: AtomicU64,
    logs: Option<SyncSender<LogRecord>>,
    control: Option<Sender<Control>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    fallback: Option<&'static str>,
}

/// Accès à la console depuis le serveur ; se clone librement.
#[derive(Clone)]
pub struct ConsoleHandle {
    shared: Arc<Shared>,
}

/// Point d'entrée.
pub struct Console;

impl Console {
    /// Démarre la console. `submit` reçoit chaque ligne tapée ; `interrupt` est appelé quand
    /// l'utilisateur confirme Ctrl+C dans la console interactive (en mode ligne par ligne, Ctrl+C
    /// reste un signal que le serveur traite lui-même).
    pub fn start(
        options: ConsoleOptions,
        submit: impl Fn(String) + Send + 'static,
        interrupt: impl Fn() + Send + 'static,
    ) -> ConsoleHandle {
        let color = options.color && std::env::var_os("NO_COLOR").is_none();
        let unavailable = interactive_unavailable();
        let interactive = options.mode != ConsoleMode::Plain && unavailable.is_none();
        let fallback = match options.mode {
            ConsoleMode::Interactive => unavailable,
            _ => None,
        };

        if !interactive {
            plain::spawn_stdin_reader(Box::new(submit));
            return ConsoleHandle {
                shared: Arc::new(Shared {
                    interactive: false,
                    color,
                    running: AtomicBool::new(false),
                    dropped: AtomicU64::new(0),
                    logs: None,
                    control: None,
                    thread: Mutex::new(None),
                    fallback,
                }),
            };
        }

        let (log_tx, log_rx): (SyncSender<LogRecord>, Receiver<LogRecord>) =
            mpsc::sync_channel(LOG_QUEUE);
        let (control_tx, control_rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            interactive: true,
            color,
            running: AtomicBool::new(true),
            dropped: AtomicU64::new(0),
            logs: Some(log_tx),
            control: Some(control_tx),
            thread: Mutex::new(None),
            fallback: None,
        });
        let setup = inline::Setup {
            color,
            banner: options.banner,
            history_file: options.history_file,
            submit: Box::new(submit),
            interrupt: Box::new(interrupt),
        };
        let thread_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("mc-rs-console".to_string())
            .spawn(move || inline::run(setup, thread_shared, log_rx, control_rx));
        match spawned {
            Ok(thread) => {
                if let Ok(mut slot) = shared.thread.lock() {
                    *slot = Some(thread);
                }
            }
            Err(_) => shared.running.store(false, Ordering::SeqCst),
        }
        ConsoleHandle { shared }
    }
}

impl ConsoleHandle {
    /// La console interactive est en place (sinon : ligne par ligne).
    pub fn is_interactive(&self) -> bool {
        self.shared.interactive
    }

    /// Pourquoi le mode interactif demandé n'a pas pu s'ouvrir.
    pub fn fallback_reason(&self) -> Option<&'static str> {
        self.shared.fallback
    }

    /// Affiche une entrée du journal. Ne bloque jamais : si l'affichage prend du retard, l'entrée
    /// est comptée et signalée.
    pub fn log(&self, record: LogRecord) {
        if self.shared.running.load(Ordering::SeqCst) {
            if let Some(logs) = &self.shared.logs {
                match logs.try_send(record) {
                    Ok(()) => return,
                    Err(TrySendError::Full(_)) => {
                        self.shared.dropped.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                    Err(TrySendError::Disconnected(record)) => {
                        self.print_plain(&record);
                        return;
                    }
                }
            }
        }
        self.print_plain(&record);
    }

    fn print_plain(&self, record: &LogRecord) {
        let mut out = std::io::stdout().lock();
        for line in format::log_lines(record) {
            let _ = writeln!(out, "{}", line.to_ansi(self.shared.color));
        }
    }

    /// Remplace la liste des commandes proposées.
    pub fn set_commands(&self, commands: Vec<CommandSpec>) {
        self.send(Control::Commands(commands));
    }

    /// Branche la source de l'état du serveur (barre d'état, valeurs du moment).
    pub fn attach_host(&self, host: impl ConsoleHost) {
        self.send(Control::Host(Box::new(host)));
    }

    fn send(&self, control: Control) {
        if let Some(sender) = &self.shared.control {
            let _ = sender.send(control);
        }
    }

    /// Affiche le journal en attente, efface la zone de saisie et rend le terminal dans son état
    /// d'origine. Le journal qui suit s'écrit ligne par ligne.
    pub fn shutdown(&self) {
        if !self.shared.running.load(Ordering::SeqCst) {
            return;
        }
        let (ack_tx, ack_rx) = mpsc::channel();
        self.send(Control::Shutdown(ack_tx));
        // Un terminal disparu (fenêtre fermée, session tmux tuée) peut bloquer le thread dans une
        // lecture : sans réponse, il est laissé de côté, le processus n'attend pas.
        if ack_rx.recv_timeout(Duration::from_secs(2)).is_ok() {
            let thread = self.shared.thread.lock().ok().and_then(|mut t| t.take());
            if let Some(thread) = thread {
                let _ = thread.join();
            }
        }
        self.shared.running.store(false, Ordering::SeqCst);
        restore_terminal();
    }

    #[cfg(feature = "tracing")]
    /// Couche `tracing` qui envoie chaque événement à la console.
    pub fn tracing_layer(&self) -> ConsoleLayer {
        ConsoleLayer::new(self.clone())
    }
}

/// Le terminal est en mode brut (console interactive en place).
static RAW_ACTIVE: AtomicBool = AtomicBool::new(false);

/// La console interactive possède le terminal : rien d'autre ne doit y écrire.
pub fn is_active() -> bool {
    RAW_ACTIVE.load(Ordering::SeqCst)
}

/// Rend le terminal (mode brut coupé, curseur visible). Sans effet si la console interactive ne
/// tourne pas ; à appeler avant de quitter le processus par un autre chemin que
/// [`ConsoleHandle::shutdown`], par exemple sur un panic du thread principal.
pub fn restore_terminal() {
    if RAW_ACTIVE.swap(false, Ordering::SeqCst) {
        let mut out = std::io::stdout();
        let _ = crossterm::execute!(out, crossterm::cursor::Show);
        #[cfg(not(windows))]
        let _ = crossterm::execute!(out, crossterm::event::DisableBracketedPaste);
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = out.write_all(b"\r\n");
        let _ = out.flush();
    }
}

/// Raison pour laquelle la console interactive ne peut pas s'ouvrir ici.
fn interactive_unavailable() -> Option<&'static str> {
    if !std::io::stdin().is_terminal() {
        return Some("standard input is not a terminal");
    }
    if !std::io::stdout().is_terminal() {
        return Some("standard output is not a terminal");
    }
    if std::env::var("TERM").is_ok_and(|term| term == "dumb") {
        return Some("TERM is dumb");
    }
    #[cfg(windows)]
    if !crossterm::ansi_support::supports_ansi() {
        return Some("the terminal does not support ANSI sequences");
    }
    None
}
