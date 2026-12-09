//! Branchement de la console du terminal (crate `mc-rs-console`) : choix du mode (ligne de commande
//! puis `[console]` de `server.toml`), logo, et état du serveur pour la barre d'état et les
//! suggestions, lu dans l'instantané que tient aussi le webui.

use std::sync::Arc;

use mc_rs_console::{
    Banner, ConsoleHandle, ConsoleHost, ConsoleMode, ConsoleOptions, ParamKind, StatusItem, Tone,
};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::RwLock;
use tracing::info;

use crate::config::ServerConfig;

/// Réglages de la console tirés de la ligne de commande.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ConsoleArgs {
    pub mode: Option<ConsoleMode>,
    pub no_banner: bool,
    /// Arguments non reconnus, signalés une fois le journal prêt.
    pub ignored: Vec<String>,
}

impl ConsoleArgs {
    /// `--console=<auto|interactive|plain>` (ou `--console <mode>`), `--no-banner`.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut parsed = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let value = if arg == "--console" {
                args.next()
            } else {
                arg.strip_prefix("--console=").map(String::from)
            };
            if arg == "--no-banner" {
                parsed.no_banner = true;
            } else if let Some(mode) = value.as_deref().and_then(ConsoleMode::parse) {
                parsed.mode = Some(mode);
            } else {
                parsed.ignored.push(match value {
                    Some(value) if arg == "--console" => format!("{arg} {value}"),
                    _ => arg,
                });
            }
        }
        parsed
    }
}

/// Démarre la console : chaque ligne tapée part dans `console_tx`, comme les commandes du webui ; un
/// Ctrl+C confirmé y envoie `stop`. Renvoie aussi les remarques à journaliser une fois le journal prêt.
pub fn start(
    config: &ServerConfig,
    args: &ConsoleArgs,
    console_tx: UnboundedSender<String>,
) -> (ConsoleHandle, Vec<String>) {
    let mut notes = Vec::new();
    let configured = ConsoleMode::parse(&config.console.mode).unwrap_or_else(|| {
        notes.push(format!(
            "[console] mode = \"{}\" is not auto, interactive or plain; using auto",
            config.console.mode
        ));
        ConsoleMode::Auto
    });
    for arg in &args.ignored {
        notes.push(format!("Unknown command-line argument ignored: {arg}"));
    }
    let banner = (config.console.banner && !args.no_banner).then(|| banner(config));
    let history_file = (!config.console.history_file.trim().is_empty())
        .then(|| config.console.history_file.clone().into());
    let submit_tx = console_tx.clone();
    let handle = mc_rs_console::Console::start(
        ConsoleOptions {
            mode: args.mode.unwrap_or(configured),
            banner,
            history_file,
            color: config.logging.ansi,
        },
        move |line| {
            let _ = submit_tx.send(line);
        },
        move || {
            info!("Ctrl+C received, stopping the server as the stop command does");
            let _ = console_tx.send("stop".to_string());
        },
    );
    if let Some(reason) = handle.fallback_reason() {
        notes.push(format!(
            "Interactive console unavailable ({reason}); using the plain console"
        ));
    }
    (handle, notes)
}

/// Rend le terminal quand `main` se termine, quel que soit le chemin (échec au démarrage compris) :
/// sans lui, une sortie anticipée laisserait le terminal en mode brut.
pub struct ShutdownGuard(pub ConsoleHandle);

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

fn banner(config: &ServerConfig) -> Banner {
    let mut lines = vec![
        format!("mc-rs {}", env!("CARGO_PKG_VERSION")),
        format!(
            "Bedrock {} · protocol {}",
            mc_rs_proto::MINECRAFT_VERSION,
            mc_rs_proto::CURRENT_PROTOCOL
        ),
        format!(
            "world {} · {} · {}",
            config.world.name, config.gameplay.gamemode, config.gameplay.difficulty
        ),
        format!(
            "port {} · {}",
            config.server.port,
            if config.nethernet.enabled {
                "RakNet + NetherNet"
            } else {
                "RakNet"
            }
        ),
    ];
    if config.webui.enabled {
        lines.push(format!("webui http://{}", config.webui.bind));
    }
    Banner { lines }
}

