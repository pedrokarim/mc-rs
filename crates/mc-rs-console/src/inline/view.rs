//! Composition de la zone du bas : cadre de saisie, aide ou avertissement, suggestions, barre d'état.
//! Aucune ligne ne dépasse la largeur du terminal moins une colonne, pour qu'aucune ne passe à la
//! ligne suivante : la zone se redessine alors en remontant d'un nombre de lignes connu.

use crossterm::style::Color;
use unicode_width::UnicodeWidthChar;

use crate::completion::{Completion, Hint};
use crate::text::{Line, Style, ACCENT, MUTED};
use crate::{StatusItem, Tone};

/// Suggestions visibles à la fois.
const LIST_ROWS: usize = 6;
/// Largeur maximale de la colonne des valeurs dans la liste.
const VALUE_COLUMN: usize = 28;
/// Raccourcis rappelés à droite de la barre d'état.
const KEY_HINTS: &str = "Tab complete · ↑↓ history · Ctrl+C stop";

pub(crate) struct ViewInput<'a> {
    pub text: &'a str,
    /// Curseur, en octets.
    pub cursor: usize,
    /// Fin de la suggestion choisie, affichée en gris après le curseur.
    pub ghost: Option<&'a str>,
    pub completion: &'a Completion,
    pub list_visible: bool,
    pub selected: usize,
    /// Avertissement qui prend la place de l'aide (Ctrl+C, arrêt…).
    pub notice: Option<&'a Line>,
    pub status: &'a [StatusItem],
    pub width: usize,
    pub height: usize,
}

pub(crate) struct Region {
    pub lines: Vec<Line>,
    /// Ligne et colonne du curseur dans la zone.
    pub cursor_row: usize,
    pub cursor_col: usize,
}

/// Partie visible de la saisie quand elle dépasse le cadre : défile pour garder le curseur visible.
/// Renvoie le texte visible et la colonne du curseur dans ce texte.
fn visible_input(text: &str, cursor: usize, avail: usize) -> (String, usize) {
    let width = |s: &str| s.chars().map(|c| c.width().unwrap_or(0)).sum::<usize>();
    let mut start = 0;
    while width(&text[start..cursor]) >= avail.max(1) {
        let Some(c) = text[start..].chars().next() else {
            break;
        };
        start += c.len_utf8();
    }
    let mut visible = String::new();
    let mut used = 0;
    for c in text[start..].chars() {
        let w = c.width().unwrap_or(0);
        if used + w > avail {
            break;
        }
        used += w;
        visible.push(c);
    }
    (visible, width(&text[start..cursor]))
}

fn tone_style(tone: Tone) -> Style {
    match tone {
        Tone::Normal => Style::PLAIN,
        Tone::Good => Style::fg(Color::Green),
        Tone::Warn => Style::fg(Color::Yellow),
        Tone::Bad => Style::fg(Color::Red).bold(),
        Tone::Muted => Style::fg(MUTED),
    }
}

fn hint_line(hint: &Hint) -> Line {
    let mut line = Line::new().with("  ", Style::PLAIN);
    match hint {
        Hint::Signature(parts) => {
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    line.push(" ", Style::PLAIN);
                }
                let style = if part.active {
                    Style::fg(ACCENT).bold()
                } else {
                    Style::fg(MUTED)
                };
                line.push(part.text.clone(), style);
            }
        }
        Hint::Error(message) => {
            line.push(message.clone(), Style::fg(Color::Red));
        }
    }
    line
}

fn status_line(status: &[StatusItem], width: usize) -> Line {
    let mut line = Line::new().with("  ", Style::PLAIN);
    for (index, item) in status.iter().enumerate() {
        if index > 0 {
            line.push(" · ", Style::fg(MUTED));
        }
        line.push(item.text.clone(), tone_style(item.tone));
    }
    let hints_width = unicode_width::UnicodeWidthStr::width(KEY_HINTS);
    if line.width() + 4 + hints_width <= width {
        let gap = width - line.width() - hints_width;
        line.push(" ".repeat(gap), Style::PLAIN);
        line.push(KEY_HINTS, Style::fg(MUTED));
    }
    line
}

