use crate::row::HighlightType;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Parser, Query, QueryCursor};

#[derive(Clone, Copy)]
pub struct Syntax {
    pub file_type: &'static str,
    pub file_extensions: &'static [&'static str],
    pub keywords: &'static [&'static str],
    pub types: &'static [&'static str],
    pub control_flow: &'static [&'static str],
    pub single_line_comment: &'static str,
    pub single_quote_strings: bool,
}

impl Default for Syntax {
    fn default() -> Self {
        DEFAULT_SYNTAX
    }
}

impl Syntax {
    pub fn select(filename: &str) -> &'static Syntax {
        if let Some((_, ext)) = filename.rsplit_once('.') {
            for syntax in SYNTAX_LIST.iter() {
                if syntax.file_extensions.contains(&ext) {
                    return syntax;
                }
            }
        }
        &DEFAULT_SYNTAX
    }

    pub fn default_ref() -> &'static Syntax {
        &DEFAULT_SYNTAX
    }
}

static DEFAULT_SYNTAX: Syntax = Syntax {
    file_type: "Text",
    file_extensions: &[],
    keywords: &[],
    types: &[],
    control_flow: &[],
    single_line_comment: "",
    single_quote_strings: false,
};

static SYNTAX_LIST: &[Syntax] = &[
    Syntax {
        file_type: "Rust",
        file_extensions: &["rs"],
        keywords: &[
            "fn", "let", "mut", "pub", "use", "mod", "struct", "enum", "impl", "trait", "const",
            "static", "type", "as", "ref", "in", "where", "crate", "super", "self", "Self",
            "true", "false", "None", "Some", "Ok", "Err", "async", "dyn", "move", "unsafe",
        ],
        single_line_comment: "//",
        types: &[
            "bool", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128",
            "isize", "f32", "f64", "char", "str", "String", "Vec", "Option", "Result", "Self",
            "Box", "Rc", "Arc",
        ],
        control_flow: &[
            "match", "if", "else", "for", "while", "loop", "return", "break", "continue", "await",
            "yield",
        ],
        single_quote_strings: false,
    },
    Syntax {
        file_type: "C",
        file_extensions: &["c", "h"],
        keywords: &[
            "struct", "union", "typedef", "static", "enum", "const", "extern", "inline",
            "register", "restrict", "sizeof", "volatile", "NULL",
        ],
        single_line_comment: "//",
        types: &[
            "char", "double", "float", "int", "long", "short", "signed", "unsigned", "void",
            "size_t", "ssize_t", "uint8_t", "uint16_t", "uint32_t", "uint64_t", "int8_t",
            "int16_t", "int32_t", "int64_t", "_Bool", "_Complex", "_Imaginary",
        ],
        control_flow: &[
            "break", "case", "continue", "default", "do", "else", "for", "goto", "if", "return",
            "switch", "while",
        ],
        single_quote_strings: false,
    },
    Syntax {
        file_type: "C++",
        file_extensions: &["cpp", "hpp", "cc", "cxx", "hh"],
        keywords: &[
            "struct", "union", "typedef", "static", "enum", "class", "public", "private",
            "protected", "friend", "inline", "virtual", "override", "final", "template", "using",
            "namespace", "constexpr", "const", "auto", "nullptr", "true", "false", "NULL", "new",
            "delete",
        ],
        single_line_comment: "//",
        types: &[
            "bool", "char", "double", "float", "int", "long", "short", "signed", "unsigned",
            "void", "wchar_t", "size_t", "string", "vector",
        ],
        control_flow: &[
            "break", "case", "catch", "continue", "default", "do", "else", "for", "goto", "if",
            "return", "switch", "throw", "try", "while",
        ],
        single_quote_strings: false,
    },
    Syntax {
        file_type: "Java",
        file_extensions: &["java"],
        keywords: &[
            "class", "interface", "extends", "implements", "public", "private", "protected",
            "static", "final", "abstract", "import", "package", "new", "this", "super", "true",
            "false", "null",
        ],
        single_line_comment: "//",
        types: &[
            "boolean", "byte", "char", "double", "float", "int", "long", "short", "void", "String",
            "Integer", "Double", "List", "Map", "Set",
        ],
        control_flow: &[
            "break", "case", "catch", "continue", "default", "do", "else", "finally", "for",
            "goto", "if", "return", "switch", "throw", "try", "while",
        ],
        single_quote_strings: false,
    },
    Syntax {
        file_type: "JavaScript",
        file_extensions: &["js", "jsx", "mjs", "cjs"],
        keywords: &[
            "function", "let", "var", "const", "class", "extends", "new", "this", "import",
            "export", "from", "async", "typeof", "instanceof", "true", "false", "null",
            "undefined",
        ],
        single_line_comment: "//",
        types: &[
            "Array", "Object", "Promise", "Map", "Set", "String", "Number", "Boolean",
        ],
        control_flow: &[
            "await", "break", "case", "catch", "continue", "default", "do", "else", "finally",
            "for", "if", "return", "switch", "throw", "try", "while", "yield",
        ],
        single_quote_strings: true,
    },
    Syntax {
        file_type: "TypeScript",
        file_extensions: &["ts", "tsx"],
        keywords: &[
            "function", "let", "var", "const", "class", "extends", "implements", "interface",
            "type", "enum", "namespace", "readonly", "public", "private", "protected", "new",
            "this", "import", "export", "from", "as", "async", "typeof", "keyof", "true", "false",
            "null", "undefined",
        ],
        single_line_comment: "//",
        types: &[
            "boolean", "void", "any", "unknown", "never", "string", "number", "object", "Array",
            "Object", "Promise", "Record", "Partial",
        ],
        control_flow: &[
            "await", "break", "case", "catch", "continue", "default", "do", "else", "finally",
            "for", "if", "return", "switch", "throw", "try", "while", "yield",
        ],
        single_quote_strings: true,
    },
    Syntax {
        file_type: "Python",
        file_extensions: &["py"],
        keywords: &[
            "def", "class", "import", "from", "as", "pass", "with", "lambda", "global",
            "nonlocal", "async", "and", "or", "not", "is", "in", "True", "False", "None",
        ],
        single_line_comment: "#",
        types: &[
            "bool", "int", "float", "str", "bytes", "list", "dict", "set", "tuple", "Any",
        ],
        control_flow: &[
            "await", "break", "continue", "elif", "else", "except", "finally", "for", "if",
            "raise", "return", "try", "while", "yield",
        ],
        single_quote_strings: true,
    },
    Syntax {
        file_type: "Go",
        file_extensions: &["go"],
        keywords: &[
            "package", "import", "func", "var", "const", "type", "struct", "interface", "map",
            "chan", "go", "defer", "range", "true", "false", "nil", "iota",
        ],
        single_line_comment: "//",
        types: &[
            "bool", "byte", "complex64", "complex128", "error", "float32", "float64", "int",
            "int8", "int16", "int32", "int64", "rune", "string", "uint", "uint8", "uint16",
            "uint32", "uint64", "uintptr",
        ],
        control_flow: &[
            "break", "case", "continue", "default", "else", "fallthrough", "for", "goto", "if",
            "return", "select", "switch",
        ],
        single_quote_strings: false,
    },
    Syntax {
        file_type: "TOML",
        file_extensions: &["toml"],
        keywords: &["true", "false"],
        single_line_comment: "#",
        types: &[],
        control_flow: &[],
        single_quote_strings: true,
    },
    Syntax {
        file_type: "JSON",
        file_extensions: &["json"],
        keywords: &["true", "false", "null"],
        single_line_comment: "",
        types: &[],
        control_flow: &[],
        single_quote_strings: false,
    },
    Syntax {
        file_type: "Shell",
        file_extensions: &["sh", "bash", "zsh"],
        keywords: &[
            "export", "local", "readonly", "function", "true", "false", "in",
        ],
        single_line_comment: "#",
        types: &[],
        control_flow: &[
            "if", "then", "elif", "else", "fi", "for", "while", "until", "do", "done", "case",
            "esac", "return", "exit", "break", "continue",
        ],
        single_quote_strings: true,
    },
    Syntax {
        file_type: "Markdown",
        file_extensions: &["md", "markdown"],
        keywords: &[],
        single_line_comment: "",
        types: &[],
        control_flow: &[],
        single_quote_strings: false,
    },
];

