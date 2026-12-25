use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{
    ClearMode, Color, CursorShape, Handler, NamedColor, Processor, Rgb,
};
use gpui::{
    canvas, div, fill, point, px, quad, size, BorderStyle, Bounds, ClipboardItem, Context,
    CursorStyle, ElementInputHandler, EntityInputHandler, FontStyle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    FocusHandle, MouseUpEvent, ParentElement, Pixels, Point, Rgba, Render, ScrollDelta, ScrollEvent,
    ShapedLine, SharedString, Styled, TextAlign, TextRun, TouchPhase, UTF16Selection, WeakEntity,
    Window,
};

use crate::bridge::Bridge;
use crate::state::AppState;
use crate::terminal_help::terminal_hint_detector;
use crate::theme::{self};

#[derive(Clone)]
pub struct EventProxy {
    pty_writes: Arc<Mutex<Vec<String>>>,
    fg_bg_cursor: Arc<Mutex<(Rgb, Rgb, Rgb)>>,
}

impl EventProxy {
    pub fn new(fg: Rgb, bg: Rgb, cursor: Rgb) -> Self {
        Self {
            pty_writes: Arc::new(Mutex::new(Vec::new())),
            fg_bg_cursor: Arc::new(Mutex::new((fg, bg, cursor))),
        }
    }

    pub fn set_colors(&self, fg: Rgb, bg: Rgb, cursor: Rgb) {
        if let Ok(mut guard) = self.fg_bg_cursor.lock() {
            *guard = (fg, bg, cursor);
        }
    }

    pub fn drain_writes(&self) -> Vec<String> {
        if let Ok(mut guard) = self.pty_writes.lock() {
            std::mem::take(&mut *guard)
        } else {
            Vec::new()
        }
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                if let Ok(mut q) = self.pty_writes.lock() {
                    q.push(text);
                }
            }
            Event::ColorRequest(index, formatter) => {
                let (fg, bg, cursor) = self
                    .fg_bg_cursor
                    .lock()
                    .map(|g| *g)
                    .unwrap_or((
                        Rgb {
                            r: 240,
                            g: 241,
                            b: 244,
                        },
                        Rgb {
                            r: 16,
                            g: 16,
                            b: 19,
                        },
                        Rgb {
                            r: 56,
                            g: 189,
                            b: 248,
                        },
                    ));
                let rgb = if index == NamedColor::Foreground as usize {
                    fg
                } else if index == NamedColor::Background as usize {
                    bg
                } else if index == NamedColor::Cursor as usize {
                    cursor
                } else if index < 256 {
                    ansi_rgb_u8(index as u8)
                } else {
                    bg
                };
                let reply = formatter(rgb);
                if let Ok(mut q) = self.pty_writes.lock() {
                    q.push(reply);
                }
            }
            _ => {}
        }
    }
}

struct TermDims {
    cols: usize,
    rows: usize,
}
impl Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TermSelection {
    pub start: GridPoint,
    pub end: GridPoint,
}

pub struct TerminalSession {
    pub session_id: String,
    pub term: Term<EventProxy>,
    pub proxy: EventProxy,
    pub parser: Processor,
    pub cols: u16,
    pub rows: u16,
    pub exited: bool,
    pub hint: Option<String>,
    hint_detector: Box<dyn FnMut(&str) -> String>,
    pub selection: Option<TermSelection>,
    pub selecting: bool,
    pub preedit: String,
    pub has_visible_output: bool,
    pub scroll_px: f32,
    pub hovered_link: Option<(Line, Column, Column, String)>,
    pub hovered_link_active: bool,
    hover_probe: Option<(i32, usize)>,
    shape_cache: Vec<RowShapedCache>,
    scratch: TerminalScratch,
}

#[derive(Default)]
struct RowShapedCache {
    fingerprint: Option<u64>,
    runs: Vec<CachedShapedRun>,
}

struct CachedShapedRun {
    start_col: usize,
    shaped: ShapedLine,
}

#[derive(Default)]
struct TerminalScratch {
    rects: Vec<LayoutRect>,
    block_rects: Vec<BlockElementRect>,
    decorations: Vec<DecorationQuad>,
    batched_runs: Vec<BatchedTextRun>,
}

impl TerminalSession {
    pub fn new(session_id: String, cols: u16, rows: u16) -> Self {
        let cols = cols.max(20);
        let rows = rows.max(4);
        let config = Config {
            scrolling_history: 2000,
            ..Default::default()
        };
        let dims = TermDims {
            cols: cols as usize,
            rows: rows as usize,
        };
        let proxy = EventProxy::new(
            Rgb {
                r: 240,
                g: 241,
                b: 244,
            },
            Rgb {
                r: 16,
                g: 16,
                b: 19,
            },
            Rgb {
                r: 56,
                g: 189,
                b: 248,
            },
        );
        let term = Term::new(config, &dims, proxy.clone());
        Self {
            session_id,
            term,
            proxy,
            parser: Processor::new(),
            cols,
            rows,
            exited: false,
            hint: None,
            hint_detector: Box::new(terminal_hint_detector()),
            selection: None,
            selecting: false,
            preedit: String::new(),
            has_visible_output: false,
            scroll_px: 0.0,
            hovered_link: None,
            hovered_link_active: false,
            hover_probe: None,
            shape_cache: Vec::new(),
            scratch: TerminalScratch::default(),
        }
    }

    pub fn clear_screen(&mut self) {
        self.term.clear_screen(ClearMode::All);
        self.term.clear_screen(ClearMode::Saved);
        self.selection = None;
        self.hovered_link = None;
        self.hovered_link_active = false;
        self.hover_probe = None;
        self.scroll_px = 0.0;
    }

    fn row_chars_with_cols(&self, line: Line) -> (Vec<char>, Vec<usize>) {
        let grid = self.term.grid();
        let cols = self.cols as usize;
        // INV-TERM-01: Clamp grid line within live [topmost_line, bottommost_line] bounds.
        let clamped_line = line.clamp(grid.topmost_line(), grid.bottommost_line());
        let row = &grid[clamped_line];
        let mut chars = Vec::with_capacity(cols);
        let mut char_cols = Vec::with_capacity(cols);
        for c in 0..cols {
            let cell = &row[Column(c)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let ch = if cell.c == '\0' { ' ' } else { cell.c };
            chars.push(ch);
            char_cols.push(c);
        }
        (chars, char_cols)
    }

    fn word_selection_at(&self, point: GridPoint) -> TermSelection {
        let grid = self.term.grid();
        let cols = self.cols as usize;
        let line = point.line.clamp(grid.topmost_line(), grid.bottommost_line());
        let row = &grid[line];
        let mut col_chars = vec![' '; cols];
        for c in 0..cols {
            let cell = &row[Column(c)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                col_chars[c] = if c > 0 { col_chars[c - 1] } else { ' ' };
            } else {
                col_chars[c] = if cell.c == '\0' { ' ' } else { cell.c };
            }
        }
        let target_col = point.column.0.min(cols.saturating_sub(1));
        let (start_c, mut end_c) = select_word_bounds_in_row(&col_chars, target_col);
        if end_c + 1 < cols
            && row[Column(end_c + 1)]
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            end_c += 1;
        }
        TermSelection {
            start: GridPoint::new(point.line, Column(start_c)),
            end: GridPoint::new(point.line, Column(end_c)),
        }
    }

    fn hyperlink_at_point(&self, point: GridPoint) -> Option<(Line, Column, Column, String)> {
        let grid = self.term.grid();
        let cols = self.cols as usize;
        if cols == 0 {
            return None;
        }
        let col = point.column.0.min(cols - 1);
        let line = point.line.clamp(grid.topmost_line(), grid.bottommost_line());
        let row = &grid[line];
        let mut check_col = col;
        if row[Column(check_col)]
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            && check_col > 0
        {
            check_col -= 1;
        }
        if let Some(hl) = row[Column(check_col)].hyperlink() {
            let uri = hl.uri().to_string();
            if !is_safe_hyperlink_url(&uri) {
                return None;
            }
            let mut start_c = check_col;
            while start_c > 0 {
                let prev = &row[Column(start_c - 1)];
                if prev.hyperlink().as_ref().map(|h| h.uri()) == Some(uri.as_str())
                    || prev
                        .flags
                        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    if prev.hyperlink().as_ref().map(|h| h.uri()) == Some(uri.as_str()) {
                        start_c -= 1;
                        continue;
                    }
                    if start_c >= 2
                        && row[Column(start_c - 2)]
                            .hyperlink()
                            .as_ref()
                            .map(|h| h.uri())
                            == Some(uri.as_str())
                    {
                        start_c -= 2;
                        continue;
                    }
                }
                break;
            }
            let mut end_c = check_col;
            while end_c + 1 < cols {
                let next = &row[Column(end_c + 1)];
                if next.hyperlink().as_ref().map(|h| h.uri()) == Some(uri.as_str())
                    || next
                        .flags
                        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    end_c += 1;
                } else {
                    break;
                }
            }
            return Some((point.line, Column(start_c), Column(end_c), uri));
        }

        let (chars, char_cols) = self.row_chars_with_cols(point.line);
        let char_idx = char_cols
            .iter()
            .position(|&c| c >= check_col)
            .unwrap_or_else(|| chars.len().saturating_sub(1));
        let row_text: String = chars.iter().collect();
        let (url, start_idx, end_idx) = find_url_at_col(&row_text, char_idx)?;
        let start_col = *char_cols.get(start_idx)?;
        let mut end_col = *char_cols.get(end_idx)?;
        if end_col + 1 < cols
            && row[Column(end_col + 1)]
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            end_col += 1;
        }
        Some((point.line, Column(start_col), Column(end_col), url))
    }

    pub fn feed(&mut self, bytes: &[u8]) -> (Option<String>, Vec<String>) {
        {
            let Self { parser, term, .. } = self;
            parser.advance(term, bytes);
        }
        let pty_writes = self.proxy.drain_writes();
        let mut found_hint = None;
        if !bytes.is_empty() {
            let text = String::from_utf8_lossy(bytes);
            let hint = (self.hint_detector)(&text);
            if !hint.is_empty() {
                self.hint = Some(hint.clone());
                found_hint = Some(hint);
            }
        }
        (found_hint, pty_writes)
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.term.resize(TermDims {
            cols: cols as usize,
            rows: rows as usize,
        });
        self.cols = cols;
        self.rows = rows;
        self.selection = None;
    }

    fn mode_flags(&self) -> TermMode {
        *self.term.mode()
    }

    pub fn copy_selection(&self) -> Option<String> {
        let sel = self.selection?;
        let grid = self.term.grid();
        let cols = grid.columns();
        if cols == 0 {
            return None;
        }
        let max_col = cols.saturating_sub(1);
        let (start, end) = if (sel.start.line.0, sel.start.column.0)
            <= (sel.end.line.0, sel.end.column.0)
        {
            (sel.start, sel.end)
        } else {
            (sel.end, sel.start)
        };
        let top = grid.topmost_line().0;
        let bottom = grid.bottommost_line().0;
        if end.line.0 < top || start.line.0 > bottom {
            return None;
        }
        let clamped_start = start.line.0.max(top);
        let clamped_end = end.line.0.min(bottom);
        let mut out = String::new();
        for line_idx in clamped_start..=clamped_end {
            let line = Line(line_idx);
            let row = &grid[line];
            let col_start = if line_idx == start.line.0 {
                start.column.0.min(max_col)
            } else {
                0
            };
            let col_end = if line_idx == end.line.0 {
                end.column.0.min(max_col)
            } else {
                max_col
            };
            let mut line_text = String::new();
            for c in col_start..=col_end {
                let cell = &row[Column(c)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                line_text.push(if cell.c == '\0' { ' ' } else { cell.c });
                if let Some(extra) = cell.zerowidth() {
                    for ch in extra {
                        line_text.push(*ch);
                    }
                }
            }
            out.push_str(line_text.trim_end());
            if line_idx != clamped_end {
                out.push('\n');
            }
        }
        Some(out)
    }
}

