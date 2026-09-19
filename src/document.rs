use crate::editor::Position;
use crate::row::Row;
use ropey::Rope;
use std::fs;
use std::io::{BufWriter, Error};

#[derive(PartialEq, Copy, Clone)]
pub enum SearchDirection {
    Forward,
    Backward,
}

#[derive(Clone, Debug)]
pub enum EditAction {
    Insert { pos: Position, text: String },
    Delete { pos: Position, text: String },
}

pub struct Document {
    pub content: Rope,
    pub file_name: Option<String>,
    pub dirty: bool,
    pub syntax: &'static crate::syntax::Syntax,
    pub undo_stack: Vec<EditAction>,
    pub redo_stack: Vec<EditAction>,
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
        })
    }

    pub fn save(&mut self) -> Result<(), Error> {
        if let Some(file_name) = &self.file_name {
            let file = fs::File::create(file_name)?;
            let mut writer = BufWriter::new(file);
            self.content.write_to(&mut writer)?;
            self.dirty = false;
        }
        Ok(())
    }

    pub fn save_as(&mut self, filename: &str) -> Result<(), Error> {
        let file = fs::File::create(filename)?;
        let mut writer = BufWriter::new(file);
        self.content.write_to(&mut writer)?;
        self.file_name = Some(filename.to_string());
        self.syntax = crate::syntax::Syntax::select(filename);
        self.dirty = false;
        Ok(())
    }

    pub fn row(&self, index: usize) -> Option<Row> {
        if index >= self.len() {
            return None;
        }

        let line = self.content.line(index);
        let line_cow = line.to_string();
        let content = if line_cow.ends_with('\n') {
            let mut s = line_cow;
            s.pop();
            if s.ends_with('\r') {
                s.pop();
            }
            s
        } else {
            line_cow
        };

        let mut row = Row::from(content.as_str());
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

    pub fn insert(&mut self, at: &crate::editor::Position, c: char) {
        let char_idx = self.position_to_char_idx(at);
        if char_idx <= self.content.len_chars() {
            self.content.insert_char(char_idx, c);
            self.dirty = true;
            self.undo_stack.push(EditAction::Insert {
                pos: *at,
                text: c.to_string(),
            });
            self.redo_stack.clear();
        }
    }

    pub fn insert_newline(&mut self, at: &crate::editor::Position) {
        self.insert(at, '\n');
    }

    pub fn delete(&mut self, at: &crate::editor::Position) {
        let char_idx = self.position_to_char_idx(at);
        if char_idx < self.content.len_chars() {
            let c = self.content.char(char_idx);
            self.content.remove(char_idx..char_idx + 1);
            self.dirty = true;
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
        let line_str = self.content.line(line_idx).to_string();

        self.content.remove(line_start..line_start + line_len);
        self.dirty = true;
        let pos = Position { x: 0, y: line_idx };
        self.undo_stack.push(EditAction::Delete {
            pos,
            text: line_str.clone(),
        });
        self.redo_stack.clear();
        Some(line_str)
    }

    pub fn undo(&mut self) -> Option<Position> {
        if let Some(action) = self.undo_stack.pop() {
            let cursor_pos = match &action {
                EditAction::Insert { pos, text } => {
                    let char_idx = self.position_to_char_idx(pos);
                    let count = text.chars().count();
                    if char_idx + count <= self.content.len_chars() {
                        self.content.remove(char_idx..char_idx + count);
                        self.dirty = true;
                    }
                    *pos
                }
                EditAction::Delete { pos, text } => {
                    let char_idx = self.position_to_char_idx(pos);
                    if char_idx <= self.content.len_chars() {
                        self.content.insert(char_idx, text);
                        self.dirty = true;
                    }
                    *pos
                }
            };
            self.redo_stack.push(action);
            Some(cursor_pos)
        } else {
            None
        }
    }

    pub fn redo(&mut self) -> Option<Position> {
        if let Some(action) = self.redo_stack.pop() {
            let cursor_pos = match &action {
                EditAction::Insert { pos, text } => {
                    let char_idx = self.position_to_char_idx(pos);
                    if char_idx <= self.content.len_chars() {
                        self.content.insert(char_idx, text);
                        self.dirty = true;
                    }
                    *pos
                }
                EditAction::Delete { pos, text } => {
                    let char_idx = self.position_to_char_idx(pos);
                    let count = text.chars().count();
                    if char_idx + count <= self.content.len_chars() {
                        self.content.remove(char_idx..char_idx + count);
                        self.dirty = true;
                    }
                    *pos
                }
            };
            self.undo_stack.push(action);
            Some(cursor_pos)
        } else {
            None
        }
    }

    // Helper to convert Position (x, y) to absolute char index for Rope
    fn position_to_char_idx(&self, pos: &Position) -> usize {
        if pos.y >= self.len() {
            return self.content.len_chars();
        }
        let line_char_idx = self.content.line_to_char(pos.y);

        if pos.x + line_char_idx > self.content.len_chars() {
            return self.content.len_chars();
        }

        line_char_idx + pos.x
    }

    pub fn get_substring(&self, start: &Position, end: &Position) -> String {
        let start_idx = self.position_to_char_idx(start);
        let end_idx = self.position_to_char_idx(end);
        let (start_idx, end_idx) = if start_idx <= end_idx {
            (start_idx, end_idx)
        } else {
            (end_idx, start_idx)
        };

        let len = self.content.len_chars();
        let end_idx = (end_idx + 1).min(len);

        if start_idx >= len {
            return String::new();
        }

        self.content.slice(start_idx..end_idx).to_string()
    }

    pub fn delete_range(&mut self, start: &Position, end: &Position) {
        let start_idx = self.position_to_char_idx(start);
        let end_idx = self.position_to_char_idx(end);
        let (start_idx, end_idx) = if start_idx <= end_idx {
            (start_idx, end_idx)
        } else {
            (end_idx, start_idx)
        };

        let len = self.content.len_chars();
        let end_idx = (end_idx + 1).min(len);

        if start_idx < len {
            let text = self.content.slice(start_idx..end_idx).to_string();
            self.content.remove(start_idx..end_idx);
            self.dirty = true;
            let min_pos = if start.y < end.y || (start.y == end.y && start.x <= end.x) {
                *start
            } else {
                *end
            };
            self.undo_stack.push(EditAction::Delete { pos: min_pos, text });
            self.redo_stack.clear();
        }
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
                if start_y < total_lines {
                    let line = self.content.line(start_y).to_string();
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
                    let line = self.content.line(y).to_string();
                    if let Some(byte_idx) = line.find(query) {
                        let char_offset = line[..byte_idx].chars().count();
                        return Some(Position { x: char_offset, y });
                    }
                }

                // 3. Wrap around from line 0 to start_y
                for y in 0..=start_y {
                    let line = self.content.line(y).to_string();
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
            SearchDirection::Backward => {
                // 1. Current line before start_x
                if start_y < total_lines {
                    let line = self.content.line(start_y).to_string();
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
                    let line = self.content.line(y).to_string();
                    if let Some(byte_idx) = line.rfind(query) {
                        let char_offset = line[..byte_idx].chars().count();
                        return Some(Position { x: char_offset, y });
                    }
                }

                // 3. Wrap around from bottom to start_y
                for y in (start_y..total_lines).rev() {
                    let line = self.content.line(y).to_string();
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

        None
    }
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
        doc.insert_newline(&Position { x: 1, y: 0 });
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
}