pub struct RustHighlighter {
    parser: Parser,
    query: Query,
}

impl RustHighlighter {
    pub fn new() -> Option<Self> {
        let language: tree_sitter::Language = tree_sitter_rust::LANGUAGE.into();
        let mut parser = Parser::new();
        parser.set_language(&language).ok()?;
        let query = Query::new(&language, tree_sitter_rust::HIGHLIGHTS_QUERY).ok()?;
        Some(Self { parser, query })
    }

    pub fn highlight(&mut self, source: &str, line_char_lens: &[usize]) -> Vec<Vec<HighlightType>> {
        let mut out: Vec<Vec<HighlightType>> = line_char_lens
            .iter()
            .map(|&len| vec![HighlightType::None; len])
            .collect();

        let Some(tree) = self.parser.parse(source, None) else {
            return out;
        };

        let line_strs: Vec<&str> = source
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();

        let mut cursor = QueryCursor::new();
        let capture_names = self.query.capture_names();
        let mut captures = cursor.captures(&self.query, tree.root_node(), source.as_bytes());

        while let Some((mat, cap_idx)) = captures.next() {
            let cap = mat.captures[*cap_idx];
            let cap_name = capture_names[cap.index as usize];
            let node = cap.node;
            let ht = map_capture_to_highlight(cap_name, node.kind());
            if ht == HighlightType::None {
                continue;
            }

            let start = node.start_position();
            let end = node.end_position();
            if start.row >= out.len() {
                continue;
            }
            let last_row = end.row.min(out.len().saturating_sub(1));

            for (row_idx, row_highlights) in out
                .iter_mut()
                .enumerate()
                .take(last_row + 1)
                .skip(start.row)
            {
                let Some(&line_str) = line_strs.get(row_idx) else {
                    continue;
                };
                let line_char_len = row_highlights.len();
                if line_char_len == 0 {
                    continue;
                }

                let start_char = if row_idx == start.row {
                    byte_col_to_char_idx(line_str, start.column).min(line_char_len)
                } else {
                    0
                };
                let end_char = if row_idx == end.row {
                    byte_col_to_char_idx(line_str, end.column).min(line_char_len)
                } else {
                    line_char_len
                };

                for cell in row_highlights.iter_mut().take(end_char).skip(start_char) {
                    if highlight_priority(ht) >= highlight_priority(*cell) {
                        *cell = ht;
                    }
                }
            }
        }

        out
    }
}

