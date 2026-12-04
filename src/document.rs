use crate::editor::Position;
use crate::row::{HighlightType, Row};
use crate::syntax::RustHighlighter;
use ropey::Rope;
use std::cell::RefCell;
use std::fs;
use std::io::{BufWriter, Error, Write};

#[derive(PartialEq, Copy, Clone)]
pub enum SearchDirection {
    Forward,
    Backward,
}

#[derive(Clone, Debug)]
pub enum EditAction {
    Insert {
        pos: Position,
        text: String,
    },
    Delete {
        pos: Position,
        text: String,
    },
    Replace {
        pos: Position,
        deleted: String,
        inserted: String,
    },
}

struct HighlightCache {
    revision: u64,
    file_type: &'static str,
    highlighter: Option<RustHighlighter>,
    lines: Vec<Vec<HighlightType>>,
}

impl Default for HighlightCache {
    fn default() -> Self {
        Self {
            revision: u64::MAX,
            file_type: "",
            highlighter: None,
            lines: Vec::new(),
        }
    }
}

pub struct Document {
    pub content: Rope,
    pub file_name: Option<String>,
    pub dirty: bool,
    pub syntax: &'static crate::syntax::Syntax,
    pub undo_stack: Vec<EditAction>,
    pub redo_stack: Vec<EditAction>,
    pub revision: u64,
    highlight_cache: RefCell<HighlightCache>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            content: Rope::new(),
            file_name: None,
            dirty: false,
            syntax: crate::syntax::Syntax::default_ref(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            revision: 0,
            highlight_cache: RefCell::new(HighlightCache::default()),
        }
    }
}

impl Document {
    pub fn open(filename: &str) -> Result<Self, std::io::Error> {
        let contents = fs::read_to_string(filename)?;
        let content = Rope::from_str(&contents);
        let syntax = crate::syntax::Syntax::select(filename);

        Ok(Self {
            content,
            file_name: Some(filename.to_string()),
            dirty: false,
            syntax,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            revision: 1,
            highlight_cache: RefCell::new(HighlightCache::default()),
        })
    }

    pub fn save(&mut self) -> Result<(), Error> {
        if let Some(file_name) = &self.file_name {
            let file = fs::File::create(file_name)?;
            let mut writer = BufWriter::new(file);
            self.content.write_to(&mut writer)?;
            writer.flush()?;
            self.dirty = false;
        }
        Ok(())
    }

