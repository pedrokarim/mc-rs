//! Texte en couleur, mesuré en colonnes de terminal, et sa traduction en séquences ANSI.

use std::fmt::Write as _;

use crossterm::style::{Attribute, Color, SetAttribute, SetForegroundColor};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Couleur d'accent (cyan) : invite, bordure active, paramètre attendu.
pub const ACCENT: Color = Color::AnsiValue(44);
/// Texte secondaire. Un gris plutôt que l'attribut « atténué », que conhost n'affiche pas.
pub const MUTED: Color = Color::DarkGrey;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Color>,
    pub bold: bool,
}

impl Style {
    pub const PLAIN: Style = Style {
        fg: None,
        bold: false,
    };

    pub const fn fg(color: Color) -> Style {
        Style {
            fg: Some(color),
            bold: false,
        }
    }

    pub const fn bold(self) -> Style {
        Style { bold: true, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

/// Une ligne de terminal : une suite de morceaux stylés.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub spans: Vec<Span>,
}

impl Line {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, text: impl Into<String>, style: Style) -> &mut Self {
        let text = text.into();
        if !text.is_empty() {
            self.spans.push(Span { text, style });
        }
        self
    }

    pub fn with(mut self, text: impl Into<String>, style: Style) -> Self {
        self.push(text, style);
        self
    }

    /// Largeur affichée, en colonnes.
    pub fn width(&self) -> usize {
        self.spans.iter().map(|s| s.text.width()).sum()
    }

    /// Coupe la ligne à `max` colonnes, avec « … » à la fin si elle dépasse.
    pub fn truncated(&self, max: usize) -> Line {
        if self.width() <= max {
            return self.clone();
        }
        let mut out = Line::new();
        let mut used = 0;
        let budget = max.saturating_sub(1);
        'spans: for span in &self.spans {
            let mut piece = String::new();
            for c in span.text.chars() {
                let w = c.width().unwrap_or(0);
                if used + w > budget {
                    out.push(piece, span.style);
                    break 'spans;
                }
                used += w;
                piece.push(c);
            }
            out.push(piece, span.style);
        }
        if max > 0 {
            out.push("…", Style::fg(MUTED));
        }
        out
    }

    /// Complète par des espaces jusqu'à `width` colonnes.
    pub fn pad_to(&mut self, width: usize) {
        let current = self.width();
        if current < width {
            self.push(" ".repeat(width - current), Style::PLAIN);
        }
    }

    /// Texte avec ou sans séquences de couleur.
    pub fn to_ansi(&self, color: bool) -> String {
        let mut out = String::new();
        for span in &self.spans {
            if color && span.style != Style::PLAIN {
                if let Some(fg) = span.style.fg {
                    let _ = write!(out, "{}", SetForegroundColor(fg));
                }
                if span.style.bold {
                    let _ = write!(out, "{}", SetAttribute(Attribute::Bold));
                }
                out.push_str(&span.text);
                let _ = write!(out, "{}", SetAttribute(Attribute::Reset));
            } else {
                out.push_str(&span.text);
            }
        }
        out
    }

    /// Texte seul, sans style.
    #[cfg(test)]
    pub fn plain(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_counts_columns_and_adds_an_ellipsis() {
        let line = Line::new()
            .with("12:00 ", Style::fg(MUTED))
            .with("été au château", Style::PLAIN);
        assert_eq!(line.width(), 20);
        let cut = line.truncated(10);
        assert_eq!(cut.plain(), "12:00 été…");
        assert_eq!(cut.width(), 10);
        assert_eq!(line.truncated(40), line);
    }

    #[test]
    fn plain_output_has_no_escape_sequences() {
        let line = Line::new().with("WARN", Style::fg(Color::Yellow).bold());
        assert_eq!(line.to_ansi(false), "WARN");
        assert!(line.to_ansi(true).contains('\u{1b}'));
    }
}
