//! Console ligne par ligne : lecture de l'entrée standard, une commande par ligne.

use std::io::BufRead;

/// Lit l'entrée standard dans un thread à part et passe chaque ligne non vide à `submit`.
pub(crate) fn spawn_stdin_reader(submit: Box<dyn Fn(String) + Send>) {
    let spawned = std::thread::Builder::new()
        .name("mc-rs-console-stdin".to_string())
        .spawn(move || {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(line) => {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            submit(trimmed.to_string());
                        }
                    }
                    Err(_error) => {
                        #[cfg(feature = "tracing")]
                        tracing::warn!(
                            "Local console input stopped after a read error: {_error}. Server will continue running."
                        );
                        return;
                    }
                }
            }
            #[cfg(feature = "tracing")]
            tracing::info!("Local console input closed; server will continue running.");
        });
    if let Err(_error) = spawned {
        #[cfg(feature = "tracing")]
        tracing::warn!("Local console input unavailable: {_error}");
    }
}
