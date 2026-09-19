use crate::config::Config;
use crate::document::{Document, SearchDirection};
use crate::terminal::Terminal;
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};
use std::io;
use std::time::{Duration, Instant};

fn parse_hex_color(hex: &str) -> Color {
    if hex.len() != 7 || !hex.starts_with('#') {
        return Color::Reset;
    }

    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(0);

    Color::Rgb(r, g, b)
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Position {
    pub x: usize,
    pub y: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Normal,
    Insert,
    Command,
    Visual,
    Search,
}

pub struct Editor {
    should_quit: bool,
    terminal: Terminal,
    cursor_position: Position,
    offset: Position,
    document: Document,
    status_message: String,
    status_time: Instant,
    mode: Mode,
    selection_start: Option<Position>,
    mouse_drag_start: Option<Position>,
    last_search_query: Option<String>,
    clipboard: Option<arboard::Clipboard>,
    #[allow(dead_code)]
    config: Config,
    command_buffer: String,
    pending_key: Option<char>,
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
        if let Some(filename) = args.get(1) {
            if let Ok(doc) = Document::open(filename) {
                document = doc;
            } else {
                // If file doesn't exist, we'll create it on save
                document.file_name = Some(filename.clone());
            }
        }

        let clipboard = arboard::Clipboard::new().ok();

        Self {
            should_quit: false,
            terminal: Terminal::new().expect("Failed to initialize terminal"),
            cursor_position: Position::default(),
            offset: Position::default(),
            document,
            status_message: String::new(),
            status_time: Instant::now(),
            mode: Mode::Normal,
            selection_start: None,
            mouse_drag_start: None,
            last_search_query: None,
            clipboard,
            config,
            command_buffer: String::new(),
            pending_key: None,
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
            if let Err(e) = self.refresh_screen() {
                die(e);
            }
            if self.should_quit {
                break;
            }
            if let Err(e) = self.process_keypress() {
                die(e);
            }
        }
        self.terminal.stop().unwrap();
    }

    fn refresh_screen(&mut self) -> Result<(), io::Error> {
        let mode = self.mode;
        let command_buf = self.command_buffer.clone();
        let status_msg = self.status_message.clone();
        let doc_len = self.document.len();
        let filename = self
            .document
            .file_name
            .clone()
            .unwrap_or("[No Name]".to_string());

        // Calculate viewport
        let terminal_size = self.terminal.backend.size()?;
        let height = terminal_size.height as usize;
        let width = terminal_size.width as usize;

        let offset_x = self.offset.x;
        let offset_y = self.offset.y;

        let cursor_x = self.cursor_position.x.saturating_sub(offset_x);
        let cursor_y = self.cursor_position.y.saturating_sub(offset_y);

        // Calculate gutter width for line numbers
        let gutter_width = if self.config.editor.line_numbers {
            // Width of line number + 1 space padding
            let digits = doc_len.to_string().len();
            digits + 2 // " 1 " style padding
        } else {
            0
        };

        let text_width = width.saturating_sub(gutter_width);

        // Prepare text to render
        let mut lines = Vec::new();
        for y in 0..height.saturating_sub(2) {
            // Reserve space for status bar
            let file_row = y + offset_y;
            if file_row < doc_len {
                if let Some(row) = self.document.row(file_row) {
                    let mut spans = Vec::new();

                    if self.config.editor.line_numbers {
                        let line_num = file_row + 1;
                        let digits = doc_len.to_string().len();
                        // Right align line number
                        let default_style = Style::default()
                            .fg(Color::DarkGray)
                            .bg(parse_hex_color(&self.config.theme.background));
                        // Use background color for gutter to match rendering or distinct?
                        // Usually gutter has same bg or slightly different. Let's use theme background for now.
                        let gutter_str = format!("{:>width$} ", line_num, width = digits + 1);
                        spans.push(Span::styled(gutter_str, default_style));
                    }

                    let mut current_x = 0;
                    let mut current_style = Style::default();
                    let mut current_span_content = String::new();

                    for (i, c) in row.content.chars().enumerate() {
                        if !self.config.editor.wrap {
                            if current_x < offset_x {
                                current_x += 1;
                                continue;
                            }
                            if current_x >= offset_x + text_width {
                                break;
                            }
                        }

                        let highlight = row
                            .highlighting
                            .get(i)
                            .unwrap_or(&crate::row::HighlightType::None);
                        let mut style =
                            match highlight {
                                crate::row::HighlightType::Number => {
                                    Style::default().fg(parse_hex_color(&self.config.theme.number))
                                }
                                crate::row::HighlightType::String => {
                                    Style::default().fg(parse_hex_color(&self.config.theme.string))
                                }
                                crate::row::HighlightType::Comment => {
                                    Style::default().fg(parse_hex_color(&self.config.theme.comment))
                                }
                                crate::row::HighlightType::Keyword => {
                                    Style::default().fg(parse_hex_color(&self.config.theme.keyword))
                                }
                                crate::row::HighlightType::Type => Style::default()
                                    .fg(parse_hex_color(&self.config.theme.type_color)),
                                crate::row::HighlightType::ControlFlow => Style::default()
                                    .fg(parse_hex_color(&self.config.theme.control_flow)),
                                _ => Style::default()
                                    .fg(parse_hex_color(&self.config.theme.foreground)),
                            };

                        if self.mode == Mode::Visual {
                            if let Some(start_pos) = self.selection_start {
                                let (start, end) = if start_pos.y < self.cursor_position.y
                                    || (start_pos.y == self.cursor_position.y
                                        && start_pos.x <= self.cursor_position.x)
                                {
                                    (start_pos, self.cursor_position)
                                } else {
                                    (self.cursor_position, start_pos)
                                };

                                let is_selected = if file_row > start.y && file_row < end.y {
                                    true
                                } else if file_row == start.y && file_row == end.y {
                                    current_x >= start.x && current_x <= end.x
                                } else if file_row == start.y {
                                    current_x >= start.x
                                } else if file_row == end.y {
                                    current_x <= end.x
                                } else {
                                    false
                                };

                                if is_selected {
                                    style =
                                        style.bg(parse_hex_color(&self.config.theme.selection_bg));
                                }
                            }
                        }

                        if i == 0 || style != current_style {
                            if !current_span_content.is_empty() {
                                spans.push(Span::styled(
                                    current_span_content.clone(),
                                    current_style,
                                ));
                            }
                            current_style = style;
                            current_span_content = c.to_string();
                        } else {
                            current_span_content.push(c);
                        }

                        // Live Hex Color Swatch Badge detection (#RRGGBB)
                        if c == '#' && i + 7 <= row.content.len() {
                            let hex_sub = &row.content[i..i + 7];
                            if hex_sub[1..].chars().all(|ch| ch.is_ascii_hexdigit()) {
                                let before_ok = i == 0 || !row.content.as_bytes()[i - 1].is_ascii_alphanumeric();
                                let after_ok = i + 7 == row.content.len() || !row.content.as_bytes()[i + 7].is_ascii_alphanumeric();
                                if before_ok && after_ok {
                                    if !current_span_content.is_empty() {
                                        spans.push(Span::styled(current_span_content.clone(), current_style));
                                        current_span_content.clear();
                                    }
                                    let swatch_color = parse_hex_color(hex_sub);
                                    spans.push(Span::styled("■ ", Style::default().fg(swatch_color)));
                                }
                            }
                        }

                        current_x += 1;
                    }

                    if !current_span_content.is_empty() {
                        spans.push(Span::styled(current_span_content, current_style));
                    }

                    // Inline Ghost Math & Expression Evaluator
                    if let Some((_, val)) = crate::eval::find_math_trigger(&row.content) {
                        let val_str = if val.fract() == 0.0 {
                            format!("{}", val as i64)
                        } else {
                            format!("{:.4}", val).trim_end_matches('0').to_string()
                        };
                        spans.push(Span::styled(
                            format!("  [= {}]", val_str),
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(ratatui::style::Modifier::ITALIC),
                        ));
                    }

                    lines.push(Line::from(spans));
                }
            } else if file_row == doc_len && doc_len == 0 {
                // Empty buffer
                let mut empty_line_spans = Vec::new();
                if self.config.editor.line_numbers {
                    let digits = 1; // 0 len -> 1 digit
                    let gutter_str = format!("{:>width$} ", 1, width = digits + 1);
                    empty_line_spans.push(Span::styled(
                        gutter_str,
                        Style::default().fg(Color::DarkGray),
                    ));
                }
                empty_line_spans.push(Span::styled(
                    "~ empty buffer ~",
                    Style::default().fg(Color::DarkGray),
                ));
                lines.push(Line::from(empty_line_spans));
            } else {
                lines.push(Line::styled("~", Style::default().fg(Color::DarkGray)));
            }
        }

        let now = Instant::now();
        let (wpm, cat_face) = self.get_typing_stats();

        let speed_text = if wpm > 0 {
            format!("⚡ {} WPM | ", wpm)
        } else {
            "🐾 0 WPM | ".to_string()
        };

        let pomodoro_text = if let Some(end) = self.pomodoro_end {
            if now < end {
                let remaining = end.duration_since(now).as_secs();
                format!("⏰ {:02}:{:02} | ", remaining / 60, remaining % 60)
            } else {
                "⏰ Finished! | ".to_string()
            }
        } else {
            String::new()
        };

        self.terminal.backend.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints(
                    [
                        Constraint::Min(1),
                        Constraint::Length(1),
                        Constraint::Length(1),
                    ]
                    .as_ref(),
                )
                .split(f.area());

            let mut text_area = Paragraph::new(lines)
                .style(Style::default().bg(parse_hex_color(&self.config.theme.background)));
            if self.config.editor.wrap {
                text_area = text_area.wrap(Wrap { trim: false });
            }
            f.render_widget(text_area, chunks[0]);

            // Status Bar & Cat Companion / Pomodoro
            let mode_str = match mode {
                Mode::Normal => "NORMAL",
                Mode::Insert => "INSERT",
                Mode::Command => "COMMAND",
                Mode::Visual => "VISUAL",
                Mode::Search => "SEARCH",
            };

            let status_text = format!(
                " {} | {} | {} | {}{}{} | Lines: {} | Bytes: {}",
                mode_str,
                filename,
                self.document.syntax.file_type,
                pomodoro_text,
                speed_text,
                cat_face,
                doc_len,
                self.document.size_bytes()
            );
            let status_bar = Paragraph::new(status_text).style(
                Style::default()
                    .bg(parse_hex_color(&self.config.theme.status_bg))
                    .fg(parse_hex_color(&self.config.theme.status_fg)),
            );
            f.render_widget(status_bar, chunks[1]);

            // Command/Message Line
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

            f.render_widget(Paragraph::new(cmd_text), chunks[2]);

            if self.completion_active && !self.completion_list.is_empty() {
                let x_pos = chunks[0].x + gutter_width as u16 + cursor_x as u16;
                let y_pos = chunks[0].y + cursor_y as u16 + 1;

                let max_width = self
                    .completion_list
                    .iter()
                    .map(|s| s.len())
                    .max()
                    .unwrap_or(10)
                    .min(40) as u16
                    + 4;
                let height = self.completion_list.len().min(10) as u16 + 2;

                let area = Rect::new(x_pos, y_pos, max_width, height);

                let items: Vec<ListItem> = self
                    .completion_list
                    .iter()
                    .enumerate()
                    .map(|(i, text)| {
                        let style = if i == self.completion_index {
                            Style::default()
                                .bg(parse_hex_color(&self.config.theme.selection_bg))
                                .fg(parse_hex_color(&self.config.theme.foreground))
                        } else {
                            Style::default()
                                .fg(parse_hex_color(&self.config.theme.foreground))
                                .bg(parse_hex_color(&self.config.theme.background))
                        };
                        ListItem::new(Span::styled(text.clone(), style))
                    })
                    .collect();

                let list = List::new(items)
                    .block(Block::default().borders(Borders::ALL))
                    .style(Style::default().bg(parse_hex_color(&self.config.theme.background)));

                f.render_widget(list, area);
            }

            if mode != Mode::Command && mode != Mode::Search {
                f.set_cursor_position((
                    chunks[0].x + gutter_width as u16 + cursor_x as u16,
                    chunks[0].y + cursor_y as u16,
                ));
            } else {
                f.set_cursor_position((chunks[2].x + 1 + command_buf.len() as u16, chunks[2].y));
            }
        })?;
        Ok(())
    }

    fn process_keypress(&mut self) -> Result<(), io::Error> {
        if crossterm::event::poll(Duration::from_millis(60))? {
            let event = crossterm::event::read()?;
            let now = Instant::now();
            self.keystroke_timestamps.push(now);
            self.keystroke_timestamps.retain(|t| now.duration_since(*t) <= Duration::from_secs(6));

            match event {
                crossterm::event::Event::Key(key) => match self.mode {
                    Mode::Normal => self.process_normal_mode(key),
                    Mode::Insert => self.process_insert_mode(key),
                    Mode::Command => self.process_command_mode(key),
                    Mode::Visual => self.process_visual_mode(key),
                    Mode::Search => self.process_search_mode(key),
                },
                crossterm::event::Event::Mouse(mouse_event) => {
                    self.process_mouse(mouse_event);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn process_mouse(&mut self, event: MouseEvent) {
        let x = event.column as usize;
        let y = event.row as usize;
        let terminal_height = self.terminal.backend.size().unwrap().height as usize;

        let doc_len = self.document.len();
        let gutter_width = if self.config.editor.line_numbers {
            doc_len.to_string().len() + 2
        } else {
            0
        };

        // Check if click is within text area (simplified)
        if y < terminal_height.saturating_sub(2) {
            let doc_x = if x >= gutter_width {
                self.offset.x + (x - gutter_width)
            } else {
                self.offset.x // Click on gutter -> start of line?
            };
            let doc_y = self.offset.y + y;

            // Ignore click on gutter? or select line?
            // For now let's just allow it to move cursor to start if clicked on gutter (x < gutter_width -> doc_x = offset_x)

            match event.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    self.move_cursor_absolute(doc_x, doc_y);
                    self.mode = Mode::Normal;
                    self.selection_start = None;
                    self.mouse_drag_start = Some(self.cursor_position);
                }
                MouseEventKind::Drag(MouseButton::Left) => {
                    self.move_cursor_absolute(doc_x, doc_y);
                    if self.mouse_drag_start.is_some() {
                        if self.mode == Mode::Normal {
                            self.mode = Mode::Visual;
                            self.selection_start = self.mouse_drag_start;
                        }
                    }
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
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.selection_start = None;
            }
            KeyCode::Char('h') => self.move_cursor(-1, 0),
            KeyCode::Char('j') => self.move_cursor(0, 1),
            KeyCode::Char('k') => self.move_cursor(0, -1),
            KeyCode::Char('l') => self.move_cursor(1, 0),
            KeyCode::Char('y') => {
                if let Some(start) = self.selection_start {
                    let content = self.document.get_substring(&start, &self.cursor_position);
                    if let Some(cb) = &mut self.clipboard {
                        let _ = cb.set_text(content);
                    }
                }
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.set_status_message("Yanked!".to_string());
            }
            KeyCode::Char('d') => {
                if let Some(start) = self.selection_start {
                    self.document.delete_range(&start, &self.cursor_position);
                    // Move cursor to start of deletion
                    let (new_pos, _) = if start.y < self.cursor_position.y
                        || (start.y == self.cursor_position.y && start.x <= self.cursor_position.x)
                    {
                        (start, self.cursor_position)
                    } else {
                        (self.cursor_position, start)
                    };
                    self.move_cursor_absolute(new_pos.x, new_pos.y);
                }
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.set_status_message("Deleted".to_string());
            }
            KeyCode::Char('x') => {
                if let Some(start) = self.selection_start {
                    let content = self.document.get_substring(&start, &self.cursor_position);
                    if let Some(cb) = &mut self.clipboard {
                        let _ = cb.set_text(content);
                    }
                    self.document.delete_range(&start, &self.cursor_position);
                    // Move cursor to start of deletion
                    let (new_pos, _) = if start.y < self.cursor_position.y
                        || (start.y == self.cursor_position.y && start.x <= self.cursor_position.x)
                    {
                        (start, self.cursor_position)
                    } else {
                        (self.cursor_position, start)
                    };
                    self.move_cursor_absolute(new_pos.x, new_pos.y);
                }
                self.mode = Mode::Normal;
                self.selection_start = None;
                self.set_status_message("Cut!".to_string());
            }
            KeyCode::Left => self.move_cursor(-1, 0),
            KeyCode::Right => self.move_cursor(1, 0),
            KeyCode::Up => self.move_cursor(0, -1),
            KeyCode::Down => self.move_cursor(0, 1),
            _ => {}
        }
    }

    fn process_normal_mode(&mut self, key: KeyEvent) {
        // Handle Ctrl combinations
        if key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL) {
            if let KeyCode::Char('r') = key.code {
                if let Some(pos) = self.document.redo() {
                    self.move_cursor_absolute(pos.x, pos.y);
                    self.set_status_message("1 change redone".to_string());
                } else {
                    self.set_status_message("Already at newest change".to_string());
                }
                return;
            }
        }

        // Handle multi-key pending state (e.g. gg, dd, yy)
        if let Some(pending) = self.pending_key.take() {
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
                    if let Some(row) = self.document.row(self.cursor_position.y) {
                        let text = format!("{}\n", row.content);
                        if let Some(cb) = &mut self.clipboard {
                            let _ = cb.set_text(text);
                        }
                        self.set_status_message("1 line yanked".to_string());
                    }
                    return;
                }
                _ => {
                    // Canceled pending key, proceed to handle current key
                }
            }
        }

        match key.code {
            KeyCode::Char('i') => self.mode = Mode::Insert,
            KeyCode::Char('a') => {
                if let Some(row) = self.document.row(self.cursor_position.y) {
                    if self.cursor_position.x < row.len() {
                        self.move_cursor(1, 0);
                    }
                }
                self.mode = Mode::Insert;
            }
            KeyCode::Char('A') => {
                if let Some(row) = self.document.row(self.cursor_position.y) {
                    self.move_cursor_absolute(row.len(), self.cursor_position.y);
                }
                self.mode = Mode::Insert;
            }
            KeyCode::Char('o') => {
                if let Some(row) = self.document.row(self.cursor_position.y) {
                    let end_pos = Position {
                        x: row.len(),
                        y: self.cursor_position.y,
                    };
                    self.document.insert_newline(&end_pos);
                    self.move_cursor_absolute(0, self.cursor_position.y + 1);
                } else {
                    let pos = Position { x: 0, y: 0 };
                    self.document.insert_newline(&pos);
                    self.move_cursor_absolute(0, 0);
                }
                self.mode = Mode::Insert;
            }
            KeyCode::Char('O') => {
                let start_pos = Position {
                    x: 0,
                    y: self.cursor_position.y,
                };
                self.document.insert_newline(&start_pos);
                self.move_cursor_absolute(0, self.cursor_position.y);
                self.mode = Mode::Insert;
            }
            KeyCode::Char('u') => {
                if let Some(pos) = self.document.undo() {
                    self.move_cursor_absolute(pos.x, pos.y);
                    self.set_status_message("1 change undone".to_string());
                } else {
                    self.set_status_message("Already at oldest change".to_string());
                }
            }
            KeyCode::Char('g') => {
                self.pending_key = Some('g');
            }
            KeyCode::Char('d') => {
                self.pending_key = Some('d');
            }
            KeyCode::Char('y') => {
                self.pending_key = Some('y');
            }
            KeyCode::Char('D') => {
                if let Some(row) = self.document.row(self.cursor_position.y) {
                    let start_pos = self.cursor_position;
                    let end_pos = Position {
                        x: row.len(),
                        y: self.cursor_position.y,
                    };
                    self.document.delete_range(&start_pos, &end_pos);
                    self.set_status_message("Deleted to end of line".to_string());
                }
            }
            KeyCode::Char('C') => {
                if let Some(row) = self.document.row(self.cursor_position.y) {
                    let start_pos = self.cursor_position;
                    let end_pos = Position {
                        x: row.len(),
                        y: self.cursor_position.y,
                    };
                    self.document.delete_range(&start_pos, &end_pos);
                    self.mode = Mode::Insert;
                }
            }
            KeyCode::Char('G') => {
                let last_line = self.document.len().saturating_sub(1);
                self.move_cursor_absolute(0, last_line);
            }
            KeyCode::Char('0') => self.move_cursor_absolute(0, self.cursor_position.y),
            KeyCode::Char('^') => self.move_to_first_non_whitespace(),
            KeyCode::Char('$') => self.move_to_line_end(),
            KeyCode::Char('w') => self.move_word_forward(),
            KeyCode::Char('b') => self.move_word_backward(),
            KeyCode::Char('e') => self.move_word_end(),
            KeyCode::Char(':') => {
                self.mode = Mode::Command;
                self.command_buffer.clear();
            }
            KeyCode::Char('h') => self.move_cursor(-1, 0),
            KeyCode::Char('j') => self.move_cursor(0, 1),
            KeyCode::Char('k') => self.move_cursor(0, -1),
            KeyCode::Char('l') => self.move_cursor(1, 0),
            KeyCode::Char('x') => self.document.delete(&self.cursor_position),
            KeyCode::Char('v') => {
                self.mode = Mode::Visual;
                self.selection_start = Some(self.cursor_position);
            }
            KeyCode::Char('p') => {
                if let Some(cb) = &mut self.clipboard {
                    if let Ok(content) = cb.get_text() {
                        for c in content.chars() {
                            self.document.insert(&self.cursor_position, c);
                            if c == '\n' {
                                let pos = Position {
                                    x: 0,
                                    y: self.cursor_position.y + 1,
                                };
                                self.move_cursor_absolute(pos.x, pos.y);
                            } else {
                                self.move_cursor(1, 0);
                            }
                        }
                    }
                }
            }
            KeyCode::Char('/') => {
                self.mode = Mode::Search;
                self.command_buffer.clear();
            }
            KeyCode::Char('n') => {
                if let Some(query) = self.last_search_query.clone() {
                    self.run_search(&query, SearchDirection::Forward);
                }
            }
            KeyCode::Char('N') => {
                if let Some(query) = self.last_search_query.clone() {
                    self.run_search(&query, SearchDirection::Backward);
                }
            }
            KeyCode::Left => self.move_cursor(-1, 0),
            KeyCode::Right => self.move_cursor(1, 0),
            KeyCode::Up => self.move_cursor(0, -1),
            KeyCode::Down => self.move_cursor(0, 1),
            _ => {}
        }
    }

    fn process_insert_mode(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.completion_active = false;
                self.mode = Mode::Normal;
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
                    self.document.insert_newline(&self.cursor_position);
                    self.move_cursor_absolute(0, self.cursor_position.y + 1);
                }
            }
            KeyCode::Backspace => {
                if self.cursor_position.x > 0 || self.cursor_position.y > 0 {
                    if self.cursor_position.x > 0 {
                        self.move_cursor(-1, 0);
                        self.document.delete(&self.cursor_position);
                    } else if self.cursor_position.y > 0 {
                        let prev_y = self.cursor_position.y - 1;
                        if let Some(row) = self.document.row(prev_y) {
                            let len = row.len();
                            self.move_cursor_absolute(len, prev_y);
                            self.document.delete(&self.cursor_position);
                        }
                    }
                    self.update_completion();
                }
            }
            KeyCode::Tab => {
                if self.completion_active {
                    self.insert_completion();
                } else {
                    let mut math_inserted = false;
                    if let Some(row) = self.document.row(self.cursor_position.y) {
                        if self.cursor_position.x >= row.len() {
                            if let Some((_, val)) = crate::eval::find_math_trigger(&row.content) {
                                let val_str = if val.fract() == 0.0 {
                                    format!(" = {}", val as i64)
                                } else {
                                    format!(" = {:.4}", val).trim_end_matches('0').to_string()
                                };
                                for c in val_str.chars() {
                                    self.document.insert(&self.cursor_position, c);
                                    self.move_cursor(1, 0);
                                }
                                math_inserted = true;
                            }
                        }
                    }

                    if !math_inserted {
                        let tab_size = self.config.editor.tab_size;
                        for _ in 0..tab_size {
                            self.document.insert(&self.cursor_position, ' ');
                            self.move_cursor(1, 0);
                        }
                    }
                }
            }
            KeyCode::BackTab => {
                // Future: implement unindent
            }
            KeyCode::Up => {
                if self.completion_active {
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
                if self.completion_active {
                    if !self.completion_list.is_empty() {
                        if self.completion_index < self.completion_list.len() - 1 {
                            self.completion_index += 1;
                        } else {
                            self.completion_index = 0;
                        }
                    }
                } else {
                    self.move_cursor(0, 1);
                }
            }
            KeyCode::Left => self.move_cursor(-1, 0),
            KeyCode::Right => self.move_cursor(1, 0),
            _ => {}
        }
    }

    fn process_command_mode(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.command_buffer.clear();
            }
            KeyCode::Char(c) => {
                self.command_buffer.push(c);
            }
            KeyCode::Backspace => {
                self.command_buffer.pop();
            }
            KeyCode::Enter => {
                self.execute_command();
                self.mode = Mode::Normal;
            }
            _ => {}
        }
    }

    fn process_search_mode(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.command_buffer.clear();
            }
            KeyCode::Char(c) => {
                self.command_buffer.push(c);
            }
            KeyCode::Backspace => {
                self.command_buffer.pop();
            }
            KeyCode::Enter => {
                let query = self.command_buffer.clone();
                self.last_search_query = Some(query.clone());
                self.mode = Mode::Normal;
                self.run_search(&query, SearchDirection::Forward);
                self.command_buffer.clear();
            }
            _ => {}
        }
    }

    fn run_search(&mut self, query: &str, direction: SearchDirection) {
        let start_pos = match direction {
            SearchDirection::Forward => {
                // Forward search should start AFTER current char to find next match
                // But wait, our find logic scans matches >= start_x.
                // So if we are on match, we find it again.
                // So for 'n', we should advance by 1?
                // Or we pass cursor pos, and `find` is inclusive.
                // We want strictly next.

                // Let's modify start pos.
                if self.cursor_position.x < usize::MAX {
                    // Safety match
                    Position {
                        x: self.cursor_position.x + 1,
                        y: self.cursor_position.y,
                    }
                } else {
                    self.cursor_position
                }
            }
            SearchDirection::Backward => {
                // For backward, we want match < current_x.
                // Our find logic looks for matches < limit_x
                // So passing cursor_position is correct (exclusive logic there)
                self.cursor_position
            }
        };

        if let Some(pos) = self.document.find(query, &start_pos, direction) {
            self.move_cursor_absolute(pos.x, pos.y);
            self.selection_start = None; // clear selection if any
            self.set_status_message(String::new());
        } else {
            self.set_status_message(format!("Pattern not found: {}", query));
        }
    }

    fn execute_command(&mut self) {
        let cmd = self.command_buffer.trim();
        if cmd == "q" {
            if self.document.dirty {
                self.set_status_message("No write since last change (use :q! to override)".to_string());
            } else {
                self.should_quit = true;
            }
        } else if cmd == "q!" {
            self.should_quit = true;
        } else if cmd == "w" {
            if self.document.file_name.is_none() {
                self.set_status_message("No file name (use :w <filename>)".to_string());
            } else if let Err(e) = self.document.save() {
                self.set_status_message(format!("Error: {}", e));
            } else {
                let fname = self.document.file_name.as_deref().unwrap_or("");
                self.set_status_message(format!("\"{}\" written ({} bytes)", fname, self.document.size_bytes()));
            }
        } else if cmd.starts_with("w ") {
            let target = cmd[2..].trim();
            if target.is_empty() {
                self.set_status_message("No file name provided".to_string());
            } else if let Err(e) = self.document.save_as(target) {
                self.set_status_message(format!("Error: {}", e));
            } else {
                self.set_status_message(format!("\"{}\" written ({} bytes)", target, self.document.size_bytes()));
            }
        } else if cmd == "catnap" || cmd.starts_with("catnap ") {
            let arg = cmd.strip_prefix("catnap").unwrap().trim();
            if arg == "stop" {
                self.pomodoro_end = None;
                self.set_status_message("🐾 Catnap timer stopped.".to_string());
            } else {
                let mins: u64 = if arg.is_empty() { 25 } else { arg.parse().unwrap_or(25) };
                self.pomodoro_end = Some(Instant::now() + Duration::from_secs(mins * 60));
                self.pomodoro_duration_mins = mins;
                self.set_status_message(format!("🐾 Catnap timer set for {} minutes! Happy coding!", mins));
            }
        } else if cmd == "wrap" {
            self.config.editor.wrap = !self.config.editor.wrap;
            self.set_status_message(if self.config.editor.wrap {
                "Text wrap enabled".to_string()
            } else {
                "Text wrap disabled".to_string()
            });
        } else if cmd == "set wrap" || cmd == "wrap on" {
            self.config.editor.wrap = true;
            self.set_status_message("Text wrap enabled".to_string());
        } else if cmd == "set nowrap" || cmd == "nowrap" || cmd == "wrap off" {
            self.config.editor.wrap = false;
            self.set_status_message("Text wrap disabled".to_string());
        } else if cmd == "wq" || cmd == "wq!" {
            if self.document.file_name.is_none() {
                self.set_status_message("No file name (use :w <filename>)".to_string());
            } else if let Err(e) = self.document.save() {
                self.set_status_message(format!("Error: {}", e));
            } else {
                self.should_quit = true;
            }
        } else if cmd == "x" {
            if self.document.dirty {
                if let Err(e) = self.document.save() {
                    self.set_status_message(format!("Error: {}", e));
                    return;
                }
            }
            self.should_quit = true;
        } else {
            self.set_status_message(format!("Not an editor command: {}", cmd));
        }
    }

    fn set_status_message(&mut self, msg: String) {
        self.status_message = msg;
        self.status_time = Instant::now();
    }

    fn move_cursor(&mut self, dx: i32, dy: i32) {
        let x = self.cursor_position.x as i32 + dx;
        let y = self.cursor_position.y as i32 + dy;
        self.move_cursor_absolute(x.max(0) as usize, y.max(0) as usize);
    }

    fn move_cursor_absolute(&mut self, x: usize, y: usize) {
        let height = self.document.len();
        let mut y = y;
        if y >= height {
            y = height;
        }
        self.cursor_position.y = y;

        let row_len = if y < height {
            self.document.row(y).unwrap().len()
        } else {
            0
        };

        let mut x = x;
        if x > row_len {
            x = row_len;
        }
        self.cursor_position.x = x;
        self.scroll();
    }

    fn scroll(&mut self) {
        let size = self.terminal.backend.size().unwrap();
        let height = size.height as usize;
        let mut width = size.width as usize;

        if self.config.editor.line_numbers {
            let digits = self.document.len().to_string().len();
            width = width.saturating_sub(digits + 2);
        }

        if self.cursor_position.y < self.offset.y {
            self.offset.y = self.cursor_position.y;
        } else if self.cursor_position.y >= self.offset.y.saturating_add(height).saturating_sub(2) {
            self.offset.y = self
                .cursor_position
                .y
                .saturating_sub(height)
                .saturating_add(2)
                .saturating_add(1);
        }

        if self.cursor_position.x < self.offset.x {
            self.offset.x = self.cursor_position.x;
        } else if self.cursor_position.x >= self.offset.x.saturating_add(width) {
            self.offset.x = self
                .cursor_position
                .x
                .saturating_sub(width)
                .saturating_add(1);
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
            if let Some(row) = self.document.row(y) {
                let chars: Vec<char> = row.content.chars().collect();
                let row_len = chars.len();

                if x < row_len {
                    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                    let initial_type = is_word_char(chars[x]);

                    // Step 1: Skip current token cluster
                    while x < row_len && is_word_char(chars[x]) == initial_type && !chars[x].is_whitespace() {
                        x += 1;
                    }

                    // Step 2: Skip whitespace
                    while x < row_len && chars[x].is_whitespace() {
                        x += 1;
                    }

                    if x < row_len {
                        self.move_cursor_absolute(x, y);
                        return;
                    }
                }
            }
            // Move to start of next line
            y += 1;
            x = 0;
            if y < doc_len {
                if let Some(next_row) = self.document.row(y) {
                    let next_chars: Vec<char> = next_row.content.chars().collect();
                    while x < next_chars.len() && next_chars[x].is_whitespace() {
                        x += 1;
                    }
                    self.move_cursor_absolute(x, y);
                    return;
                }
            }
        }
    }

    fn move_word_backward(&mut self) {
        if self.document.len() == 0 {
            return;
        }

        let mut y = self.cursor_position.y;
        let mut x = self.cursor_position.x;

        loop {
            if let Some(row) = self.document.row(y) {
                let chars: Vec<char> = row.content.chars().collect();
                if x > 0 {
                    x -= 1;
                    // Skip whitespace backwards
                    while x > 0 && chars[x].is_whitespace() {
                        x -= 1;
                    }

                    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                    let target_type = is_word_char(chars[x]);

                    // Skip word chars backwards to beginning of word
                    while x > 0 && is_word_char(chars[x - 1]) == target_type && !chars[x - 1].is_whitespace() {
                        x -= 1;
                    }

                    self.move_cursor_absolute(x, y);
                    return;
                }
            }

            if y > 0 {
                y -= 1;
                if let Some(prev_row) = self.document.row(y) {
                    x = prev_row.len();
                }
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
            if let Some(row) = self.document.row(y) {
                let chars: Vec<char> = row.content.chars().collect();
                let row_len = chars.len();

                if x + 1 < row_len {
                    x += 1;
                    while x < row_len && chars[x].is_whitespace() {
                        x += 1;
                    }

                    if x < row_len {
                        let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                        let target_type = is_word_char(chars[x]);
                        while x + 1 < row_len && is_word_char(chars[x + 1]) == target_type && !chars[x + 1].is_whitespace() {
                            x += 1;
                        }
                        self.move_cursor_absolute(x, y);
                        return;
                    }
                }
            }

            y += 1;
            x = 0;
            if y < doc_len {
                if let Some(next_row) = self.document.row(y) {
                    let next_chars: Vec<char> = next_row.content.chars().collect();
                    while x < next_chars.len() && next_chars[x].is_whitespace() {
                        x += 1;
                    }
                    let is_word_char = |c: char| c.is_alphanumeric() || c == '_';
                    if x < next_chars.len() {
                        let target_type = is_word_char(next_chars[x]);
                        while x + 1 < next_chars.len() && is_word_char(next_chars[x + 1]) == target_type && !next_chars[x + 1].is_whitespace() {
                            x += 1;
                        }
                    }
                    self.move_cursor_absolute(x, y);
                    return;
                }
            }
        }
    }

    fn move_to_first_non_whitespace(&mut self) {
        if let Some(row) = self.document.row(self.cursor_position.y) {
            let mut x = 0;
            for (i, c) in row.content.chars().enumerate() {
                if !c.is_whitespace() {
                    x = i;
                    break;
                }
            }
            self.move_cursor_absolute(x, self.cursor_position.y);
        }
    }

    fn move_to_line_end(&mut self) {
        if let Some(row) = self.document.row(self.cursor_position.y) {
            let len = row.len();
            let x = if len > 0 { len.saturating_sub(1) } else { 0 };
            self.move_cursor_absolute(x, self.cursor_position.y);
        }
    }

    fn update_completion(&mut self) {
        if let Some(row) = self.document.row(self.cursor_position.y) {
            let col = self.cursor_position.x;
            let chars: Vec<char> = row.content.chars().collect();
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

            let mut options = Vec::new();
            let syntax = &self.document.syntax;

            // 1. Language syntax keywords, types, control flow
            for &cand in syntax
                .keywords
                .iter()
                .chain(syntax.types.iter())
                .chain(syntax.control_flow.iter())
            {
                if cand.starts_with(&word) && cand != &word {
                    options.push(cand.to_string());
                }
            }

            // 2. Buffer words from open document
            let doc_len = self.document.len();
            for y in 0..doc_len {
                if let Some(doc_row) = self.document.row(y) {
                    for token in doc_row
                        .content
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                    {
                        if token.len() >= 2 && token.starts_with(&word) && token != &word {
                            options.push(token.to_string());
                        }
                    }
                }
            }

            options.sort();
            options.dedup();
            options.truncate(10);

            if options.is_empty() {
                self.completion_active = false;
            } else {
                self.completion_active = true;
                self.completion_list = options;
                self.completion_index = 0;
            }
        }
    }

    fn insert_completion(&mut self) {
        if !self.completion_active || self.completion_list.is_empty() {
            return;
        }

        let completion = self.completion_list[self.completion_index].clone();

        if let Some(row) = self.document.row(self.cursor_position.y) {
            let col = self.cursor_position.x;
            let chars: Vec<char> = row.content.chars().collect();
            let mut start = col;
            while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
                start -= 1;
            }

            let end = self.cursor_position;
            let start_pos = Position { x: start, y: end.y };
            self.document.delete_range(&start_pos, &end);
            self.cursor_position = start_pos;

            for c in completion.chars() {
                self.document.insert(&self.cursor_position, c);
                self.move_cursor(1, 0);
            }
        }
        self.completion_active = false;
    }

    fn get_typing_stats(&self) -> (usize, &'static str) {
        let now = Instant::now();
        let elapsed_ms = self.start_time.elapsed().as_millis();

        // Calculate WPM from keystrokes in the last 6 seconds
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

        // Time since last keystroke
        let idle_secs = if let Some(last) = self.keystroke_timestamps.last() {
            now.duration_since(*last).as_secs_f64()
        } else {
            999.0
        };

        let anim_frame = (elapsed_ms / 350) as usize;

        let face = if idle_secs > 3.0 {
            // Sleeping / Resting animation (4 frames)
            let sleep_frames = [
                "(^._.^)~ zZ",
                "( -.- )~ zZ",
                "( -.- )  zZ",
                "(^._.^)~   ",
            ];
            sleep_frames[anim_frame % sleep_frames.len()]
        } else if wpm > 75 {
            // Hyper Speed / Super Nyan Mode (fast 120ms cycle)
            let hyper_frame = (elapsed_ms / 120) as usize;
            let god_frames = [
                "🚀 (=✧Д✧=)b 🔥",
                "⚡ (=\\`Д´=)ﾉ 🔥",
                "✨ (ﾉ>ω<)ﾉ ⚡",
                "🔥 (=✧ω✧=)ᕗ 💥",
            ];
            god_frames[hyper_frame % god_frames.len()]
        } else if wpm > 40 {
            // High speed / Purring flow mode (180ms cycle)
            let fast_frame = (elapsed_ms / 180) as usize;
            let flow_frames = [
                "(=`ω`=)੭ ⚡",
                "(=^･ω･^=)੭ ⚡",
                "(=✧ω✧=) ⚡",
                "(ﾉ=^･ω･^=)ﾉ ⚡",
            ];
            flow_frames[fast_frame % flow_frames.len()]
        } else {
            // Active typing animation (250ms cycle)
            let type_frame = (elapsed_ms / 250) as usize;
            let active_frames = [
                "(=^･ω･^=)੭",
                "(=^･ω･^=)",
                "(=^･ｪ･^=)੭",
                "(=^･ω･^=)✧",
            ];
            active_frames[type_frame % active_frames.len()]
        };

        (wpm, face)
    }
}

fn die(e: io::Error) {
    panic!("{}", e);
}