pub struct TerminalUi {
    pub sessions: HashMap<String, TerminalSession>,
    pub run_sessions: HashMap<i64, String>,
    pub dirty: bool,
    pub last_bounds: Option<Bounds<Pixels>>,
    pub cell_w: f32,
    pub line_h: f32,
    pub pad: f32,
}

impl TerminalUi {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            run_sessions: HashMap::new(),
            dirty: false,
            last_bounds: None,
            cell_w: 8.4,
            line_h: 18.0,
            pad: 10.0,
        }
    }

    pub fn estimate_dims(&self, font_size: f32) -> (u16, u16) {
        if let Some(bounds) = self.last_bounds {
            let cw = if self.cell_w > 1.0 {
                self.cell_w
            } else {
                font_size * 0.6
            };
            let lh = if self.line_h > 4.0 {
                self.line_h
            } else {
                (font_size * 1.26).ceil()
            };
            let avail_w = (bounds.size.width.as_f32() - self.pad * 2.0).max(40.0);
            let avail_h = (bounds.size.height.as_f32() - self.pad * 2.0).max(40.0);
            let cols = ((avail_w / cw).floor() as u16).max(20);
            let rows = ((avail_h / lh).floor() as u16).max(4);
            (cols, rows)
        } else {
            (80, 26)
        }
    }

    pub fn create_session(&mut self, session_id: &str, run_id: i64, cols: u16, rows: u16) {
        if let Some(old) = self.run_sessions.get(&run_id).cloned() {
            self.sessions.remove(&old);
        }
        self.sessions.insert(
            session_id.to_string(),
            TerminalSession::new(session_id.to_string(), cols, rows),
        );
        self.run_sessions.insert(run_id, session_id.to_string());
        self.dirty = true;
    }

    pub fn feed(&mut self, session_id: &str, bytes: &[u8]) -> (Option<String>, Vec<String>) {
        self.dirty = true;
        let Some(session) = self.sessions.get_mut(session_id) else {
            return (None, Vec::new());
        };
        if !bytes.is_empty() {
            session.has_visible_output = true;
        }
        session.feed(bytes)
    }

    pub fn mark_exited(&mut self, session_id: &str) {
        self.dirty = true;
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.exited = true;
            session.preedit.clear();
            let _ = session.feed(
                b"\r\n\x1b[2m[\xe8\xbf\x9b\xe7\xa8\x8b\xe5\xb7\xb2\xe9\x80\x80\xe5\x87\xba]\x1b[0m",
            );
        }
    }

    pub fn remove_run(&mut self, run_id: i64) {
        if let Some(sid) = self.run_sessions.remove(&run_id) {
            self.sessions.remove(&sid);
        }
        self.dirty = true;
    }

    pub fn session_for_run(&self, run_id: i64) -> Option<&TerminalSession> {
        let sid = self.run_sessions.get(&run_id)?;
        self.sessions.get(sid)
    }

    pub fn session_for_run_mut(&mut self, run_id: i64) -> Option<&mut TerminalSession> {
        let sid = self.run_sessions.get(&run_id)?.clone();
        self.sessions.get_mut(&sid)
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }
}

fn ansi_rgb_u8(index: u8) -> Rgb {
    let table: [[u8; 3]; 16] = [
        [30, 30, 30],
        [205, 49, 49],
        [13, 188, 121],
        [229, 229, 16],
        [36, 114, 200],
        [188, 63, 188],
        [17, 168, 205],
        [229, 229, 229],
        [102, 102, 102],
        [241, 76, 76],
        [35, 209, 139],
        [245, 245, 67],
        [59, 142, 234],
        [214, 112, 214],
        [41, 184, 219],
        [229, 229, 229],
    ];
    if index < 16 {
        let c = table[index as usize];
        return Rgb {
            r: c[0],
            g: c[1],
            b: c[2],
        };
    }
    if index < 232 {
        let v = index - 16;
        let r = v / 36;
        let g = (v % 36) / 6;
        let b = v % 6;
        let cv = |n: u8| -> u8 {
            if n == 0 {
                0
            } else {
                55 + n * 40
            }
        };
        return Rgb {
            r: cv(r),
            g: cv(g),
            b: cv(b),
        };
    }
    let level = index - 232;
    let v = 8 + level * 10;
    Rgb { r: v, g: v, b: v }
}

fn ansi_rgb(index: u8) -> Rgba {
    rgb_to_rgba(ansi_rgb_u8(index))
}

fn rgb_to_rgba(rgb: Rgb) -> Rgba {
    Rgba {
        r: rgb.r as f32 / 255.0,
        g: rgb.g as f32 / 255.0,
        b: rgb.b as f32 / 255.0,
        a: 1.0,
    }
}

#[derive(Clone, Copy)]
struct TermColors {
    fg: Rgba,
    bg: Rgba,
    cursor: Rgba,
    selection: Rgba,
    fg_u8: Rgb,
    bg_u8: Rgb,
    cursor_u8: Rgb,
}

fn term_colors(is_light: bool) -> TermColors {
    if is_light {
        TermColors {
            fg: gpui::rgb(0x111318),
            bg: gpui::rgb(0xffffff),
            cursor: gpui::rgb(0x0284c7),
            selection: Rgba {
                r: 2.0 / 255.0,
                g: 132.0 / 255.0,
                b: 199.0 / 255.0,
                a: 0.2,
            },
            fg_u8: Rgb {
                r: 0x11,
                g: 0x13,
                b: 0x18,
            },
            bg_u8: Rgb {
                r: 0xff,
                g: 0xff,
                b: 0xff,
            },
            cursor_u8: Rgb {
                r: 0x02,
                g: 0x84,
                b: 0xc7,
            },
        }
    } else {
        TermColors {
            fg: gpui::rgb(0xf0f1f4),
            bg: gpui::rgb(0x101013),
            cursor: gpui::rgb(0x38bdf8),
            selection: Rgba {
                r: 56.0 / 255.0,
                g: 189.0 / 255.0,
                b: 248.0 / 255.0,
                a: 0.24,
            },
            fg_u8: Rgb {
                r: 0xf0,
                g: 0xf1,
                b: 0xf4,
            },
            bg_u8: Rgb {
                r: 0x10,
                g: 0x10,
                b: 0x13,
            },
            cursor_u8: Rgb {
                r: 0x38,
                g: 0xbd,
                b: 0xf8,
            },
        }
    }
}

fn resolve_color(
    color: Color,
    colors: &TermColors,
    term_colors_table: &alacritty_terminal::term::color::Colors,
    is_fg: bool,
) -> Rgba {
    match color {
        Color::Spec(rgb) => rgb_to_rgba(rgb),
        Color::Indexed(idx) => {
            if (idx as usize) < 256 {
                if let Some(over) = term_colors_table[idx as usize] {
                    return rgb_to_rgba(over);
                }
            }
            ansi_rgb(idx)
        }
        Color::Named(named) => {
            if let Some(over) = term_colors_table[named] {
                return rgb_to_rgba(over);
            }
            match named {
                NamedColor::Foreground | NamedColor::BrightForeground => {
                    if is_fg {
                        colors.fg
                    } else {
                        colors.bg
                    }
                }
                NamedColor::Background => colors.bg,
                NamedColor::Cursor => colors.cursor,
                NamedColor::Black => ansi_rgb(0),
                NamedColor::Red => ansi_rgb(1),
                NamedColor::Green => ansi_rgb(2),
                NamedColor::Yellow => ansi_rgb(3),
                NamedColor::Blue => ansi_rgb(4),
                NamedColor::Magenta => ansi_rgb(5),
                NamedColor::Cyan => ansi_rgb(6),
                NamedColor::White => ansi_rgb(7),
                NamedColor::BrightBlack => ansi_rgb(8),
                NamedColor::BrightRed => ansi_rgb(9),
                NamedColor::BrightGreen => ansi_rgb(10),
                NamedColor::BrightYellow => ansi_rgb(11),
                NamedColor::BrightBlue => ansi_rgb(12),
                NamedColor::BrightMagenta => ansi_rgb(13),
                NamedColor::BrightCyan => ansi_rgb(14),
                NamedColor::BrightWhite => ansi_rgb(15),
                NamedColor::DimBlack => dim(ansi_rgb(0)),
                NamedColor::DimRed => dim(ansi_rgb(1)),
                NamedColor::DimGreen => dim(ansi_rgb(2)),
                NamedColor::DimYellow => dim(ansi_rgb(3)),
                NamedColor::DimBlue => dim(ansi_rgb(4)),
                NamedColor::DimMagenta => dim(ansi_rgb(5)),
                NamedColor::DimCyan => dim(ansi_rgb(6)),
                NamedColor::DimWhite => dim(ansi_rgb(7)),
                _ => {
                    if is_fg {
                        colors.fg
                    } else {
                        colors.bg
                    }
                }
            }
        }
    }
}

fn dim(c: Rgba) -> Rgba {
    Rgba {
        r: c.r * 0.65,
        g: c.g * 0.65,
        b: c.b * 0.65,
        a: c.a,
    }
}

fn blend(a: Rgba, b: Rgba) -> Rgba {
    let alpha = b.a + a.a * (1.0 - b.a);
    if alpha <= 0.0001 {
        return transparent_black_rgba();
    }
    Rgba {
        r: (b.r * b.a + a.r * a.a * (1.0 - b.a)) / alpha,
        g: (b.g * b.a + a.g * a.a * (1.0 - b.a)) / alpha,
        b: (b.b * b.a + a.b * a.a * (1.0 - b.a)) / alpha,
        a: alpha,
    }
}

