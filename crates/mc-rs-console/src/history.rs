//! Historique des lignes envoyées, gardé dans un fichier texte (une ligne par commande) et relu au
//! démarrage.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

/// Lignes gardées en mémoire et dans le fichier.
const MAX_ENTRIES: usize = 500;

#[derive(Debug, Default)]
pub struct History {
    entries: Vec<String>,
    /// Ligne affichée pendant la navigation ; `None` : saisie en cours.
    position: Option<usize>,
    /// Saisie mise de côté au début de la navigation.
    draft: String,
    path: Option<PathBuf>,
}

impl History {
    /// Relit le fichier s'il existe ; sans fichier, l'historique ne vit que le temps du processus.
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut entries: Vec<String> = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|content| {
                content
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if entries.len() > MAX_ENTRIES {
            entries.drain(..entries.len() - MAX_ENTRIES);
        }
        Self {
            entries,
            position: None,
            draft: String::new(),
            path,
        }
    }

    /// Ajoute une ligne envoyée (sauf si elle répète la précédente) et l'écrit dans le fichier.
    pub fn push(&mut self, line: &str) {
        self.position = None;
        self.draft.clear();
        if self.entries.last().is_some_and(|last| last == line) {
            return;
        }
        self.entries.push(line.to_string());
        let rewrite = self.entries.len() > MAX_ENTRIES;
        if rewrite {
            self.entries.drain(..self.entries.len() - MAX_ENTRIES);
        }
        let Some(path) = &self.path else {
            return;
        };
        // Une écriture ratée (disque plein, droits) ne doit pas gêner la console.
        if rewrite {
            let mut content = self.entries.join("\n");
            content.push('\n');
            let _ = std::fs::write(path, content);
        } else if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }

    /// Ligne précédente ; `current` est la saisie à garder pour le retour.
    pub fn previous(&mut self, current: &str) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        let next = match self.position {
            None => {
                self.draft = current.to_string();
                self.entries.len() - 1
            }
            Some(0) => 0,
            Some(index) => index - 1,
        };
        self.position = Some(next);
        Some(&self.entries[next])
    }

    /// Ligne suivante, puis la saisie mise de côté.
    pub fn next(&mut self) -> Option<&str> {
        let index = self.position?;
        if index + 1 < self.entries.len() {
            self.position = Some(index + 1);
            Some(&self.entries[index + 1])
        } else {
            self.position = None;
            Some(&self.draft)
        }
    }

    /// Quitte la navigation (la ligne a été modifiée).
    pub fn reset(&mut self) {
        self.position = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_returns_to_the_draft() {
        let mut h = History::load(None);
        h.push("time set day");
        h.push("weather clear");
        h.push("weather clear");
        assert_eq!(h.previous("gam"), Some("weather clear"));
        assert_eq!(h.previous("ignored"), Some("time set day"));
        assert_eq!(h.previous("ignored"), Some("time set day"));
        assert_eq!(h.next(), Some("weather clear"));
        assert_eq!(h.next(), Some("gam"));
        assert_eq!(h.next(), None);
    }

    #[test]
    fn file_is_appended_and_reloaded() {
        let dir = std::env::temp_dir().join(format!("mcrs-console-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.txt");
        let _ = std::fs::remove_file(&path);
        let mut h = History::load(Some(path.clone()));
        h.push("say one");
        h.push("say two");
        let mut reloaded = History::load(Some(path.clone()));
        assert_eq!(reloaded.previous(""), Some("say two"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
    }
}