fn byte_col_to_char_idx(line: &str, byte_col: usize) -> usize {
    let mut clamped = byte_col.min(line.len());
    while clamped > 0 && !line.is_char_boundary(clamped) {
        clamped -= 1;
    }
    line[..clamped].chars().count()
}

fn highlight_priority(ht: HighlightType) -> u8 {
    match ht {
        HighlightType::None => 0,
        HighlightType::Type => 1,
        HighlightType::Keyword => 2,
        HighlightType::ControlFlow => 3,
        HighlightType::Number => 4,
        HighlightType::String => 5,
        HighlightType::Comment => 6,
    }
}

fn map_capture_to_highlight(capture_name: &str, node_kind: &str) -> HighlightType {
    match capture_name {
        "comment" | "comment.documentation" => HighlightType::Comment,
        "string" | "escape" => HighlightType::String,
        "type" | "type.builtin" | "constructor" | "function.macro" | "attribute" => {
            HighlightType::Type
        }
        "constant" => HighlightType::Number,
        "constant.builtin" => match node_kind {
            "integer_literal" | "float_literal" => HighlightType::Number,
            _ => HighlightType::Keyword,
        },
        "keyword" => match node_kind {
            "if" | "else" | "match" | "for" | "while" | "loop" | "return" | "break"
            | "continue" | "await" | "yield" => HighlightType::ControlFlow,
            _ => HighlightType::Keyword,
        },
        "variable.builtin" | "label" => HighlightType::Keyword,
        _ => HighlightType::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rust_tree_sitter_multiline_comment_and_string() {
        let code = "/* multi\nline comment */\nfn main() {\n    let x = \"hello\";\n    if x.len() > 0 { return; }\n}\n";
        let lens: Vec<usize> = code.split('\n').map(|l| l.chars().count()).collect();
        let mut hl = RustHighlighter::new().expect("Rust tree-sitter should initialize");
        let rows = hl.highlight(code, &lens);

        // Lines 0 and 1 should be Comment
        assert!(rows[0].iter().all(|&h| h == HighlightType::Comment));
        assert!(rows[1].iter().all(|&h| h == HighlightType::Comment));
        // "fn" on line 2 should be Keyword
        assert_eq!(rows[2][0], HighlightType::Keyword);
        assert_eq!(rows[2][1], HighlightType::Keyword);
        // "if" on line 4 should be ControlFlow
        assert_eq!(rows[4][4], HighlightType::ControlFlow);
        assert_eq!(rows[4][5], HighlightType::ControlFlow);
    }
}