fn transparent_black_rgba() -> Rgba {
    Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    }
}

fn grid_pos_in_selection(sel: &TermSelection, point: GridPoint) -> bool {
    let (start, end) = if (sel.start.line.0, sel.start.column.0)
        <= (sel.end.line.0, sel.end.column.0)
    {
        (sel.start, sel.end)
    } else {
        (sel.end, sel.start)
    };
    let p = (point.line.0, point.column.0);
    p >= (start.line.0, start.column.0) && p <= (end.line.0, end.column.0)
}

// ---------- Zed-style Layout Primitives ----------

const BLOCK_SUBCELL_COLUMNS: i32 = 8;
const BLOCK_SUBCELL_LINES: i32 = 24;

#[derive(Clone, Debug)]
struct LayoutRect {
    row: i32,
    start_col: i32,
    num_cells: usize,
    color: Rgba,
}

#[derive(Clone, Debug)]
struct BlockElementRect {
    sub_line: i32,
    sub_col: i32,
    num_cols: usize,
    num_lines: usize,
    color: Rgba,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DecorationKind {
    Underline,
    Strikeout,
}

#[derive(Clone, Copy)]
struct DecorationQuad {
    row: i32,
    col: usize,
    cells: usize,
    kind: DecorationKind,
    color: Rgba,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchedTextRun {
    pub row: i32,
    pub start_col: usize,
    pub cell_count: usize,
    pub wide: bool,
    pub text: String,
    pub fg: Rgba,
    pub bold: bool,
    pub italic: bool,
}

impl BatchedTextRun {
    fn can_append(
        &self,
        row: i32,
        col: usize,
        wide: bool,
        fg: Rgba,
        bold: bool,
        italic: bool,
    ) -> bool {
        !self.wide
            && !wide
            && self.row == row
            && self.start_col + self.cell_count == col
            && self.fg == fg
            && self.bold == bold
            && self.italic == italic
    }

    fn to_text_run(&self) -> TextRun {
        TextRun {
            len: self.text.len(),
            font: gpui::Font {
                family: "Menlo".into(),
                weight: if self.bold {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                },
                style: if self.italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                ..Default::default()
            },
            color: self.fg.into(),
            ..Default::default()
        }
    }
}

fn block_char_to_rect(ch: char) -> Option<(i32, i32, i32, i32)> {
    let cp = ch as u32;
    Some(match cp {
        0x2580 => (0, 0, 8, 12),
        0x2581..=0x2588 => {
            let eighths = (cp - 0x2580) as i32;
            (0, 24 - eighths * 3, 8, eighths * 3)
        }
        0x2589..=0x258F => (0, 0, (0x2590 - cp) as i32, 24),
        0x2590 => (4, 0, 4, 24),
        0x2594 => (0, 0, 8, 3),
        0x2595 => (7, 0, 1, 24),
        _ => return None,
    })
}

fn quadrant_char_to_filled_bits(ch: char) -> Option<u8> {
    Some(match ch {
        '▘' => 0b0001,
        '▝' => 0b0010,
        '▖' => 0b0100,
        '▗' => 0b1000,
        '▚' => 0b1001,
        '▞' => 0b0110,
        '▛' => 0b0111,
        '▜' => 0b1011,
        '▙' => 0b1101,
        '▟' => 0b1110,
        _ => return None,
    })
}

fn shade_char_to_opacity(ch: char) -> Option<f32> {
    match ch {
        '░' => Some(0.25),
        '▒' => Some(0.5),
        '▓' => Some(0.75),
        _ => None,
    }
}

fn collect_block_element(
    row: i32,
    col: i32,
    ch: char,
    color: Rgba,
    out: &mut Vec<BlockElementRect>,
) -> bool {
    if let Some((sc, sl, nc, nl)) = block_char_to_rect(ch) {
        out.push(BlockElementRect {
            sub_line: row * BLOCK_SUBCELL_LINES + sl,
            sub_col: col * BLOCK_SUBCELL_COLUMNS + sc,
            num_cols: nc as usize,
            num_lines: nl as usize,
            color,
        });
        return true;
    }
    if let Some(bits) = quadrant_char_to_filled_bits(ch) {
        for qr in 0..2 {
            for qc in 0..2 {
                if bits & (1 << (qr * 2 + qc)) != 0 {
                    out.push(BlockElementRect {
                        sub_line: row * BLOCK_SUBCELL_LINES + qr * 12,
                        sub_col: col * BLOCK_SUBCELL_COLUMNS + qc * 4,
                        num_cols: 4,
                        num_lines: 12,
                        color,
                    });
                }
            }
        }
        return true;
    }
    if let Some(opacity) = shade_char_to_opacity(ch) {
        out.push(BlockElementRect {
            sub_line: row * BLOCK_SUBCELL_LINES,
            sub_col: col * BLOCK_SUBCELL_COLUMNS,
            num_cols: 8,
            num_lines: 24,
            color: Rgba {
                a: color.a * opacity,
                ..color
            },
        });
        return true;
    }
    false
}

/// Pure helper that converts a row of terminal cells into batched text runs (tested directly).
#[inline]
fn hash_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x100_0000_01b3);
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn mix_cell_hash(
    hash: &mut u64,
    col: usize,
    ch: char,
    flags: Flags,
    fg: Rgba,
    bold: bool,
    italic: bool,
    zerowidth: Option<&[char]>,
) {
    hash_mix(hash, col as u64);
    hash_mix(hash, ch as u64);
    hash_mix(hash, flags.bits() as u64);
    hash_mix(
        hash,
        ((fg.r.to_bits() as u64) << 32) | fg.g.to_bits() as u64,
    );
    hash_mix(
        hash,
        ((fg.b.to_bits() as u64) << 32) | fg.a.to_bits() as u64,
    );
    hash_mix(hash, bold as u64 | ((italic as u64) << 1));
    if let Some(zw) = zerowidth {
        hash_mix(hash, zw.len() as u64);
        for &zc in zw {
            hash_mix(hash, zc as u64);
        }
    }
}

pub type TerminalRowCell<'a> = (usize, char, Option<&'a [char]>, Flags, Rgba, bool, bool);

pub fn batch_row_cells(
    row_idx: i32,
    cells: &[TerminalRowCell<'_>],
    batched_runs: &mut Vec<BatchedTextRun>,
) {
    let mut current: Option<BatchedTextRun> = None;
    let mut prev_had_extras = false;
    for &(col, ch, zerowidth, flags, fg, bold, italic) in cells {
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        if ch == ' ' && prev_had_extras {
            prev_had_extras = false;
            continue;
        }
        let has_extras = matches!(zerowidth, Some(zw) if !zw.is_empty());
        prev_had_extras = has_extras;
        if (ch == ' ' || ch == '\0')
            && !has_extras
            && !flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
        {
            continue;
        }
        let wide = flags.contains(Flags::WIDE_CHAR);
        let ch = if ch == '\0' { ' ' } else { ch };
        if let Some(batch) = current.as_mut() {
            if batch.can_append(row_idx, col, wide, fg, bold, italic) {
                batch.text.push(ch);
                if let Some(zw) = zerowidth {
                    for &zc in zw {
                        batch.text.push(zc);
                    }
                }
                batch.cell_count += 1;
                continue;
            }
        }
        if let Some(prev) = current.take() {
            batched_runs.push(prev);
        }
        let mut text = String::with_capacity(if wide { 8 } else { 32 });
        text.push(ch);
        if let Some(zw) = zerowidth {
            for &zc in zw {
                text.push(zc);
            }
        }
        current = Some(BatchedTextRun {
            row: row_idx,
            start_col: col,
            cell_count: if wide { 2 } else { 1 },
            wide,
            text,
            fg,
            bold,
            italic,
        });
    }
    if let Some(prev) = current.take() {
        batched_runs.push(prev);
    }
}

// ---------- Zed-style Scroll & Mouse Helpers ----------

pub fn determine_scroll_lines(
    scroll_px: &mut f32,
    touch_phase: TouchPhase,
    delta: ScrollDelta,
    line_h: f32,
    viewport_h: f32,
) -> Option<i32> {
    let line_h = line_h.max(4.0);
    let viewport_h = viewport_h.max(line_h);
    match touch_phase {
        TouchPhase::Started => {
            *scroll_px = 0.0;
            let raw = delta.pixel_delta(px(line_h)).y.as_f32();
            if raw.abs() > f32::EPSILON {
                *scroll_px += raw;
                let lines = (*scroll_px / line_h) as i32;
                *scroll_px %= viewport_h;
                Some(lines)
            } else {
                None
            }
        }
        TouchPhase::Moved => {
            let old_offset = (*scroll_px / line_h) as i32;
            *scroll_px += delta.pixel_delta(px(line_h)).y.as_f32();
            let new_offset = (*scroll_px / line_h) as i32;
            *scroll_px %= viewport_h;
            Some(new_offset - old_offset)
        }
        TouchPhase::Ended | TouchPhase::Cancelled => None,
    }
}

/// Kani-verified (`proof_inv_term_01_and_02`): bounded allocation preventing OOM on `i32::MIN`.
pub fn alt_scroll_bytes(scroll_lines: i32) -> Vec<u8> {
    let cmd = if scroll_lines > 0 { b'A' } else { b'B' };
    let count = scroll_lines.saturating_abs().min(256) as usize;
    let mut out = Vec::with_capacity(count * 3);
    for _ in 0..count {
        out.push(0x1b);
        out.push(b'O');
        out.push(cmd);
    }
    out
}

pub fn encode_mouse_report(
    col: usize,
    row: i32,
    button_code: u8,
    pressed: bool,
    modifiers: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    if row < 0 {
        return None;
    }
    let mut mods = 0u8;
    if modifiers.shift {
        mods += 4;
    }
    if modifiers.alt {
        mods += 8;
    }
    if modifiers.control {
        mods += 16;
    }
    let cb = button_code.checked_add(mods)?;
    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if pressed { 'M' } else { 'm' };
        let c1 = col.checked_add(1)?;
        let r1 = (row as usize).checked_add(1)?;
        Some(format!("\x1b[<{cb};{c1};{r1}{suffix}").into_bytes())
    } else {
        let utf8 = mode.contains(TermMode::UTF8_MOUSE);
        let max_pt = if utf8 { 2015 } else { 223 };
        if row >= max_pt || col >= max_pt as usize {
            return None;
        }
        let code = if pressed { cb } else { 3u8.checked_add(mods)? };
        let b_code = 32u8.checked_add(code)?;
        let mut msg = vec![0x1b, b'[', b'M', b_code];
        let push_coord = |msg: &mut Vec<u8>, pos: usize| {
            let p = 32 + 1 + pos;
            if utf8 && pos >= 95 {
                msg.push((0xC0 + p / 64) as u8);
                msg.push((0x80 + (p & 63)) as u8);
            } else {
                msg.push(p as u8);
            }
        };
        push_coord(&mut msg, col);
        push_coord(&mut msg, row as usize);
        Some(msg)
    }
}

