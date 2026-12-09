//! Mise en forme des lignes de journal et du logo de démarrage.

use crossterm::style::Color;

use crate::text::{Line, Style, ACCENT, MUTED};
use crate::{Banner, Level, LogRecord};

/// Largeur de l'heure et du niveau (`12:04:01 INFO  `) : retrait des lignes suivantes d'un message.
const PREFIX_WIDTH: usize = 15;

fn level_style(level: Level) -> (&'static str, Style) {
    match level {
        Level::Error => ("ERROR", Style::fg(Color::Red).bold()),
        Level::Warn => ("WARN ", Style::fg(Color::Yellow)),
        Level::Info => ("INFO ", Style::fg(Color::Green)),
        Level::Debug => ("DEBUG", Style::fg(Color::Blue)),
        Level::Trace => ("TRACE", Style::fg(Color::Magenta)),
    }
}

/// Lignes d'un enregistrement : heure, niveau, module (sauf pour INFO), message. Un message sur
/// plusieurs lignes garde ses retours, en retrait sous le premier.
pub fn log_lines(record: &LogRecord) -> Vec<Line> {
    let (label, style) = level_style(record.level);
    let mut lines = Vec::new();
    for (index, text) in record.message.split('\n').enumerate() {
        let mut line = Line::new();
        if index == 0 {
            line.push(
                record.time.format("%H:%M:%S ").to_string(),
                Style::fg(MUTED),
            )
            .push(label, style)
            .push(" ", Style::PLAIN);
            if record.level != Level::Info && !record.target.is_empty() {
                line.push(format!("{} ", record.target), Style::fg(MUTED));
            }
        } else {
            line.push(" ".repeat(PREFIX_WIDTH), Style::PLAIN);
        }
        let text_style = match record.level {
            Level::Error => Style::fg(Color::Red),
            _ => Style::PLAIN,
        };
        line.push(text.trim_end_matches('\r'), text_style);
        lines.push(line);
    }
    lines
}

/// Ligne rappelant une commande envoyée depuis la console.
pub fn echo_line(command: &str) -> Line {
    Line::new()
        .with("› ", Style::fg(ACCENT).bold())
        .with(command, Style::PLAIN)
}

/// Lettres du logo, en blocs (police « ANSI Shadow »), chacune sur six lignes de même largeur.
const GLYPHS: [[&str; 6]; 5] = [
    [
        "███╗   ███╗",
        "████╗ ████║",
        "██╔████╔██║",
        "██║╚██╔╝██║",
        "██║ ╚═╝ ██║",
        "╚═╝     ╚═╝",
    ],
    [
        " ██████╗",
        "██╔════╝",
        "██║     ",
        "██║     ",
        "╚██████╗",
        " ╚═════╝",
    ],
    ["      ", "      ", "█████╗", "╚════╝", "      ", "      "],
    [
        "██████╗ ",
        "██╔══██╗",
        "██████╔╝",
        "██╔══██╗",
        "██║  ██║",
        "╚═╝  ╚═╝",
    ],
    [
        "███████╗",
        "██╔════╝",
        "███████╗",
        "╚════██║",
        "███████║",
        "╚══════╝",
    ],
];

/// Dégradé du logo, du vert d'eau au bleu, une teinte par ligne.
const LOGO_COLORS: [u8; 6] = [50, 44, 38, 32, 26, 20];

/// Les six lignes du logo « MC-RS ».
pub fn logo() -> Vec<String> {
    (0..6)
        .map(|row| GLYPHS.iter().map(|glyph| glyph[row]).collect())
        .collect()
}

/// Logo et informations côte à côte si la largeur le permet, l'un sous l'autre sinon, et seulement
/// les informations dans un terminal trop étroit pour le logo.
pub fn banner_lines(banner: &Banner, width: usize) -> Vec<Line> {
    use unicode_width::UnicodeWidthStr;
    let logo = logo();
    let logo_width = logo[0].width();
    let info: Vec<Line> = banner
        .lines
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let style = if index == 0 {
                Style::fg(ACCENT).bold()
            } else {
                Style::PLAIN
            };
            Line::new().with(text.clone(), style)
        })
        .collect();
    let info_width = info.iter().map(Line::width).max().unwrap_or(0);
    let logo_line = |row: usize| {
        Line::new().with("  ", Style::PLAIN).with(
            logo[row].clone(),
            Style::fg(Color::AnsiValue(LOGO_COLORS[row])),
        )
    };

    let mut out = vec![Line::new()];
    if width >= 2 + logo_width + 4 + info_width {
        // Informations centrées verticalement sur les six lignes du logo.
        let top = 6usize.saturating_sub(info.len()) / 2;
        for row in 0..6 {
            let mut line = logo_line(row);
            if let Some(text) = row.checked_sub(top).and_then(|i| info.get(i)) {
                line.push("    ", Style::PLAIN);
                line.spans.extend(text.spans.iter().cloned());
            }
            out.push(line);
        }
        for text in info.iter().skip(6 - top) {
            let mut line = Line::new().with(" ".repeat(2 + logo_width + 4), Style::PLAIN);
            line.spans.extend(text.spans.iter().cloned());
            out.push(line);
        }
    } else {
        if width >= 2 + logo_width {
            out.extend((0..6).map(logo_line));
            out.push(Line::new());
        }
        for text in info {
            let mut line = Line::new().with("  ", Style::PLAIN);
            line.spans.extend(text.spans);
            out.push(line);
        }
    }
    out.push(Line::new());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn logo_rows_have_the_same_width() {
        let logo = logo();
        assert!(logo.iter().all(|row| row.width() == logo[0].width()));
        assert_eq!(logo[0].width(), 41);
    }

    #[test]
    fn multi_line_messages_are_indented() {
        let record = LogRecord {
            time: chrono::Local::now(),
            level: Level::Warn,
            target: "mc_rs_server::world".to_string(),
            message: "first\nsecond".to_string(),
        };
        let lines = log_lines(&record);
        assert_eq!(lines.len(), 2);
        assert!(lines[0]
            .plain()
            .ends_with("WARN  mc_rs_server::world first"));
        assert_eq!(lines[1].plain(), format!("{}second", " ".repeat(15)));
    }

    #[test]
    fn banner_falls_back_when_narrow() {
        let banner = Banner {
            lines: vec!["mc-rs 0.1.0".to_string(), "port 19132".to_string()],
        };
        let wide = banner_lines(&banner, 120);
        assert_eq!(wide.len(), 8);
        assert!(wide[3].plain().ends_with("mc-rs 0.1.0"));
        let narrow = banner_lines(&banner, 30);
        assert_eq!(narrow.len(), 4);
        assert_eq!(narrow[1].plain(), "  mc-rs 0.1.0");
    }
}
