//! Console interactive : un thread possède le terminal, lit les touches, imprime le journal reçu par
//! canal et redessine la zone du bas. Le serveur ne fait jamais d'entrée-sortie terminal lui-même.

mod screen;
mod view;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::Color;
use crossterm::terminal;

use crate::completion::{complete, Completion};
use crate::editor::LineEditor;
use crate::format;
use crate::history::History;
use crate::spec::CommandSpec;
use crate::text::{Line, Style};
use crate::{Banner, ConsoleHost, Control, LogRecord, Shared, StatusItem, Tone, RAW_ACTIVE};

use screen::Screen;
use view::{compose, ViewInput};

/// Attente maximale d'une touche avant de regarder le journal : l'affichage suit à 40 images par
/// seconde au plus.
const POLL: Duration = Duration::from_millis(25);
/// Rafraîchissement de la barre d'état.
const STATUS_EVERY: Duration = Duration::from_millis(500);
/// Délai pour confirmer Ctrl+C.
const CONFIRM_WINDOW: Duration = Duration::from_secs(2);
/// Entrées du journal imprimées par image ; le reste attend l'image suivante.
const LOGS_PER_FRAME: usize = 2000;

pub(crate) struct Setup {
    pub color: bool,
    pub banner: Option<Banner>,
    pub history_file: Option<PathBuf>,
    pub submit: Box<dyn Fn(String) + Send>,
    pub interrupt: Box<dyn Fn() + Send>,
}

/// Rend le terminal quand le thread s'arrête, y compris sur panic.
struct TerminalGuard {
    shared: Arc<Shared>,
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        self.shared.running.store(false, Ordering::SeqCst);
        crate::restore_terminal();
    }
}

struct App {
    screen: Screen,
    editor: LineEditor,
    history: History,
    commands: Vec<CommandSpec>,
    host: Option<Box<dyn ConsoleHost>>,
    completion: Completion,
    selected: usize,
    /// La sélection a été déplacée aux flèches : Entrée la prend au lieu d'envoyer la ligne.
    touched: bool,
    /// Liste fermée par Échap jusqu'à la prochaine modification.
    dismissed: bool,
    status: Vec<StatusItem>,
    notice: Option<(Line, Instant)>,
    confirm_until: Option<Instant>,
    stopping: bool,
    width: usize,
    height: usize,
    submit: Box<dyn Fn(String) + Send>,
    interrupt: Box<dyn Fn() + Send>,
}

pub(crate) fn run(
    setup: Setup,
    shared: Arc<Shared>,
    logs: Receiver<LogRecord>,
    control: Receiver<Control>,
) {
    let _guard = TerminalGuard {
        shared: shared.clone(),
    };
    if terminal::enable_raw_mode().is_err() {
        return;
    }
    RAW_ACTIVE.store(true, Ordering::SeqCst);
    #[cfg(not(windows))]
    let _ = crossterm::execute!(std::io::stdout(), crossterm::event::EnableBracketedPaste);

    let (width, height) = terminal::size()
        .map(|(w, h)| (w as usize, h as usize))
        .unwrap_or((80, 24));
    let mut app = App {
        screen: Screen::new(setup.color),
        editor: LineEditor::default(),
        history: History::load(setup.history_file),
        commands: Vec::new(),
        host: None,
        completion: Completion::default(),
        selected: 0,
        touched: false,
        dismissed: false,
        status: vec![StatusItem::new("starting", Tone::Muted)],
        notice: None,
        confirm_until: None,
        stopping: false,
        width,
        height,
        submit: setup.submit,
        interrupt: setup.interrupt,
    };
    let banner = setup
        .banner
        .map(|b| format::banner_lines(&b, width))
        .unwrap_or_default();
    let _ = app.draw(&banner);

    let mut last_status = Instant::now() - STATUS_EVERY;
    let mut reported_drops = 0u64;
    loop {
        let mut printed = Vec::new();
        let mut dirty = false;

        loop {
            match control.try_recv() {
                Ok(Control::Commands(commands)) => {
                    app.commands = commands;
                    app.refresh_completion();
                    dirty = true;
                }
                Ok(Control::Host(host)) => {
                    app.host = Some(host);
                    last_status = Instant::now() - STATUS_EVERY;
                }
                Ok(Control::Shutdown(ack)) => {
                    while let Ok(record) = logs.try_recv() {
                        printed.extend(format::log_lines(&record));
                    }
                    let _ = app.screen.finish(&printed);
                    drop(_guard);
                    let _ = ack.send(());
                    return;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let _ = app.screen.finish(&printed);
                    return;
                }
            }
        }

        for _ in 0..LOGS_PER_FRAME {
            match logs.try_recv() {
                Ok(record) => printed.extend(format::log_lines(&record)),
                Err(_) => break,
            }
        }
        let dropped = shared.dropped.load(Ordering::Relaxed);
        if dropped > reported_drops {
            printed.push(Line::new().with(
                format!(
                    "{} log lines were not shown here (the console could not keep up); they are in the log file",
                    dropped - reported_drops
                ),
                Style::fg(Color::Yellow),
            ));
            reported_drops = dropped;
        }

        if event::poll(if printed.is_empty() {
            POLL
        } else {
            Duration::ZERO
        })
        .unwrap_or(false)
        {
            // Une erreur de lecture (terminal fermé) arrête la saisie ; le journal continue de
            // s'afficher tant que la sortie le permet.
            while let Ok(event) = event::read() {
                dirty |= app.handle(event);
                if !event::poll(Duration::ZERO).unwrap_or(false) {
                    break;
                }
            }
        }

        if last_status.elapsed() >= STATUS_EVERY {
            last_status = Instant::now();
            dirty |= app.refresh_status();
        }
        if let Some((_, until)) = &app.notice {
            if Instant::now() >= *until && !app.stopping {
                app.notice = None;
                dirty = true;
            }
        }

        if dirty || !printed.is_empty() {
            let _ = app.draw(&printed);
        }
    }
}