/// État du serveur vu par la console : l'instantané que la boucle principale met à jour pour le webui.
pub struct ServerHost {
    pub snapshot: Arc<RwLock<mc_rs_webui::ServerSnapshot>>,
}

impl ConsoleHost for ServerHost {
    fn status(&self) -> Option<Vec<StatusItem>> {
        let snapshot = self.snapshot.try_read().ok()?;
        Some(status_items(&snapshot))
    }

    fn suggest(&self, kind: &ParamKind) -> Option<Vec<String>> {
        match kind {
            ParamKind::Target => {
                let snapshot = self.snapshot.try_read().ok()?;
                let mut names: Vec<String> =
                    snapshot.players.iter().map(|p| p.name.clone()).collect();
                names.sort_by_key(|name| name.to_ascii_lowercase());
                Some(names)
            }
            _ => None,
        }
    }
}

fn status_items(snapshot: &mc_rs_webui::ServerSnapshot) -> Vec<StatusItem> {
    if snapshot.total_ticks == 0 {
        return vec![StatusItem::new("starting", Tone::Muted)];
    }
    let tps_tone = if snapshot.tps >= 19.5 {
        Tone::Good
    } else if snapshot.tps >= 15.0 {
        Tone::Warn
    } else {
        Tone::Bad
    };
    let mut items = vec![
        StatusItem::new(format!("{:.1} TPS", snapshot.tps), tps_tone),
        StatusItem::new(
            format!(
                "{}/{} players",
                snapshot.players.len(),
                snapshot.max_players
            ),
            Tone::Normal,
        ),
    ];
    let mem = snapshot.system.mem_mb;
    if mem > 0.0 {
        items.push(StatusItem::new(
            if mem >= 1024.0 {
                format!("{:.1} GB", mem / 1024.0)
            } else {
                format!("{mem:.0} MB")
            },
            Tone::Normal,
        ));
    }
    items.push(StatusItem::new(
        world_clock(snapshot.world_time),
        Tone::Normal,
    ));
    if snapshot.weather != "clear" {
        items.push(StatusItem::new(snapshot.weather.clone(), Tone::Normal));
    }
    items
}

/// Jour et heure de la partie : le tick 0 est 6 h du matin du premier jour, une journée dure 24 000.
fn world_clock(time: i64) -> String {
    let time = time.max(0);
    let day = time / 24_000 + 1;
    let in_day = time % 24_000;
    let hour = (in_day / 1000 + 6) % 24;
    let minute = (in_day % 1000) * 60 / 1000;
    format!("day {day}, {hour:02}:{minute:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> ConsoleArgs {
        ConsoleArgs::parse(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn command_line_overrides() {
        assert_eq!(args(&["--console=plain"]).mode, Some(ConsoleMode::Plain));
        assert_eq!(
            args(&["--console", "interactive"]).mode,
            Some(ConsoleMode::Interactive)
        );
        let parsed = args(&["--no-banner", "--console=fancy", "--verbose"]);
        assert!(parsed.no_banner);
        assert_eq!(parsed.mode, None);
        assert_eq!(parsed.ignored, ["--console=fancy", "--verbose"]);
    }

    #[test]
    fn world_clock_starts_at_six() {
        assert_eq!(world_clock(0), "day 1, 06:00");
        assert_eq!(world_clock(6000), "day 1, 12:00");
        assert_eq!(world_clock(18_500), "day 1, 00:30");
        assert_eq!(world_clock(24_000 * 2 + 666), "day 3, 06:39");
    }

    #[test]
    fn status_shows_tps_players_and_clock() {
        let snapshot = mc_rs_webui::ServerSnapshot {
            tps: 18.0,
            total_ticks: 100,
            max_players: 20,
            world_time: 1000,
            weather: "rain".to_string(),
            ..Default::default()
        };
        let items = status_items(&snapshot);
        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["18.0 TPS", "0/20 players", "day 1, 07:00", "rain"]);
        assert_eq!(items[0].tone, Tone::Warn);
    }
}