    pub fn save_as(&mut self, filename: &str) -> Result<(), Error> {
        let file = fs::File::create(filename)?;
        let mut writer = BufWriter::new(file);
        self.content.write_to(&mut writer)?;
        writer.flush()?;
        self.file_name = Some(filename.to_string());
        self.syntax = crate::syntax::Syntax::select(filename);
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Returns line content without trailing `\n` or `\r\n`, without running syntax highlighting.
    pub fn line_content(&self, index: usize) -> Option<String> {
        if index >= self.len() {
            return None;
        }
        let mut s = self.content.line(index).to_string();
        if s.ends_with('\n') {
            s.pop();
            if s.ends_with('\r') {
                s.pop();
            }
        }
        Some(s)
    }

    /// Character length of line `index` excluding trailing newline.
    pub fn line_len(&self, index: usize) -> usize {
        if index >= self.len() {
            return 0;
        }
        let line = self.content.line(index);
        let mut len = line.len_chars();
        if len > 0 && line.char(len - 1) == '\n' {
            len -= 1;
            if len > 0 && line.char(len - 1) == '\r' {
                len -= 1;
            }
        }
        len
    }

    fn ensure_rust_cache(&self) {
        let mut cache = self.highlight_cache.borrow_mut();
        if cache.revision == self.revision && cache.file_type == self.syntax.file_type {
            return;
        }
        if cache.highlighter.is_none() {
            cache.highlighter = RustHighlighter::new();
        }
        let doc_len = self.len();
        let line_lens: Vec<usize> = (0..doc_len).map(|i| self.line_len(i)).collect();
        let source = self.content.to_string();
        if let Some(hl) = cache.highlighter.as_mut() {
            cache.lines = hl.highlight(&source, &line_lens);
            cache.revision = self.revision;
            cache.file_type = self.syntax.file_type;
        }
    }

    pub fn row(&self, index: usize) -> Option<Row> {
        let content = self.line_content(index)?;
        let mut row = Row::from(content.as_str());
        if self.syntax.file_type == "Rust" {
            self.ensure_rust_cache();
            let cache = self.highlight_cache.borrow();
            if let Some(hl_line) = cache.lines.get(index)
                && hl_line.len() == row.len
            {
                row.highlighting = hl_line.clone();
                return Some(row);
            }
        }
        row.update_highlighting(self.syntax);
        Some(row)
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.content.len_chars() == 0
    }

    pub fn len(&self) -> usize {
        self.content.len_lines()
    }

    pub fn size_bytes(&self) -> usize {
        self.content.len_bytes()
    }

    fn mark_mutated(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn insert(&mut self, at: &Position, c: char) {
        let char_idx = self.position_to_char_idx(at);
        if char_idx <= self.content.len_chars() {
            self.content.insert_char(char_idx, c);
            self.mark_mutated();
            self.undo_stack.push(EditAction::Insert {
                pos: *at,
                text: c.to_string(),
            });
            self.redo_stack.clear();
        }
    }

    pub fn insert_str(&mut self, at: &Position, text: &str) -> Position {
        if text.is_empty() {
            return *at;
        }
        let normalized = text.replace("\r\n", "\n");
        let char_idx = self.position_to_char_idx(at);
        self.content.insert(char_idx, &normalized);
        self.mark_mutated();
        self.undo_stack.push(EditAction::Insert {
            pos: *at,
            text: normalized.clone(),
        });
        self.redo_stack.clear();
        advance_position(*at, &normalized)
    }

    pub fn delete(&mut self, at: &Position) {
        let char_idx = self.position_to_char_idx(at);
        if char_idx < self.content.len_chars() {
            let c = self.content.char(char_idx);
            self.content.remove(char_idx..char_idx + 1);
            self.mark_mutated();
            self.undo_stack.push(EditAction::Delete {
                pos: *at,
                text: c.to_string(),
            });
            self.redo_stack.clear();
        }
    }

    pub fn delete_line(&mut self, line_idx: usize) -> Option<String> {
        if line_idx >= self.len() {
            return None;
        }
        let line_start = self.content.line_to_char(line_idx);
        let line_len = self.content.line(line_idx).len_chars();
        if line_len == 0 {
            return None;
        }
        let line_str = self.content.line(line_idx).to_string();

        self.content.remove(line_start..line_start + line_len);
        self.mark_mutated();
        let pos = Position { x: 0, y: line_idx };
        self.undo_stack.push(EditAction::Delete {
            pos,
            text: line_str.clone(),
        });
        self.redo_stack.clear();
        Some(line_str)
    }

    pub fn replace_range(&mut self, start: &Position, end: &Position, replacement: &str) -> Position {
        let (min_pos, max_pos) = order_positions(*start, *end);
        let start_idx = self.position_to_char_idx(&min_pos);
        let end_idx = self.position_to_char_idx(&max_pos);
        let normalized = replacement.replace("\r\n", "\n");

        let deleted = if start_idx < end_idx {
            let s = self.content.slice(start_idx..end_idx).to_string();
            self.content.remove(start_idx..end_idx);
            s
        } else {
            String::new()
        };

        if !normalized.is_empty() {
            self.content.insert(start_idx, &normalized);
        }

        if !deleted.is_empty() || !normalized.is_empty() {
            self.mark_mutated();
            self.undo_stack.push(EditAction::Replace {
                pos: min_pos,
                deleted,
                inserted: normalized.clone(),
            });
            self.redo_stack.clear();
        }

        advance_position(min_pos, &normalized)
    }

    pub fn undo(&mut self) -> Option<Position> {
        let action = self.undo_stack.pop()?;
        let cursor_pos = match &action {
            EditAction::Insert { pos, text } => {
                let char_idx = self.position_to_char_idx(pos);
                let count = text.chars().count();
                if char_idx + count <= self.content.len_chars() {
                    self.content.remove(char_idx..char_idx + count);
                    self.mark_mutated();
                }
                *pos
            }
            EditAction::Delete { pos, text } => {
                let char_idx = self.position_to_char_idx(pos);
                if char_idx <= self.content.len_chars() {
                    self.content.insert(char_idx, text);
                    self.mark_mutated();
                }
                *pos
            }
            EditAction::Replace {
                pos,
                deleted,
                inserted,
            } => {
                let char_idx = self.position_to_char_idx(pos);
                let ins_count = inserted.chars().count();
                if char_idx + ins_count <= self.content.len_chars() {
                    self.content.remove(char_idx..char_idx + ins_count);
                }
                if !deleted.is_empty() {
                    self.content.insert(char_idx, deleted);
                }
                self.mark_mutated();
                *pos
            }
        };
        self.redo_stack.push(action);
        Some(cursor_pos)
    }

    pub fn redo(&mut self) -> Option<Position> {
        let action = self.redo_stack.pop()?;
        let cursor_pos = match &action {
            EditAction::Insert { pos, text } => {
                let char_idx = self.position_to_char_idx(pos);
                if char_idx <= self.content.len_chars() {
                    self.content.insert(char_idx, text);
                    self.mark_mutated();
                }
                advance_position(*pos, text)
            }
            EditAction::Delete { pos, text } => {
                let char_idx = self.position_to_char_idx(pos);
                let count = text.chars().count();
                if char_idx + count <= self.content.len_chars() {
                    self.content.remove(char_idx..char_idx + count);
                    self.mark_mutated();
                }
                *pos
            }
            EditAction::Replace {
                pos,
                deleted,
                inserted,
            } => {
                let char_idx = self.position_to_char_idx(pos);
                let del_count = deleted.chars().count();
                if char_idx + del_count <= self.content.len_chars() {
                    self.content.remove(char_idx..char_idx + del_count);
                }
                if !inserted.is_empty() {
                    self.content.insert(char_idx, inserted);
                }
                self.mark_mutated();
                advance_position(*pos, inserted)
            }
        };
        self.undo_stack.push(action);
        Some(cursor_pos)
    }

    /// Convert `Position (x, y)` to absolute char index in `Rope`, clamped to line length.
    fn position_to_char_idx(&self, pos: &Position) -> usize {
        if pos.y >= self.len() {
            return self.content.len_chars();
        }
        let line_char_idx = self.content.line_to_char(pos.y);
        let max_x = self.line_len(pos.y);
        let clamped_x = pos.x.min(max_x);
        (line_char_idx + clamped_x).min(self.content.len_chars())
    }

    /// Inclusive substring for Visual mode selection.
    pub fn get_substring_inclusive(&self, start: &Position, end: &Position) -> String {
        let (min_pos, max_pos) = order_positions(*start, *end);
        let start_idx = self.position_to_char_idx(&min_pos);
        let end_idx = self.position_to_char_idx(&max_pos);
        let len = self.content.len_chars();
        if start_idx >= len {
            return String::new();
        }
        let line_end_idx = if max_pos.y < self.len() {
            self.content.line_to_char(max_pos.y) + self.line_len(max_pos.y)
        } else {
            len
        };
        let inclusive_end = (end_idx + 1).min(line_end_idx).min(len);
        if start_idx >= inclusive_end {
            return String::new();
        }
        self.content.slice(start_idx..inclusive_end).to_string()
    }

    /// Inclusive range deletion (for Visual mode `d` / `x`).
    pub fn delete_range_inclusive(&mut self, start: &Position, end: &Position) {
        let (min_pos, max_pos) = order_positions(*start, *end);
        let start_idx = self.position_to_char_idx(&min_pos);
        let end_idx = self.position_to_char_idx(&max_pos);
        let len = self.content.len_chars();
        if start_idx >= len {
            return;
        }
        let line_end_idx = if max_pos.y < self.len() {
            self.content.line_to_char(max_pos.y) + self.line_len(max_pos.y)
        } else {
            len
        };
        let inclusive_end = (end_idx + 1).min(line_end_idx).min(len);
        if start_idx < inclusive_end {
            let text = self.content.slice(start_idx..inclusive_end).to_string();
            self.content.remove(start_idx..inclusive_end);
            self.mark_mutated();
            self.undo_stack.push(EditAction::Delete { pos: min_pos, text });
            self.redo_stack.clear();
        }
    }

    /// Exclusive range deletion `[start, end)` (for `D`, `C`, completion replacement).
    pub fn delete_range_exclusive(&mut self, start: &Position, end: &Position) {
        let (min_pos, max_pos) = order_positions(*start, *end);
        let start_idx = self.position_to_char_idx(&min_pos);
        let end_idx = self.position_to_char_idx(&max_pos).min(self.content.len_chars());
        if start_idx < end_idx {
            let text = self.content.slice(start_idx..end_idx).to_string();
            self.content.remove(start_idx..end_idx);
            self.mark_mutated();
            self.undo_stack.push(EditAction::Delete { pos: min_pos, text });
            self.redo_stack.clear();
        }
    }

    /// Replace all occurrences of `pattern` in line `y` (or whole document when `y` is `None`).
    /// Returns the number of replacements made.
    pub fn replace_pattern(
        &mut self,
        pattern: &str,
        replacement: &str,
        line_only: Option<usize>,
        global: bool,
    ) -> usize {
        if pattern.is_empty() {
            return 0;
        }
        let mut count = 0;
        let line_range = match line_only {
            Some(y) if y < self.len() => y..y + 1,
            Some(_) => return 0,
            None => 0..self.len(),
        };

        // Process bottom-up so earlier line indices remain valid
        for y in line_range.rev() {
            let Some(line) = self.line_content(y) else {
                continue;
            };
            let matches = find_all_in_line(&line, pattern);
            if matches.is_empty() {
                continue;
            }
            let targets: Vec<(usize, usize)> = if global {
                matches.into_iter().rev().collect()
            } else {
                vec![matches[0]]
            };
            for (start_x, end_x) in targets {
                self.replace_range(
                    &Position { x: start_x, y },
                    &Position { x: end_x, y },
                    replacement,
                );
                count += 1;
            }
        }
        count
    }

    pub fn find(&self, query: &str, at: &Position, direction: SearchDirection) -> Option<Position> {
        if query.is_empty() || self.content.len_chars() == 0 {
            return None;
        }

        let total_lines = self.content.len_lines();
        if total_lines == 0 {
            return None;
        }

        let start_y = at.y.min(total_lines.saturating_sub(1));
        let start_x = at.x;

        match direction {
            SearchDirection::Forward => {
                // 1. Remainder of current line
                if let Some(line) = self.line_content(start_y) {
                    let line_chars: Vec<char> = line.chars().collect();
                    if start_x < line_chars.len() {
                        let sub: String = line_chars[start_x..].iter().collect();
                        if let Some(byte_idx) = sub.find(query) {
                            let char_offset = sub[..byte_idx].chars().count();
                            return Some(Position {
                                x: start_x + char_offset,
                                y: start_y,
                            });
                        }
                    }
                }

                // 2. Lines after start_y
                for y in (start_y + 1)..total_lines {
                    if let Some(line) = self.line_content(y)
                        && let Some(byte_idx) = line.find(query)
                    {
                        let char_offset = line[..byte_idx].chars().count();
                        return Some(Position { x: char_offset, y });
                    }
                }

                // 3. Wrap around from line 0 to start_y
                for y in 0..=start_y {
                    if let Some(line) = self.line_content(y) {
                        if y == start_y {
                            let line_chars: Vec<char> = line.chars().collect();
                            let limit = start_x.min(line_chars.len());
                            let sub: String = line_chars[..limit].iter().collect();
                            if let Some(byte_idx) = sub.find(query) {
                                let char_offset = sub[..byte_idx].chars().count();
                                return Some(Position { x: char_offset, y });
                            }
                        } else if let Some(byte_idx) = line.find(query) {
                            let char_offset = line[..byte_idx].chars().count();
                            return Some(Position { x: char_offset, y });
                        }
                    }
                }
            }
            SearchDirection::Backward => {
                // 1. Current line before start_x
                if let Some(line) = self.line_content(start_y) {
                    let line_chars: Vec<char> = line.chars().collect();
                    let limit = start_x.min(line_chars.len());
                    let sub: String = line_chars[..limit].iter().collect();
                    if let Some(byte_idx) = sub.rfind(query) {
                        let char_offset = sub[..byte_idx].chars().count();
                        return Some(Position {
                            x: char_offset,
                            y: start_y,
                        });
                    }
                }

                // 2. Lines before start_y (in reverse)
                for y in (0..start_y).rev() {
                    if let Some(line) = self.line_content(y)
                        && let Some(byte_idx) = line.rfind(query)
                    {
                        let char_offset = line[..byte_idx].chars().count();
                        return Some(Position { x: char_offset, y });
                    }
                }

                // 3. Wrap around from bottom to start_y
                for y in (start_y..total_lines).rev() {
                    if let Some(line) = self.line_content(y) {
                        if y == start_y {
                            let line_chars: Vec<char> = line.chars().collect();
                            if start_x < line_chars.len() {
                                let sub: String = line_chars[start_x..].iter().collect();
                                if let Some(byte_idx) = sub.rfind(query) {
                                    let char_offset = sub[..byte_idx].chars().count();
                                    return Some(Position {
                                        x: start_x + char_offset,
                                        y,
                                    });
                                }
                            }
                        } else if let Some(byte_idx) = line.rfind(query) {
                            let char_offset = line[..byte_idx].chars().count();
                            return Some(Position { x: char_offset, y });
                        }
                    }
                }
            }
        }

        None
    }
}

pub fn order_positions(a: Position, b: Position) -> (Position, Position) {
    if a.y < b.y || (a.y == b.y && a.x <= b.x) {
        (a, b)
    } else {
        (b, a)
    }
}

fn advance_position(start: Position, text: &str) -> Position {
    let mut pos = start;
    for c in text.chars() {
        if c == '\n' {
            pos.y += 1;
            pos.x = 0;
        } else {
            pos.x += 1;
        }
    }
    pos
}

/// Find all non-overlapping `(start_char, end_char)` spans of `query` in `line`.
pub fn find_all_in_line(line: &str, query: &str) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let query_chars = query.chars().count();
    let mut matches = Vec::new();
    let mut byte_offset = 0;
    let mut char_offset = 0;

    while let Some(rel_byte) = line[byte_offset..].find(query) {
        let prefix = &line[byte_offset..byte_offset + rel_byte];
        char_offset += prefix.chars().count();
        matches.push((char_offset, char_offset + query_chars));
        byte_offset += rel_byte + query.len();
        char_offset += query_chars;
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_insert_undo_redo() {
        let mut doc = Document::default();
        let pos0 = Position { x: 0, y: 0 };
        doc.insert(&pos0, 'H');
        doc.insert(&Position { x: 1, y: 0 }, 'i');
        assert_eq!(doc.content.to_string(), "Hi");

        // Undo 'i'
        doc.undo();
        assert_eq!(doc.content.to_string(), "H");

        // Undo 'H'
        doc.undo();
        assert_eq!(doc.content.to_string(), "");

        // Redo 'H'
        doc.redo();
        assert_eq!(doc.content.to_string(), "H");

        // Redo 'i'
        doc.redo();
        assert_eq!(doc.content.to_string(), "Hi");
    }

    #[test]
    fn test_delete_line_undo_redo() {
        let mut doc = Document::default();
        doc.insert(&Position { x: 0, y: 0 }, 'A');
        doc.insert(&Position { x: 1, y: 0 }, '\n');
        doc.insert(&Position { x: 0, y: 1 }, 'B');

        let deleted = doc.delete_line(0);
        assert_eq!(deleted, Some("A\n".to_string()));

        // Undo line deletion
        doc.undo();
        assert_eq!(doc.row(0).unwrap().content, "A");
        assert_eq!(doc.row(1).unwrap().content, "B");
    }

    #[test]
    fn test_search_forward_backward() {
        let mut doc = Document::default();
        let text = "apple banana apple cherry";
        for (i, c) in text.chars().enumerate() {
            doc.insert(&Position { x: i, y: 0 }, c);
        }

        let first = doc.find("apple", &Position { x: 0, y: 0 }, SearchDirection::Forward);
        assert_eq!(first, Some(Position { x: 0, y: 0 }));

        let next = doc.find("apple", &Position { x: 1, y: 0 }, SearchDirection::Forward);
        assert_eq!(next, Some(Position { x: 13, y: 0 }));

        let prev = doc.find("banana", &Position { x: 20, y: 0 }, SearchDirection::Backward);
        assert_eq!(prev, Some(Position { x: 6, y: 0 }));
    }

    #[test]
    fn test_exclusive_delete_preserves_newline_and_position_clamping() {
        let mut doc = Document::default();
        doc.insert_str(&Position { x: 0, y: 0 }, "hello world\nsecond line");

        // Deleting to end of line 0 exclusively must NOT delete '\n'
        doc.delete_range_exclusive(&Position { x: 5, y: 0 }, &Position { x: 11, y: 0 });
        assert_eq!(doc.line_content(0), Some("hello".to_string()));
        assert_eq!(doc.line_content(1), Some("second line".to_string()));

        // Oversized x on line 0 must clamp to line 0 rather than overflowing to line 1
        doc.insert(&Position { x: 99, y: 0 }, '!');
        assert_eq!(doc.line_content(0), Some("hello!".to_string()));
        assert_eq!(doc.line_content(1), Some("second line".to_string()));
    }

    #[test]
    fn test_replace_range_atomic_undo_and_pattern_replace() {
        let mut doc = Document::default();
        doc.insert_str(&Position { x: 0, y: 0 }, "foo bar foo\nfoo baz");
        let count = doc.replace_pattern("foo", "qux", None, true);
        assert_eq!(count, 3);
        assert_eq!(doc.content.to_string(), "qux bar qux\nqux baz");

        // Replace one range atomically and undo in one step
        doc.replace_range(&Position { x: 0, y: 0 }, &Position { x: 3, y: 0 }, "hello");
        assert_eq!(doc.line_content(0), Some("hello bar qux".to_string()));
        doc.undo();
        assert_eq!(doc.line_content(0), Some("qux bar qux".to_string()));
    }
}
