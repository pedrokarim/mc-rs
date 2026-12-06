//! Arrêt demandé par le système : Ctrl+C, fermeture de la console, fin de session Windows, `SIGTERM`.
//!
//! Chaque signal passe par la commande `stop` de la console, comme si l'opérateur l'avait tapée : même
//! message aux joueurs, même sauvegarde du monde et des joueurs. Sans ce relais, Ctrl+C tuait le processus
//! et perdait tout ce qui n'était pas encore écrit (jusqu'à 15 s de jeu entre deux sauvegardes).
//!
//! Windows : pour la fermeture de la console, la fin de session et l'extinction, tokio garde le
//! gestionnaire du système bloqué ; le système laisse alors environ 5 s au processus avant de le tuer,
//! le temps de la sauvegarde. Un second Ctrl+C, une fois le premier reçu, n'a plus d'écouteur : le
//! gestionnaire par défaut du système termine le processus sans attendre.

use tokio::sync::mpsc::UnboundedSender;
use tracing::{info, warn};

/// Attend le premier signal d'arrêt, puis envoie `stop` à la console du serveur.
pub fn spawn(console_tx: UnboundedSender<String>) {
    tokio::spawn(async move {
        match wait().await {
            Ok(signal) => {
                info!("{signal} received, stopping the server as the stop command does");
                let _ = console_tx.send("stop".to_string());
            }
            Err(error) => warn!("Shutdown signals unavailable: {error}"),
        }
    });
}

#[cfg(windows)]
async fn wait() -> std::io::Result<&'static str> {
    use tokio::signal::windows;
    let mut ctrl_c = windows::ctrl_c()?;
    let mut ctrl_break = windows::ctrl_break()?;
    let mut close = windows::ctrl_close()?;
    let mut logoff = windows::ctrl_logoff()?;
    let mut shutdown = windows::ctrl_shutdown()?;
    Ok(tokio::select! {
        _ = ctrl_c.recv() => "Ctrl+C",
        _ = ctrl_break.recv() => "Ctrl+Break",
        _ = close.recv() => "Console close",
        _ = logoff.recv() => "Session logoff",
        _ = shutdown.recv() => "System shutdown",
    })
}

#[cfg(unix)]
async fn wait() -> std::io::Result<&'static str> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    Ok(tokio::select! {
        _ = interrupt.recv() => "SIGINT",
        _ = terminate.recv() => "SIGTERM",
        _ = hangup.recv() => "SIGHUP",
    })
}
