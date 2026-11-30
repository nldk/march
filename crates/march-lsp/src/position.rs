//! Byte offsets (MARCH spans) ⇄ LSP positions (line, UTF-16 code unit).
//!
//! Lines end at `\r\n`, `\n` or a lone `\r`, as in `march_diagnostics::LineIndex`.
//! A leading BOM is not a column.

use lsp_types::{Position, Range};

#[derive(Debug, Clone)]
pub struct LineMap {
    text: String,
    line_starts: Vec<u32>,
}

impl LineMap {
    pub fn new(text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut line_starts = vec![0];
        for (i, &b) in bytes.iter().enumerate() {
            let lone_cr = b == b'\r' && bytes.get(i + 1) != Some(&b'\n');
            if b == b'\n' || lone_cr {
                line_starts.push(i as u32 + 1);
            }
        }
        LineMap {
            text: text.to_owned(),
            line_starts,
        }
    }

    /// Byte range of line `line`'s content (without its line ending).
    fn line_bounds(&self, line: usize) -> (usize, usize) {
        let start = self.line_starts[line] as usize;
        let mut end = self
            .line_starts
            .get(line + 1)
            .map_or(self.text.len(), |&s| s as usize);
        let b = self.text.as_bytes();
        if end > start && b[end - 1] == b'\n' {
            end -= 1;
        }
        if end > start && b[end - 1] == b'\r' {
            end -= 1;
        }
        (start, end)
    }

    /// Clamps past the end; snaps back from inside a multi-byte char.
    pub fn position(&self, offset: u32) -> Position {
        let mut offset = (offset as usize).min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.line_starts.partition_point(|&s| s as usize <= offset) - 1;
        let start = self.line_starts[line] as usize;
        let character = self.text[start..offset]
            .chars()
            .filter(|&c| c != '\u{feff}')
            .map(|c| c.len_utf16() as u32)
            .sum();
        Position {
            line: line as u32,
            character,
        }
    }

    /// Clamps to the end of the line / file; a position inside a surrogate
    /// pair snaps back to the start of that character.
    pub fn offset(&self, pos: Position) -> u32 {
        let line = pos.line as usize;
        if line >= self.line_starts.len() {
            return self.text.len() as u32;
        }
        let (start, end) = self.line_bounds(line);
        let mut units = 0;
        for (i, c) in self.text[start..end].char_indices() {
            if c == '\u{feff}' {
                continue;
            }
            let next = units + c.len_utf16() as u32;
            if next > pos.character {
                return (start + i) as u32;
            }
            units = next;
        }
        end as u32
    }

    pub fn range(&self, start: u32, end: u32) -> Range {
        Range {
            start: self.position(start),
            end: self.position(end),
        }
    }

    /// Position just past the last character.
    pub fn end(&self) -> Position {
        self.position(self.text.len() as u32)
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn multibyte_counts_utf16_units() {
        let m = LineMap::new("aé日本x");
        assert_eq!(m.position(9), pos(0, 4));
        assert_eq!(m.offset(pos(0, 4)), 9);
    }

    #[test]
    fn astral_char_is_two_units() {
        let m = LineMap::new("😀x");
        assert_eq!(m.position(4), pos(0, 2));
        assert_eq!(m.offset(pos(0, 2)), 4);
    }

    #[test]
    fn bom_is_not_a_column() {
        let m = LineMap::new("\u{feff}ab");
        assert_eq!(m.position(3), pos(0, 0));
        assert_eq!(m.position(4), pos(0, 1));
        assert_eq!(m.offset(pos(0, 0)), 3);
        assert_eq!(m.offset(pos(0, 1)), 4);
    }

    #[test]
    fn line_endings() {
        let m = LineMap::new("a\r\nb\rc\nd");
        assert_eq!(m.position(3), pos(1, 0));
        assert_eq!(m.position(5), pos(2, 0));
        assert_eq!(m.position(7), pos(3, 0));
        assert_eq!(m.offset(pos(1, 0)), 3);
        assert_eq!(m.offset(pos(2, 0)), 5);
        assert_eq!(m.offset(pos(3, 0)), 7);
    }

    #[test]
    fn stale_positions_clamp() {
        let m = LineMap::new("ab\r\ncd");
        assert_eq!(m.offset(pos(0, 99)), 2, "end of line, before the newline");
        assert_eq!(m.offset(pos(9, 0)), 6, "past the last line");
        assert_eq!(m.position(99), pos(1, 2));
        let m = LineMap::new("😀x");
        assert_eq!(m.offset(pos(0, 1)), 0, "inside a surrogate pair");
        assert_eq!(m.position(2), pos(0, 0), "inside a multi-byte char");
    }

    #[test]
    fn range_and_end() {
        let m = LineMap::new("é\nab");
        assert_eq!(m.range(3, 5).start, pos(1, 0));
        assert_eq!(m.range(3, 5).end, pos(1, 2));
        assert_eq!(m.end(), pos(1, 2));
    }
}
