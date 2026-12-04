use crate::config::Config;
use crate::document::{Document, SearchDirection, find_all_in_line, order_positions};
use crate::eval::{find_math_trigger, format_math_value};
use crate::row::{HighlightType, Row, char_display_width};
use crate::terminal::Terminal;
use crate::theme::{BUILTIN_THEME_NAMES, load_theme};
use crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
};
use std::collections::BTreeSet;
use std::io;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthStr;

fn parse_hex_color(hex: &str) -> Color {
    if hex.len() != 7 || !hex.starts_with('#') || !hex.is_ascii() {
        return Color::Reset;
    }

    let Ok(r) = u8::from_str_radix(&hex[1..3], 16) else {
        return Color::Reset;
    };
    let Ok(g) = u8::from_str_radix(&hex[3..5], 16) else {
        return Color::Reset;
    };
    let Ok(b) = u8::from_str_radix(&hex[5..7], 16) else {
        return Color::Reset;
    };

    Color::Rgb(r, g, b)
}

/// Detect `#RRGGBB` color literal starting at UTF-8 byte index `byte_idx` with word-like boundaries.
fn find_hex_swatch_at(line: &str, byte_idx: usize) -> Option<Color> {
    if !line.is_char_boundary(byte_idx) || byte_idx + 7 > line.len() {
        return None;
    }
    if !line.is_char_boundary(byte_idx + 7) {
        return None;
    }
    let hex_sub = &line[byte_idx..byte_idx + 7];
    if !hex_sub.starts_with('#') || !hex_sub[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let before_ok = line[..byte_idx]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_ascii_alphanumeric());
    let after_ok = line[byte_idx + 7..]
        .chars()
        .next()
        .is_none_or(|ch| !ch.is_ascii_alphanumeric());
    if before_ok && after_ok {
        Some(parse_hex_color(hex_sub))
    } else {
        None
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: usize,
    pub y: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Command,
    Visual,
    Search,
}

/// Maps a single screen row back to document coordinates for accurate wrapping & mouse clicks.
#[derive(Clone, Debug)]
struct VisualLineMap {
    doc_y: usize,
    /// `(screen_col_start_in_text_area, screen_col_end_in_text_area, doc_char_idx)`
    cells: Vec<(usize, usize, usize)>,
    end_char: usize,
}

struct RenderedLineInfo {
    lines: Vec<Line<'static>>,
    maps: Vec<VisualLineMap>,
    cursor_sub_row_and_col: Option<(usize, usize)>,
}

pub struct Editor {
    should_quit: bool,
    terminal: Terminal,
    cursor_position: Position,
    offset: Position,
    offset_sub_row: usize,
    document: Document,
    status_message: String,
    status_time: Instant,
    mode: Mode,
    selection_start: Option<Position>,
    visual_line: bool,
    mouse_drag_start: Option<Position>,
    last_search_query: Option<String>,
    search_highlight_active: bool,
    clipboard: Option<arboard::Clipboard>,
    config: Config,
    command_buffer: String,
    command_cursor: usize,
    pending_key: Option<char>,
    show_help: bool,
    needs_redraw: bool,
    last_cat_frame_key: usize,
    last_timer_secs: Option<u64>,
    visible_maps: Vec<VisualLineMap>,
    // Unique features
    start_time: Instant,
    keystroke_timestamps: Vec<Instant>,
    pomodoro_end: Option<Instant>,
    pomodoro_duration_mins: u64,
    // Auto-completion
    completion_active: bool,
    completion_index: usize,
    completion_list: Vec<String>,
}

impl Editor {
    pub fn new(config: Config) -> Self {
        let args: Vec<String> = std::env::args().collect();
        let mut document = Document::default();
        let mut initial_status = String::new();

        if let Some(filename) = args.get(1) {
            match Document::open(filename) {
                Ok(doc) => document = doc,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    document.file_name = Some(filename.clone());
                    document.syntax = crate::syntax::Syntax::select(filename);
                    initial_status = format!("\"{}\" [New File]", filename);
                }
                Err(e) => {
                    initial_status = format!("Error opening \"{}\": {}", filename, e);
                }
            }
        }

        let clipboard = arboard::Clipboard::new().ok();
        let terminal = Terminal::new(config.editor.mouse_support)
            .expect("Failed to initialize terminal");

        Self {
            should_quit: false,
            terminal,
            cursor_position: Position::default(),
            offset: Position::default(),
            offset_sub_row: 0,
            document,
            status_message: initial_status,
            status_time: Instant::now(),
            mode: Mode::Normal,
            selection_start: None,
            visual_line: false,
            mouse_drag_start: None,
            last_search_query: None,
            search_highlight_active: false,
            clipboard,
            config,
            command_buffer: String::new(),
            command_cursor: 0,
            pending_key: None,
            show_help: false,
            needs_redraw: true,
            last_cat_frame_key: usize::MAX,
            last_timer_secs: None,
            visible_maps: Vec::new(),
            start_time: Instant::now(),
            keystroke_timestamps: Vec::new(),
            pomodoro_end: None,
            pomodoro_duration_mins: 25,
            completion_active: false,
            completion_index: 0,
            completion_list: Vec::new(),
        }
    }

    pub fn run(&mut self) {
        loop {
            if self.needs_redraw {
                if let Err(e) = self.refresh_screen() {
                    die(e);
                }
                self.needs_redraw = false;
            }
            if self.should_quit {
                break;
            }
            if let Err(e) = self.process_events() {
                die(e);
            }
        }
        let _ = self.terminal.stop();
    }

    fn gutter_width(&self) -> usize {
        if self.config.editor.line_numbers {
            let digits = self.document.len().max(1).to_string().len();
            digits + 2
        } else {
            0
        }
    }

    fn highlight_style(&self, ht: HighlightType) -> Style {
        let color = match ht {
            HighlightType::Number => parse_hex_color(&self.config.theme.number),
            HighlightType::String => parse_hex_color(&self.config.theme.string),
            HighlightType::Comment => parse_hex_color(&self.config.theme.comment),
            HighlightType::Keyword => parse_hex_color(&self.config.theme.keyword),
            HighlightType::Type => parse_hex_color(&self.config.theme.type_color),
            HighlightType::ControlFlow => parse_hex_color(&self.config.theme.control_flow),
            HighlightType::None => parse_hex_color(&self.config.theme.foreground),
        };
        Style::default().fg(color)
    }

    fn is_char_selected(&self, file_row: usize, char_x: usize) -> bool {
        if self.mode != Mode::Visual {
            return false;
        }
        let Some(start_pos) = self.selection_start else {
            return false;
        };
        let (start, end) = order_positions(start_pos, self.cursor_position);
        if self.visual_line {
            return file_row >= start.y && file_row <= end.y;
        }
        if file_row > start.y && file_row < end.y {
            true
        } else if file_row == start.y && file_row == end.y {
            char_x >= start.x && char_x <= end.x
        } else if file_row == start.y {
            char_x >= start.x
        } else if file_row == end.y {
            char_x <= end.x
        } else {
            false
        }
    }

    fn active_search_term(&self) -> Option<String> {
        if self.mode == Mode::Search {
            if self.command_buffer.is_empty() {
                None
            } else {
                Some(self.command_buffer.clone())
            }
        } else if self.search_highlight_active {
            self.last_search_query.clone()
        } else {
            None
        }
    }

    /// Render a single document row into 1 (unwrapped) or >=1 (wrapped) styled `Line`s
    /// with exact visual column mapping and cursor coordinates.
    fn render_document_row(
        &self,
        file_row: usize,
        row: &Row,
        text_width: usize,
        gutter_width: usize,
        search_term: Option<&str>,
    ) -> RenderedLineInfo {
        let doc_len = self.document.len().max(1);
        let digits = doc_len.to_string().len();
        let bg_color = parse_hex_color(&self.config.theme.background);
        let sel_bg = parse_hex_color(&self.config.theme.selection_bg);
        let tab_size = self.config.editor.tab_size.max(1);
        let gutter_style = Style::default().fg(Color::DarkGray).bg(bg_color);

        let search_ranges = search_term
            .map(|q| find_all_in_line(&row.content, q))
            .unwrap_or_default();

        // Build styled display tokens for the row: (text, width, style, optional_doc_char_idx)
        let mut tokens: Vec<(String, usize, Style, Option<usize>)> = Vec::new();
        let mut raw_col = 0usize;

        for (char_idx, (byte_idx, c)) in row.content.char_indices().enumerate() {
            if let Some(swatch_color) = find_hex_swatch_at(&row.content, byte_idx) {
                tokens.push((
                    "■ ".to_string(),
                    2,
                    Style::default().fg(swatch_color),
                    None,
                ));
            }

            let hl = row
                .highlighting
                .get(char_idx)
                .copied()
                .unwrap_or(HighlightType::None);
            let mut style = self.highlight_style(hl);

            let in_search = search_ranges
                .iter()
                .any(|&(s, e)| char_idx >= s && char_idx < e);
            if in_search {
                style = Style::default()
                    .bg(Color::Yellow)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD);
            }

            if self.is_char_selected(file_row, char_idx) {
                style = style.bg(sel_bg);
            }

            let w = char_display_width(c, raw_col, tab_size);
            raw_col += w;

            let display_text = if c == '\t' {
                " ".repeat(w)
            } else if c.is_control() {
                String::new()
            } else {
                c.to_string()
            };

            tokens.push((display_text, w, style, Some(char_idx)));
        }

        // Inline Ghost Math & Expression Evaluator
        if let Some((_, val)) = find_math_trigger(&row.content) {
            let val_str = format_math_value(val);
            if !val_str.is_empty() {
                let ghost = format!("  [= {}]", val_str);
                let ghost_w = ghost.width();
                tokens.push((
                    ghost,
                    ghost_w,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::ITALIC),
                    None,
                ));
            }
        }

        let is_cursor_row = file_row == self.cursor_position.y;
        let make_gutter = |first: bool| -> Option<Span<'static>> {
            if !self.config.editor.line_numbers {
                return None;
            }
            if first {
                let s = format!("{:>width$} ", file_row + 1, width = digits + 1);
                Some(Span::styled(s, gutter_style))
            } else {
                let s = " ".repeat(gutter_width);
                Some(Span::styled(s, gutter_style))
            }
        };

        if self.config.editor.wrap {
            let eff_width = text_width.max(1);
            let mut lines = Vec::new();
            let mut maps = Vec::new();
            let mut cur_spans: Vec<Span<'static>> = Vec::new();
            if let Some(g) = make_gutter(true) {
                cur_spans.push(g);
            }
            let mut cur_text = String::new();
            let mut cur_style = Style::default();
            let mut sub_col = 0usize;
            let mut sub_row_idx = 0usize;
            let mut cur_cells: Vec<(usize, usize, usize)> = Vec::new();
            let mut cursor_pos_out: Option<(usize, usize)> = None;

            for (text, w, style, doc_char) in tokens {
                if w > 0 && sub_col + w > eff_width && sub_col > 0 {
                    if !cur_text.is_empty() {
                        cur_spans.push(Span::styled(std::mem::take(&mut cur_text), cur_style));
                    }
                    lines.push(Line::from(std::mem::take(&mut cur_spans)));
                    let end_char = doc_char.unwrap_or(row.len);
                    maps.push(VisualLineMap {
                        doc_y: file_row,
                        cells: std::mem::take(&mut cur_cells),
                        end_char,
                    });
                    sub_row_idx += 1;
                    sub_col = 0;
                    if let Some(g) = make_gutter(false) {
                        cur_spans.push(g);
                    }
                }

                if let Some(ci) = doc_char {
                    if is_cursor_row && ci == self.cursor_position.x {
                        cursor_pos_out = Some((sub_row_idx, sub_col));
                    }
                    cur_cells.push((sub_col, sub_col + w, ci));
                }

                if !text.is_empty() {
                    if cur_text.is_empty() {
                        cur_style = style;
                        cur_text = text;
                    } else if style == cur_style {
                        cur_text.push_str(&text);
                    } else {
                        cur_spans.push(Span::styled(std::mem::take(&mut cur_text), cur_style));
                        cur_style = style;
                        cur_text = text;
                    }
                }

                sub_col += w;
            }

            if is_cursor_row && cursor_pos_out.is_none() {
                if sub_col >= eff_width && sub_col > 0 {
                    // Cursor sits at start of next wrapped row when line exactly fills eff_width
                    if !cur_text.is_empty() {
                        cur_spans.push(Span::styled(std::mem::take(&mut cur_text), cur_style));
                    }
                    lines.push(Line::from(std::mem::take(&mut cur_spans)));
                    maps.push(VisualLineMap {
                        doc_y: file_row,
                        cells: std::mem::take(&mut cur_cells),
                        end_char: row.len,
                    });
                    sub_row_idx += 1;
                    sub_col = 0;
                    if let Some(g) = make_gutter(false) {
                        cur_spans.push(g);
                    }
                }
                cursor_pos_out = Some((sub_row_idx, sub_col));
            }

            if !cur_text.is_empty() {
                cur_spans.push(Span::styled(cur_text, cur_style));
            }
            lines.push(Line::from(cur_spans));
            maps.push(VisualLineMap {
                doc_y: file_row,
                cells: cur_cells,
                end_char: row.len,
            });

            RenderedLineInfo {
                lines,
                maps,
                cursor_sub_row_and_col: cursor_pos_out,
            }
        } else {
            // Unwrapped: horizontal scroll by display columns (`self.offset.x`)
            let offset_x = self.offset.x;
            let mut spans: Vec<Span<'static>> = Vec::new();
            if let Some(g) = make_gutter(true) {
                spans.push(g);
            }
            let mut cur_text = String::new();
            let mut cur_style = Style::default();
            let mut abs_col = 0usize;
            let mut cells: Vec<(usize, usize, usize)> = Vec::new();
            let mut cursor_screen_col: Option<usize> = None;

            for (text, w, style, doc_char) in tokens {
                if let Some(ci) = doc_char
                    && is_cursor_row
                    && ci == self.cursor_position.x
                {
                    cursor_screen_col = Some(abs_col.saturating_sub(offset_x));
                }

                let tok_start = abs_col;
                let tok_end = abs_col + w;
                abs_col = tok_end;

                if tok_end <= offset_x {
                    continue;
                }
                let visible_start = tok_start.saturating_sub(offset_x);
                if visible_start >= text_width {
                    if doc_char.is_none() {
                        break;
                    }
                    continue;
                }

                if let Some(ci) = doc_char {
                    let vis_end = (tok_end - offset_x).min(text_width);
                    cells.push((visible_start, vis_end, ci));
                }

                // If a tab straddles `offset_x`, emit only the visible spaces
                let clipped_text = if tok_start < offset_x && text.chars().all(|ch| ch == ' ') {
                    let rem = (tok_end - offset_x).min(text_width - visible_start);
                    " ".repeat(rem)
                } else if tok_start < offset_x {
                    // Wide char straddling left edge -> pad remaining columns with spaces
                    let rem = (tok_end - offset_x).min(text_width - visible_start);
                    " ".repeat(rem)
                } else {
                    text
                };

                if !clipped_text.is_empty() {
                    if cur_text.is_empty() {
                        cur_style = style;
                        cur_text = clipped_text;
                    } else if style == cur_style {
                        cur_text.push_str(&clipped_text);
                    } else {
                        spans.push(Span::styled(std::mem::take(&mut cur_text), cur_style));
                        cur_style = style;
                        cur_text = clipped_text;
                    }
                }
            }

            if is_cursor_row && cursor_screen_col.is_none() {
                cursor_screen_col = Some(abs_col.saturating_sub(offset_x));
            }
            if !cur_text.is_empty() {
                spans.push(Span::styled(cur_text, cur_style));
            }

            RenderedLineInfo {
                lines: vec![Line::from(spans)],
                maps: vec![VisualLineMap {
                    doc_y: file_row,
                    cells,
                    end_char: row.len,
                }],
                cursor_sub_row_and_col: cursor_screen_col.map(|c| (0, c)),
            }
        }
    }

    fn count_visual_rows_for_line(&self, line_idx: usize, text_width: usize) -> usize {
        if !self.config.editor.wrap {
            return 1;
        }
        let Some(row) = self.document.row(line_idx) else {
            return 1;
        };
        let rendered = self.render_document_row(
            line_idx,
            &row,
            text_width,
            self.gutter_width(),
            None,
        );
        rendered.lines.len().max(1)
    }

    fn cursor_display_col_on_line(&self, line_idx: usize, char_x: usize) -> usize {
        let Some(content) = self.document.line_content(line_idx) else {
            return 0;
        };
        let tab_size = self.config.editor.tab_size.max(1);
        let mut col = 0usize;
        for (i, (byte_idx, c)) in content.char_indices().enumerate() {
            if i >= char_x {
                break;
            }
            if find_hex_swatch_at(&content, byte_idx).is_some() {
                col += 2;
            }
            col += char_display_width(c, col, tab_size);
        }
        col
    }

    fn refresh_screen(&mut self) -> Result<(), io::Error> {
        let mode = self.mode;
        let command_buf = self.command_buffer.clone();
        let command_cursor = self.command_cursor;
        let status_msg = self.status_message.clone();
        let doc_len = self.document.len();
        let filename = self
            .document
            .file_name
            .clone()
            .unwrap_or_else(|| "[No Name]".to_string());
        let dirty_indicator = if self.document.dirty { " [+]" } else { "" };

        let terminal_size = self.terminal.backend.size()?;
        let height = terminal_size.height as usize;
        let width = terminal_size.width as usize;
        let viewport_rows = height.saturating_sub(2);
        let gutter_width = self.gutter_width();
        let text_width = width.saturating_sub(gutter_width);

        let search_term = self.active_search_term();
        let mut lines: Vec<Line<'static>> = Vec::with_capacity(viewport_rows);
        let mut new_maps: Vec<VisualLineMap> = Vec::with_capacity(viewport_rows);
        let mut screen_cursor_x: usize = 0;
        let mut screen_cursor_y: usize = 0;
        let mut cursor_found = false;

        let mut file_row = self.offset.y;
        let mut skip_sub = if self.config.editor.wrap {
            self.offset_sub_row
        } else {
            0
        };

        while lines.len() < viewport_rows {
            if file_row < doc_len {
                if let Some(row) = self.document.row(file_row) {
                    let rendered = self.render_document_row(
                        file_row,
                        &row,
                        text_width,
                        gutter_width,
                        search_term.as_deref(),
                    );
                    let total_sub = rendered.lines.len();
                    let start_sub = skip_sub.min(total_sub.saturating_sub(1));
                    skip_sub = 0;

                    for sub_i in start_sub..total_sub {
                        if lines.len() >= viewport_rows {
                            break;
                        }
                        if let Some((c_sub, c_col)) = rendered.cursor_sub_row_and_col
                            && c_sub == sub_i
                        {
                            screen_cursor_y = lines.len();
                            screen_cursor_x = c_col.min(text_width.saturating_sub(1));
                            cursor_found = true;
                        }
                        lines.push(rendered.lines[sub_i].clone());
                        new_maps.push(rendered.maps[sub_i].clone());
                    }
                }
                file_row += 1;
            } else {
                lines.push(Line::styled("~", Style::default().fg(Color::DarkGray)));
            }
        }

        self.visible_maps = new_maps;

        let now = Instant::now();
        let (wpm, cat_face, frame_key) = self.get_typing_stats();
        self.last_cat_frame_key = frame_key;

        let speed_text = format!("{} WPM | ", wpm);
        let pomodoro_text = if let Some(end) = self.pomodoro_end {
            if now < end {
                let remaining = end.duration_since(now).as_secs();
                self.last_timer_secs = Some(remaining);
                format!("Timer {:02}:{:02} | ", remaining / 60, remaining % 60)
            } else {
                self.last_timer_secs = Some(0);
                "Timer Finished! | ".to_string()
            }
        } else {
            self.last_timer_secs = None;
            String::new()
        };

        let bg_color = parse_hex_color(&self.config.theme.background);
        let fg_color = parse_hex_color(&self.config.theme.foreground);
        let sel_bg = parse_hex_color(&self.config.theme.selection_bg);
        let status_bg = parse_hex_color(&self.config.theme.status_bg);
        let status_fg = parse_hex_color(&self.config.theme.status_fg);

        let mode_str = match mode {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Command => "COMMAND",
            Mode::Visual if self.visual_line => "V-LINE",
            Mode::Visual => "VISUAL",
            Mode::Search => "SEARCH",
        };

        let status_text = format!(
            " {} | {}{} | {} | {}{}{} | Ln {}, Col {} | {}L",
            mode_str,
            filename,
            dirty_indicator,
            self.document.syntax.file_type,
            pomodoro_text,
            speed_text,
            cat_face,
            self.cursor_position.y + 1,
            self.cursor_position.x + 1,
            doc_len,
        );

        let cmd_text = match mode {
            Mode::Command => format!(":{}", command_buf),
            Mode::Search => format!("/{}", command_buf),
            _ => {
                if status_msg.is_empty()
                    || Instant::now().duration_since(self.status_time) > Duration::from_secs(5)
                {
                    String::new()
                } else {
                    status_msg
                }
            }
        };

        let completion_active = self.completion_active && !self.completion_list.is_empty();
        let completion_list = &self.completion_list;
        let completion_index = self.completion_index;
        let show_help = self.show_help;

        self.terminal.backend.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Min(1),
                    Constraint::Length(1),
                    Constraint::Length(1),
                ])
                .split(f.area());

            let text_area = Paragraph::new(lines).style(Style::default().bg(bg_color));
            f.render_widget(text_area, chunks[0]);

            let status_bar = Paragraph::new(status_text)
                .style(Style::default().bg(status_bg).fg(status_fg));
            f.render_widget(status_bar, chunks[1]);

            f.render_widget(Paragraph::new(cmd_text), chunks[2]);

            // Completion popup clamped inside chunks[0]
            if completion_active && chunks[0].width > 6 && chunks[0].height > 3 {
                let raw_x = chunks[0].x + gutter_width as u16 + screen_cursor_x as u16;
                let max_width = (completion_list
                    .iter()
                    .map(|s| s.width())
                    .max()
                    .unwrap_or(10)
                    .clamp(10, 40) as u16
                    + 4)
                    .min(chunks[0].width);
                let popup_h = (completion_list.len().min(10) as u16 + 2).min(chunks[0].height);

                let x_pos = raw_x.min(chunks[0].right().saturating_sub(max_width));
                let below_y = chunks[0].y + screen_cursor_y as u16 + 1;
                let y_pos = if below_y + popup_h <= chunks[0].bottom() {
                    below_y
                } else {
                    (chunks[0].y + screen_cursor_y as u16).saturating_sub(popup_h)
                };

                let area = Rect::new(x_pos, y_pos, max_width, popup_h);
                f.render_widget(Clear, area);

                let items: Vec<ListItem> = completion_list
                    .iter()
                    .enumerate()
                    .map(|(i, text)| {
                        let style = if i == completion_index {
                            Style::default().bg(sel_bg).fg(fg_color)
                        } else {
                            Style::default().fg(fg_color).bg(bg_color)
                        };
                        ListItem::new(Span::styled(text.clone(), style))
                    })
                    .collect();

                let list = List::new(items)
                    .block(Block::default().borders(Borders::ALL))
                    .style(Style::default().bg(bg_color).fg(fg_color));
                f.render_widget(list, area);
            }

            if show_help {
                let help_lines = vec![
                    Line::from(" Meow Text Editor - Quick Reference (Esc/q to close)"),
                    Line::from(""),
                    Line::from(" Normal:  h/j/k/l, w/b/e, 0/^/$, gg/G, Ctrl+d/u"),
                    Line::from(" Edit:    i/a/A/I, o/O, r<c>, x, dd, yy, cc/S, D, C, J, >>/<<"),
                    Line::from(" Undo:    u (undo), Ctrl+r (redo), Ctrl+s (save)"),
                    Line::from(" Visual:  v (char), V (line), y (yank), d (del), x (cut), >/<"),
                    Line::from(" Search:  /<query> (search), n/N (next/prev), :noh (clear)"),
                    Line::from(" Command: :w [file], :e[!] <file>, :q[!], :wq, :x, :<line>"),
                    Line::from("          :s/a/b/[g], :%s/a/b/[g], :theme [name]"),
                    Line::from("          :wrap/:nowrap, :set nu/:nonu, :set tabsize <n>"),
                    Line::from("          :catnap [mins|stop], Tab on //= math expr"),
                ];
                let popup_w = 68u16.min(f.area().width.saturating_sub(4)).max(20);
                let popup_h = (help_lines.len() as u16 + 2)
                    .min(f.area().height.saturating_sub(2))
                    .max(4);
                let popup_x = f.area().x + (f.area().width.saturating_sub(popup_w)) / 2;
                let popup_y = f.area().y + (f.area().height.saturating_sub(popup_h)) / 2;
                let area = Rect::new(popup_x, popup_y, popup_w, popup_h);
                f.render_widget(Clear, area);
                let help_box = Paragraph::new(help_lines)
                    .block(Block::default().title(" Help ").borders(Borders::ALL))
                    .style(Style::default().bg(bg_color).fg(fg_color));
                f.render_widget(help_box, area);
            }

            if mode != Mode::Command && mode != Mode::Search {
                if cursor_found {
                    let cx = (chunks[0].x + gutter_width as u16 + screen_cursor_x as u16)
                        .min(chunks[0].right().saturating_sub(1));
                    let cy = (chunks[0].y + screen_cursor_y as u16)
                        .min(chunks[0].bottom().saturating_sub(1));
                    f.set_cursor_position((cx, cy));
                }
            } else {
                let prefix_cols: usize = command_buf
                    .chars()
                    .take(command_cursor)
                    .map(|c| char_display_width(c, 0, 1))
                    .sum();
                let cx = (chunks[2].x + 1 + prefix_cols as u16)
                    .min(chunks[2].right().saturating_sub(1));
                f.set_cursor_position((cx, chunks[2].y));
            }
        })?;
        Ok(())
    }

    fn process_events(&mut self) -> Result<(), io::Error> {
        let now = Instant::now();
        let idle_secs = self
            .keystroke_timestamps
            .last()
            .map(|t| now.duration_since(*t).as_secs_f64())
            .unwrap_or(999.0);
        let timer_active = self.pomodoro_end.is_some();
        let poll_ms = if timer_active || idle_secs <= 3.5 {
            120
        } else {
            400
        };

        if crossterm::event::poll(Duration::from_millis(poll_ms))? {
            let event = crossterm::event::read()?;
            match event {
                crossterm::event::Event::Key(key) => {
                    if self.show_help {
                        if matches!(
                            key.code,
                            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')
                        ) {
                            self.show_help = false;
                            self.needs_redraw = true;
                        }
                        return Ok(());
                    }

                    match self.mode {
                        Mode::Normal => self.process_normal_mode(key),
                        Mode::Insert => {
                            if matches!(
                                key.code,
                                KeyCode::Char(_)
                                    | KeyCode::Enter
                                    | KeyCode::Backspace
                                    | KeyCode::Tab
                            ) {
                                let ts = Instant::now();
                                self.keystroke_timestamps.push(ts);
                                self.keystroke_timestamps
                                    .retain(|t| ts.duration_since(*t) <= Duration::from_secs(6));
                            }
                            self.process_insert_mode(key);
                        }
                        Mode::Command => self.process_command_mode(key),
                        Mode::Visual => self.process_visual_mode(key),
                        Mode::Search => self.process_search_mode(key),
                    }
                    self.needs_redraw = true;
                }
                crossterm::event::Event::Mouse(mouse_event) => {
                    if self.config.editor.mouse_support && !self.show_help {
                        self.process_mouse(mouse_event);
                        self.needs_redraw = true;
                    }
                }
                crossterm::event::Event::Resize(_, _) => {
                    self.scroll();
                    self.needs_redraw = true;
                }
                _ => {}
            }
        } else {
            // Only redraw on idle tick if timer or cat animation frame changed
            let (_, _, frame_key) = self.get_typing_stats();
            let timer_changed = match self.pomodoro_end {
                Some(end) => {
                    let rem = if Instant::now() < end {
                        end.duration_since(Instant::now()).as_secs()
                    } else {
                        0
                    };
                    self.last_timer_secs != Some(rem)
                }
                None => false,
            };
            if frame_key != self.last_cat_frame_key || timer_changed {
                self.needs_redraw = true;
            }
        }
        Ok(())
    }

    fn map_screen_to_doc(&self, x: usize, y: usize) -> Position {
        let gutter_width = self.gutter_width();
        let text_col = x.saturating_sub(gutter_width);

        if let Some(vmap) = self.visible_maps.get(y) {
            for &(c_start, c_end, doc_char) in &vmap.cells {
                if text_col < c_end {
                    let _ = c_start;
                    return Position {
                        x: doc_char,
                        y: vmap.doc_y,
                    };
                }
            }
            return Position {
                x: vmap.end_char,
                y: vmap.doc_y,
            };
        }

        let last_y = self.document.len().saturating_sub(1);
        let last_x = self.document.line_len(last_y);
        Position {
            x: last_x,
            y: last_y,
        }
    }

    fn process_mouse(&mut self, event: MouseEvent) {
        let x = event.column as usize;
        let y = event.row as usize;
        let Ok(size) = self.terminal.backend.size() else {
            return;
        };
        let terminal_height = size.height as usize;

        if y < terminal_height.saturating_sub(2) {
            match event.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    let pos = self.map_screen_to_doc(x, y);
                    self.mode = Mode::Normal;
                    self.selection_start = None;
                    self.visual_line = false;
                    self.move_cursor_absolute(pos.x, pos.y);
                    self.mouse_drag_start = Some(self.cursor_position);
                }
                MouseEventKind::Drag(MouseButton::Left) => {
                    let pos = self.map_screen_to_doc(x, y);
                    if self.mouse_drag_start.is_some() && self.mode == Mode::Normal {
                        self.mode = Mode::Visual;
                        self.visual_line = false;
                        self.selection_start = self.mouse_drag_start;
                    }
                    self.move_cursor_absolute(pos.x, pos.y);
                }
                MouseEventKind::Up(MouseButton::Left) => {
                    self.mouse_drag_start = None;
                }
                MouseEventKind::ScrollUp => {
                    self.move_cursor(0, -3);
                }
                MouseEventKind::ScrollDown => {
                    self.move_cursor(0, 3);
                }
                _ => {}
            }
        }
    }

    fn process_visual_mode(&mut self, key: KeyEvent) {
        if let Some(pending) = self.pending_key.take()
            && pending == 'g'
            && key.code == KeyCode::Char('g')
        {
            self.move_cursor_absolute(0, 0);
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.visual_line = false;
                self.clamp_cursor_for_current_mode();
            }
            KeyCode::Char('h') | KeyCode::Left => self.move_cursor(-1, 0),
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(0, 1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(0, -1),
            KeyCode::Char('l') | KeyCode::Right => self.move_cursor(1, 0),
            KeyCode::Char('w') => self.move_word_forward(),
            KeyCode::Char('b') => self.move_word_backward(),
            KeyCode::Char('e') => self.move_word_end(),
            KeyCode::Char('0') | KeyCode::Home => {
                self.move_cursor_absolute(0, self.cursor_position.y)
            }
            KeyCode::Char('^') => self.move_to_first_non_whitespace(),
            KeyCode::Char('$') | KeyCode::End => self.move_to_line_end(),
            KeyCode::Char('g') => self.pending_key = Some('g'),
            KeyCode::Char('G') => {
                let last_line = self.document.len().saturating_sub(1);
                self.move_cursor_absolute(0, last_line);
            }
            KeyCode::PageUp => self.move_page(-1),
            KeyCode::PageDown => self.move_page(1),
            KeyCode::Char('y') => {
                if let Some(start) = self.selection_start {
                    let content = self.visual_selected_text(start, self.cursor_position);
                    if let Some(cb) = &mut self.clipboard {
                        let _ = cb.set_text(content);
                    }
                }
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.visual_line = false;
                self.clamp_cursor_for_current_mode();
                self.set_status_message("Yanked!".to_string());
            }
            KeyCode::Char('d') => {
                if let Some(start) = self.selection_start {
                    let new_pos = self.delete_visual_selection(start, self.cursor_position);
                    self.mode = Mode::Normal;
                    self.selection_start = None;
                    self.visual_line = false;
                    self.move_cursor_absolute(new_pos.x, new_pos.y);
                } else {
                    self.mode = Mode::Normal;
                    self.visual_line = false;
                }
                self.set_status_message("Deleted".to_string());
            }
            KeyCode::Char('x') => {
                if let Some(start) = self.selection_start {
                    let content = self.visual_selected_text(start, self.cursor_position);
                    if let Some(cb) = &mut self.clipboard {
                        let _ = cb.set_text(content);
                    }
                    let new_pos = self.delete_visual_selection(start, self.cursor_position);
                    self.mode = Mode::Normal;
                    self.selection_start = None;
                    self.visual_line = false;
                    self.move_cursor_absolute(new_pos.x, new_pos.y);
                } else {
                    self.mode = Mode::Normal;
                    self.visual_line = false;
                }
                self.set_status_message("Cut!".to_string());
            }
            KeyCode::Char('>') => {
                if let Some(start) = self.selection_start {
                    let (min_pos, max_pos) = order_positions(start, self.cursor_position);
                    for y in min_pos.y..=max_pos.y {
                        self.indent_line(y);
                    }
                }
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.visual_line = false;
                self.clamp_cursor_for_current_mode();
            }
            KeyCode::Char('<') => {
                if let Some(start) = self.selection_start {
                    let (min_pos, max_pos) = order_positions(start, self.cursor_position);
                    for y in min_pos.y..=max_pos.y {
                        self.unindent_line(y);
                    }
                }
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.visual_line = false;
                self.clamp_cursor_for_current_mode();
            }
            _ => {}
        }
    }

    fn visual_selected_text(&self, start: Position, end: Position) -> String {
        if self.visual_line {
            let (min_pos, max_pos) = order_positions(start, end);
            let mut out = String::new();
            for y in min_pos.y..=max_pos.y {
                if let Some(line) = self.document.line_content(y) {
                    out.push_str(&line);
                    out.push('\n');
                }
            }
            out
        } else {
            self.document.get_substring_inclusive(&start, &end)
        }
    }

    fn delete_visual_selection(&mut self, start: Position, end: Position) -> Position {
        let (min_pos, max_pos) = order_positions(start, end);
        if self.visual_line {
            let start_pos = Position { x: 0, y: min_pos.y };
            let doc_len = self.document.len();
            if max_pos.y + 1 < doc_len {
                let end_pos = Position {
                    x: 0,
                    y: max_pos.y + 1,
                };
                self.document.delete_range_exclusive(&start_pos, &end_pos);
            } else {
                let end_x = self.document.line_len(max_pos.y);
                let end_pos = Position {
                    x: end_x,
                    y: max_pos.y,
                };
                self.document.delete_range_exclusive(&start_pos, &end_pos);
            }
            Position {
                x: 0,
                y: min_pos.y.min(self.document.len().saturating_sub(1)),
            }
        } else {
            self.document.delete_range_inclusive(&start, &end);
            min_pos
        }
    }

    fn process_normal_mode(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('r') => {
                    if let Some(pos) = self.document.redo() {
                        self.move_cursor_absolute(pos.x, pos.y);
                        self.set_status_message("1 change redone".to_string());
                    } else {
                        self.set_status_message("Already at newest change".to_string());
                    }
                }
                KeyCode::Char('s') => self.save_current_document(),
                KeyCode::Char('d') => self.move_half_page(1),
                KeyCode::Char('u') => self.move_half_page(-1),
                _ => {}
            }
            return;
        }

        if key.modifiers.contains(KeyModifiers::ALT) {
            return;
        }

        if let Some(pending) = self.pending_key.take() {
            if pending == 'r' {
                if let KeyCode::Char(c) = key.code {
                    let y = self.cursor_position.y;
                    let x = self.cursor_position.x;
                    let line_len = self.document.line_len(y);
                    if x < line_len {
                        let start = Position { x, y };
                        let end = Position { x: x + 1, y };
                        self.document.replace_range(&start, &end, &c.to_string());
                    }
                }
                return;
            }

            match (pending, key.code) {
                ('g', KeyCode::Char('g')) => {
                    self.move_cursor_absolute(0, 0);
                    return;
                }
                ('d', KeyCode::Char('d')) => {
                    if let Some(deleted) = self.document.delete_line(self.cursor_position.y) {
                        if let Some(cb) = &mut self.clipboard {
                            let _ = cb.set_text(deleted);
                        }
                        self.set_status_message("1 line deleted".to_string());
                        self.move_cursor_absolute(self.cursor_position.x, self.cursor_position.y);
                    }
                    return;
                }
                ('y', KeyCode::Char('y')) => {
                    if let Some(content) = self.document.line_content(self.cursor_position.y) {
                        let text = format!("{}\n", content);
                        if let Some(cb) = &mut self.clipboard {
                            let _ = cb.set_text(text);
                        }
                        self.set_status_message("1 line yanked".to_string());
                    }
                    return;
                }
                ('c', KeyCode::Char('c')) => {
                    self.change_whole_line();
                    return;
                }
                ('>', KeyCode::Char('>')) => {
                    self.indent_line(self.cursor_position.y);
                    self.move_to_first_non_whitespace();
                    return;
                }
                ('<', KeyCode::Char('<')) => {
                    self.unindent_line(self.cursor_position.y);
                    self.move_to_first_non_whitespace();
                    return;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Esc => {
                self.pending_key = None;
                self.search_highlight_active = false;
            }
            KeyCode::Char('i') => self.mode = Mode::Insert,
            KeyCode::Char('I') => {
                self.move_to_first_non_whitespace();
                self.mode = Mode::Insert;
            }
            KeyCode::Char('a') => {
                self.mode = Mode::Insert;
                let line_len = self.document.line_len(self.cursor_position.y);
                if self.cursor_position.x < line_len {
                    self.move_cursor(1, 0);
                }
            }
            KeyCode::Char('A') => {
                self.mode = Mode::Insert;
                let line_len = self.document.line_len(self.cursor_position.y);
                self.move_cursor_absolute(line_len, self.cursor_position.y);
            }
            KeyCode::Char('o') => {
                let y = self.cursor_position.y;
                let line_len = self.document.line_len(y);
                let indent = self.compute_newline_indent(y, line_len);
                let end_pos = Position { x: line_len, y };
                let insert_txt = format!("\n{}", indent);
                self.mode = Mode::Insert;
                let next_pos = self.document.insert_str(&end_pos, &insert_txt);
                self.move_cursor_absolute(next_pos.x, next_pos.y);
            }
            KeyCode::Char('O') => {
                let y = self.cursor_position.y;
                let indent = self.leading_whitespace(y);
                let start_pos = Position { x: 0, y };
                let insert_txt = format!("{}\n", indent);
                self.mode = Mode::Insert;
                self.document.insert_str(&start_pos, &insert_txt);
                self.move_cursor_absolute(indent.chars().count(), y);
            }
            KeyCode::Char('S') => self.change_whole_line(),
            KeyCode::Char('J') => self.join_next_line(),
            KeyCode::Char('r') => self.pending_key = Some('r'),
            KeyCode::Char('u') => {
                if let Some(pos) = self.document.undo() {
                    self.move_cursor_absolute(pos.x, pos.y);
                    self.set_status_message("1 change undone".to_string());
                } else {
                    self.set_status_message("Already at oldest change".to_string());
                }
            }
            KeyCode::Char('g') => self.pending_key = Some('g'),
            KeyCode::Char('d') => self.pending_key = Some('d'),
            KeyCode::Char('y') => self.pending_key = Some('y'),
            KeyCode::Char('c') => self.pending_key = Some('c'),
            KeyCode::Char('>') => self.pending_key = Some('>'),
            KeyCode::Char('<') => self.pending_key = Some('<'),
            KeyCode::Char('D') => {
                let y = self.cursor_position.y;
                let line_len = self.document.line_len(y);
                let start_pos = self.cursor_position;
                let end_pos = Position { x: line_len, y };
                self.document.delete_range_exclusive(&start_pos, &end_pos);
                self.clamp_cursor_for_current_mode();
                self.set_status_message("Deleted to end of line".to_string());
            }
            KeyCode::Char('C') => {
                let y = self.cursor_position.y;
                let line_len = self.document.line_len(y);
                let start_pos = self.cursor_position;
                let end_pos = Position { x: line_len, y };
                self.document.delete_range_exclusive(&start_pos, &end_pos);
                self.mode = Mode::Insert;
                self.move_cursor_absolute(start_pos.x, y);
            }
            KeyCode::Char('G') => {
                let last_line = self.document.len().saturating_sub(1);
                self.move_cursor_absolute(0, last_line);
            }
            KeyCode::Char('0') | KeyCode::Home => {
                self.move_cursor_absolute(0, self.cursor_position.y)
            }
            KeyCode::Char('^') => self.move_to_first_non_whitespace(),
            KeyCode::Char('$') | KeyCode::End => self.move_to_line_end(),
            KeyCode::Char('w') => self.move_word_forward(),
            KeyCode::Char('b') => self.move_word_backward(),
            KeyCode::Char('e') => self.move_word_end(),
            KeyCode::Char(':') => {
                self.mode = Mode::Command;
                self.command_buffer.clear();
                self.command_cursor = 0;
            }
            KeyCode::Char('h') | KeyCode::Left => self.move_cursor(-1, 0),
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(0, 1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(0, -1),
            KeyCode::Char('l') | KeyCode::Right => self.move_cursor(1, 0),
            KeyCode::PageUp => self.move_page(-1),
            KeyCode::PageDown => self.move_page(1),
            KeyCode::Char('x') | KeyCode::Delete => {
                let line_len = self.document.line_len(self.cursor_position.y);
                if self.cursor_position.x < line_len {
                    self.document.delete(&self.cursor_position);
                    self.clamp_cursor_for_current_mode();
                }
            }
            KeyCode::Char('v') => {
                self.mode = Mode::Visual;
                self.visual_line = false;
                self.selection_start = Some(self.cursor_position);
            }
            KeyCode::Char('V') => {
                self.mode = Mode::Visual;
                self.visual_line = true;
                self.selection_start = Some(self.cursor_position);
            }
            KeyCode::Char('p') => self.paste_from_clipboard(),
            KeyCode::Char('/') => {
                self.mode = Mode::Search;
                self.command_buffer.clear();
                self.command_cursor = 0;
            }
            KeyCode::Char('n') => {
                if let Some(query) = self.last_search_query.clone() {
                    self.search_highlight_active = true;
                    self.run_search(&query, SearchDirection::Forward, true);
                }
            }
            KeyCode::Char('N') => {
                if let Some(query) = self.last_search_query.clone() {
                    self.search_highlight_active = true;
                    self.run_search(&query, SearchDirection::Backward, true);
                }
            }
            _ => {}
        }
    }

    fn process_insert_mode(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if let KeyCode::Char('s') = key.code {
                self.save_current_document();
            }
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.completion_active = false;
                self.mode = Mode::Normal;
                if self.cursor_position.x > 0 {
                    self.move_cursor(-1, 0);
                } else {
                    self.clamp_cursor_for_current_mode();
                }
            }
            KeyCode::Char(c) => {
                self.document.insert(&self.cursor_position, c);
                self.move_cursor(1, 0);
                self.update_completion();
            }
            KeyCode::Enter => {
                if self.completion_active {
                    self.insert_completion();
                } else {
                    let y = self.cursor_position.y;
                    let x = self.cursor_position.x;
                    let indent = self.compute_newline_indent(y, x);
                    let insert_txt = format!("\n{}", indent);
                    let next_pos = self.document.insert_str(&self.cursor_position, &insert_txt);
                    self.move_cursor_absolute(next_pos.x, next_pos.y);
                }
            }
            KeyCode::Backspace => {
                self.completion_active = false;
                if self.cursor_position.x > 0 {
                    self.move_cursor(-1, 0);
                    self.document.delete(&self.cursor_position);
                    self.update_completion();
                } else if self.cursor_position.y > 0 {
                    let prev_y = self.cursor_position.y - 1;
                    let prev_len = self.document.line_len(prev_y);
                    self.move_cursor_absolute(prev_len, prev_y);
                    self.document.delete(&self.cursor_position);
                }
            }
            KeyCode::Delete => {
                self.completion_active = false;
                self.document.delete(&self.cursor_position);
            }
            KeyCode::Tab => {
                if self.completion_active {
                    self.insert_completion();
                } else {
                    let mut math_inserted = false;
                    if let Some(content) = self.document.line_content(self.cursor_position.y) {
                        let line_len = content.chars().count();
                        if self.cursor_position.x >= line_len
                            && let Some((_, val)) = find_math_trigger(&content)
                        {
                            let formatted = format_math_value(val);
                            if !formatted.is_empty() {
                                let val_str = format!(" = {}", formatted);
                                let next_pos = self
                                    .document
                                    .insert_str(&self.cursor_position, &val_str);
                                self.move_cursor_absolute(next_pos.x, next_pos.y);
                                math_inserted = true;
                            }
                        }
                    }

                    if !math_inserted {
                        let spaces = " ".repeat(self.config.editor.tab_size.max(1));
                        let next_pos = self.document.insert_str(&self.cursor_position, &spaces);
                        self.move_cursor_absolute(next_pos.x, next_pos.y);
                    }
                }
            }
            KeyCode::BackTab => {
                let removed = self.unindent_line(self.cursor_position.y);
                let new_x = self.cursor_position.x.saturating_sub(removed);
                self.move_cursor_absolute(new_x, self.cursor_position.y);
            }
            KeyCode::Up => {
                if self.completion_active && !self.completion_list.is_empty() {
                    if self.completion_index > 0 {
                        self.completion_index -= 1;
                    } else {
                        self.completion_index = self.completion_list.len() - 1;
                    }
                } else {
                    self.move_cursor(0, -1);
                }
            }
            KeyCode::Down => {
                if self.completion_active && !self.completion_list.is_empty() {
                    if self.completion_index < self.completion_list.len() - 1 {
                        self.completion_index += 1;
                    } else {
                        self.completion_index = 0;
                    }
                } else {
                    self.move_cursor(0, 1);
                }
            }
            KeyCode::Left => {
                self.completion_active = false;
                self.move_cursor(-1, 0);
            }
            KeyCode::Right => {
                self.completion_active = false;
                self.move_cursor(1, 0);
            }
            KeyCode::Home => {
                self.completion_active = false;
                self.move_cursor_absolute(0, self.cursor_position.y);
            }
            KeyCode::End => {
                self.completion_active = false;
                let line_len = self.document.line_len(self.cursor_position.y);
                self.move_cursor_absolute(line_len, self.cursor_position.y);
            }
            KeyCode::PageUp => {
                self.completion_active = false;
                self.move_page(-1);
            }
            KeyCode::PageDown => {
                self.completion_active = false;
                self.move_page(1);
            }
            _ => {}
        }
    }

    fn edit_prompt_buffer(&mut self, key: KeyEvent) -> Option<bool> {
        // Returns Some(true) on Enter, Some(false) on Esc, None otherwise
        match key.code {
            KeyCode::Esc => {
                self.command_buffer.clear();
                self.command_cursor = 0;
                Some(false)
            }
            KeyCode::Enter => Some(true),
            KeyCode::Char(c) => {
                let byte_idx = char_to_byte_idx(&self.command_buffer, self.command_cursor);
                self.command_buffer.insert(byte_idx, c);
                self.command_cursor += 1;
                None
            }
            KeyCode::Backspace => {
                if self.command_cursor > 0 {
                    let end_b = char_to_byte_idx(&self.command_buffer, self.command_cursor);
                    let start_b =
                        char_to_byte_idx(&self.command_buffer, self.command_cursor - 1);
                    self.command_buffer.replace_range(start_b..end_b, "");
                    self.command_cursor -= 1;
                }
                None
            }
            KeyCode::Delete => {
                let char_len = self.command_buffer.chars().count();
                if self.command_cursor < char_len {
                    let start_b = char_to_byte_idx(&self.command_buffer, self.command_cursor);
                    let end_b =
                        char_to_byte_idx(&self.command_buffer, self.command_cursor + 1);
                    self.command_buffer.replace_range(start_b..end_b, "");
                }
                None
            }
            KeyCode::Left => {
                self.command_cursor = self.command_cursor.saturating_sub(1);
                None
            }
            KeyCode::Right => {
                let char_len = self.command_buffer.chars().count();
                if self.command_cursor < char_len {
                    self.command_cursor += 1;
                }
                None
            }
            KeyCode::Home => {
                self.command_cursor = 0;
                None
            }
            KeyCode::End => {
                self.command_cursor = self.command_buffer.chars().count();
                None
            }
            _ => None,
        }
    }

    fn process_command_mode(&mut self, key: KeyEvent) {
        match self.edit_prompt_buffer(key) {
            Some(false) => {
                self.mode = Mode::Normal;
            }
            Some(true) => {
                self.execute_command();
                self.mode = Mode::Normal;
                self.command_buffer.clear();
                self.command_cursor = 0;
            }
            None => {}
        }
    }

    fn process_search_mode(&mut self, key: KeyEvent) {
        match self.edit_prompt_buffer(key) {
            Some(false) => {
                self.mode = Mode::Normal;
            }
            Some(true) => {
                let query = self.command_buffer.clone();
                self.mode = Mode::Normal;
                self.command_buffer.clear();
                self.command_cursor = 0;
                if !query.is_empty() {
                    self.last_search_query = Some(query.clone());
                    self.search_highlight_active = true;
                    self.run_search(&query, SearchDirection::Forward, false);
                }
            }
            None => {}
        }
    }

    fn run_search(&mut self, query: &str, direction: SearchDirection, advance_from_cursor: bool) {
        let start_pos = match direction {
            SearchDirection::Forward if advance_from_cursor => Position {
                x: self.cursor_position.x.saturating_add(1),
                y: self.cursor_position.y,
            },
            _ => self.cursor_position,
        };

        if let Some(pos) = self.document.find(query, &start_pos, direction) {
            self.move_cursor_absolute(pos.x, pos.y);
            self.selection_start = None;
            self.set_status_message(String::new());
        } else {
            self.set_status_message(format!("Pattern not found: {}", query));
        }
    }

    fn save_current_document(&mut self) {
        if self.document.file_name.is_none() {
            self.set_status_message("No file name (use :w <filename>)".to_string());
        } else if let Err(e) = self.document.save() {
            self.set_status_message(format!("Error: {}", e));
        } else {
            let fname = self.document.file_name.as_deref().unwrap_or("");
            self.set_status_message(format!(
                "\"{}\" written ({} bytes)",
                fname,
                self.document.size_bytes()
            ));
        }
    }

    fn execute_command(&mut self) {
        let cmd = self.command_buffer.trim().to_string();
        if cmd.is_empty() {
            return;
        }

        if cmd == "q" {
            if self.document.dirty {
                self.set_status_message(
                    "No write since last change (use :q! to override)".to_string(),
                );
            } else {
                self.should_quit = true;
            }
        } else if cmd == "q!" {
            self.should_quit = true;
        } else if cmd == "w" {
            self.save_current_document();
        } else if let Some(rest) = cmd.strip_prefix("w ") {
            let target = rest.trim();
            if target.is_empty() {
                self.set_status_message("No file name provided".to_string());
            } else if let Err(e) = self.document.save_as(target) {
                self.set_status_message(format!("Error: {}", e));
            } else {
                self.set_status_message(format!(
                    "\"{}\" written ({} bytes)",
                    target,
                    self.document.size_bytes()
                ));
            }
        } else if cmd == "wq" || cmd == "wq!" {
            if self.document.file_name.is_none() {
                self.set_status_message("No file name (use :w <filename>)".to_string());
            } else if let Err(e) = self.document.save() {
                self.set_status_message(format!("Error: {}", e));
            } else {
                self.should_quit = true;
            }
        } else if cmd == "x" {
            if self.document.dirty
                && let Err(e) = self.document.save()
            {
                self.set_status_message(format!("Error: {}", e));
                return;
            }
            self.should_quit = true;
        } else if let Some(rest) = cmd.strip_prefix("e! ") {
            self.open_file_command(rest.trim(), true);
        } else if let Some(rest) = cmd.strip_prefix("e ") {
            self.open_file_command(rest.trim(), false);
        } else if cmd == "catnap" || cmd.starts_with("catnap ") {
            let arg = cmd.strip_prefix("catnap").unwrap().trim();
            if arg == "stop" {
                self.pomodoro_end = None;
                self.set_status_message("Catnap timer stopped.".to_string());
            } else if arg.is_empty() {
                let mins = 25u64;
                self.pomodoro_end = Some(Instant::now() + Duration::from_secs(mins * 60));
                self.pomodoro_duration_mins = mins;
                self.set_status_message(format!(
                    "Catnap timer set for {} minutes! Happy coding!",
                    mins
                ));
            } else if let Ok(mins) = arg.parse::<u64>()
                && mins > 0
            {
                self.pomodoro_end = Some(Instant::now() + Duration::from_secs(mins * 60));
                self.pomodoro_duration_mins = mins;
                self.set_status_message(format!(
                    "Catnap timer set for {} minutes! Happy coding!",
                    mins
                ));
            } else {
                self.set_status_message("Usage: :catnap [minutes > 0 | stop]".to_string());
            }
        } else if cmd == "wrap" {
            self.config.editor.wrap = !self.config.editor.wrap;
            self.offset_sub_row = 0;
            self.scroll();
            self.set_status_message(if self.config.editor.wrap {
                "Text wrap enabled".to_string()
            } else {
                "Text wrap disabled".to_string()
            });
        } else if cmd == "set wrap" || cmd == "wrap on" {
            self.config.editor.wrap = true;
            self.offset_sub_row = 0;
            self.scroll();
            self.set_status_message("Text wrap enabled".to_string());
        } else if cmd == "set nowrap" || cmd == "nowrap" || cmd == "wrap off" {
            self.config.editor.wrap = false;
            self.offset_sub_row = 0;
            self.scroll();
            self.set_status_message("Text wrap disabled".to_string());
        } else if cmd == "set nu" || cmd == "nu" {
            self.config.editor.line_numbers = true;
            self.scroll();
            self.set_status_message("Line numbers enabled".to_string());
        } else if cmd == "set nonu" || cmd == "nonu" {
            self.config.editor.line_numbers = false;
            self.scroll();
            self.set_status_message("Line numbers disabled".to_string());
        } else if cmd == "set mouse" {
            self.config.editor.mouse_support = true;
            let _ = self.terminal.set_mouse_support(true);
            self.set_status_message("Mouse support enabled".to_string());
        } else if cmd == "set nomouse" {
            self.config.editor.mouse_support = false;
            let _ = self.terminal.set_mouse_support(false);
            self.set_status_message("Mouse support disabled".to_string());
        } else if let Some(rest) = cmd.strip_prefix("set tabsize ") {
            if let Ok(ts) = rest.trim().parse::<usize>()
                && (1..=16).contains(&ts)
            {
                self.config.editor.tab_size = ts;
                self.set_status_message(format!("Tab size set to {}", ts));
            } else {
                self.set_status_message("Tab size must be between 1 and 16".to_string());
            }
        } else if cmd == "theme" {
            self.set_status_message(format!("Themes: {}", BUILTIN_THEME_NAMES.join(", ")));
        } else if let Some(rest) = cmd.strip_prefix("theme ") {
            let name = rest.trim();
            if let Some(theme) = load_theme(name) {
                self.config.editor.theme = name.to_string();
                self.config.theme = theme;
                self.set_status_message(format!("Theme switched to '{}'", name));
            } else {
                self.set_status_message(format!("Unknown theme '{}'", name));
            }
        } else if cmd == "noh" || cmd == "nohlsearch" {
            self.search_highlight_active = false;
            self.set_status_message("Search highlight cleared".to_string());
        } else if cmd == "help" || cmd == "h" {
            self.show_help = true;
        } else if let Some((pat, rep, whole_file, global)) = parse_substitute_command(&cmd) {
            let line_only = if whole_file {
                None
            } else {
                Some(self.cursor_position.y)
            };
            let count = self
                .document
                .replace_pattern(&pat, &rep, line_only, global);
            self.clamp_cursor_for_current_mode();
            self.set_status_message(format!("{} substitution(s) made", count));
        } else if let Ok(line_num) = cmd.parse::<usize>()
            && line_num >= 1
        {
            let target_y = (line_num - 1).min(self.document.len().saturating_sub(1));
            self.move_cursor_absolute(0, target_y);
        } else {
            self.set_status_message(format!("Not an editor command: {}", cmd));
        }
    }

    fn open_file_command(&mut self, filename: &str, force: bool) {
        if filename.is_empty() {
            self.set_status_message("No file name provided".to_string());
            return;
        }
        if self.document.dirty && !force {
            self.set_status_message(
                "Unsaved changes! Save first or use :e! <filename>".to_string(),
            );
            return;
        }
        match Document::open(filename) {
            Ok(doc) => {
                self.document = doc;
                self.offset = Position::default();
                self.offset_sub_row = 0;
                self.move_cursor_absolute(0, 0);
                self.set_status_message(format!("Opened \"{}\"", filename));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut doc = Document::default();
                doc.file_name = Some(filename.to_string());
                doc.syntax = crate::syntax::Syntax::select(filename);
                self.document = doc;
                self.offset = Position::default();
                self.offset_sub_row = 0;
                self.move_cursor_absolute(0, 0);
                self.set_status_message(format!("\"{}\" [New File]", filename));
            }
            Err(e) => {
                self.set_status_message(format!("Error opening \"{}\": {}", filename, e));
            }
        }
    }

    fn paste_from_clipboard(&mut self) {
        let Some(cb) = &mut self.clipboard else {
            return;
        };
        let Ok(content) = cb.get_text() else {
            return;
        };
        if content.is_empty() {
            return;
        }
        let normalized = content.replace("\r\n", "\n");
        if normalized.ends_with('\n') {
            // Linewise paste below current line
            let y = self.cursor_position.y;
            let line_len = self.document.line_len(y);
            let at_eof_newline = Position { x: line_len, y };
            let trimmed = normalized.strip_suffix('\n').unwrap_or(&normalized);
            let payload = format!("\n{}", trimmed);
            self.document.insert_str(&at_eof_newline, &payload);
            self.move_cursor_absolute(0, y + 1);
        } else {
            let line_len = self.document.line_len(self.cursor_position.y);
            let insert_x = if line_len == 0 {
                0
            } else {
                (self.cursor_position.x + 1).min(line_len)
            };
            let insert_pos = Position {
                x: insert_x,
                y: self.cursor_position.y,
            };
            let end_pos = self.document.insert_str(&insert_pos, &normalized);
            let target_x = end_pos.x.saturating_sub(1);
            self.move_cursor_absolute(target_x, end_pos.y);
        }
    }

    fn leading_whitespace(&self, y: usize) -> String {
        let Some(line) = self.document.line_content(y) else {
            return String::new();
        };
        line.chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }

    fn compute_newline_indent(&self, y: usize, up_to_x: usize) -> String {
        let mut indent = self.leading_whitespace(y);
        if let Some(line) = self.document.line_content(y) {
            let before_cursor: String = line.chars().take(up_to_x).collect();
            let trimmed = before_cursor.trim_end();
            if trimmed.ends_with('{') || trimmed.ends_with(':') {
                indent.push_str(&" ".repeat(self.config.editor.tab_size.max(1)));
            }
        }
        indent
    }

    fn indent_line(&mut self, y: usize) {
        if y >= self.document.len() {
            return;
        }
        let spaces = " ".repeat(self.config.editor.tab_size.max(1));
        self.document.insert_str(&Position { x: 0, y }, &spaces);
    }

    fn unindent_line(&mut self, y: usize) -> usize {
        let Some(line) = self.document.line_content(y) else {
            return 0;
        };
        let tab_size = self.config.editor.tab_size.max(1);
        let mut chars_to_remove = 0usize;
        for c in line.chars().take(tab_size) {
            if c == ' ' {
                chars_to_remove += 1;
            } else if c == '\t' {
                if chars_to_remove == 0 {
                    chars_to_remove = 1;
                }
                break;
            } else {
                break;
            }
        }
        if chars_to_remove > 0 {
            self.document.delete_range_exclusive(
                &Position { x: 0, y },
                &Position {
                    x: chars_to_remove,
                    y,
                },
            );
        }
        chars_to_remove
    }

    fn change_whole_line(&mut self) {
        let y = self.cursor_position.y;
        let line_len = self.document.line_len(y);
        let indent = self.leading_whitespace(y);
        let indent_len = indent.chars().count();
        self.document.replace_range(
            &Position { x: 0, y },
            &Position { x: line_len, y },
            &indent,
        );
        self.mode = Mode::Insert;
        self.move_cursor_absolute(indent_len, y);
    }

    fn join_next_line(&mut self) {
        let y = self.cursor_position.y;
        if y + 1 >= self.document.len() {
            return;
        }
        let cur_len = self.document.line_len(y);
        let next_content = self.document.line_content(y + 1).unwrap_or_default();
        let trimmed_next = next_content.trim_start();
        let join_sep = if cur_len == 0 || trimmed_next.is_empty() {
            ""
        } else {
            " "
        };
        let next_full_len = next_content.chars().count();
        self.document.replace_range(
            &Position { x: cur_len, y },
            &Position {
                x: next_full_len,
                y: y + 1,
            },
            &format!("{}{}", join_sep, trimmed_next),
        );
        self.move_cursor_absolute(cur_len, y);
    }

    fn set_status_message(&mut self, msg: String) {
        self.status_message = msg;
        self.status_time = Instant::now();
    }

    fn clamp_cursor_for_current_mode(&mut self) {
        self.move_cursor_absolute(self.cursor_position.x, self.cursor_position.y);
    }

    fn move_cursor(&mut self, dx: i32, dy: i32) {
        let x = self.cursor_position.x as isize + dx as isize;
        let y = self.cursor_position.y as isize + dy as isize;
        self.move_cursor_absolute(x.max(0) as usize, y.max(0) as usize);
    }

    fn move_half_page(&mut self, dir: isize) {
        let Ok(size) = self.terminal.backend.size() else {
            return;
        };
        let half = (size.height as isize).saturating_sub(2).max(2) / 2;
        self.move_cursor(0, (dir * half) as i32);
    }

    fn move_page(&mut self, dir: isize) {
        let Ok(size) = self.terminal.backend.size() else {
            return;
        };
        let page = (size.height as isize).saturating_sub(3).max(1);
        self.move_cursor(0, (dir * page) as i32);
    }

    fn move_cursor_absolute(&mut self, x: usize, y: usize) {
        let max_y = self.document.len().saturating_sub(1);
        let clamped_y = y.min(max_y);
        self.cursor_position.y = clamped_y;

        let row_len = self.document.line_len(clamped_y);
        let max_x = if self.mode == Mode::Insert {
            row_len
        } else {
            row_len.saturating_sub(1)
        };
        self.cursor_position.x = x.min(max_x);
        self.scroll();
    }

    fn scroll(&mut self) {
        let Ok(size) = self.terminal.backend.size() else {
            return;
        };
        let height = size.height as usize;
        let viewport_rows = height.saturating_sub(2).max(1);
        let width = size.width as usize;
        let text_width = width.saturating_sub(self.gutter_width()).max(1);

        if self.config.editor.wrap {
            self.offset.x = 0;

            if self.cursor_position.y < self.offset.y {
                self.offset.y = self.cursor_position.y;
                self.offset_sub_row = 0;
            }

            // Compute cursor's sub-row on its line
            let cursor_sub = if let Some(row) = self.document.row(self.cursor_position.y) {
                self.render_document_row(
                    self.cursor_position.y,
                    &row,
                    text_width,
                    self.gutter_width(),
                    None,
                )
                .cursor_sub_row_and_col
                .map(|(s, _)| s)
                .unwrap_or(0)
            } else {
                0
            };

            if self.cursor_position.y == self.offset.y && cursor_sub < self.offset_sub_row {
                self.offset_sub_row = cursor_sub;
            }

            // Count visual rows from (offset.y, offset_sub_row) to (cursor.y, cursor_sub)
            loop {
                let mut visual_dist = 0usize;
                for line_y in self.offset.y..=self.cursor_position.y {
                    if line_y == self.cursor_position.y {
                        let start_sub = if line_y == self.offset.y {
                            self.offset_sub_row
                        } else {
                            0
                        };
                        visual_dist += cursor_sub.saturating_sub(start_sub) + 1;
                    } else {
                        let cnt = self.count_visual_rows_for_line(line_y, text_width);
                        let start_sub = if line_y == self.offset.y {
                            self.offset_sub_row
                        } else {
                            0
                        };
                        visual_dist += cnt.saturating_sub(start_sub);
                    }
                }

                if visual_dist <= viewport_rows {
                    break;
                }

                if self.offset.y < self.cursor_position.y {
                    let top_cnt = self.count_visual_rows_for_line(self.offset.y, text_width);
                    if self.offset_sub_row + 1 < top_cnt {
                        self.offset_sub_row += 1;
                    } else {
                        self.offset.y += 1;
                        self.offset_sub_row = 0;
                    }
                } else {
                    self.offset_sub_row = cursor_sub.saturating_sub(viewport_rows.saturating_sub(1));
                    break;
                }
            }
        } else {
            self.offset_sub_row = 0;
            if self.cursor_position.y < self.offset.y {
                self.offset.y = self.cursor_position.y;
            } else if self.cursor_position.y >= self.offset.y + viewport_rows {
                self.offset.y = self.cursor_position.y + 1 - viewport_rows;
            }

            let cursor_col =
                self.cursor_display_col_on_line(self.cursor_position.y, self.cursor_position.x);
            if cursor_col < self.offset.x {
                self.offset.x = cursor_col;
            } else if cursor_col >= self.offset.x + text_width {
                self.offset.x = cursor_col + 1 - text_width;
            }
        }
    }

    fn move_word_forward(&mut self) {
        let doc_len = self.document.len();
        if doc_len == 0 {
            return;
        }

        let mut y = self.cursor_position.y;
        let mut x = self.cursor_position.x;

        while y < doc_len {
            if let Some(content) = self.document.line_content(y) {
                let chars: Vec<char> = content.chars().collect();
                let row_len = chars.len();

                if x < row_len {
                    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                    let initial_type = is_word_char(chars[x]);

                    while x < row_len
                        && is_word_char(chars[x]) == initial_type
                        && !chars[x].is_whitespace()
                    {
                        x += 1;
                    }

                    while x < row_len && chars[x].is_whitespace() {
                        x += 1;
                    }

                    if x < row_len {
                        self.move_cursor_absolute(x, y);
                        return;
                    }
                }
            }
            y += 1;
            x = 0;
            if y < doc_len
                && let Some(next_content) = self.document.line_content(y)
            {
                let next_chars: Vec<char> = next_content.chars().collect();
                while x < next_chars.len() && next_chars[x].is_whitespace() {
                    x += 1;
                }
                self.move_cursor_absolute(x, y);
                return;
            }
        }
    }

    fn move_word_backward(&mut self) {
        if self.document.is_empty() {
            return;
        }

        let mut y = self.cursor_position.y;
        let mut x = self.cursor_position.x;

        loop {
            if let Some(content) = self.document.line_content(y) {
                let chars: Vec<char> = content.chars().collect();
                let mut cur_x = x.min(chars.len());
                if cur_x > 0 {
                    cur_x -= 1;
                    while cur_x > 0 && chars[cur_x].is_whitespace() {
                        cur_x -= 1;
                    }
                    if !chars[cur_x].is_whitespace() {
                        let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                        let target_type = is_word_char(chars[cur_x]);
                        while cur_x > 0
                            && is_word_char(chars[cur_x - 1]) == target_type
                            && !chars[cur_x - 1].is_whitespace()
                        {
                            cur_x -= 1;
                        }
                        self.move_cursor_absolute(cur_x, y);
                        return;
                    }
                }
            }

            if y > 0 {
                y -= 1;
                x = self.document.line_len(y);
            } else {
                self.move_cursor_absolute(0, 0);
                return;
            }
        }
    }

    fn move_word_end(&mut self) {
        let doc_len = self.document.len();
        if doc_len == 0 {
            return;
        }

        let mut y = self.cursor_position.y;
        let mut x = self.cursor_position.x;

        while y < doc_len {
            if let Some(content) = self.document.line_content(y) {
                let chars: Vec<char> = content.chars().collect();
                let row_len = chars.len();

                if x + 1 < row_len {
                    x += 1;
                    while x < row_len && chars[x].is_whitespace() {
                        x += 1;
                    }

                    if x < row_len {
                        let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                        let target_type = is_word_char(chars[x]);
                        while x + 1 < row_len
                            && is_word_char(chars[x + 1]) == target_type
                            && !chars[x + 1].is_whitespace()
                        {
                            x += 1;
                        }
                        self.move_cursor_absolute(x, y);
                        return;
                    }
                }
            }

            y += 1;
            x = 0;
            if y < doc_len
                && let Some(next_content) = self.document.line_content(y)
            {
                let next_chars: Vec<char> = next_content.chars().collect();
                while x < next_chars.len() && next_chars[x].is_whitespace() {
                    x += 1;
                }
                let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                if x < next_chars.len() {
                    let target_type = is_word_char(next_chars[x]);
                    while x + 1 < next_chars.len()
                        && is_word_char(next_chars[x + 1]) == target_type
                        && !next_chars[x + 1].is_whitespace()
                    {
                        x += 1;
                    }
                    self.move_cursor_absolute(x, y);
                    return;
                }
            }
        }
    }

    fn move_to_first_non_whitespace(&mut self) {
        if let Some(content) = self.document.line_content(self.cursor_position.y) {
            let x = content
                .chars()
                .position(|c| !c.is_whitespace())
                .unwrap_or(0);
            self.move_cursor_absolute(x, self.cursor_position.y);
        }
    }

    fn move_to_line_end(&mut self) {
        let len = self.document.line_len(self.cursor_position.y);
        let x = len.saturating_sub(1);
        self.move_cursor_absolute(x, self.cursor_position.y);
    }

    fn update_completion(&mut self) {
        let Some(content) = self.document.line_content(self.cursor_position.y) else {
            self.completion_active = false;
            return;
        };
        let col = self.cursor_position.x;
        let chars: Vec<char> = content.chars().collect();
        if col > chars.len() {
            self.completion_active = false;
            return;
        }

        let mut start = col;
        while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
            start -= 1;
        }
        if start == col {
            self.completion_active = false;
            return;
        }

        let word: String = chars[start..col].iter().collect();
        if word.is_empty() {
            self.completion_active = false;
            return;
        }

        let mut candidates = BTreeSet::new();
        let syntax = self.document.syntax;

        for &cand in syntax
            .keywords
            .iter()
            .chain(syntax.types.iter())
            .chain(syntax.control_flow.iter())
        {
            if cand.starts_with(&word) && cand != word {
                candidates.insert(cand.to_string());
            }
        }

        // Fast rope scan without syntax highlighting overhead (capped for huge files)
        for line_slice in self.document.content.lines().take(5000) {
            let line_str = line_slice.to_string();
            for token in line_str.split(|c: char| !c.is_alphanumeric() && c != '_') {
                if token.chars().nth(1).is_some() && token.starts_with(&word) && token != word {
                    candidates.insert(token.to_string());
                }
            }
        }

        let mut options: Vec<String> = candidates.into_iter().collect();
        options.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        options.truncate(10);

        if options.is_empty() {
            self.completion_active = false;
        } else {
            self.completion_active = true;
            self.completion_list = options;
            self.completion_index = 0;
        }
    }

    fn insert_completion(&mut self) {
        if !self.completion_active || self.completion_list.is_empty() {
            return;
        }

        let completion = self.completion_list[self.completion_index].clone();

        if let Some(content) = self.document.line_content(self.cursor_position.y) {
            let col = self.cursor_position.x;
            let chars: Vec<char> = content.chars().collect();
            let mut start = col.min(chars.len());
            while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
                start -= 1;
            }

            let start_pos = Position {
                x: start,
                y: self.cursor_position.y,
            };
            let end_pos = Position {
                x: col.min(chars.len()),
                y: self.cursor_position.y,
            };
            let next_pos = self.document.replace_range(&start_pos, &end_pos, &completion);
            self.move_cursor_absolute(next_pos.x, next_pos.y);
        }
        self.completion_active = false;
    }

    fn get_typing_stats(&self) -> (usize, &'static str, usize) {
        let now = Instant::now();
        let elapsed_ms = self.start_time.elapsed().as_millis();

        let recent: Vec<&Instant> = self
            .keystroke_timestamps
            .iter()
            .filter(|t| now.duration_since(**t) <= Duration::from_secs(6))
            .collect();

        let wpm = if recent.len() >= 2 {
            let count = recent.len();
            let oldest = **recent.first().unwrap();
            let span_secs = now.duration_since(oldest).as_secs_f64().max(0.5);
            ((count as f64 / 5.0) / (span_secs / 60.0)).round() as usize
        } else {
            0
        };

        let idle_secs = if let Some(last) = self.keystroke_timestamps.last() {
            now.duration_since(*last).as_secs_f64()
        } else {
            999.0
        };

        let anim_frame = (elapsed_ms / 350) as usize;

        if idle_secs > 3.0 {
            let sleep_frames = [
                "(^._.^)~ zZ",
                "( -.- )~ zZ",
                "( -.- )  zZ",
                "(^._.^)~   ",
            ];
            let idx = anim_frame % sleep_frames.len();
            (wpm, sleep_frames[idx], idx)
        } else if wpm > 75 {
            let hyper_frame = (elapsed_ms / 120) as usize;
            let god_frames = [
                "🚀 (=✧Д✧=)b 🔥",
                "⚡ (=`Д´=)ﾉ 🔥",
                "✨ (ﾉ>ω<)ﾉ ⚡",
                "🔥 (=✧ω✧=)ᕗ 💥",
            ];
            let idx = hyper_frame % god_frames.len();
            (wpm, god_frames[idx], 100 + idx)
        } else if wpm > 40 {
            let fast_frame = (elapsed_ms / 180) as usize;
            let flow_frames = [
                "(=`ω`=)੭ ⚡",
                "(=^･ω･^=)੭ ⚡",
                "(=✧ω✧=) ⚡",
                "(ﾉ=^･ω･^=)ﾉ ⚡",
            ];
            let idx = fast_frame % flow_frames.len();
            (wpm, flow_frames[idx], 200 + idx)
        } else {
            let type_frame = (elapsed_ms / 250) as usize;
            let active_frames = [
                "(=^･ω･^=)੭",
                "(=^･ω･^=)",
                "(=^･ｪ･^=)੭",
                "(=^･ω･^=)✧",
            ];
            let idx = type_frame % active_frames.len();
            (wpm, active_frames[idx], 300 + idx)
        }
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// Parse `:s/old/new/[g]` or `:%s/old/new/[g]` commands (supports custom delimiter like `|`).
fn parse_substitute_command(cmd: &str) -> Option<(String, String, bool, bool)> {
    let (rest, whole_file) = if let Some(s) = cmd.strip_prefix("%s") {
        (s, true)
    } else {
        let s = cmd.strip_prefix('s')?;
        (s, false)
    };

    let mut chars = rest.chars();
    let delim = chars.next()?;
    if delim.is_alphanumeric() || delim.is_whitespace() {
        return None;
    }

    let body = chars.as_str();
    let parts: Vec<&str> = body.split(delim).collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let pattern = parts[0].to_string();
    if pattern.is_empty() {
        return None;
    }
    let replacement = parts[1].to_string();
    let global = parts.get(2).is_some_and(|flags| flags.contains('g'));
    Some((pattern, replacement, whole_file, global))
}

fn die(e: io::Error) {
    panic!("{}", e);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_hex_swatch_utf8_safe() {
        let line = "🦀 color = \"#ff79c6\"; // ok";
        let hash_byte = line.find('#').unwrap();
        assert_eq!(
            find_hex_swatch_at(line, hash_byte),
            Some(Color::Rgb(0xff, 0x79, 0xc6))
        );
        // Mid-emoji byte index must safely return None without panicking
        assert_eq!(find_hex_swatch_at(line, 1), None);
        // Alphanumeric before/after invalidates swatch
        assert_eq!(find_hex_swatch_at("a#ff79c6", 1), None);
        assert_eq!(find_hex_swatch_at("#ff79c6z", 0), None);
    }

    #[test]
    fn test_parse_hex_color_validation() {
        assert_eq!(parse_hex_color("#1e1e1e"), Color::Rgb(0x1e, 0x1e, 0x1e));
        assert_eq!(parse_hex_color("#zzzzzz"), Color::Reset);
        assert_eq!(parse_hex_color("#123"), Color::Reset);
    }

    #[test]
    fn test_parse_substitute_command() {
        assert_eq!(
            parse_substitute_command("%s/foo/bar/g"),
            Some(("foo".into(), "bar".into(), true, true))
        );
        assert_eq!(
            parse_substitute_command("s|a/b|c/d|"),
            Some(("a/b".into(), "c/d".into(), false, false))
        );
        assert_eq!(parse_substitute_command("set wrap"), None);
    }
}
