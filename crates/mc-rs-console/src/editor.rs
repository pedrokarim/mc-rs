//! Ligne en cours de saisie et position du curseur (en octets, toujours sur une limite de caractère).

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineEditor {
    text: String,
    cursor: usize,
}

impl LineEditor {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Texte avant le curseur : ce que la complétion regarde.
    pub fn before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }

    pub fn at_end(&self) -> bool {
        self.cursor == self.text.len()
    }

    pub fn set(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.text.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    pub fn insert(&mut self, c: char) {
        self.text.insert(self.cursor, c);
        self.cursor += c.len_utf8();
    }

    pub fn insert_str(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    /// Remplace `from..curseur` par `value`.
    pub fn replace_before_cursor(&mut self, from: usize, value: &str) {
        let from = from.min(self.cursor);
        self.text.replace_range(from..self.cursor, value);
        self.cursor = from + value.len();
    }

    fn previous_boundary(&self, index: usize) -> usize {
        self.text[..index]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_boundary(&self, index: usize) -> usize {
        self.text[index..]
            .chars()
            .next()
            .map(|c| index + c.len_utf8())
            .unwrap_or(index)
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            let start = self.previous_boundary(self.cursor);
            self.text.replace_range(start..self.cursor, "");
            self.cursor = start;
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.text.len() {
            let end = self.next_boundary(self.cursor);
            self.text.replace_range(self.cursor..end, "");
        }
    }

    pub fn left(&mut self) {
        self.cursor = self.previous_boundary(self.cursor);
    }

    pub fn right(&mut self) {
        self.cursor = self.next_boundary(self.cursor);
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.len();
    }

    /// Efface le mot qui précède le curseur et les espaces qui le suivent (Ctrl+W).
    pub fn delete_word_before(&mut self) {
        let before = &self.text[..self.cursor];
        let trimmed = before.trim_end();
        let start = trimmed
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
    }

    /// Efface du début de la ligne au curseur (Ctrl+U).
    pub fn kill_before(&mut self) {
        self.text.replace_range(..self.cursor, "");
        self.cursor = 0;
    }

    /// Efface du curseur à la fin de la ligne (Ctrl+K).
    pub fn kill_after(&mut self) {
        self.text.truncate(self.cursor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_respect_multibyte_characters() {
        let mut e = LineEditor::default();
        for c in "say été".chars() {
            e.insert(c);
        }
        e.backspace();
        assert_eq!(e.text(), "say ét");
        e.left();
        e.left();
        e.insert('x');
        assert_eq!(e.text(), "say xét");
        e.delete();
        assert_eq!(e.text(), "say xt");
    }

    #[test]
    fn word_and_line_kills() {
        let mut e = LineEditor::default();
        e.set("give Steve apple  ");
        e.delete_word_before();
        assert_eq!(e.text(), "give Steve ");
        e.delete_word_before();
        assert_eq!(e.text(), "give ");
        e.home();
        e.right();
        e.kill_after();
        assert_eq!(e.text(), "g");
        e.end();
        e.kill_before();
        assert!(e.is_empty());
    }

    #[test]
    fn replace_the_word_being_typed() {
        let mut e = LineEditor::default();
        e.set("gamemode cre");
        e.replace_before_cursor(9, "creative ");
        assert_eq!(e.text(), "gamemode creative ");
        assert!(e.at_end());
    }
}
