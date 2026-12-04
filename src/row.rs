use unicode_width::UnicodeWidthChar;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightType {
    None,
    Number,
    Keyword,
    Type,
    ControlFlow,
    String,
    Comment,
}

#[derive(Default, Clone)]
pub struct Row {
    pub content: String,
    pub len: usize,
    pub highlighting: Vec<HighlightType>,
}

impl From<&str> for Row {
    fn from(slice: &str) -> Self {
        let content = String::from(slice);
        let len = content.chars().count();
        let highlighting = vec![HighlightType::None; len];
        Self {
            content,
            len,
            highlighting,
        }
    }
}

/// Compute the terminal display width of character `c` starting at visual column `col`.
pub fn char_display_width(c: char, col: usize, tab_size: usize) -> usize {
    if c == '\t' {
        let ts = tab_size.max(1);
        ts - (col % ts)
    } else if c.is_control() {
        0
    } else {
        c.width().unwrap_or(0)
    }
}

fn starts_with_chars(haystack: &[char], needle: &str) -> Option<usize> {
    let mut count = 0;
    for nc in needle.chars() {
        if haystack.get(count) != Some(&nc) {
            return None;
        }
        count += 1;
    }
    Some(count)
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Row {
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn update_highlighting(&mut self, syntax: &crate::syntax::Syntax) {
        self.highlighting.clear();
        self.highlighting.resize(self.len, HighlightType::None);

        let chars: Vec<char> = self.content.chars().collect();
        let comment_chars: Vec<char> = syntax.single_line_comment.chars().collect();
        let mut i = 0;
        let mut string_delim: Option<char> = None;

        while i < chars.len() {
            let c = chars[i];

            if let Some(delim) = string_delim {
                self.highlighting[i] = HighlightType::String;
                if c == '\\' && i + 1 < chars.len() {
                    self.highlighting[i + 1] = HighlightType::String;
                    i += 2;
                    continue;
                }
                if c == delim {
                    string_delim = None;
                }
                i += 1;
                continue;
            }

            if c == '"' {
                string_delim = Some('"');
                self.highlighting[i] = HighlightType::String;
                i += 1;
                continue;
            }

            // Single-quoted strings (JS/Python/etc.) or single-char literals ('a', '\n')
            if c == '\'' {
                if syntax.single_quote_strings {
                    string_delim = Some('\'');
                    self.highlighting[i] = HighlightType::String;
                    i += 1;
                    continue;
                } else if i + 2 < chars.len() && chars[i + 1] != '\'' {
                    // Check char literal like 'a' or '\n' without capturing Rust lifetimes like 'a
                    let close_idx = if chars[i + 1] == '\\' && i + 3 < chars.len() && chars[i + 3] == '\'' {
                        Some(i + 3)
                    } else if chars[i + 2] == '\'' {
                        Some(i + 2)
                    } else {
                        None
                    };
                    if let Some(end) = close_idx {
                        for cell in self.highlighting.iter_mut().take(end + 1).skip(i) {
                            *cell = HighlightType::String;
                        }
                        i = end + 1;
                        continue;
                    }
                }
            }

            // Single-line comment (UTF-8 safe char comparison)
            if !comment_chars.is_empty()
                && i + comment_chars.len() <= chars.len()
                && chars[i..i + comment_chars.len()] == comment_chars[..]
            {
                while i < chars.len() {
                    self.highlighting[i] = HighlightType::Comment;
                    i += 1;
                }
                break;
            }

            // Numbers (only when not attached to identifier prefix)
            if c.is_ascii_digit() {
                let prev_is_ident = i > 0 && is_ident_char(chars[i - 1]);
                let prev_is_dot_num = i > 1 && chars[i - 1] == '.' && chars[i - 2].is_ascii_digit();
                if !prev_is_ident || prev_is_dot_num {
                    let mut end = i + 1;
                    while end < chars.len()
                        && (chars[end].is_ascii_alphanumeric()
                            || chars[end] == '_'
                            || (chars[end] == '.'
                                && end + 1 < chars.len()
                                && chars[end + 1].is_ascii_digit()))
                    {
                        end += 1;
                    }
                    for cell in self.highlighting.iter_mut().take(end).skip(i) {
                        *cell = HighlightType::Number;
                    }
                    i = end;
                    continue;
                }
            }

            // Token detection (Types, ControlFlow, Keywords) without per-token Vec allocation
            if is_ident_char(c) {
                let before_ok = i == 0 || !is_ident_char(chars[i - 1]);
                if before_ok {
                    let mut matched_len = None;
                    'outer: for (tokens, highlight_type) in [
                        (syntax.types, HighlightType::Type),
                        (syntax.control_flow, HighlightType::ControlFlow),
                        (syntax.keywords, HighlightType::Keyword),
                    ] {
                        for &token in tokens {
                            if let Some(tlen) = starts_with_chars(&chars[i..], token) {
                                let after_ok =
                                    i + tlen == chars.len() || !is_ident_char(chars[i + tlen]);
                                if after_ok {
                                    for cell in self.highlighting.iter_mut().skip(i).take(tlen) {
                                        *cell = highlight_type;
                                    }
                                    matched_len = Some(tlen);
                                    break 'outer;
                                }
                            }
                        }
                    }
                    if let Some(tlen) = matched_len {
                        i += tlen;
                        continue;
                    }
                }
            }

            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::Syntax;

    #[test]
    fn test_utf8_comment_highlighting_no_panic() {
        let mut row = Row::from("let s = \"🦀\"; // comment with émoji 🚀");
        row.update_highlighting(Syntax::select("main.rs"));
        assert_eq!(row.len, row.highlighting.len());
        // Last char '🚀' should be highlighted as Comment
        assert_eq!(*row.highlighting.last().unwrap(), HighlightType::Comment);
    }

    #[test]
    fn test_escaped_string_and_number_boundaries() {
        let mut row = Row::from("let var1 = \"a\\\"b\" + 42;");
        row.update_highlighting(Syntax::select("main.rs"));
        // "var1" -> '1' should NOT be HighlightType::Number
        let idx_1 = row.content.find('1').unwrap();
        assert_eq!(row.highlighting[idx_1], HighlightType::None);
        // "42" -> should be HighlightType::Number
        let idx_4 = row.content.find('4').unwrap();
        assert_eq!(row.highlighting[idx_4], HighlightType::Number);
        // '+' outside string should NOT be String
        let idx_plus = row.content.find('+').unwrap();
        assert_eq!(row.highlighting[idx_plus], HighlightType::None);
    }

    #[test]
    fn test_display_width_tabs_and_unicode() {
        let mut col = 0;
        for c in "\t🦀a".chars() {
            col += char_display_width(c, col, 4);
        }
        assert_eq!(col, 7);
        assert_eq!(char_display_width('\t', 0, 4), 4);
        assert_eq!(char_display_width('\t', 2, 4), 2);
        assert_eq!(char_display_width('🦀', 4, 4), 2);
    }
}