pub(crate) fn compose(input: &ViewInput<'_>) -> Region {
    let width = input.width.saturating_sub(1).max(12);
    let mut lines = Vec::new();

    let border = Style::fg(MUTED);
    lines.push(Line::new().with(format!("╭{}╮", "─".repeat(width - 2)), border));

    // « │ › » + texte + « │ ».
    let avail = width - 6;
    let (visible, cursor_col) = visible_input(input.text, input.cursor, avail);
    let mut content = Line::new().with(visible, Style::PLAIN);
    if let Some(ghost) = input.ghost {
        let room = avail.saturating_sub(content.width());
        if room > 0 {
            let ghost = Line::new().with(ghost, Style::fg(MUTED)).truncated(room);
            content.spans.extend(ghost.spans);
        }
    }
    let mut content = content.truncated(avail);
    content.pad_to(avail);
    let mut middle = Line::new()
        .with("│ ", border)
        .with("› ", Style::fg(ACCENT).bold());
    middle.spans.extend(content.spans);
    middle.push(" │", border);
    lines.push(middle);
    lines.push(Line::new().with(format!("╰{}╯", "─".repeat(width - 2)), border));

    if let Some(notice) = input.notice {
        let mut line = Line::new().with("  ", Style::PLAIN);
        line.spans.extend(notice.spans.iter().cloned());
        lines.push(line);
    } else if let Some(hint) = &input.completion.hint {
        lines.push(hint_line(hint));
    }

    // Place laissée aux suggestions : la zone ne prend jamais tout l'écran.
    let room = input.height.saturating_sub(lines.len() + 2);
    let candidates = &input.completion.candidates;
    if input.list_visible && !candidates.is_empty() && room > 0 {
        let rows = LIST_ROWS.min(room).min(candidates.len());
        let first = input
            .selected
            .saturating_sub(rows - 1)
            .min(candidates.len() - rows);
        let window = &candidates[first..first + rows];
        let column = window
            .iter()
            .map(|c| unicode_width::UnicodeWidthStr::width(c.value.as_str()))
            .max()
            .unwrap_or(0)
            .min(VALUE_COLUMN);
        for (offset, candidate) in window.iter().enumerate() {
            let selected = first + offset == input.selected;
            let mut value = Line::new()
                .with(
                    candidate.value.clone(),
                    if selected {
                        Style::fg(ACCENT).bold()
                    } else {
                        Style::PLAIN
                    },
                )
                .truncated(column);
            value.pad_to(column);
            let mut line = Line::new().with(
                if selected { "  › " } else { "    " },
                Style::fg(ACCENT).bold(),
            );
            line.spans.extend(value.spans);
            line.push("  ", Style::PLAIN);
            line.push(candidate.detail.clone(), Style::fg(MUTED));
            if offset == rows - 1 && candidates.len() > rows {
                line.push(
                    format!("  ({}/{})", input.selected + 1, candidates.len()),
                    Style::fg(MUTED),
                );
            }
            lines.push(line);
        }
    }

    lines.push(status_line(input.status, width));

    let lines = lines.into_iter().map(|l| l.truncated(width)).collect();
    Region {
        lines,
        cursor_row: 1,
        cursor_col: 4 + cursor_col,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::completion::{Candidate, HintPart};

    fn status() -> Vec<StatusItem> {
        vec![
            StatusItem::new("20.0 TPS", Tone::Good),
            StatusItem::new("2/20 players", Tone::Normal),
        ]
    }

    #[test]
    fn every_line_fits_the_terminal() {
        let completion = Completion {
            candidates: (0..40)
                .map(|i| Candidate {
                    value: format!("minecraft:very_long_item_name_number_{i}"),
                    detail: "Item".to_string(),
                })
                .collect(),
            hint: Some(Hint::Signature(vec![HintPart {
                text: "give".to_string(),
                active: false,
            }])),
            ..Completion::default()
        };
        let status = status();
        for width in [20, 40, 80, 200] {
            let region = compose(&ViewInput {
                text: "give Steve minecraft:very_long_item_name_number_",
                cursor: 47,
                ghost: Some("12"),
                completion: &completion,
                list_visible: true,
                selected: 12,
                notice: None,
                status: &status,
                width,
                height: 30,
            });
            for line in &region.lines {
                assert!(line.width() < width.max(13), "{width}: {}", line.plain());
            }
            assert_eq!(region.lines.len(), 3 + 1 + 6 + 1);
            assert!(region.cursor_col < width.max(13));
        }
    }

    #[test]
    fn list_follows_the_selection_and_respects_height() {
        let completion = Completion {
            candidates: (0..10)
                .map(|i| Candidate {
                    value: format!("v{i}"),
                    detail: String::new(),
                })
                .collect(),
            ..Completion::default()
        };
        let status = status();
        let region = compose(&ViewInput {
            text: "x ",
            cursor: 2,
            ghost: None,
            completion: &completion,
            list_visible: true,
            selected: 8,
            notice: None,
            status: &status,
            width: 80,
            height: 8,
        });
        // 3 lignes de cadre, 3 suggestions (8 − 3 − 2), la barre d'état.
        assert_eq!(region.lines.len(), 7);
        assert!(region.lines[5].plain().starts_with("  › v8"));
    }

    #[test]
    fn long_input_scrolls_to_keep_the_cursor_visible() {
        let (visible, col) = visible_input("abcdefghij", 10, 5);
        assert_eq!(visible, "ghij");
        assert_eq!(col, 4);
        let (visible, col) = visible_input("abcdefghij", 2, 5);
        assert_eq!(visible, "abcde");
        assert_eq!(col, 2);
    }
}