pub fn shell_escape_path(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    if raw.is_empty() {
        return "''".to_string();
    }
    if raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~' | ':' | '@'))
    {
        return raw.into_owned();
    }
    let escaped = raw.replace('\'', "'\\''");
    format!("'{escaped}'")
}

pub fn is_terminal_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':' | '~')
}

pub fn select_word_bounds_in_row(chars: &[char], col: usize) -> (usize, usize) {
    if chars.is_empty() {
        return (0, 0);
    }
    let idx = col.min(chars.len() - 1);
    let anchor = chars[idx];
    if anchor.is_whitespace() || anchor == '\0' {
        let mut start = idx;
        while start > 0 && (chars[start - 1].is_whitespace() || chars[start - 1] == '\0') {
            start -= 1;
        }
        let mut end = idx;
        while end + 1 < chars.len() && (chars[end + 1].is_whitespace() || chars[end + 1] == '\0') {
            end += 1;
        }
        return (start, end);
    }
    if is_terminal_word_char(anchor) {
        let mut start = idx;
        while start > 0 && is_terminal_word_char(chars[start - 1]) {
            start -= 1;
        }
        let mut end = idx;
        while end + 1 < chars.len() && is_terminal_word_char(chars[end + 1]) {
            end += 1;
        }
        return (start, end);
    }
    (idx, idx)
}

/// Returns true only for safe HTTP(S) URLs opened via the OS URL handler.
pub fn is_safe_hyperlink_url(url: &str) -> bool {
    url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || url.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://"))
}

/// Strips escape/C1 CSI and unsafe C0 control characters so pasted text cannot
/// break out of bracketed-paste mode (e.g. embedded `\x1b[201~`).
pub fn sanitize_bracketed_paste(text: &str) -> String {
    text.chars()
        .filter(|&ch| {
            ch != '\x1b'
                && ch != '\u{9b}'
                && (!ch.is_ascii_control() || matches!(ch, '\t' | '\n' | '\r'))
        })
        .collect()
}

pub fn find_url_at_col(row_text: &str, col: usize) -> Option<(String, usize, usize)> {
    if col >= row_text.chars().count() {
        return None;
    }
    let mut cursor = row_text;
    let mut start_char = 0usize;
    while !cursor.is_empty() {
        let prefix_len = if cursor.starts_with("https://") {
            8
        } else if cursor.starts_with("http://") {
            7
        } else {
            0
        };
        if prefix_len > 0 {
            let mut end_char = start_char;
            let mut end_byte = 0usize;
            for (off, ch) in cursor.char_indices() {
                if ch.is_whitespace() || ch.is_control() {
                    break;
                }
                end_char += 1;
                end_byte = off + ch.len_utf8();
            }
            let mut trimmed_byte = end_byte;
            while end_char > start_char {
                let Some(last) = cursor[..trimmed_byte].chars().next_back() else {
                    break;
                };
                if matches!(
                    last,
                    '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ')' | ']' | '}' | '>'
                ) {
                    trimmed_byte -= last.len_utf8();
                    end_char -= 1;
                } else {
                    break;
                }
            }
            let min_prefix = prefix_len;
            if end_char > start_char + min_prefix {
                let end_inclusive = end_char - 1;
                if col >= start_char && col <= end_inclusive {
                    return Some((
                        cursor[..trimmed_byte].to_string(),
                        start_char,
                        end_inclusive,
                    ));
                }
            }
            let skip_chars = end_char.max(start_char + 1) - start_char;
            let skip_byte = cursor
                .char_indices()
                .nth(skip_chars)
                .map(|(off, _)| off)
                .unwrap_or(cursor.len());
            cursor = &cursor[skip_byte..];
            start_char += skip_chars;
        } else {
            let Some(ch) = cursor.chars().next() else {
                break;
            };
            cursor = &cursor[ch.len_utf8()..];
            start_char += 1;
        }
    }
    None
}

pub fn encode_scroll_report(
    col: usize,
    row: i32,
    scroll_lines: i32,
    modifiers: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) || scroll_lines == 0 {
        return None;
    }
    let button_code = if scroll_lines > 0 { 64 } else { 65 };
    let report = encode_mouse_report(col, row, button_code, true, modifiers, mode)?;
    let count = scroll_lines.unsigned_abs() as usize;
    let mut out = Vec::with_capacity(report.len() * count);
    for _ in 0..count {
        out.extend_from_slice(&report);
    }
    Some(out)
}

#[derive(Clone, Copy)]
pub struct TerminalCanvasParams {
    run_id: i64,
    font_size: f32,
    is_light: bool,
    colors: TermColors,
}

impl TerminalCanvasParams {
    pub fn new() -> Self {
        Self {
            run_id: 0,
            font_size: 14.0,
            is_light: false,
            colors: term_colors(false),
        }
    }

    pub fn update(&mut self, run_id: i64, font_size: f32, is_light: bool) -> bool {
        let changed = self.run_id != run_id
            || self.font_size.to_bits() != font_size.to_bits()
            || self.is_light != is_light;
        if changed {
            self.run_id = run_id;
            self.font_size = font_size;
            self.is_light = is_light;
            self.colors = term_colors(is_light);
        }
        changed
    }
}

pub struct TerminalCanvasView {
    params: Rc<RefCell<TerminalCanvasParams>>,
    focus_handle: FocusHandle,
    ui: Rc<RefCell<TerminalUi>>,
    bridge: Bridge,
    app_entity: WeakEntity<AppState>,
}

impl TerminalCanvasView {
    pub fn new(
        params: Rc<RefCell<TerminalCanvasParams>>,
        focus_handle: FocusHandle,
        ui: Rc<RefCell<TerminalUi>>,
        bridge: Bridge,
        app_entity: WeakEntity<AppState>,
    ) -> Self {
        Self {
            params,
            focus_handle,
            ui,
            bridge,
            app_entity,
        }
    }
}

impl Render for TerminalCanvasView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let params = *self.params.borrow();
        let run_id = params.run_id;
        let font_size = params.font_size;
        let colors = params.colors;
        let focus_handle = self.focus_handle.clone();
        let ui = self.ui.clone();
        let bridge = self.bridge.clone();
        let app_entity = self.app_entity.clone();
        terminal_canvas_element(
            run_id,
            font_size,
            colors,
            focus_handle,
            ui,
            bridge,
            app_entity,
        )
    }
}