impl App {
    fn draw(&mut self, printed: &[Line]) -> std::io::Result<()> {
        let ghost = self.ghost();
        let region = compose(&ViewInput {
            text: self.editor.text(),
            cursor: self.editor.cursor(),
            ghost: ghost.as_deref(),
            completion: &self.completion,
            list_visible: self.list_visible(),
            selected: self.selected,
            notice: self.notice.as_ref().map(|(line, _)| line),
            status: &self.status,
            width: self.width,
            height: self.height,
        });
        self.screen.frame(printed, &region)
    }

    fn refresh_status(&mut self) -> bool {
        let Some(status) = self.host.as_ref().and_then(|host| host.status()) else {
            return false;
        };
        if status == self.status {
            return false;
        }
        self.status = status;
        true
    }

    fn refresh_completion(&mut self) {
        let host = self.host.as_deref();
        self.completion = complete(self.editor.before_cursor(), &self.commands, &|kind| {
            host.and_then(|h| h.suggest(kind))
        });
        self.selected = 0;
        self.touched = false;
    }

    fn list_visible(&self) -> bool {
        let candidates = &self.completion.candidates;
        !self.dismissed
            && !self.editor.text().trim().is_empty()
            && !candidates.is_empty()
            && !(candidates.len() == 1
                && candidates[0]
                    .value
                    .eq_ignore_ascii_case(&self.completion.partial))
    }

    /// Fin de la suggestion choisie, si elle prolonge le mot tapé.
    fn ghost(&self) -> Option<String> {
        let partial = &self.completion.partial;
        if partial.is_empty() || !self.editor.at_end() || !self.list_visible() {
            return None;
        }
        let candidate = self.completion.candidates.get(self.selected)?;
        let head = candidate.value.get(..partial.len())?;
        if !head.eq_ignore_ascii_case(partial) {
            return None;
        }
        Some(candidate.value[partial.len()..].to_string())
    }

    /// Remplace le mot en cours par la suggestion choisie, suivie d'une espace.
    fn accept(&mut self) -> bool {
        let Some(candidate) = self.completion.candidates.get(self.selected) else {
            return false;
        };
        let value = format!("{} ", candidate.value);
        self.editor
            .replace_before_cursor(self.completion.replace_from, &value);
        self.after_edit();
        true
    }

    fn after_edit(&mut self) {
        self.dismissed = false;
        self.history.reset();
        self.refresh_completion();
    }

    fn set_notice(&mut self, text: &str, color: Color, duration: Duration) {
        self.notice = Some((
            Line::new().with(text, Style::fg(color)),
            Instant::now() + duration,
        ));
    }

    fn submit_line(&mut self) -> Option<Line> {
        let line = self.editor.text().trim().to_string();
        if line.is_empty() {
            return None;
        }
        self.history.push(&line);
        self.editor.clear();
        self.after_edit();
        (self.submit)(line.clone());
        Some(format::echo_line(&line))
    }

