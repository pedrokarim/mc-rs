//! Écriture dans le terminal : le journal s'imprime au-dessus de la zone du bas, qui s'efface puis
//! se redessine à chaque image. Le journal reste ainsi dans l'historique du terminal (défilement,
//! sélection, copie), comme dans une console ordinaire.

use std::io::{self, Stdout, Write};

use crossterm::cursor::{Hide, MoveToColumn, MoveUp, Show};
use crossterm::queue;
use crossterm::style::Print;
use crossterm::terminal::{BeginSynchronizedUpdate, Clear, ClearType, EndSynchronizedUpdate};

use super::view::Region;
use crate::text::Line;

pub(crate) struct Screen {
    out: Stdout,
    color: bool,
    /// Lignes entre le haut de la zone et la ligne du curseur.
    cursor_row: usize,
    /// Largeur et colonne du curseur de la dernière image, pour remonter après un redimensionnement.
    drawn_widths: Vec<usize>,
    drawn_col: usize,
}

impl Screen {
    pub fn new(color: bool) -> Self {
        Self {
            out: io::stdout(),
            color,
            cursor_row: 0,
            drawn_widths: Vec::new(),
            drawn_col: 0,
        }
    }

    pub fn color(&self) -> bool {
        self.color
    }

    /// Remonte au début de la zone et l'efface.
    fn clear_region(&mut self) -> io::Result<()> {
        queue!(self.out, MoveToColumn(0))?;
        if self.cursor_row > 0 {
            queue!(self.out, MoveUp(self.cursor_row as u16))?;
        }
        queue!(self.out, Clear(ClearType::FromCursorDown))?;
        self.cursor_row = 0;
        Ok(())
    }

    fn print(&mut self, lines: &[Line]) -> io::Result<()> {
        for line in lines {
            queue!(self.out, Print(line.to_ansi(self.color)), Print("\r\n"))?;
        }
        Ok(())
    }

    /// Une image : `printed` s'ajoute au journal, puis la zone se redessine dessous.
    pub fn frame(&mut self, printed: &[Line], region: &Region) -> io::Result<()> {
        queue!(self.out, BeginSynchronizedUpdate, Hide)?;
        self.clear_region()?;
        self.print(printed)?;
        let last = region.lines.len().saturating_sub(1);
        for (index, line) in region.lines.iter().enumerate() {
            queue!(self.out, Print(line.to_ansi(self.color)))?;
            if index < last {
                queue!(self.out, Print("\r\n"))?;
            }
        }
        let up = last.saturating_sub(region.cursor_row);
        if up > 0 {
            queue!(self.out, MoveUp(up as u16))?;
        }
        queue!(
            self.out,
            MoveToColumn(region.cursor_col as u16),
            Show,
            EndSynchronizedUpdate
        )?;
        self.out.flush()?;
        self.cursor_row = region.cursor_row;
        self.drawn_widths = region.lines.iter().map(Line::width).collect();
        self.drawn_col = region.cursor_col;
        Ok(())
    }

    /// Après un rétrécissement, les lignes de la zone ont pu passer à la ligne : recalcule de combien
    /// remonter pour retrouver son haut.
    // shortcut: suppose que le terminal replie les lignes au redimensionnement (Windows Terminal, la
    // plupart des terminaux Linux) ; conhost ne le fait pas et peut laisser une trace de l'ancienne
    // zone, à reprendre si on le constate.
    pub fn resized(&mut self, width: usize) {
        let width = width.max(1);
        let rows = |w: usize| w.max(1).div_ceil(width);
        let above: usize = self
            .drawn_widths
            .iter()
            .take(self.cursor_row)
            .map(|w| rows(*w))
            .sum();
        self.cursor_row = above + self.drawn_col / width;
    }

    /// Imprime le journal restant et efface la zone, curseur au début d'une ligne vide.
    pub fn finish(&mut self, printed: &[Line]) -> io::Result<()> {
        self.clear_region()?;
        self.print(printed)?;
        queue!(self.out, Show)?;
        self.out.flush()
    }
}