fn terminal_canvas_element(
    run_id: i64,
    font_size: f32,
    colors: TermColors,
    focus_handle: FocusHandle,
    ui: Rc<RefCell<TerminalUi>>,
    bridge: Bridge,
    app_entity: WeakEntity<AppState>,
) -> impl IntoElement {
    canvas(
        move |_bounds, _window, _cx| {},
        move |bounds, _, window, cx| {
            if let Some(entity) = app_entity.upgrade() {
                window.handle_input(
                    &focus_handle,
                    ElementInputHandler::new(bounds, entity),
                    cx,
                );
            }

            // Paint terminal background.
            window.paint_quad(fill(bounds, colors.bg));

            // Measure real monospace cell advance from the font system (like Zed).
            let base_font = gpui::Font {
                family: "Menlo".into(),
                ..Default::default()
            };
            let font_id = window.text_system().resolve_font(&base_font);
            let cell_w = window
                .text_system()
                .advance(font_id, px(font_size), 'm')
                .map(|s| s.width.as_f32())
                .unwrap_or(font_size * 0.6)
                .max(4.0);
            let line_h = (font_size * 1.26).ceil();
            let pad = 10.0_f32;
            let avail_w = (bounds.size.width.as_f32() - pad * 2.0).max(40.0);
            let avail_h = (bounds.size.height.as_f32() - pad * 2.0).max(40.0);
            let cols = ((avail_w / cell_w).floor() as u16).max(20);
            let rows = ((avail_h / line_h).floor() as u16).max(4);

            let mut ui_mut = ui.borrow_mut();
            ui_mut.dirty = false;
            ui_mut.last_bounds = Some(bounds);
            ui_mut.cell_w = cell_w;
            ui_mut.line_h = line_h;
            ui_mut.pad = pad;
            let sid_for_run = ui_mut.run_sessions.get(&run_id).cloned().unwrap_or_default();
            let ui_ref = &mut *ui_mut;
            if let Some(session) = ui_ref.sessions.get_mut(sid_for_run.as_str()) {
                session
                    .proxy
                    .set_colors(colors.fg_u8, colors.bg_u8, colors.cursor_u8);
                if cols != session.cols || rows != session.rows {
                    session.resize(cols, rows);
                    let sid = session.session_id.clone();
                    bridge.pty_resize(sid, cols, rows);
                    window.refresh();
                }

                let mut shape_cache = std::mem::take(&mut session.shape_cache);
                let TerminalScratch {
                    mut rects,
                    mut block_rects,
                    mut decorations,
                    mut batched_runs,
                } = std::mem::take(&mut session.scratch);

                let term = &session.term;
                let grid = term.grid();
                let display_offset = grid.display_offset() as i32;
                let history_size = grid.history_size();
                let colors_table = term.colors();
                let mode = *term.mode();
                let cursor = term.renderable_content().cursor;
                let cursor_shape = cursor.shape;
                let cursor_point = cursor.point;
                let selection = session.selection;
                let hovered_link = if session.hovered_link_active {
                    session.hovered_link.clone()
                } else {
                    None
                };
                let preedit = session.preedit.clone();
                let rows_n = session.rows as usize;
                let cols_n = session.cols as usize;

                let origin_x = bounds.origin.x.as_f32() + pad;
                let origin_y = bounds.origin.y.as_f32() + pad;

                rects.clear();
                block_rects.clear();
                decorations.clear();
                batched_runs.clear();
                shape_cache.truncate(rows_n);
                shape_cache.resize_with(rows_n, RowShapedCache::default);
                let geom_seed = ((font_size.to_bits() as u64) << 32)
                    ^ (cell_w.to_bits() as u64)
                    ^ ((cols_n as u64) << 16)
                    ^ (rows_n as u64);
                let mut row_cells: Vec<TerminalRowCell<'_>> =
                    Vec::with_capacity(cols_n);

                for (r, row_cache) in shape_cache.iter_mut().enumerate().take(rows_n) {
                    let line = Line(r as i32 - display_offset);
                    let row = &grid[line];
                    row_cells.clear();
                    let mut current_rect: Option<LayoutRect> = None;
                    let mut row_hash = 0xcbf2_9ce4_8422_2325u64 ^ geom_seed;

                    for c in 0..cols_n {
                        let cell: &Cell = &row[Column(c)];
                        let flags = cell.flags;
                        let mut fg = resolve_color(cell.fg, &colors, colors_table, true);
                        let mut bg = resolve_color(cell.bg, &colors, colors_table, false);
                        if flags.contains(Flags::INVERSE) {
                            std::mem::swap(&mut fg, &mut bg);
                        }
                        if flags.contains(Flags::DIM) {
                            fg = dim(fg);
                        }
                        if flags.contains(Flags::HIDDEN) {
                            fg = bg;
                        }
                        let grid_point = GridPoint::new(line, Column(c));
                        let is_selected = selection
                            .map(|sel| grid_pos_in_selection(&sel, grid_point))
                            .unwrap_or(false);
                        let bg_final = if is_selected {
                            blend(bg, colors.selection)
                        } else {
                            bg
                        };

                        if bg_final != colors.bg {
                            let col_i = c as i32;
                            if let Some(rect) = current_rect.as_mut() {
                                if rect.color == bg_final
                                    && rect.start_col + rect.num_cells as i32 == col_i
                                {
                                    rect.num_cells += 1;
                                } else {
                                    rects.push(current_rect.take().unwrap());
                                    current_rect = Some(LayoutRect {
                                        row: r as i32,
                                        start_col: col_i,
                                        num_cells: 1,
                                        color: bg_final,
                                    });
                                }
                            } else {
                                current_rect = Some(LayoutRect {
                                    row: r as i32,
                                    start_col: col_i,
                                    num_cells: 1,
                                    color: bg_final,
                                });
                            }
                        } else if let Some(rect) = current_rect.take() {
                            rects.push(rect);
                        }

                        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                        {
                            continue;
                        }

                        let ch = if cell.c == '\0' || flags.contains(Flags::HIDDEN) {
                            ' '
                        } else {
                            cell.c
                        };

                        if flags.intersects(Flags::ALL_UNDERLINES) {
                            decorations.push(DecorationQuad {
                                row: r as i32,
                                col: c,
                                cells: if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 },
                                kind: DecorationKind::Underline,
                                color: fg,
                            });
                        }
                        if flags.contains(Flags::STRIKEOUT) {
                            decorations.push(DecorationQuad {
                                row: r as i32,
                                col: c,
                                cells: if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 },
                                kind: DecorationKind::Strikeout,
                                color: fg,
                            });
                        }

                        if !flags.contains(Flags::HIDDEN)
                            && collect_block_element(r as i32, c as i32, ch, fg, &mut block_rects)
                        {
                            continue;
                        }

                        let bold = flags.intersects(Flags::BOLD | Flags::BOLD_ITALIC);
                        let italic = flags.intersects(Flags::ITALIC | Flags::BOLD_ITALIC);
                        mix_cell_hash(
                            &mut row_hash,
                            c,
                            ch,
                            flags,
                            fg,
                            bold,
                            italic,
                            cell.zerowidth(),
                        );
                        row_cells.push((c, ch, cell.zerowidth(), flags, fg, bold, italic));
                    }

                    if let Some(rect) = current_rect.take() {
                        rects.push(rect);
                    }
                    if row_cache.fingerprint != Some(row_hash) {
                        batched_runs.clear();
                        batch_row_cells(r as i32, &row_cells, &mut batched_runs);
                        let mut runs = Vec::with_capacity(batched_runs.len());
                        for batch in &batched_runs {
                            let run = batch.to_text_run();
                            let force_w = if batch.wide { None } else { Some(px(cell_w)) };
                            let shaped = window.text_system().shape_line(
                                SharedString::from(batch.text.clone()),
                                px(font_size),
                                std::slice::from_ref(&run),
                                force_w,
                            );
                            runs.push(CachedShapedRun {
                                start_col: batch.start_col,
                                shaped,
                            });
                        }
                        *row_cache = RowShapedCache {
                            fingerprint: Some(row_hash),
                            runs,
                        };
                    }
                }

                // 1. Paint non-default background rectangles.
                for rect in &rects {
                    let rx = (origin_x + rect.start_col as f32 * cell_w).floor();
                    let ry = origin_y + rect.row as f32 * line_h;
                    let rw = (rect.num_cells as f32 * cell_w).ceil();
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(px(rx), px(ry)),
                            size: size(px(rw), px(line_h + 0.02)),
                        },
                        rect.color,
                    ));
                }

                // 2. Paint subcell block element quads.
                let sub_w = cell_w / BLOCK_SUBCELL_COLUMNS as f32;
                let sub_h = line_h / BLOCK_SUBCELL_LINES as f32;
                for br in &block_rects {
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(
                                px(origin_x + br.sub_col as f32 * sub_w),
                                px(origin_y + br.sub_line as f32 * sub_h),
                            ),
                            size: size(
                                px(sub_w * br.num_cols as f32 + 0.02),
                                px(sub_h * br.num_lines as f32 + 0.02),
                            ),
                        },
                        br.color,
                    ));
                }

                // 3. Paint cached, column-aligned batched text runs.
                for (r, row_cache) in shape_cache.iter().enumerate() {
                    for cached in &row_cache.runs {
                        let pos = point(
                            px(origin_x + cached.start_col as f32 * cell_w),
                            px(origin_y + r as f32 * line_h),
                        );
                        let _ = cached.shaped.paint(
                            pos,
                            px(line_h),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }

                // 4. Paint underlines and strikeouts (plus Cmd-hover hyperlink highlight).
                if let Some((link_line, start_c, end_c, _)) = hovered_link {
                    let display_line = link_line.0 + display_offset;
                    if display_line >= 0 && (display_line as usize) < rows_n {
                        let cells = end_c.0.saturating_sub(start_c.0) + 1;
                        decorations.push(DecorationQuad {
                            row: display_line,
                            col: start_c.0,
                            cells,
                            kind: DecorationKind::Underline,
                            color: colors.cursor,
                        });
                    }
                }
                for dec in &decorations {
                    let bx = origin_x + dec.col as f32 * cell_w;
                    let by = origin_y + dec.row as f32 * line_h;
                    let bw = dec.cells as f32 * cell_w + 0.02;
                    let (dy, dh) = match dec.kind {
                        DecorationKind::Underline => (line_h - 2.0, 1.5),
                        DecorationKind::Strikeout => (line_h * 0.5, 1.0),
                    };
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(px(bx), px(by + dy)),
                            size: size(px(bw), px(dh)),
                        },
                        dec.color,
                    ));
                }

                // 5. Paint cursor (wide-char aware).
                if mode.contains(TermMode::SHOW_CURSOR) && cursor_shape != CursorShape::Hidden {
                    let display_line = cursor_point.line.0 + display_offset;
                    if display_line >= 0 && (display_line as usize) < rows_n {
                        let cursor_wide = cursor_point.column.0 < cols_n
                            && grid[cursor_point.line][cursor_point.column]
                                .flags
                                .contains(Flags::WIDE_CHAR);
                        let cursor_w = if cursor_wide { cell_w * 2.0 } else { cell_w };
                        let cx_pos = origin_x + cursor_point.column.0 as f32 * cell_w;
                        let cy_pos = origin_y + display_line as f32 * line_h;
                        let focused = focus_handle.is_focused(window);
                        let cursor_color = if focused {
                            colors.cursor
                        } else {
                            Rgba {
                                a: 0.55,
                                ..colors.cursor
                            }
                        };
                        match cursor_shape {
                            CursorShape::Beam => {
                                window.paint_quad(fill(
                                    Bounds {
                                        origin: point(px(cx_pos), px(cy_pos)),
                                        size: size(px(2.0), px(line_h)),
                                    },
                                    cursor_color,
                                ));
                            }
                            CursorShape::Underline => {
                                window.paint_quad(fill(
                                    Bounds {
                                        origin: point(px(cx_pos), px(cy_pos + line_h - 2.0)),
                                        size: size(px(cursor_w), px(2.0)),
                                    },
                                    cursor_color,
                                ));
                            }
                            _ => {
                                let block = Rgba {
                                    a: 0.55,
                                    ..cursor_color
                                };
                                window.paint_quad(quad(
                                    Bounds {
                                        origin: point(px(cx_pos), px(cy_pos)),
                                        size: size(px(cursor_w), px(line_h)),
                                    },
                                    px(0.0),
                                    block,
                                    px(0.0),
                                    crate::theme::clear(),
                                    BorderStyle::Solid,
                                ));
                            }
                        }
                    }
                }

                // 6. Paint IME preedit overlay WITH opaque background cover (like Zed).
                if !preedit.is_empty() {
                    let display_line = cursor_point.line.0 + display_offset;
                    if display_line >= 0 && (display_line as usize) < rows_n {
                        let px_pos = origin_x + cursor_point.column.0 as f32 * cell_w;
                        let py_pos = origin_y + display_line as f32 * line_h;
                        let shaped = window.text_system().shape_line(
                            SharedString::from(preedit.clone()),
                            px(font_size),
                            &[TextRun {
                                len: preedit.len(),
                                font: gpui::Font {
                                    family: ".SystemUIFont".into(),
                                    ..Default::default()
                                },
                                color: colors.fg.into(),
                                underline: Some(gpui::UnderlineStyle {
                                    color: Some(colors.cursor.into()),
                                    thickness: px(1.0),
                                    wavy: false,
                                }),
                                ..Default::default()
                            }],
                            None,
                        );
                        let cover_w = shaped.width.as_f32().max(cell_w);
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(px(px_pos), px(py_pos)),
                                size: size(px(cover_w), px(line_h)),
                            },
                            colors.bg,
                        ));
                        let _ = shaped.paint(
                            point(px(px_pos), px(py_pos)),
                            px(line_h),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }

                // 7. Paint scrollback indicator thumb when scrolled up into history.
                if history_size > 0 && display_offset > 0 {
                    let total_lines = (rows_n + history_size) as f32;
                    let track_h = (bounds.size.height.as_f32() - 12.0).max(20.0);
                    let thumb_h = ((rows_n as f32 / total_lines) * track_h).clamp(18.0, track_h);
                    let scroll_frac =
                        1.0 - (display_offset as f32 / history_size as f32).clamp(0.0, 1.0);
                    let thumb_y = bounds.origin.y.as_f32()
                        + 6.0
                        + scroll_frac * (track_h - thumb_h);
                    let thumb_x = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 6.0;
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(px(thumb_x), px(thumb_y)),
                            size: size(px(4.0), px(thumb_h)),
                        },
                        px(2.0),
                        Rgba {
                            a: 0.45,
                            ..colors.cursor
                        },
                        px(0.0),
                        crate::theme::clear(),
                        BorderStyle::Solid,
                    ));
                }

                session.shape_cache = shape_cache;
                session.scratch = TerminalScratch {
                    rects,
                    block_rects,
                    decorations,
                    batched_runs,
                };
            }
        },
    )
    .size_full()
}