    fn ctrl_c(&mut self) {
        if !self.editor.is_empty() {
            self.editor.clear();
            self.after_edit();
            return;
        }
        if self.stopping {
            return;
        }
        if self
            .confirm_until
            .is_some_and(|until| Instant::now() < until)
        {
            self.confirm_until = None;
            self.stopping = true;
            self.set_notice(
                "Stopping the server…",
                Color::Yellow,
                Duration::from_secs(60),
            );
            (self.interrupt)();
        } else {
            self.confirm_until = Some(Instant::now() + CONFIRM_WINDOW);
            self.set_notice(
                "Press Ctrl+C again to stop the server",
                Color::Yellow,
                CONFIRM_WINDOW,
            );
        }
    }

    /// Traite un événement ; `true` si la zone doit être redessinée.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => self.key(key),
            Event::Paste(text) => {
                let flat: String = text
                    .chars()
                    .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                    .collect();
                self.editor.insert_str(&flat);
                self.after_edit();
                true
            }
            Event::Resize(width, height) => {
                self.screen.resized(width as usize);
                self.width = width as usize;
                self.height = height as usize;
                true
            }
            _ => false,
        }
    }

    fn key(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Release {
            return false;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // AltGr se lit Ctrl+Alt sous Windows : `@`, `[`, `]` d'un clavier AZERTY sont des caractères.
        let alt_gr = ctrl && key.modifiers.contains(KeyModifiers::ALT);
        let list = self.list_visible();
        match key.code {
            KeyCode::Char(c) if ctrl && !alt_gr => match c.to_ascii_lowercase() {
                'c' => self.ctrl_c(),
                'a' => self.editor.home(),
                'e' => self.editor.end(),
                'u' => {
                    self.editor.kill_before();
                    self.after_edit();
                }
                'k' => {
                    self.editor.kill_after();
                    self.after_edit();
                }
                'w' => {
                    self.editor.delete_word_before();
                    self.after_edit();
                }
                'h' => {
                    self.editor.backspace();
                    self.after_edit();
                }
                'l' => {
                    let _ = crossterm::execute!(
                        std::io::stdout(),
                        terminal::Clear(terminal::ClearType::All),
                        crossterm::cursor::MoveTo(0, 0)
                    );
                    self.screen = Screen::new(self.screen_color());
                }
                _ => return false,
            },
            KeyCode::Char(c) => {
                self.editor.insert(c);
                self.after_edit();
            }
            KeyCode::Enter => {
                if list && self.touched {
                    self.accept();
                } else if let Some(echo) = self.submit_line() {
                    let _ = self.draw(&[echo]);
                    return false;
                }
            }
            KeyCode::Tab => {
                if list {
                    self.accept();
                } else {
                    self.dismissed = false;
                    self.refresh_completion();
                }
            }
            KeyCode::BackTab if list => {
                self.selected = self
                    .selected
                    .checked_sub(1)
                    .unwrap_or(self.completion.candidates.len() - 1);
                self.touched = true;
            }
            KeyCode::Up if list => {
                self.selected = self
                    .selected
                    .checked_sub(1)
                    .unwrap_or(self.completion.candidates.len() - 1);
                self.touched = true;
            }
            KeyCode::Down if list => {
                self.selected = (self.selected + 1) % self.completion.candidates.len();
                self.touched = true;
            }
            KeyCode::Up => {
                if let Some(line) = self.history.previous(self.editor.text()) {
                    let line = line.to_string();
                    self.editor.set(line);
                    self.dismissed = true;
                    self.refresh_completion();
                }
            }
            KeyCode::Down => {
                if let Some(line) = self.history.next() {
                    let line = line.to_string();
                    self.editor.set(line);
                    self.dismissed = true;
                    self.refresh_completion();
                }
            }
            KeyCode::Esc => {
                if list {
                    self.dismissed = true;
                } else {
                    self.notice = None;
                }
            }
            KeyCode::Backspace if ctrl => {
                self.editor.delete_word_before();
                self.after_edit();
            }
            KeyCode::Backspace => {
                self.editor.backspace();
                self.after_edit();
            }
            KeyCode::Delete => {
                self.editor.delete();
                self.after_edit();
            }
            KeyCode::Left => {
                self.editor.left();
                self.refresh_completion();
            }
            KeyCode::Right => {
                if self.editor.at_end() && self.ghost().is_some() {
                    self.accept();
                } else {
                    self.editor.right();
                    self.refresh_completion();
                }
            }
            KeyCode::Home => {
                self.editor.home();
                self.refresh_completion();
            }
            KeyCode::End => {
                self.editor.end();
                self.refresh_completion();
            }
            _ => return false,
        }
        true
    }

    fn screen_color(&self) -> bool {
        self.screen.color()
    }
}