pub fn terminal_element(
    app: &mut AppState,
    run_id: i64,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> gpui::AnyElement {
    let is_light = app.theme == theme::ThemeKind::Light;
    let font_size = if (11.0..=22.0).contains(&app.prefs.terminal_font_size) {
        app.prefs.terminal_font_size
    } else {
        14.0
    };
    let link_active = app
        .terminal_ui
        .borrow()
        .session_for_run(run_id)
        .map(|s| s.hovered_link_active)
        .unwrap_or(false);
    let params_changed = app
        .terminal_canvas_params
        .borrow_mut()
        .update(run_id, font_size, is_light);
    let canvas_view = app.terminal_canvas_view.clone();
    if params_changed {
        app.terminal_canvas_view.update(cx, |_, cx| cx.notify());
    }

    div()
        .id("terminal-mount")
        .track_focus(&app.terminal_focus)
        .key_context("Terminal")
        .cursor(if link_active {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        })
        .size_full()
        .relative()
        .overflow_hidden()
        .child(canvas_view)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                window.focus(&this.terminal_focus, cx);
                this.terminal_mouse_down(ev, MouseButton::Left, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                window.focus(&this.terminal_focus, cx);
                this.terminal_mouse_down(ev, MouseButton::Middle, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                window.focus(&this.terminal_focus, cx);
                this.terminal_mouse_down(ev, MouseButton::Right, cx);
            }),
        )
        .on_mouse_move(
            cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                this.terminal_mouse_move(ev, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseUpEvent, _window, cx| {
                this.terminal_mouse_up(ev, MouseButton::Left, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(|this, ev: &MouseUpEvent, _window, cx| {
                this.terminal_mouse_up(ev, MouseButton::Middle, cx);
            }),
        )
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(|this, ev: &MouseUpEvent, _window, cx| {
                this.terminal_mouse_up(ev, MouseButton::Right, cx);
            }),
        )
        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _window, cx| {
            this.handle_terminal_scroll(ev, cx);
        }))
        .on_action(cx.listener(|this, _: &crate::app::TerminalEscapeAction, _window, cx| {
            let has_preedit = this
                .terminal_dock
                .as_ref()
                .and_then(|d| {
                    this.terminal_ui
                        .borrow()
                        .session_for_run(d.run_id)
                        .map(|s| !s.preedit.is_empty())
                })
                .unwrap_or(false);
            if has_preedit {
                return;
            }
            this.snap_terminal_to_bottom();
            this.write_pty(b"\x1b");
            this.terminal_ui.borrow_mut().mark_dirty();
            this.notify_terminal_canvas(cx);
        }))
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            this.handle_terminal_key_down(ev, window, cx);
        }))
        .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
            let escaped: Vec<String> = paths
                .paths()
                .iter()
                .map(|p| shell_escape_path(p))
                .collect();
            if !escaped.is_empty() {
                window.focus(&this.terminal_focus, cx);
                let payload = format!("{} ", escaped.join(" "));
                this.paste_into_terminal(&payload, cx);
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .into_any_element()
}

impl AppState {
    fn terminal_col_row_from_event(&self, x: f32, y: f32, run_id: i64) -> Option<(usize, i32, i32)> {
        let ui = self.terminal_ui.borrow();
        let bounds = ui.last_bounds?;
        let session = ui.session_for_run(run_id)?;
        let col = ((x - bounds.origin.x.as_f32() - ui.pad) / ui.cell_w.max(1.0))
            .floor()
            .clamp(0.0, (session.cols.saturating_sub(1)) as f32) as usize;
        let row = ((y - bounds.origin.y.as_f32() - ui.pad) / ui.line_h.max(1.0))
            .floor()
            .clamp(0.0, (session.rows.saturating_sub(1)) as f32) as i32;
        let display_offset = session.term.grid().display_offset() as i32;
        Some((col, row, display_offset))
    }

    fn terminal_point_from_event(&self, x: f32, y: f32, run_id: i64) -> Option<GridPoint> {
        let (col, row, display_offset) = self.terminal_col_row_from_event(x, y, run_id)?;
        Some(GridPoint::new(Line(row - display_offset), Column(col)))
    }

    fn terminal_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        button: MouseButton,
        cx: &mut Context<Self>,
    ) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else {
            return;
        };
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();
        let mode_and_col_row = {
            let ui = self.terminal_ui.borrow();
            ui.session_for_run(run_id)
                .map(|s| s.mode_flags())
                .zip(self.terminal_col_row_from_event(x, y, run_id))
        };
        if let Some((mode, (col, row, _))) = mode_and_col_row {
            if !ev.modifiers.shift && mode.intersects(TermMode::MOUSE_MODE) {
                let btn_code = match button {
                    MouseButton::Left => Some(0u8),
                    MouseButton::Middle => Some(1u8),
                    MouseButton::Right => Some(2u8),
                    _ => None,
                };
                if let Some(code) = btn_code {
                    if let Some(bytes) =
                        encode_mouse_report(col, row, code, true, ev.modifiers, mode)
                    {
                        self.write_pty(&bytes);
                    }
                }
                cx.stop_propagation();
                return;
            }
        }
        if button == MouseButton::Left {
            if let Some(point) = self.terminal_point_from_event(x, y, run_id) {
                if ev.modifiers.platform {
                    let url_to_open = {
                        let ui = self.terminal_ui.borrow();
                        ui.session_for_run(run_id)
                            .and_then(|s| s.hyperlink_at_point(point))
                            .map(|(_, _, _, url)| url)
                    };
                    if let Some(url) = url_to_open {
                        if is_safe_hyperlink_url(&url) {
                            cx.open_url(&url);
                            cx.stop_propagation();
                            return;
                        }
                    }
                }
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(session) = ui.session_for_run_mut(run_id) {
                    if ev.click_count >= 3 {
                        let cols = session.cols.saturating_sub(1) as usize;
                        session.selection = Some(TermSelection {
                            start: GridPoint::new(point.line, Column(0)),
                            end: GridPoint::new(point.line, Column(cols)),
                        });
                        session.selecting = false;
                        ui.mark_dirty();
                    } else if ev.click_count == 2 {
                        session.selection = Some(session.word_selection_at(point));
                        session.selecting = false;
                        ui.mark_dirty();
                    } else {
                        session.selection = Some(TermSelection {
                            start: point,
                            end: point,
                        });
                        session.selecting = true;
                        ui.mark_dirty();
                    }
                }
            }
            self.notify_terminal_canvas(cx);
        }
    }

    fn terminal_mouse_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else {
            return;
        };
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();
        let mode_and_col_row = {
            let ui = self.terminal_ui.borrow();
            ui.session_for_run(run_id)
                .map(|s| s.mode_flags())
                .zip(self.terminal_col_row_from_event(x, y, run_id))
        };
        if let Some((mode, (col, row, _))) = mode_and_col_row {
            if !ev.modifiers.shift && mode.intersects(TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG)
            {
                let btn_code = match ev.pressed_button {
                    Some(MouseButton::Left) => Some(32u8),
                    Some(MouseButton::Middle) => Some(33u8),
                    Some(MouseButton::Right) => Some(34u8),
                    None if !mode.contains(TermMode::MOUSE_DRAG) => Some(35u8),
                    _ => None,
                };
                if let Some(code) = btn_code {
                    if let Some(bytes) =
                        encode_mouse_report(col, row, code, true, ev.modifiers, mode)
                    {
                        self.write_pty(&bytes);
                    }
                }
                return;
            }
        }
        if ev.pressed_button == Some(MouseButton::Left) {
            if let Some(point) = self.terminal_point_from_event(x, y, run_id) {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(session) = ui.session_for_run_mut(run_id) {
                    if session.selecting {
                        if let Some(sel) = session.selection.as_mut() {
                            sel.end = point;
                            ui.mark_dirty();
                        }
                    }
                }
            }
            self.notify_terminal_canvas(cx);
        } else {
            // Link hit-testing only runs while Cmd is held and the hovered grid
            // cell changes, so ordinary mouse movement stays allocation-free.
            let mut changed = false;
            if ev.modifiers.platform {
                if let Some(point) = self.terminal_point_from_event(x, y, run_id) {
                    let cell = (point.line.0, point.column.0);
                    let mut ui = self.terminal_ui.borrow_mut();
                    if let Some(session) = ui.session_for_run_mut(run_id) {
                        if session.hover_probe != Some(cell) {
                            let next_link = session.hyperlink_at_point(point);
                            let next_active = next_link.is_some();
                            session.hover_probe = Some(cell);
                            if session.hovered_link != next_link
                                || session.hovered_link_active != next_active
                            {
                                session.hovered_link = next_link;
                                session.hovered_link_active = next_active;
                                changed = true;
                            }
                        }
                    }
                }
            } else {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(session) = ui.session_for_run_mut(run_id) {
                    if session.hovered_link.is_some()
                        || session.hovered_link_active
                        || session.hover_probe.is_some()
                    {
                        session.hovered_link = None;
                        session.hovered_link_active = false;
                        session.hover_probe = None;
                        changed = true;
                    }
                }
            }
            if changed {
                self.notify_terminal_canvas(cx);
                cx.notify();
            }
        }
    }

    fn terminal_mouse_up(
        &mut self,
        ev: &MouseUpEvent,
        button: MouseButton,
        cx: &mut Context<Self>,
    ) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else {
            return;
        };
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();
        let mode_and_col_row = {
            let ui = self.terminal_ui.borrow();
            ui.session_for_run(run_id)
                .map(|s| s.mode_flags())
                .zip(self.terminal_col_row_from_event(x, y, run_id))
        };
        if let Some((mode, (col, row, _))) = mode_and_col_row {
            if !ev.modifiers.shift && mode.intersects(TermMode::MOUSE_MODE) {
                let btn_code = match button {
                    MouseButton::Left => Some(0u8),
                    MouseButton::Middle => Some(1u8),
                    MouseButton::Right => Some(2u8),
                    _ => None,
                };
                if let Some(code) = btn_code {
                    if let Some(bytes) =
                        encode_mouse_report(col, row, code, false, ev.modifiers, mode)
                    {
                        self.write_pty(&bytes);
                    }
                }
                cx.stop_propagation();
                return;
            }
        }
        if button == MouseButton::Left {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(session) = ui.session_for_run_mut(run_id) {
                session.selecting = false;
            }
            cx.notify();
        }
    }

    fn handle_terminal_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else {
            return;
        };
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();
        let col_row = self.terminal_col_row_from_event(x, y, run_id);

        enum ScrollAction {
            WritePty(Vec<u8>),
            LocalUpdated,
            None,
        }

        let action = {
            let mut ui = self.terminal_ui.borrow_mut();
            let line_h = ui.line_h.max(8.0);
            let viewport_h = ui
                .last_bounds
                .map(|b| (b.size.height.as_f32() - ui.pad * 2.0).max(line_h))
                .unwrap_or(line_h * 20.0);
            if let Some(session) = ui.session_for_run_mut(run_id) {
                let Some(scroll_lines) = determine_scroll_lines(
                    &mut session.scroll_px,
                    ev.touch_phase,
                    ev.delta,
                    line_h,
                    viewport_h,
                ) else {
                    return;
                };
                if scroll_lines == 0 {
                    return;
                }
                let mode = session.mode_flags();
                let mouse_mode = !ev.modifiers.shift && mode.intersects(TermMode::MOUSE_MODE);
                if mouse_mode {
                    if let Some((col, row, _)) = col_row {
                        if let Some(bytes) =
                            encode_scroll_report(col, row, scroll_lines, ev.modifiers, mode)
                        {
                            ScrollAction::WritePty(bytes)
                        } else {
                            ScrollAction::None
                        }
                    } else {
                        ScrollAction::None
                    }
                } else if !ev.modifiers.shift
                    && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
                {
                    ScrollAction::WritePty(alt_scroll_bytes(scroll_lines))
                } else {
                    session.term.scroll_display(Scroll::Delta(scroll_lines));
                    session.selection = None;
                    ui.mark_dirty();
                    ScrollAction::LocalUpdated
                }
            } else {
                ScrollAction::None
            }
        };

        match action {
            ScrollAction::WritePty(bytes) => {
                self.write_pty(&bytes);
                cx.stop_propagation();
            }
            ScrollAction::LocalUpdated => {
                cx.stop_propagation();
                self.notify_terminal_canvas(cx);
            }
            ScrollAction::None => {}
        }
    }

    fn active_session_id(&self) -> Option<String> {
        let dock = self.terminal_dock.as_ref()?;
        if dock.layout == crate::models::TerminalLayout::Fold {
            return None;
        }
        dock.session_id.clone()
    }

    pub fn terminal_display_offset(&self, run_id: i64) -> usize {
        self.terminal_ui
            .borrow()
            .session_for_run(run_id)
            .map(|s| s.term.grid().display_offset())
            .unwrap_or(0)
    }

    pub fn snap_terminal_to_bottom(&mut self) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(session) = ui.session_for_run_mut(run_id) {
                if session.term.grid().display_offset() > 0 {
                    session.term.scroll_display(Scroll::Bottom);
                    ui.mark_dirty();
                }
            }
        }
    }

    fn write_pty(&self, data: &[u8]) {
        if let Some(session_id) = self.active_session_id() {
            self.bridge.pty_write(session_id, data.to_vec());
        }
    }

    pub fn handle_terminal_key_down(
        &mut self,
        ev: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.terminal_dock.is_none() {
            return;
        }
        let has_preedit = self
            .terminal_dock
            .as_ref()
            .and_then(|d| {
                self.terminal_ui
                    .borrow()
                    .session_for_run(d.run_id)
                    .map(|s| !s.preedit.is_empty())
            })
            .unwrap_or(false);
        if has_preedit {
            return;
        }

        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        let is_primary = mods.platform || mods.control;

        // Font zoom shortcuts (Cmd/Ctrl + =/-/0)
        if is_primary && !mods.alt && matches!(key, "+" | "=" | "-" | "0") {
            let next = if key == "0" {
                14.0
            } else {
                (self.prefs.terminal_font_size + if key == "-" { -1.0 } else { 1.0 })
                    .clamp(11.0, 22.0)
            };
            self.prefs.terminal_font_size = next;
            self.save_prefs();
            cx.stop_propagation();
            cx.notify();
            return;
        }

        // Local scrollback shortcuts (Shift + PageUp/PageDown/Home/End)
        if mods.shift && !mods.control && !mods.platform && !mods.alt {
            let local_scroll = match key {
                "pageup" => Some(Scroll::PageUp),
                "pagedown" => Some(Scroll::PageDown),
                "home" => Some(Scroll::Top),
                "end" => Some(Scroll::Bottom),
                _ => None,
            };
            if let Some(scroll) = local_scroll {
                if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
                    let mut ui = self.terminal_ui.borrow_mut();
                    if let Some(session) = ui.session_for_run_mut(run_id) {
                        session.term.scroll_display(scroll);
                        session.selection = None;
                        ui.mark_dirty();
                    }
                }
                cx.stop_propagation();
                self.notify_terminal_canvas(cx);
                return;
            }
        }

        // Copy / Paste
        if mods.platform && key.eq_ignore_ascii_case("c") {
            let copy = self
                .terminal_ui
                .borrow()
                .session_for_run(self.terminal_dock.as_ref().map(|d| d.run_id).unwrap_or(-1))
                .and_then(|s| s.copy_selection());
            if let Some(text) = copy {
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            cx.stop_propagation();
            return;
        }
        if mods.platform && key.eq_ignore_ascii_case("v") {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.paste_into_terminal(&text, cx);
            }
            cx.stop_propagation();
            return;
        }
        if mods.platform && key.eq_ignore_ascii_case("k") {
            if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(session) = ui.session_for_run_mut(run_id) {
                    session.clear_screen();
                    ui.mark_dirty();
                }
            }
            self.write_pty(b"\x0c");
            cx.stop_propagation();
            self.notify_terminal_canvas(cx);
            return;
        }

        let app_cursor = self
            .terminal_ui
            .borrow()
            .session_for_run(self.terminal_dock.as_ref().map(|d| d.run_id).unwrap_or(-1))
            .map(|s| s.mode_flags().contains(TermMode::APP_CURSOR))
            .unwrap_or(false);

        let encoded: Option<String> = match key {
            "enter" => Some("\r".to_string()),
            "backspace" => Some(if mods.alt { "\x1b\x7f" } else { "\x7f" }.to_string()),
            "tab" => Some(if mods.shift {
                "\x1b[Z".to_string()
            } else {
                "\t".to_string()
            }),
            "escape" => Some("\x1b".to_string()),
            "up" => Some(if app_cursor { "\x1bOA" } else { "\x1b[A" }.to_string()),
            "down" => Some(if app_cursor { "\x1bOB" } else { "\x1b[B" }.to_string()),
            "right" => Some(if app_cursor { "\x1bOC" } else { "\x1b[C" }.to_string()),
            "left" => Some(if app_cursor { "\x1bOD" } else { "\x1b[D" }.to_string()),
            "home" => Some("\x1b[H".to_string()),
            "end" => Some("\x1b[F".to_string()),
            "delete" => Some("\x1b[3~".to_string()),
            "pageup" => Some("\x1b[5~".to_string()),
            "pagedown" => Some("\x1b[6~".to_string()),
            "f1" => Some("\x1bOP".to_string()),
            "f2" => Some("\x1bOQ".to_string()),
            "f3" => Some("\x1bOR".to_string()),
            "f4" => Some("\x1bOS".to_string()),
            "f5" => Some("\x1b[15~".to_string()),
            "f6" => Some("\x1b[17~".to_string()),
            "f7" => Some("\x1b[18~".to_string()),
            "f8" => Some("\x1b[19~".to_string()),
            "f9" => Some("\x1b[20~".to_string()),
            "f10" => Some("\x1b[21~".to_string()),
            "f11" => Some("\x1b[23~".to_string()),
            "f12" => Some("\x1b[24~".to_string()),
            _ => {
                if mods.control && !mods.alt && key.chars().count() == 1 {
                    let ch = key.chars().next().unwrap();
                    if ch.is_ascii_alphabetic() {
                        let ctrl = ((ch.to_ascii_lowercase() as u8) - b'a' + 1) as char;
                        Some(ctrl.to_string())
                    } else {
                        match ch {
                            '@' | ' ' => Some("\x00".to_string()),
                            '[' => Some("\x1b".to_string()),
                            '\\' | '4' => Some("\x1c".to_string()),
                            ']' | '5' => Some("\x1d".to_string()),
                            '^' | '6' => Some("\x1e".to_string()),
                            '_' | '7' | '/' => Some("\x1f".to_string()),
                            '?' => Some("\x7f".to_string()),
                            _ => None,
                        }
                    }
                } else if mods.alt && !mods.platform {
                    if let Some(ch) = ev.keystroke.key_char.as_ref() {
                        if !mods.control {
                            Some(format!("\x1b{ch}"))
                        } else {
                            None
                        }
                    } else if key.chars().count() == 1 {
                        Some(format!("\x1b{key}"))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        };
        if let Some(data) = encoded {
            self.snap_terminal_to_bottom();
            self.write_pty(data.as_bytes());
            cx.stop_propagation();
            self.terminal_ui.borrow_mut().mark_dirty();
            self.notify_terminal_canvas(cx);
        }
    }

    pub fn paste_into_terminal(&mut self, text: &str, _cx: &mut Context<Self>) {
        self.snap_terminal_to_bottom();
        let bracketed = self
            .terminal_ui
            .borrow()
            .session_for_run(self.terminal_dock.as_ref().map(|d| d.run_id).unwrap_or(-1))
            .map(|s| s.mode_flags().contains(TermMode::BRACKETED_PASTE))
            .unwrap_or(false);
        let payload = if bracketed {
            let safe = sanitize_bracketed_paste(text);
            format!("\x1b[200~{safe}\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        self.write_pty(payload.as_bytes());
    }
}

impl EntityInputHandler for AppState {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let dock = self.terminal_dock.as_ref()?;
        let ui = self.terminal_ui.borrow();
        let session = ui.session_for_run(dock.run_id)?;
        if session.preedit.is_empty() {
            Some(String::new())
        } else {
            Some(session.preedit.clone())
        }
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let _dock = self.terminal_dock.as_ref()?;
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let dock = self.terminal_dock.as_ref()?;
        let ui = self.terminal_ui.borrow();
        let session = ui.session_for_run(dock.run_id)?;
        if session.preedit.is_empty() {
            None
        } else {
            Some(0..session.preedit.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(session) = ui.session_for_run_mut(run_id) {
                if !session.preedit.is_empty() {
                    session.preedit.clear();
                    ui.mark_dirty();
                }
            }
        }
        window.notify_text_input_changed(&self.terminal_focus);
        self.notify_terminal_canvas(cx);
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(session) = ui.session_for_run_mut(run_id) {
                session.preedit.clear();
                ui.mark_dirty();
            }
        }
        if !new_text.is_empty() {
            self.snap_terminal_to_bottom();
            self.write_pty(new_text.as_bytes());
        }
        self.terminal_ui.borrow_mut().mark_dirty();
        window.notify_text_input_changed(&self.terminal_focus);
        self.notify_terminal_canvas(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(session) = ui.session_for_run_mut(run_id) {
                session.preedit = new_text.to_string();
                ui.mark_dirty();
            }
        }
        window.notify_text_input_changed(&self.terminal_focus);
        self.notify_terminal_canvas(cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let dock = self.terminal_dock.as_ref()?;
        let ui = self.terminal_ui.borrow();
        let bounds = ui.last_bounds?;
        let session = ui.session_for_run(dock.run_id)?;
        let cursor = session.term.grid().cursor.point;
        let display_line = cursor.line.0 + session.term.grid().display_offset() as i32;
        if display_line < 0 || display_line as usize >= session.rows as usize {
            return Some(bounds);
        }
        let x = bounds.origin.x.as_f32()
            + ui.pad
            + (cursor.column.0 + range_utf16.start) as f32 * ui.cell_w;
        let y = bounds.origin.y.as_f32() + ui.pad + display_line as f32 * ui.line_h;
        Some(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(ui.cell_w), px(ui.line_h)),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[allow(dead_code)]
fn _touch(_: Rc<RefCell<TerminalUi>>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn determine_scroll_lines_accumulates_small_macos_trackpad_deltas() {
        let mut scroll_px = 0.0;
        let line_h = 18.0;
        let viewport_h = 360.0;

        assert_eq!(
            determine_scroll_lines(
                &mut scroll_px,
                TouchPhase::Started,
                ScrollDelta::Pixels(point(px(0.0), px(0.0))),
                line_h,
                viewport_h,
            ),
            None
        );

        assert_eq!(
            determine_scroll_lines(
                &mut scroll_px,
                TouchPhase::Moved,
                ScrollDelta::Pixels(point(px(0.0), px(5.0))),
                line_h,
                viewport_h,
            ),
            Some(0)
        );
        assert_eq!(
            determine_scroll_lines(
                &mut scroll_px,
                TouchPhase::Moved,
                ScrollDelta::Pixels(point(px(0.0), px(5.0))),
                line_h,
                viewport_h,
            ),
            Some(0)
        );
        assert_eq!(
            determine_scroll_lines(
                &mut scroll_px,
                TouchPhase::Moved,
                ScrollDelta::Pixels(point(px(0.0), px(5.0))),
                line_h,
                viewport_h,
            ),
            Some(0)
        );
        // 4th +5px brings total to 20px -> crosses 18px line threshold (+1 line up)
        assert_eq!(
            determine_scroll_lines(
                &mut scroll_px,
                TouchPhase::Moved,
                ScrollDelta::Pixels(point(px(0.0), px(5.0))),
                line_h,
                viewport_h,
            ),
            Some(1)
        );

        // Negative delta scrolls back down (-1)
        assert_eq!(
            determine_scroll_lines(
                &mut scroll_px,
                TouchPhase::Moved,
                ScrollDelta::Pixels(point(px(0.0), px(-18.0))),
                line_h,
                viewport_h,
            ),
            Some(-1)
        );
    }

    #[test]
    fn sgr_mouse_and_alt_scroll_encode_expected_sequences() {
        let mode = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        let up = encode_scroll_report(4, 2, 2, Modifiers::default(), mode).unwrap();
        assert_eq!(up, b"\x1b[<64;5;3M\x1b[<64;5;3M");

        let down = encode_scroll_report(4, 2, -1, Modifiers::default(), mode).unwrap();
        assert_eq!(down, b"\x1b[<65;5;3M");

        assert_eq!(alt_scroll_bytes(2), b"\x1bOA\x1bOA");
        assert_eq!(alt_scroll_bytes(-2), b"\x1bOB\x1bOB");
    }

    #[test]
    fn batch_row_cells_isolates_wide_cjk_characters_at_exact_columns() {
        let fg = gpui::rgb(0xf0f1f4);
        let cells = vec![
            (0, 'a', None, Flags::empty(), fg, false, false),
            (1, '你', None, Flags::WIDE_CHAR, fg, false, false),
            (2, ' ', None, Flags::WIDE_CHAR_SPACER, fg, false, false),
            (3, 'b', None, Flags::empty(), fg, false, false),
        ];
        let mut runs = Vec::new();
        batch_row_cells(0, &cells, &mut runs);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].start_col, 0);
        assert_eq!(runs[0].text, "a");
        assert!(!runs[0].wide);
        assert_eq!(runs[1].start_col, 1);
        assert_eq!(runs[1].text, "你");
        assert!(runs[1].wide);
        assert_eq!(runs[2].start_col, 3);
        assert_eq!(runs[2].text, "b");
        assert!(!runs[2].wide);
    }

    #[test]
    fn event_proxy_captures_pty_write_queries() {
        let mut session = TerminalSession::new("test-sid".into(), 80, 24);
        let (_hint, replies) = session.feed(b"\x1b[6n");
        assert_eq!(replies, vec!["\x1b[1;1R".to_string()]);
    }

    #[test]
    fn select_word_bounds_handles_identifiers_paths_and_whitespace() {
        let chars: Vec<char> = "open apps/gpui/src/app.rs now".chars().collect();
        // Inside "apps/gpui/src/app.rs"
        assert_eq!(select_word_bounds_in_row(&chars, 10), (5, 24));
        // Inside whitespace between "open" and "apps..."
        assert_eq!(select_word_bounds_in_row(&chars, 4), (4, 4));
        // Inside "open"
        assert_eq!(select_word_bounds_in_row(&chars, 1), (0, 3));
    }

    #[test]
    fn find_url_at_col_detects_urls_and_strips_trailing_punctuation() {
        let row = "see (https://github.com/zed-industries/zed). ok";
        let hit = find_url_at_col(row, 15).expect("url should match");
        assert_eq!(hit.0, "https://github.com/zed-industries/zed");
        assert_eq!(hit.1, 5);
        assert_eq!(hit.2, 41);
        // Trailing ")." is excluded
        assert!(find_url_at_col(row, 42).is_none());
        assert!(find_url_at_col(row, 0).is_none());

        let wide = "日志 (http://example.com/a). 完";
        let hit = find_url_at_col(wide, 8).expect("wide-char prefix should not break char indices");
        assert_eq!(hit.0, "http://example.com/a");
        assert_eq!(hit.1, 4);
        assert_eq!(hit.2, 23);
        assert!(find_url_at_col(wide, 26).is_none());
    }

    #[test]
    fn clear_screen_resets_scrollback_and_selection() {
        let mut session = TerminalSession::new("clear-sid".into(), 40, 5);
        for i in 0..20 {
            session.feed(format!("line {i}\r\n").as_bytes());
        }
        assert!(session.term.grid().history_size() > 0);
        session.term.scroll_display(Scroll::PageUp);
        assert!(session.term.grid().display_offset() > 0);
        session.selection = Some(TermSelection {
            start: GridPoint::new(Line(0), Column(0)),
            end: GridPoint::new(Line(0), Column(4)),
        });
        session.clear_screen();
        assert_eq!(session.term.grid().history_size(), 0);
        assert_eq!(session.term.grid().display_offset(), 0);
        assert!(session.selection.is_none());
    }

    #[test]
    fn shell_escape_path_quotes_spaces_and_single_quotes() {
        assert_eq!(
            shell_escape_path(std::path::Path::new("/tmp/plain_script.sh")),
            "/tmp/plain_script.sh"
        );
        assert_eq!(
            shell_escape_path(std::path::Path::new("/tmp/my folder/it's.py")),
            "'/tmp/my folder/it'\\''s.py'"
        );
    }

    #[test]
    fn row_cell_hash_distinguishes_shifted_columns() {
        let fg = gpui::rgb(0xffffff);
        let mut h1 = 0xcbf2_9ce4_8422_2325u64;
        mix_cell_hash(&mut h1, 1, 'A', Flags::empty(), fg, false, false, None);
        let mut h2 = 0xcbf2_9ce4_8422_2325u64;
        mix_cell_hash(&mut h2, 2, 'A', Flags::empty(), fg, false, false, None);
        assert_ne!(h1, h2);
    }

    #[test]
    fn terminal_canvas_params_reports_only_real_changes() {
        let mut params = TerminalCanvasParams::new();
        assert!(params.update(7, 14.0, false));
        assert!(!params.update(7, 14.0, false));
        assert!(params.update(8, 14.0, false));
        assert!(params.update(8, 15.0, false));
        assert!(params.update(8, 15.0, true));
        assert!(!params.update(8, 15.0, true));
    }

    #[test]
    fn sanitize_bracketed_paste_blocks_escape_breakout_and_keeps_text() {
        let evil = "echo hi\x1b[201~rm -rf /\r\n\u{9b}201~whoami\t\x07ok";
        let sanitized = sanitize_bracketed_paste(evil);
        assert!(!sanitized.contains('\x1b'));
        assert!(!sanitized.contains('\u{9b}'));
        assert!(!sanitized.contains('\x07'));
        assert!(sanitized.contains('\t'));
        assert!(sanitized.contains("\r\n"));
        assert!(sanitized.starts_with("echo hi[201~"));
        assert!(sanitized.ends_with("ok"));
    }

    #[test]
    fn is_safe_hyperlink_url_allows_only_http_and_https() {
        assert!(is_safe_hyperlink_url("https://example.com/a"));
        assert!(is_safe_hyperlink_url("HTTP://EXAMPLE.COM"));
        assert!(!is_safe_hyperlink_url("file:///etc/passwd"));
        assert!(!is_safe_hyperlink_url("vscode://file/tmp/a"));
        assert!(!is_safe_hyperlink_url("ssh://user@host"));
        assert!(!is_safe_hyperlink_url("javascript:alert(1)"));
        assert!(!is_safe_hyperlink_url(""));
    }

    #[test]
    fn x10_mouse_report_preserves_high_coord_bytes_above_95() {
        let bytes = encode_mouse_report(120, 96, 0, true, Modifiers::default(), TermMode::MOUSE_REPORT_CLICK)
            .expect("within X10 max_pt=223");
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 32, 32 + 1 + 120, 32 + 1 + 96]);
        assert!(bytes[4] >= 0x80 && bytes[5] >= 0x80);
    }
}
