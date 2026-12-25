use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{
    ClearMode, Color, CursorShape, Handler, NamedColor, Processor, Rgb,
};
use gpui::{
    canvas, div, fill, point, px, quad, size, BorderStyle, Bounds, ClipboardItem, Context,
    CursorStyle, ElementInputHandler, EntityInputHandler, FocusHandle, FontStyle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, ScrollDelta,
    ScrollEvent, ShapedLine, SharedString, Styled, TextAlign, TextRun, TouchPhase, UTF16Selection,
    WeakEntity, Window,
};

use crate::bridge::Bridge;
use crate::state::AppState;
use crate::terminal_help::terminal_hint_detector;
use crate::theme;

const DEFAULT_FG: Rgb = Rgb { r: 240, g: 241, b: 244 };
const DEFAULT_BG: Rgb = Rgb { r: 16, g: 16, b: 19 };
const DEFAULT_CURSOR: Rgb = Rgb { r: 56, g: 189, b: 248 };
const BLOCK_SUBCELL_COLUMNS: i32 = 8;
const BLOCK_SUBCELL_LINES: i32 = 24;
const ANSI_16: [[u8; 3]; 16] = [
    [30, 30, 30], [205, 49, 49], [13, 188, 121], [229, 229, 16],
    [36, 114, 200], [188, 63, 188], [17, 168, 205], [229, 229, 229],
    [102, 102, 102], [241, 76, 76], [35, 209, 139], [245, 245, 67],
    [59, 142, 234], [214, 112, 214], [41, 184, 219], [229, 229, 229],
];
const VT_KEYS: &[(&str, &str)] = &[
    ("home", "\x1b[H"), ("end", "\x1b[F"), ("delete", "\x1b[3~"),
    ("pageup", "\x1b[5~"), ("pagedown", "\x1b[6~"),
    ("f1", "\x1bOP"), ("f2", "\x1bOQ"), ("f3", "\x1bOR"), ("f4", "\x1bOS"),
    ("f5", "\x1b[15~"), ("f6", "\x1b[17~"), ("f7", "\x1b[18~"), ("f8", "\x1b[19~"),
    ("f9", "\x1b[20~"), ("f10", "\x1b[21~"), ("f11", "\x1b[23~"), ("f12", "\x1b[24~"),
];

#[derive(Clone)]
pub struct EventProxy {
    pty_writes: Arc<Mutex<Vec<String>>>,
    fg_bg_cursor: Arc<Mutex<(Rgb, Rgb, Rgb)>>,
}

impl EventProxy {
    pub fn new(fg: Rgb, bg: Rgb, cursor: Rgb) -> Self {
        Self { pty_writes: Arc::new(Mutex::new(Vec::new())), fg_bg_cursor: Arc::new(Mutex::new((fg, bg, cursor))) }
    }
    pub fn set_colors(&self, fg: Rgb, bg: Rgb, cursor: Rgb) {
        if let Ok(mut g) = self.fg_bg_cursor.lock() { *g = (fg, bg, cursor); }
    }
    pub fn drain_writes(&self) -> Vec<String> {
        self.pty_writes.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default()
    }
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => { if let Ok(mut q) = self.pty_writes.lock() { q.push(text); } }
            Event::ColorRequest(index, formatter) => {
                let (fg, bg, cursor) = self.fg_bg_cursor.lock().map(|g| *g).unwrap_or((DEFAULT_FG, DEFAULT_BG, DEFAULT_CURSOR));
                let rgb = if index == NamedColor::Foreground as usize { fg }
                    else if index == NamedColor::Background as usize { bg }
                    else if index == NamedColor::Cursor as usize { cursor }
                    else if index < 256 { ansi_rgb_u8(index as u8) }
                    else { bg };
                if let Ok(mut q) = self.pty_writes.lock() { q.push(formatter(rgb)); }
            }
            _ => {}
        }
    }
}

struct TermDims { cols: usize, rows: usize }
impl Dimensions for TermDims {
    fn total_lines(&self) -> usize { self.rows }
    fn screen_lines(&self) -> usize { self.rows }
    fn columns(&self) -> usize { self.cols }
}

#[derive(Clone, Copy, Debug)]
pub struct TermSelection { pub start: GridPoint, pub end: GridPoint }

#[derive(Default)]
struct RowShapedCache { fingerprint: Option<u64>, runs: Vec<(usize, ShapedLine)> }

#[derive(Default)]
struct TerminalScratch {
    rects: Vec<(i32, i32, usize, Rgba)>,
    block_rects: Vec<(i32, i32, usize, usize, Rgba)>,
    decorations: Vec<(i32, usize, usize, bool, Rgba)>,
    batched_runs: Vec<BatchedTextRun>,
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

impl TerminalSession {
    pub fn new(session_id: String, cols: u16, rows: u16) -> Self {
        let (cols, rows) = (cols.max(20), rows.max(4));
        let config = Config { scrolling_history: 2000, ..Default::default() };
        let proxy = EventProxy::new(DEFAULT_FG, DEFAULT_BG, DEFAULT_CURSOR);
        let term = Term::new(config, &TermDims { cols: cols as usize, rows: rows as usize }, proxy.clone());
        Self {
            session_id, term, proxy, parser: Processor::new(), cols, rows, exited: false,
            hint: None, hint_detector: Box::new(terminal_hint_detector()),
            selection: None, selecting: false, preedit: String::new(), has_visible_output: false,
            scroll_px: 0.0, hovered_link: None, hovered_link_active: false, hover_probe: None,
            shape_cache: Vec::new(), scratch: TerminalScratch::default(),
        }
    }

    pub fn clear_screen(&mut self) {
        self.term.clear_screen(ClearMode::All);
        self.term.clear_screen(ClearMode::Saved);
        self.selection = None; self.hovered_link = None; self.hovered_link_active = false;
        self.hover_probe = None; self.scroll_px = 0.0;
    }

    fn row_chars_with_cols(&self, line: Line) -> (Vec<char>, Vec<usize>) {
        let (grid, cols) = (self.term.grid(), self.cols as usize);
        let row = &grid[line.clamp(grid.topmost_line(), grid.bottommost_line())];
        let (mut chars, mut char_cols) = (Vec::with_capacity(cols), Vec::with_capacity(cols));
        for c in 0..cols {
            let cell = &row[Column(c)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { continue; }
            chars.push(if cell.c == '\0' { ' ' } else { cell.c });
            char_cols.push(c);
        }
        (chars, char_cols)
    }

    fn word_selection_at(&self, point: GridPoint) -> TermSelection {
        let (grid, cols) = (self.term.grid(), self.cols as usize);
        let row = &grid[point.line.clamp(grid.topmost_line(), grid.bottommost_line())];
        let mut col_chars = vec![' '; cols];
        for c in 0..cols {
            let cell = &row[Column(c)];
            col_chars[c] = if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                if c > 0 { col_chars[c - 1] } else { ' ' }
            } else if cell.c == '\0' { ' ' } else { cell.c };
        }
        let (sc, mut ec) = select_word_bounds_in_row(&col_chars, point.column.0.min(cols.saturating_sub(1)));
        if ec + 1 < cols && row[Column(ec + 1)].flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { ec += 1; }
        TermSelection { start: GridPoint::new(point.line, Column(sc)), end: GridPoint::new(point.line, Column(ec)) }
    }

    fn hyperlink_at_point(&self, point: GridPoint) -> Option<(Line, Column, Column, String)> {
        let (grid, cols) = (self.term.grid(), self.cols as usize);
        if cols == 0 { return None; }
        let row = &grid[point.line.clamp(grid.topmost_line(), grid.bottommost_line())];
        let mut cc = point.column.0.min(cols - 1);
        if cc > 0 && row[Column(cc)].flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { cc -= 1; }
        if let Some(hl) = row[Column(cc)].hyperlink() {
            let uri = hl.uri().to_string();
            if !is_safe_hyperlink_url(&uri) { return None; }
            let same_uri = |c: usize| row[Column(c)].hyperlink().as_ref().map(|h| h.uri()) == Some(uri.as_str());
            let (mut sc, mut ec) = (cc, cc);
            while sc > 0 {
                if same_uri(sc - 1) { sc -= 1; }
                else if sc >= 2 && row[Column(sc - 1)].flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) && same_uri(sc - 2) { sc -= 2; }
                else { break; }
            }
            while ec + 1 < cols && (same_uri(ec + 1) || row[Column(ec + 1)].flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)) { ec += 1; }
            return Some((point.line, Column(sc), Column(ec), uri));
        }
        let (chars, char_cols) = self.row_chars_with_cols(point.line);
        let idx = char_cols.iter().position(|&c| c >= cc).unwrap_or_else(|| chars.len().saturating_sub(1));
        let (url, si, ei) = find_url_at_col(&chars.iter().collect::<String>(), idx)?;
        let sc = *char_cols.get(si)?;
        let mut ec = *char_cols.get(ei)?;
        if ec + 1 < cols && row[Column(ec + 1)].flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { ec += 1; }
        Some((point.line, Column(sc), Column(ec), url))
    }

    pub fn feed(&mut self, bytes: &[u8]) -> (Option<String>, Vec<String>) {
        let Self { parser, term, .. } = self;
        parser.advance(term, bytes);
        let pty_writes = self.proxy.drain_writes();
        let found_hint = (!bytes.is_empty()).then(|| {
            let h = (self.hint_detector)(&String::from_utf8_lossy(bytes));
            (!h.is_empty()).then(|| { self.hint = Some(h.clone()); h })
        }).flatten();
        (found_hint, pty_writes)
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        let (cols, rows) = (cols.max(20), rows.max(4));
        if cols == self.cols && rows == self.rows { return; }
        self.term.resize(TermDims { cols: cols as usize, rows: rows as usize });
        self.cols = cols; self.rows = rows; self.selection = None;
    }

    fn mode_flags(&self) -> TermMode { *self.term.mode() }

    pub fn copy_selection(&self) -> Option<String> {
        let sel = self.selection?;
        let (grid, cols) = (self.term.grid(), self.term.grid().columns());
        if cols == 0 { return None; }
        let max_col = cols - 1;
        let (start, end) = if (sel.start.line.0, sel.start.column.0) <= (sel.end.line.0, sel.end.column.0) { (sel.start, sel.end) } else { (sel.end, sel.start) };
        let (top, bottom) = (grid.topmost_line().0, grid.bottommost_line().0);
        if end.line.0 < top || start.line.0 > bottom { return None; }
        let (cs, ce) = (start.line.0.max(top), end.line.0.min(bottom));
        let mut out = String::new();
        for li in cs..=ce {
            let row = &grid[Line(li)];
            let c0 = if li == start.line.0 { start.column.0.min(max_col) } else { 0 };
            let c1 = if li == end.line.0 { end.column.0.min(max_col) } else { max_col };
            let mut line_text = String::new();
            for c in c0..=c1 {
                let cell = &row[Column(c)];
                if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { continue; }
                line_text.push(if cell.c == '\0' { ' ' } else { cell.c });
                if let Some(extra) = cell.zerowidth() { line_text.extend(extra.iter().copied()); }
            }
            out.push_str(line_text.trim_end());
            if li != ce { out.push('\n'); }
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
        Self { sessions: HashMap::new(), run_sessions: HashMap::new(), dirty: false, last_bounds: None, cell_w: 8.4, line_h: 18.0, pad: 10.0 }
    }
    pub fn estimate_dims(&self, font_size: f32) -> (u16, u16) {
        let Some(b) = self.last_bounds else { return (80, 26) };
        let cw = if self.cell_w > 1.0 { self.cell_w } else { font_size * 0.6 };
        let lh = if self.line_h > 4.0 { self.line_h } else { (font_size * 1.26).ceil() };
        ((((b.size.width.as_f32() - self.pad * 2.0).max(40.0) / cw).floor() as u16).max(20),
         (((b.size.height.as_f32() - self.pad * 2.0).max(40.0) / lh).floor() as u16).max(4))
    }
    pub fn create_session(&mut self, session_id: &str, run_id: i64, cols: u16, rows: u16) {
        if let Some(old) = self.run_sessions.get(&run_id).cloned() { self.sessions.remove(&old); }
        self.sessions.insert(session_id.into(), TerminalSession::new(session_id.into(), cols, rows));
        self.run_sessions.insert(run_id, session_id.into());
        self.dirty = true;
    }
    pub fn feed(&mut self, session_id: &str, bytes: &[u8]) -> (Option<String>, Vec<String>) {
        self.dirty = true;
        let Some(s) = self.sessions.get_mut(session_id) else { return (None, Vec::new()) };
        if !bytes.is_empty() { s.has_visible_output = true; }
        s.feed(bytes)
    }
    pub fn mark_exited(&mut self, session_id: &str) {
        self.dirty = true;
        if let Some(s) = self.sessions.get_mut(session_id) {
            s.exited = true; s.preedit.clear();
            let _ = s.feed(b"\r\n\x1b[2m[\xe8\xbf\x9b\xe7\xa8\x8b\xe5\xb7\xb2\xe9\x80\x80\xe5\x87\xba]\x1b[0m");
        }
    }
    pub fn remove_run(&mut self, run_id: i64) {
        if let Some(sid) = self.run_sessions.remove(&run_id) { self.sessions.remove(&sid); }
        self.dirty = true;
    }
    pub fn session_for_run(&self, run_id: i64) -> Option<&TerminalSession> { self.sessions.get(self.run_sessions.get(&run_id)?) }
    pub fn session_for_run_mut(&mut self, run_id: i64) -> Option<&mut TerminalSession> {
        let sid = self.run_sessions.get(&run_id)?.clone();
        self.sessions.get_mut(&sid)
    }
    pub fn take_dirty(&mut self) -> bool { std::mem::replace(&mut self.dirty, false) }
    pub fn mark_dirty(&mut self) { self.dirty = true; }
}

fn ansi_rgb_u8(index: u8) -> Rgb {
    if index < 16 { let c = ANSI_16[index as usize]; return Rgb { r: c[0], g: c[1], b: c[2] }; }
    if index < 232 {
        let v = index - 16;
        let cv = |n: u8| if n == 0 { 0 } else { 55 + n * 40 };
        return Rgb { r: cv(v / 36), g: cv((v % 36) / 6), b: cv(v % 6) };
    }
    let v = 8 + (index - 232) * 10;
    Rgb { r: v, g: v, b: v }
}

fn rgb_to_rgba(rgb: Rgb) -> Rgba {
    Rgba { r: rgb.r as f32 / 255.0, g: rgb.g as f32 / 255.0, b: rgb.b as f32 / 255.0, a: 1.0 }
}

fn ansi_rgb(index: u8) -> Rgba {
    static LUT: OnceLock<[Rgba; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| rgb_to_rgba(ansi_rgb_u8(i as u8))))[index as usize]
}

#[derive(Clone, Copy)]
struct TermColors { fg: Rgba, bg: Rgba, cursor: Rgba, selection: Rgba, fg_u8: Rgb, bg_u8: Rgb, cursor_u8: Rgb }

fn term_colors(is_light: bool) -> TermColors {
    if is_light {
        TermColors {
            fg: gpui::rgb(0x111318), bg: gpui::rgb(0xffffff), cursor: gpui::rgb(0x0284c7),
            selection: Rgba { r: 2.0 / 255.0, g: 132.0 / 255.0, b: 199.0 / 255.0, a: 0.2 },
            fg_u8: Rgb { r: 0x11, g: 0x13, b: 0x18 }, bg_u8: Rgb { r: 0xff, g: 0xff, b: 0xff }, cursor_u8: Rgb { r: 0x02, g: 0x84, b: 0xc7 },
        }
    } else {
        TermColors {
            fg: gpui::rgb(0xf0f1f4), bg: gpui::rgb(0x101013), cursor: gpui::rgb(0x38bdf8),
            selection: Rgba { r: 56.0 / 255.0, g: 189.0 / 255.0, b: 248.0 / 255.0, a: 0.24 },
            fg_u8: DEFAULT_FG, bg_u8: DEFAULT_BG, cursor_u8: DEFAULT_CURSOR,
        }
    }
}

fn dim(c: Rgba) -> Rgba { Rgba { r: c.r * 0.65, g: c.g * 0.65, b: c.b * 0.65, a: c.a } }

fn blend(a: Rgba, b: Rgba) -> Rgba {
    let alpha = b.a + a.a * (1.0 - b.a);
    if alpha <= 0.0001 { return Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }; }
    Rgba {
        r: (b.r * b.a + a.r * a.a * (1.0 - b.a)) / alpha,
        g: (b.g * b.a + a.g * a.a * (1.0 - b.a)) / alpha,
        b: (b.b * b.a + a.b * a.a * (1.0 - b.a)) / alpha, a: alpha,
    }
}

fn resolve_color(color: Color, colors: &TermColors, table: &alacritty_terminal::term::color::Colors, is_fg: bool) -> Rgba {
    match color {
        Color::Spec(rgb) => rgb_to_rgba(rgb),
        Color::Indexed(idx) => table[idx as usize].map(rgb_to_rgba).unwrap_or_else(|| ansi_rgb(idx)),
        Color::Named(named) => {
            if let Some(over) = table[named] { return rgb_to_rgba(over); }
            let n = named as usize;
            if n <= 15 { return ansi_rgb(n as u8); }
            match named {
                NamedColor::Foreground | NamedColor::BrightForeground => if is_fg { colors.fg } else { colors.bg },
                NamedColor::Background => colors.bg,
                NamedColor::Cursor => colors.cursor,
                NamedColor::DimBlack => dim(ansi_rgb(0)), NamedColor::DimRed => dim(ansi_rgb(1)),
                NamedColor::DimGreen => dim(ansi_rgb(2)), NamedColor::DimYellow => dim(ansi_rgb(3)),
                NamedColor::DimBlue => dim(ansi_rgb(4)), NamedColor::DimMagenta => dim(ansi_rgb(5)),
                NamedColor::DimCyan => dim(ansi_rgb(6)), NamedColor::DimWhite => dim(ansi_rgb(7)),
                _ => if is_fg { colors.fg } else { colors.bg },
            }
        }
    }
}

fn grid_pos_in_selection(sel: &TermSelection, point: GridPoint) -> bool {
    let (s, e) = if (sel.start.line.0, sel.start.column.0) <= (sel.end.line.0, sel.end.column.0) { (sel.start, sel.end) } else { (sel.end, sel.start) };
    let p = (point.line.0, point.column.0);
    p >= (s.line.0, s.column.0) && p <= (e.line.0, e.column.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchedTextRun {
    pub row: i32, pub start_col: usize, pub cell_count: usize, pub wide: bool,
    pub text: String, pub fg: Rgba, pub bold: bool, pub italic: bool,
}

impl BatchedTextRun {
    fn to_text_run(&self) -> TextRun {
        TextRun {
            len: self.text.len(),
            font: gpui::Font {
                family: "Menlo".into(),
                weight: if self.bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL },
                style: if self.italic { FontStyle::Italic } else { FontStyle::Normal },
                ..Default::default()
            },
            color: self.fg.into(), ..Default::default()
        }
    }
}

fn collect_block_element(row: i32, col: i32, ch: char, color: Rgba, out: &mut Vec<(i32, i32, usize, usize, Rgba)>) -> bool {
    let rect = match ch as u32 {
        0x2580 => Some((0, 0, 8, 12)),
        cp @ 0x2581..=0x2588 => { let e = (cp - 0x2580) as i32; Some((0, 24 - e * 3, 8, e * 3)) }
        cp @ 0x2589..=0x258F => Some((0, 0, (0x2590 - cp) as i32, 24)),
        0x2590 => Some((4, 0, 4, 24)), 0x2594 => Some((0, 0, 8, 3)), 0x2595 => Some((7, 0, 1, 24)),
        _ => None,
    };
    if let Some((sc, sl, nc, nl)) = rect {
        out.push((row * BLOCK_SUBCELL_LINES + sl, col * BLOCK_SUBCELL_COLUMNS + sc, nc as usize, nl as usize, color));
        return true;
    }
    let quad_bits: Option<u8> = match ch {
        '▘' => Some(1), '▝' => Some(2), '▖' => Some(4), '▗' => Some(8), '▚' => Some(9),
        '▞' => Some(6), '▛' => Some(7), '▜' => Some(11), '▙' => Some(13), '▟' => Some(14), _ => None,
    };
    if let Some(bits) = quad_bits {
        for qr in 0..2 { for qc in 0..2 {
            if bits & (1 << (qr * 2 + qc)) != 0 {
                out.push((row * BLOCK_SUBCELL_LINES + qr * 12, col * BLOCK_SUBCELL_COLUMNS + qc * 4, 4, 12, color));
            }
        }}
        return true;
    }
    let shade = match ch { '░' => Some(0.25), '▒' => Some(0.5), '▓' => Some(0.75), _ => None };
    if let Some(op) = shade {
        out.push((row * BLOCK_SUBCELL_LINES, col * BLOCK_SUBCELL_COLUMNS, 8, 24, Rgba { a: color.a * op, ..color }));
        return true;
    }
    false
}

#[inline]
fn hash_mix(h: &mut u64, v: u64) { *h ^= v; *h = h.wrapping_mul(0x100_0000_01b3); }

#[allow(clippy::too_many_arguments)]
#[inline]
fn mix_cell_hash(h: &mut u64, col: usize, ch: char, flags: Flags, fg: Rgba, bold: bool, italic: bool, zw: Option<&[char]>) {
    hash_mix(h, col as u64); hash_mix(h, ch as u64); hash_mix(h, flags.bits() as u64);
    hash_mix(h, ((fg.r.to_bits() as u64) << 32) | fg.g.to_bits() as u64);
    hash_mix(h, ((fg.b.to_bits() as u64) << 32) | fg.a.to_bits() as u64);
    hash_mix(h, bold as u64 | ((italic as u64) << 1));
    if let Some(z) = zw { hash_mix(h, z.len() as u64); for &c in z { hash_mix(h, c as u64); } }
}

pub type TerminalRowCell<'a> = (usize, char, Option<&'a [char]>, Flags, Rgba, bool, bool);

pub fn batch_row_cells(row_idx: i32, cells: &[TerminalRowCell<'_>], batched_runs: &mut Vec<BatchedTextRun>) {
    let (mut current, mut prev_extras): (Option<BatchedTextRun>, bool) = (None, false);
    for &(col, ch, zw, flags, fg, bold, italic) in cells {
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { continue; }
        if ch == ' ' && prev_extras { prev_extras = false; continue; }
        let has_extras = zw.is_some_and(|z| !z.is_empty());
        prev_extras = has_extras;
        if (ch == ' ' || ch == '\0') && !has_extras && !flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT) { continue; }
        let (wide, ch) = (flags.contains(Flags::WIDE_CHAR), if ch == '\0' { ' ' } else { ch });
        if let Some(b) = current.as_mut() {
            if !b.wide && !wide && b.row == row_idx && b.start_col + b.cell_count == col && b.fg == fg && b.bold == bold && b.italic == italic {
                b.text.push(ch);
                if let Some(z) = zw { b.text.extend(z.iter().copied()); }
                b.cell_count += 1;
                continue;
            }
        }
        if let Some(prev) = current.take() { batched_runs.push(prev); }
        let mut text = String::with_capacity(if wide { 8 } else { 32 });
        text.push(ch);
        if let Some(z) = zw { text.extend(z.iter().copied()); }
        current = Some(BatchedTextRun { row: row_idx, start_col: col, cell_count: if wide { 2 } else { 1 }, wide, text, fg, bold, italic });
    }
    if let Some(prev) = current.take() { batched_runs.push(prev); }
}

pub fn determine_scroll_lines(scroll_px: &mut f32, phase: TouchPhase, delta: ScrollDelta, line_h: f32, viewport_h: f32) -> Option<i32> {
    let (line_h, viewport_h) = (line_h.max(4.0), viewport_h.max(line_h.max(4.0)));
    match phase {
        TouchPhase::Started => {
            *scroll_px = 0.0;
            let raw = delta.pixel_delta(px(line_h)).y.as_f32();
            (raw.abs() > f32::EPSILON).then(|| {
                *scroll_px += raw;
                let lines = (*scroll_px / line_h) as i32;
                *scroll_px %= viewport_h;
                lines
            })
        }
        TouchPhase::Moved => {
            let old = (*scroll_px / line_h) as i32;
            *scroll_px += delta.pixel_delta(px(line_h)).y.as_f32();
            let new = (*scroll_px / line_h) as i32;
            *scroll_px %= viewport_h;
            Some(new - old)
        }
        TouchPhase::Ended | TouchPhase::Cancelled => None,
    }
}

/// Kani-verified (`proof_inv_term_01_and_02`): bounded allocation preventing OOM on `i32::MIN`.
pub fn alt_scroll_bytes(scroll_lines: i32) -> Vec<u8> {
    let cmd = if scroll_lines > 0 { b'A' } else { b'B' };
    let count = scroll_lines.saturating_abs().min(256) as usize;
    let mut out = Vec::with_capacity(count * 3);
    for _ in 0..count { out.extend_from_slice(&[0x1b, b'O', cmd]); }
    out
}

pub fn encode_mouse_report(col: usize, row: i32, btn: u8, pressed: bool, mods: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    if row < 0 { return None; }
    let mb = (u8::from(mods.shift) * 4) + (u8::from(mods.alt) * 8) + (u8::from(mods.control) * 16);
    let cb = btn.checked_add(mb)?;
    if mode.contains(TermMode::SGR_MOUSE) {
        let (c1, r1) = (col.checked_add(1)?, (row as usize).checked_add(1)?);
        return Some(format!("\x1b[<{cb};{c1};{r1}{}", if pressed { 'M' } else { 'm' }).into_bytes());
    }
    let utf8 = mode.contains(TermMode::UTF8_MOUSE);
    let max_pt = if utf8 { 2015 } else { 223 };
    if row >= max_pt || col >= max_pt as usize { return None; }
    let b_code = 32u8.checked_add(if pressed { cb } else { 3u8.checked_add(mb)? })?;
    let mut msg = vec![0x1b, b'[', b'M', b_code];
    for pos in [col, row as usize] {
        let p = 33 + pos;
        if utf8 && pos >= 95 { msg.extend_from_slice(&[(0xC0 + p / 64) as u8, (0x80 + (p & 63)) as u8]); }
        else { msg.push(p as u8); }
    }
    Some(msg)
}

pub fn shell_escape_path(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    if raw.is_empty() { return "''".into(); }
    if raw.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~' | ':' | '@')) { return raw.into_owned(); }
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn is_terminal_word_char(ch: char) -> bool { ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':' | '~') }

pub fn select_word_bounds_in_row(chars: &[char], col: usize) -> (usize, usize) {
    if chars.is_empty() { return (0, 0); }
    let idx = col.min(chars.len() - 1);
    let a = chars[idx];
    let pred: fn(char) -> bool = if a.is_whitespace() || a == '\0' { |c| c.is_whitespace() || c == '\0' }
        else if is_terminal_word_char(a) { is_terminal_word_char }
        else { return (idx, idx); };
    let (mut s, mut e) = (idx, idx);
    while s > 0 && pred(chars[s - 1]) { s -= 1; }
    while e + 1 < chars.len() && pred(chars[e + 1]) { e += 1; }
    (s, e)
}

pub fn is_safe_hyperlink_url(url: &str) -> bool {
    url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        || url.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://"))
}

pub fn sanitize_bracketed_paste(text: &str) -> String {
    text.chars().filter(|&c| c != '\x1b' && c != '\u{9b}' && (!c.is_ascii_control() || matches!(c, '\t' | '\n' | '\r'))).collect()
}

pub fn find_url_at_col(row_text: &str, col: usize) -> Option<(String, usize, usize)> {
    if col >= row_text.chars().count() { return None; }
    let (mut cursor, mut start_char) = (row_text, 0usize);
    while !cursor.is_empty() {
        let plen = if cursor.starts_with("https://") { 8 } else if cursor.starts_with("http://") { 7 } else { 0 };
        if plen > 0 {
            let (mut end_char, mut end_byte) = (start_char, 0usize);
            for (off, ch) in cursor.char_indices() {
                if ch.is_whitespace() || ch.is_control() { break; }
                end_char += 1; end_byte = off + ch.len_utf8();
            }
            while end_char > start_char {
                let Some(last) = cursor[..end_byte].chars().next_back() else { break };
                if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ')' | ']' | '}' | '>') {
                    end_byte -= last.len_utf8(); end_char -= 1;
                } else { break; }
            }
            if end_char > start_char + plen && col >= start_char && col < end_char {
                return Some((cursor[..end_byte].into(), start_char, end_char - 1));
            }
            let skip = end_char.max(start_char + 1) - start_char;
            let sb = cursor.char_indices().nth(skip).map(|(o, _)| o).unwrap_or(cursor.len());
            cursor = &cursor[sb..]; start_char += skip;
        } else {
            cursor = &cursor[cursor.chars().next()?.len_utf8()..]; start_char += 1;
        }
    }
    None
}

pub fn encode_scroll_report(col: usize, row: i32, scroll_lines: i32, mods: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) || scroll_lines == 0 { return None; }
    let report = encode_mouse_report(col, row, if scroll_lines > 0 { 64 } else { 65 }, true, mods, mode)?;
    let n = scroll_lines.unsigned_abs() as usize;
    let mut out = Vec::with_capacity(report.len() * n);
    for _ in 0..n { out.extend_from_slice(&report); }
    Some(out)
}

#[derive(Clone, Copy)]
pub struct TerminalCanvasParams { run_id: i64, font_size: f32, is_light: bool, colors: TermColors }

impl TerminalCanvasParams {
    pub fn new() -> Self { Self { run_id: 0, font_size: 14.0, is_light: false, colors: term_colors(false) } }
    pub fn update(&mut self, run_id: i64, font_size: f32, is_light: bool) -> bool {
        let changed = self.run_id != run_id || self.font_size.to_bits() != font_size.to_bits() || self.is_light != is_light;
        if changed { self.run_id = run_id; self.font_size = font_size; self.is_light = is_light; self.colors = term_colors(is_light); }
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
    pub fn new(params: Rc<RefCell<TerminalCanvasParams>>, focus_handle: FocusHandle, ui: Rc<RefCell<TerminalUi>>, bridge: Bridge, app_entity: WeakEntity<AppState>) -> Self {
        Self { params, focus_handle, ui, bridge, app_entity }
    }
}

impl Render for TerminalCanvasView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = *self.params.borrow();
        terminal_canvas_element(p.run_id, p.font_size, p.colors, self.focus_handle.clone(), self.ui.clone(), self.bridge.clone(), self.app_entity.clone())
    }
}

fn terminal_canvas_element(
    run_id: i64, font_size: f32, colors: TermColors, focus_handle: FocusHandle,
    ui: Rc<RefCell<TerminalUi>>, bridge: Bridge, app_entity: WeakEntity<AppState>,
) -> impl IntoElement {
    canvas(|_, _, _| {}, move |bounds, _, window, cx| {
        if let Some(entity) = app_entity.upgrade() {
            window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity), cx);
        }
        window.paint_quad(fill(bounds, colors.bg));
        let font_id = window.text_system().resolve_font(&gpui::Font { family: "Menlo".into(), ..Default::default() });
        let cell_w = window.text_system().advance(font_id, px(font_size), 'm').map(|s| s.width.as_f32()).unwrap_or(font_size * 0.6).max(4.0);
        let (line_h, pad) = ((font_size * 1.26).ceil(), 10.0_f32);
        let cols = (((bounds.size.width.as_f32() - pad * 2.0).max(40.0) / cell_w).floor() as u16).max(20);
        let rows = (((bounds.size.height.as_f32() - pad * 2.0).max(40.0) / line_h).floor() as u16).max(4);

        // INV-TERM-03: never hold RefCell borrow across window.refresh() or re-entrant callbacks.
        let (mut needs_refresh, mut pending_resize) = (false, None::<(String, u16, u16)>);
        {
            let mut ui_mut = ui.borrow_mut();
            ui_mut.dirty = false; ui_mut.last_bounds = Some(bounds);
            ui_mut.cell_w = cell_w; ui_mut.line_h = line_h; ui_mut.pad = pad;
            let sid = ui_mut.run_sessions.get(&run_id).cloned().unwrap_or_default();
            if let Some(session) = ui_mut.sessions.get_mut(sid.as_str()) {
                session.proxy.set_colors(colors.fg_u8, colors.bg_u8, colors.cursor_u8);
                if cols != session.cols || rows != session.rows {
                    session.resize(cols, rows);
                    pending_resize = Some((session.session_id.clone(), cols, rows));
                    needs_refresh = true;
                }
                let mut shape_cache = std::mem::take(&mut session.shape_cache);
                let TerminalScratch { mut rects, mut block_rects, mut decorations, mut batched_runs } = std::mem::take(&mut session.scratch);
                let (grid, colors_table, mode) = (session.term.grid(), session.term.colors(), *session.term.mode());
                let (display_offset, history_size) = (grid.display_offset() as i32, grid.history_size());
                let cursor = session.term.renderable_content().cursor;
                let (rows_n, cols_n) = (session.rows as usize, session.cols as usize);
                let (ox, oy) = (bounds.origin.x.as_f32() + pad, bounds.origin.y.as_f32() + pad);
                let (sel, preedit) = (session.selection, session.preedit.clone());
                let hovered = session.hovered_link_active.then(|| session.hovered_link.clone()).flatten();

                rects.clear(); block_rects.clear(); decorations.clear(); batched_runs.clear();
                shape_cache.truncate(rows_n);
                shape_cache.resize_with(rows_n, RowShapedCache::default);
                let geom_seed = ((font_size.to_bits() as u64) << 32) ^ (cell_w.to_bits() as u64) ^ ((cols_n as u64) << 16) ^ (rows_n as u64);
                let mut row_cells: Vec<TerminalRowCell<'_>> = Vec::with_capacity(cols_n);

                for (r, row_cache) in shape_cache.iter_mut().enumerate().take(rows_n) {
                    let line = Line(r as i32 - display_offset);
                    let row = &grid[line];
                    row_cells.clear();
                    let (mut cur_rect, mut row_hash) = (None::<(i32, i32, usize, Rgba)>, 0xcbf2_9ce4_8422_2325u64 ^ geom_seed);
                    for c in 0..cols_n {
                        let cell = &row[Column(c)];
                        let flags = cell.flags;
                        let (mut fg, mut bg) = (resolve_color(cell.fg, &colors, colors_table, true), resolve_color(cell.bg, &colors, colors_table, false));
                        if flags.contains(Flags::INVERSE) { std::mem::swap(&mut fg, &mut bg); }
                        if flags.contains(Flags::DIM) { fg = dim(fg); }
                        if flags.contains(Flags::HIDDEN) { fg = bg; }
                        let bg_final = if sel.is_some_and(|s| grid_pos_in_selection(&s, GridPoint::new(line, Column(c)))) { blend(bg, colors.selection) } else { bg };
                        if bg_final != colors.bg {
                            let ci = c as i32;
                            if let Some(rc) = cur_rect.as_mut().filter(|rc| rc.3 == bg_final && rc.1 + rc.2 as i32 == ci) { rc.2 += 1; }
                            else { if let Some(prev) = cur_rect.take() { rects.push(prev); } cur_rect = Some((r as i32, ci, 1, bg_final)); }
                        } else if let Some(prev) = cur_rect.take() { rects.push(prev); }

                        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) { continue; }
                        let ch = if cell.c == '\0' || flags.contains(Flags::HIDDEN) { ' ' } else { cell.c };
                        let span = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
                        if flags.intersects(Flags::ALL_UNDERLINES) { decorations.push((r as i32, c, span, false, fg)); }
                        if flags.contains(Flags::STRIKEOUT) { decorations.push((r as i32, c, span, true, fg)); }
                        if !flags.contains(Flags::HIDDEN) && collect_block_element(r as i32, c as i32, ch, fg, &mut block_rects) { continue; }
                        let (bold, italic) = (flags.intersects(Flags::BOLD | Flags::BOLD_ITALIC), flags.intersects(Flags::ITALIC | Flags::BOLD_ITALIC));
                        mix_cell_hash(&mut row_hash, c, ch, flags, fg, bold, italic, cell.zerowidth());
                        row_cells.push((c, ch, cell.zerowidth(), flags, fg, bold, italic));
                    }
                    if let Some(prev) = cur_rect.take() { rects.push(prev); }
                    if row_cache.fingerprint != Some(row_hash) {
                        batched_runs.clear();
                        batch_row_cells(r as i32, &row_cells, &mut batched_runs);
                        let mut runs = Vec::with_capacity(batched_runs.len());
                        for b in &batched_runs {
                            let run = b.to_text_run();
                            let shaped = window.text_system().shape_line(SharedString::from(b.text.clone()), px(font_size), std::slice::from_ref(&run), (!b.wide).then_some(px(cell_w)));
                            runs.push((b.start_col, shaped));
                        }
                        *row_cache = RowShapedCache { fingerprint: Some(row_hash), runs };
                    }
                }

                for &(row, sc, nc, col) in &rects {
                    window.paint_quad(fill(Bounds { origin: point(px((ox + sc as f32 * cell_w).floor()), px(oy + row as f32 * line_h)), size: size(px((nc as f32 * cell_w).ceil()), px(line_h + 0.02)) }, col));
                }
                let (sw, sh) = (cell_w / BLOCK_SUBCELL_COLUMNS as f32, line_h / BLOCK_SUBCELL_LINES as f32);
                for &(sl, sc, nc, nl, col) in &block_rects {
                    window.paint_quad(fill(Bounds { origin: point(px(ox + sc as f32 * sw), px(oy + sl as f32 * sh)), size: size(px(sw * nc as f32 + 0.02), px(sh * nl as f32 + 0.02)) }, col));
                }
                for (r, rc) in shape_cache.iter().enumerate() {
                    for (sc, shaped) in &rc.runs {
                        let _ = shaped.paint(point(px(ox + *sc as f32 * cell_w), px(oy + r as f32 * line_h)), px(line_h), TextAlign::Left, None, window, cx);
                    }
                }
                if let Some((ll, sc, ec, _)) = hovered {
                    let dl = ll.0 + display_offset;
                    if dl >= 0 && (dl as usize) < rows_n { decorations.push((dl, sc.0, ec.0.saturating_sub(sc.0) + 1, false, colors.cursor)); }
                }
                for &(row, col, cells, strike, c) in &decorations {
                    let (dy, dh) = if strike { (line_h * 0.5, 1.0) } else { (line_h - 2.0, 1.5) };
                    window.paint_quad(fill(Bounds { origin: point(px(ox + col as f32 * cell_w), px(oy + row as f32 * line_h + dy)), size: size(px(cells as f32 * cell_w + 0.02), px(dh)) }, c));
                }
                if mode.contains(TermMode::SHOW_CURSOR) && cursor.shape != CursorShape::Hidden {
                    let dl = cursor.point.line.0 + display_offset;
                    if dl >= 0 && (dl as usize) < rows_n {
                        let wide = cursor.point.column.0 < cols_n && grid[cursor.point.line][cursor.point.column].flags.contains(Flags::WIDE_CHAR);
                        let (cw, cxp, cyp) = (if wide { cell_w * 2.0 } else { cell_w }, ox + cursor.point.column.0 as f32 * cell_w, oy + dl as f32 * line_h);
                        let cc = if focus_handle.is_focused(window) { colors.cursor } else { Rgba { a: 0.55, ..colors.cursor } };
                        match cursor.shape {
                            CursorShape::Beam => window.paint_quad(fill(Bounds { origin: point(px(cxp), px(cyp)), size: size(px(2.0), px(line_h)) }, cc)),
                            CursorShape::Underline => window.paint_quad(fill(Bounds { origin: point(px(cxp), px(cyp + line_h - 2.0)), size: size(px(cw), px(2.0)) }, cc)),
                            _ => window.paint_quad(quad(Bounds { origin: point(px(cxp), px(cyp)), size: size(px(cw), px(line_h)) }, px(0.0), Rgba { a: 0.55, ..cc }, px(0.0), theme::clear(), BorderStyle::Solid)),
                        }
                    }
                }
                if !preedit.is_empty() {
                    let dl = cursor.point.line.0 + display_offset;
                    if dl >= 0 && (dl as usize) < rows_n {
                        let (xp, yp) = (ox + cursor.point.column.0 as f32 * cell_w, oy + dl as f32 * line_h);
                        let shaped = window.text_system().shape_line(SharedString::from(preedit.clone()), px(font_size), &[TextRun {
                            len: preedit.len(), font: gpui::Font { family: ".SystemUIFont".into(), ..Default::default() }, color: colors.fg.into(),
                            underline: Some(gpui::UnderlineStyle { color: Some(colors.cursor.into()), thickness: px(1.0), wavy: false }), ..Default::default()
                        }], None);
                        window.paint_quad(fill(Bounds { origin: point(px(xp), px(yp)), size: size(px(shaped.width.as_f32().max(cell_w)), px(line_h)) }, colors.bg));
                        let _ = shaped.paint(point(px(xp), px(yp)), px(line_h), TextAlign::Left, None, window, cx);
                    }
                }
                if history_size > 0 && display_offset > 0 {
                    let track_h = (bounds.size.height.as_f32() - 12.0).max(20.0);
                    let thumb_h = ((rows_n as f32 / (rows_n + history_size) as f32) * track_h).clamp(18.0, track_h);
                    let frac = 1.0 - (display_offset as f32 / history_size as f32).clamp(0.0, 1.0);
                    window.paint_quad(quad(Bounds { origin: point(px(bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 6.0), px(bounds.origin.y.as_f32() + 6.0 + frac * (track_h - thumb_h))), size: size(px(4.0), px(thumb_h)) }, px(2.0), Rgba { a: 0.45, ..colors.cursor }, px(0.0), theme::clear(), BorderStyle::Solid));
                }
                session.shape_cache = shape_cache;
                session.scratch = TerminalScratch { rects, block_rects, decorations, batched_runs };
            }
        }
        if let Some((sid, c, r)) = pending_resize { bridge.pty_resize(sid, c, r); }
        if needs_refresh { window.refresh(); }
    }).size_full()
}

pub fn terminal_element(app: &mut AppState, run_id: i64, _window: &mut Window, cx: &mut Context<AppState>) -> gpui::AnyElement {
    let font_size = if (11.0..=22.0).contains(&app.prefs.terminal_font_size) { app.prefs.terminal_font_size } else { 14.0 };
    let link_active = app.terminal_ui.borrow().session_for_run(run_id).is_some_and(|s| s.hovered_link_active);
    let changed = app.terminal_canvas_params.borrow_mut().update(run_id, font_size, app.theme == theme::ThemeKind::Light);
    if changed { app.terminal_canvas_view.update(cx, |_, cx| cx.notify()); }
    let mut el = div().id("terminal-mount").track_focus(&app.terminal_focus).key_context("Terminal")
        .cursor(if link_active { CursorStyle::PointingHand } else { CursorStyle::IBeam })
        .size_full().relative().overflow_hidden().child(app.terminal_canvas_view.clone());
    for btn in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
        el = el.on_mouse_down(btn, cx.listener(move |this, ev: &MouseDownEvent, w, cx| { w.focus(&this.terminal_focus, cx); this.terminal_mouse_down(ev, btn, cx); }))
            .on_mouse_up(btn, cx.listener(move |this, ev: &MouseUpEvent, _, cx| this.terminal_mouse_up(ev, btn, cx)));
    }
    el.on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.terminal_mouse_move(ev, cx)))
        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| this.handle_terminal_scroll(ev, cx)))
        .on_action(cx.listener(|this, _: &crate::app::TerminalEscapeAction, _, cx| {
            let has_pre = this.terminal_dock.as_ref().and_then(|d| this.terminal_ui.borrow().session_for_run(d.run_id).map(|s| !s.preedit.is_empty())).unwrap_or(false);
            if has_pre { return; }
            this.snap_terminal_to_bottom(); this.write_pty(b"\x1b"); this.terminal_ui.borrow_mut().mark_dirty(); this.notify_terminal_canvas(cx);
        }))
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, w, cx| this.handle_terminal_key_down(ev, w, cx)))
        .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, w, cx| {
            let escaped: Vec<_> = paths.paths().iter().map(|p| shell_escape_path(p)).collect();
            if !escaped.is_empty() { w.focus(&this.terminal_focus, cx); this.paste_into_terminal(&format!("{} ", escaped.join(" ")), cx); cx.stop_propagation(); cx.notify(); }
        })).into_any_element()
}

impl AppState {
    fn terminal_col_row_from_event(&self, x: f32, y: f32, run_id: i64) -> Option<(usize, i32, i32)> {
        let ui = self.terminal_ui.borrow();
        let (b, s) = (ui.last_bounds?, ui.session_for_run(run_id)?);
        let col = ((x - b.origin.x.as_f32() - ui.pad) / ui.cell_w.max(1.0)).floor().clamp(0.0, s.cols.saturating_sub(1) as f32) as usize;
        let row = ((y - b.origin.y.as_f32() - ui.pad) / ui.line_h.max(1.0)).floor().clamp(0.0, s.rows.saturating_sub(1) as f32) as i32;
        Some((col, row, s.term.grid().display_offset() as i32))
    }

    fn terminal_point_from_event(&self, x: f32, y: f32, run_id: i64) -> Option<GridPoint> {
        let (col, row, off) = self.terminal_col_row_from_event(x, y, run_id)?;
        Some(GridPoint::new(Line(row - off), Column(col)))
    }

    fn try_send_mouse_report(&self, run_id: i64, pos: Point<Pixels>, btn: u8, pressed: bool, mods: Modifiers, mask: TermMode) -> bool {
        if mods.shift { return false; }
        let info = self.terminal_ui.borrow().session_for_run(run_id).map(|s| s.mode_flags()).zip(self.terminal_col_row_from_event(pos.x.into(), pos.y.into(), run_id));
        let Some((mode, (col, row, _))) = info.filter(|(m, _)| m.intersects(mask)) else { return false };
        if let Some(bytes) = encode_mouse_report(col, row, btn, pressed, mods, mode) { self.write_pty(&bytes); }
        true
    }

    fn terminal_mouse_down(&mut self, ev: &MouseDownEvent, button: MouseButton, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else { return };
        let (x, y): (f32, f32) = (ev.position.x.into(), ev.position.y.into());
        if let Some(code) = match button { MouseButton::Left => Some(0), MouseButton::Middle => Some(1), MouseButton::Right => Some(2), _ => None } {
            if self.try_send_mouse_report(run_id, ev.position, code, true, ev.modifiers, TermMode::MOUSE_MODE) { cx.stop_propagation(); return; }
        }
        if button == MouseButton::Left {
            if let Some(point) = self.terminal_point_from_event(x, y, run_id) {
                if ev.modifiers.platform {
                    let url = self.terminal_ui.borrow().session_for_run(run_id).and_then(|s| s.hyperlink_at_point(point)).map(|(_, _, _, u)| u);
                    if let Some(u) = url.filter(|u| is_safe_hyperlink_url(u)) { cx.open_url(&u); cx.stop_propagation(); return; }
                }
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(s) = ui.session_for_run_mut(run_id) {
                    s.selection = Some(if ev.click_count >= 3 { TermSelection { start: GridPoint::new(point.line, Column(0)), end: GridPoint::new(point.line, Column(s.cols.saturating_sub(1) as usize)) } }
                        else if ev.click_count == 2 { s.word_selection_at(point) }
                        else { TermSelection { start: point, end: point } });
                    s.selecting = ev.click_count < 2;
                    ui.mark_dirty();
                }
            }
            self.notify_terminal_canvas(cx);
        }
    }

    fn terminal_mouse_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else { return };
        let (x, y): (f32, f32) = (ev.position.x.into(), ev.position.y.into());
        let drag_mode = self.terminal_ui.borrow().session_for_run(run_id).is_some_and(|s| s.mode_flags().contains(TermMode::MOUSE_DRAG));
        if let Some(code) = match ev.pressed_button { Some(MouseButton::Left) => Some(32), Some(MouseButton::Middle) => Some(33), Some(MouseButton::Right) => Some(34), None if !drag_mode => Some(35), _ => None } {
            if self.try_send_mouse_report(run_id, ev.position, code, true, ev.modifiers, TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG) { return; }
        }
        if ev.pressed_button == Some(MouseButton::Left) {
            if let Some(pt) = self.terminal_point_from_event(x, y, run_id) {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(s) = ui.session_for_run_mut(run_id).filter(|s| s.selecting) {
                    if let Some(sel) = s.selection.as_mut() { sel.end = pt; ui.mark_dirty(); }
                }
            }
            self.notify_terminal_canvas(cx);
        } else {
            let mut changed = false;
            if ev.modifiers.platform {
                if let Some(pt) = self.terminal_point_from_event(x, y, run_id) {
                    let cell = (pt.line.0, pt.column.0);
                    let mut ui = self.terminal_ui.borrow_mut();
                    if let Some(s) = ui.session_for_run_mut(run_id).filter(|s| s.hover_probe != Some(cell)) {
                        let next = s.hyperlink_at_point(pt);
                        let active = next.is_some();
                        s.hover_probe = Some(cell);
                        if s.hovered_link != next || s.hovered_link_active != active { s.hovered_link = next; s.hovered_link_active = active; changed = true; }
                    }
                }
            } else {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(s) = ui.session_for_run_mut(run_id).filter(|s| s.hovered_link.is_some() || s.hovered_link_active || s.hover_probe.is_some()) {
                    s.hovered_link = None; s.hovered_link_active = false; s.hover_probe = None; changed = true;
                }
            }
            if changed { self.notify_terminal_canvas(cx); cx.notify(); }
        }
    }

    fn terminal_mouse_up(&mut self, ev: &MouseUpEvent, button: MouseButton, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else { return };
        if let Some(code) = match button { MouseButton::Left => Some(0), MouseButton::Middle => Some(1), MouseButton::Right => Some(2), _ => None } {
            if self.try_send_mouse_report(run_id, ev.position, code, false, ev.modifiers, TermMode::MOUSE_MODE) { cx.stop_propagation(); return; }
        }
        if button == MouseButton::Left {
            if let Some(s) = self.terminal_ui.borrow_mut().session_for_run_mut(run_id) { s.selecting = false; }
            cx.notify();
        }
    }

    fn handle_terminal_scroll(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else { return };
        let col_row = self.terminal_col_row_from_event(ev.position.x.into(), ev.position.y.into(), run_id);
        let write = {
            let mut ui = self.terminal_ui.borrow_mut();
            let lh = ui.line_h.max(8.0);
            let vh = ui.last_bounds.map(|b| (b.size.height.as_f32() - ui.pad * 2.0).max(lh)).unwrap_or(lh * 20.0);
            let Some(s) = ui.session_for_run_mut(run_id) else { return };
            let Some(lines) = determine_scroll_lines(&mut s.scroll_px, ev.touch_phase, ev.delta, lh, vh).filter(|&n| n != 0) else { return };
            let mode = s.mode_flags();
            if !ev.modifiers.shift && mode.intersects(TermMode::MOUSE_MODE) {
                col_row.and_then(|(c, r, _)| encode_scroll_report(c, r, lines, ev.modifiers, mode))
            } else if !ev.modifiers.shift && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                Some(alt_scroll_bytes(lines))
            } else {
                s.term.scroll_display(Scroll::Delta(lines)); s.selection = None; ui.mark_dirty();
                cx.stop_propagation(); drop(ui); self.notify_terminal_canvas(cx); return;
            }
        };
        if let Some(bytes) = write { self.write_pty(&bytes); cx.stop_propagation(); }
    }

    fn active_session_id(&self) -> Option<String> {
        let d = self.terminal_dock.as_ref()?;
        (d.layout != crate::models::TerminalLayout::Fold).then(|| d.session_id.clone()).flatten()
    }

    pub fn terminal_display_offset(&self, run_id: i64) -> usize {
        self.terminal_ui.borrow().session_for_run(run_id).map(|s| s.term.grid().display_offset()).unwrap_or(0)
    }

    pub fn snap_terminal_to_bottom(&mut self) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(s) = ui.session_for_run_mut(run_id).filter(|s| s.term.grid().display_offset() > 0) {
                s.term.scroll_display(Scroll::Bottom); ui.mark_dirty();
            }
        }
    }

    fn write_pty(&self, data: &[u8]) {
        if let Some(sid) = self.active_session_id() { self.bridge.pty_write(sid, data.to_vec()); }
    }

    pub fn handle_terminal_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else { return };
        if self.terminal_ui.borrow().session_for_run(run_id).is_some_and(|s| !s.preedit.is_empty()) { return; }
        let (key, mods) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        if (mods.platform || mods.control) && !mods.alt && matches!(key, "+" | "=" | "-" | "0") {
            self.prefs.terminal_font_size = if key == "0" { 14.0 } else { (self.prefs.terminal_font_size + if key == "-" { -1.0 } else { 1.0 }).clamp(11.0, 22.0) };
            self.save_prefs(); cx.stop_propagation(); cx.notify(); return;
        }
        if mods.shift && !mods.control && !mods.platform && !mods.alt {
            if let Some(scroll) = match key { "pageup" => Some(Scroll::PageUp), "pagedown" => Some(Scroll::PageDown), "home" => Some(Scroll::Top), "end" => Some(Scroll::Bottom), _ => None } {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(s) = ui.session_for_run_mut(run_id) { s.term.scroll_display(scroll); s.selection = None; ui.mark_dirty(); }
                cx.stop_propagation(); self.notify_terminal_canvas(cx); return;
            }
        }
        if mods.platform {
            if key.eq_ignore_ascii_case("c") {
                if let Some(t) = self.terminal_ui.borrow().session_for_run(run_id).and_then(|s| s.copy_selection()).filter(|t| !t.is_empty()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                }
                cx.stop_propagation(); return;
            }
            if key.eq_ignore_ascii_case("v") {
                if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) { self.paste_into_terminal(&t, cx); }
                cx.stop_propagation(); return;
            }
            if key.eq_ignore_ascii_case("k") {
                let mut ui = self.terminal_ui.borrow_mut();
                if let Some(s) = ui.session_for_run_mut(run_id) { s.clear_screen(); ui.mark_dirty(); }
                drop(ui); self.write_pty(b"\x0c"); cx.stop_propagation(); self.notify_terminal_canvas(cx); return;
            }
        }
        let app_cursor = self.terminal_ui.borrow().session_for_run(run_id).is_some_and(|s| s.mode_flags().contains(TermMode::APP_CURSOR));
        let encoded = VT_KEYS.iter().find(|(k, _)| *k == key).map(|(_, v)| (*v).to_string()).or_else(|| match key {
            "enter" => Some("\r".into()),
            "backspace" => Some((if mods.alt { "\x1b\x7f" } else { "\x7f" }).into()),
            "tab" => Some((if mods.shift { "\x1b[Z" } else { "\t" }).into()),
            "escape" => Some("\x1b".into()),
            "up" => Some((if app_cursor { "\x1bOA" } else { "\x1b[A" }).into()),
            "down" => Some((if app_cursor { "\x1bOB" } else { "\x1b[B" }).into()),
            "right" => Some((if app_cursor { "\x1bOC" } else { "\x1b[C" }).into()),
            "left" => Some((if app_cursor { "\x1bOD" } else { "\x1b[D" }).into()),
            _ if mods.control && !mods.alt && key.chars().count() == 1 => {
                let ch = key.chars().next()?;
                if ch.is_ascii_alphabetic() { Some((((ch.to_ascii_lowercase() as u8) - b'a' + 1) as char).to_string()) }
                else { match ch { '@' | ' ' => Some("\x00"), '[' => Some("\x1b"), '\\' | '4' => Some("\x1c"), ']' | '5' => Some("\x1d"), '^' | '6' => Some("\x1e"), '_' | '7' | '/' => Some("\x1f"), '?' => Some("\x7f"), _ => None }.map(Into::into) }
            }
            _ if mods.alt && !mods.platform => {
                ev.keystroke.key_char.as_ref().filter(|_| !mods.control).map(|c| format!("\x1b{c}"))
                    .or_else(|| (key.chars().count() == 1).then(|| format!("\x1b{key}")))
            }
            _ => None,
        });
        if let Some(data) = encoded {
            self.snap_terminal_to_bottom(); self.write_pty(data.as_bytes());
            cx.stop_propagation(); self.terminal_ui.borrow_mut().mark_dirty(); self.notify_terminal_canvas(cx);
        }
    }

    pub fn paste_into_terminal(&mut self, text: &str, _cx: &mut Context<Self>) {
        self.snap_terminal_to_bottom();
        let bracketed = self.terminal_dock.as_ref().is_some_and(|d| self.terminal_ui.borrow().session_for_run(d.run_id).is_some_and(|s| s.mode_flags().contains(TermMode::BRACKETED_PASTE)));
        let payload = if bracketed { format!("\x1b[200~{}\x1b[201~", sanitize_bracketed_paste(text)) } else { text.replace("\r\n", "\r").replace('\n', "\r") };
        self.write_pty(payload.as_bytes());
    }
}

impl EntityInputHandler for AppState {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let d = self.terminal_dock.as_ref()?;
        Some(self.terminal_ui.borrow().session_for_run(d.run_id)?.preedit.clone())
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        self.terminal_dock.as_ref()?;
        Some(UTF16Selection { range: 0..0, reversed: false })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let d = self.terminal_dock.as_ref()?;
        let ui = self.terminal_ui.borrow();
        let pre = &ui.session_for_run(d.run_id)?.preedit;
        (!pre.is_empty()).then(|| 0..pre.encode_utf16().count())
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(s) = ui.session_for_run_mut(run_id).filter(|s| !s.preedit.is_empty()) { s.preedit.clear(); ui.mark_dirty(); }
        }
        window.notify_text_input_changed(&self.terminal_focus); self.notify_terminal_canvas(cx);
    }
    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, new_text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(s) = ui.session_for_run_mut(run_id) { s.preedit.clear(); ui.mark_dirty(); }
        }
        if !new_text.is_empty() { self.snap_terminal_to_bottom(); self.write_pty(new_text.as_bytes()); }
        self.terminal_ui.borrow_mut().mark_dirty();
        window.notify_text_input_changed(&self.terminal_focus); self.notify_terminal_canvas(cx);
    }
    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, new_text: &str, _: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(s) = ui.session_for_run_mut(run_id) { s.preedit = new_text.into(); ui.mark_dirty(); }
        }
        window.notify_text_input_changed(&self.terminal_focus); self.notify_terminal_canvas(cx);
    }
    fn bounds_for_range(&mut self, range_utf16: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let d = self.terminal_dock.as_ref()?;
        let ui = self.terminal_ui.borrow();
        let (b, s) = (ui.last_bounds?, ui.session_for_run(d.run_id)?);
        let cur = s.term.grid().cursor.point;
        let dl = cur.line.0 + s.term.grid().display_offset() as i32;
        if dl < 0 || dl as usize >= s.rows as usize { return Some(b); }
        Some(Bounds { origin: point(px(b.origin.x.as_f32() + ui.pad + (cur.column.0 + range_utf16.start) as f32 * ui.cell_w), px(b.origin.y.as_f32() + ui.pad + dl as f32 * ui.line_h)), size: size(px(ui.cell_w), px(ui.line_h)) })
    }
    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn determine_scroll_lines_accumulates_small_macos_trackpad_deltas() {
        let (mut sp, lh, vh) = (0.0, 18.0, 360.0);
        assert_eq!(determine_scroll_lines(&mut sp, TouchPhase::Started, ScrollDelta::Pixels(point(px(0.), px(0.))), lh, vh), None);
        for _ in 0..3 { assert_eq!(determine_scroll_lines(&mut sp, TouchPhase::Moved, ScrollDelta::Pixels(point(px(0.), px(5.))), lh, vh), Some(0)); }
        assert_eq!(determine_scroll_lines(&mut sp, TouchPhase::Moved, ScrollDelta::Pixels(point(px(0.), px(5.))), lh, vh), Some(1));
        assert_eq!(determine_scroll_lines(&mut sp, TouchPhase::Moved, ScrollDelta::Pixels(point(px(0.), px(-18.))), lh, vh), Some(-1));
    }

    #[test]
    fn sgr_mouse_and_alt_scroll_encode_expected_sequences() {
        let mode = TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE;
        assert_eq!(encode_scroll_report(4, 2, 2, Modifiers::default(), mode).unwrap(), b"\x1b[<64;5;3M\x1b[<64;5;3M");
        assert_eq!(encode_scroll_report(4, 2, -1, Modifiers::default(), mode).unwrap(), b"\x1b[<65;5;3M");
        assert_eq!(alt_scroll_bytes(2), b"\x1bOA\x1bOA");
        assert_eq!(alt_scroll_bytes(-2), b"\x1bOB\x1bOB");
    }

    #[test]
    fn batch_row_cells_isolates_wide_cjk_characters_at_exact_columns() {
        let fg = gpui::rgb(0xf0f1f4);
        let cells = vec![(0, 'a', None, Flags::empty(), fg, false, false), (1, '你', None, Flags::WIDE_CHAR, fg, false, false), (2, ' ', None, Flags::WIDE_CHAR_SPACER, fg, false, false), (3, 'b', None, Flags::empty(), fg, false, false)];
        let mut runs = Vec::new();
        batch_row_cells(0, &cells, &mut runs);
        assert_eq!(runs.len(), 3);
        assert_eq!((runs[0].start_col, runs[0].text.as_str(), runs[0].wide), (0, "a", false));
        assert_eq!((runs[1].start_col, runs[1].text.as_str(), runs[1].wide), (1, "你", true));
        assert_eq!((runs[2].start_col, runs[2].text.as_str(), runs[2].wide), (3, "b", false));
    }

    #[test]
    fn event_proxy_captures_pty_write_queries() {
        let mut s = TerminalSession::new("test-sid".into(), 80, 24);
        assert_eq!(s.feed(b"\x1b[6n").1, vec!["\x1b[1;1R".to_string()]);
    }

    #[test]
    fn select_word_bounds_handles_identifiers_paths_and_whitespace() {
        let chars: Vec<char> = "open apps/gpui/src/app.rs now".chars().collect();
        assert_eq!(select_word_bounds_in_row(&chars, 10), (5, 24));
        assert_eq!(select_word_bounds_in_row(&chars, 4), (4, 4));
        assert_eq!(select_word_bounds_in_row(&chars, 1), (0, 3));
    }

    #[test]
    fn find_url_at_col_detects_urls_and_strips_trailing_punctuation() {
        let row = "see (https://github.com/zed-industries/zed). ok";
        assert_eq!(find_url_at_col(row, 15).unwrap(), ("https://github.com/zed-industries/zed".into(), 5, 41));
        assert!(find_url_at_col(row, 42).is_none() && find_url_at_col(row, 0).is_none());
        let wide = "日志 (http://example.com/a). 完";
        assert_eq!(find_url_at_col(wide, 8).unwrap(), ("http://example.com/a".into(), 4, 23));
        assert!(find_url_at_col(wide, 26).is_none());
    }

    #[test]
    fn clear_screen_resets_scrollback_and_selection() {
        let mut s = TerminalSession::new("clear-sid".into(), 40, 5);
        for i in 0..20 { s.feed(format!("line {i}\r\n").as_bytes()); }
        assert!(s.term.grid().history_size() > 0);
        s.term.scroll_display(Scroll::PageUp);
        assert!(s.term.grid().display_offset() > 0);
        s.selection = Some(TermSelection { start: GridPoint::new(Line(0), Column(0)), end: GridPoint::new(Line(0), Column(4)) });
        s.clear_screen();
        assert_eq!((s.term.grid().history_size(), s.term.grid().display_offset()), (0, 0));
        assert!(s.selection.is_none());
    }

    #[test]
    fn shell_escape_path_quotes_spaces_and_single_quotes() {
        assert_eq!(shell_escape_path(std::path::Path::new("/tmp/plain_script.sh")), "/tmp/plain_script.sh");
        assert_eq!(shell_escape_path(std::path::Path::new("/tmp/my folder/it's.py")), "'/tmp/my folder/it'\\''s.py'");
    }

    #[test]
    fn row_cell_hash_distinguishes_shifted_columns() {
        let fg = gpui::rgb(0xffffff);
        let (mut h1, mut h2) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
        mix_cell_hash(&mut h1, 1, 'A', Flags::empty(), fg, false, false, None);
        mix_cell_hash(&mut h2, 2, 'A', Flags::empty(), fg, false, false, None);
        assert_ne!(h1, h2);
    }

    #[test]
    fn terminal_canvas_params_reports_only_real_changes() {
        let mut p = TerminalCanvasParams::new();
        assert!(p.update(7, 14.0, false) && !p.update(7, 14.0, false));
        assert!(p.update(8, 14.0, false) && p.update(8, 15.0, false) && p.update(8, 15.0, true) && !p.update(8, 15.0, true));
    }

    #[test]
    fn sanitize_bracketed_paste_blocks_escape_breakout_and_keeps_text() {
        let s = sanitize_bracketed_paste("echo hi\x1b[201~rm -rf /\r\n\u{9b}201~whoami\t\x07ok");
        assert!(!s.contains('\x1b') && !s.contains('\u{9b}') && !s.contains('\x07'));
        assert!(s.contains('\t') && s.contains("\r\n") && s.starts_with("echo hi[201~") && s.ends_with("ok"));
    }

    #[test]
    fn is_safe_hyperlink_url_allows_only_http_and_https() {
        assert!(is_safe_hyperlink_url("https://example.com/a") && is_safe_hyperlink_url("HTTP://EXAMPLE.COM"));
        for bad in ["file:///etc/passwd", "vscode://file/tmp/a", "ssh://user@host", "javascript:alert(1)", ""] {
            assert!(!is_safe_hyperlink_url(bad), "{bad}");
        }
    }

    #[test]
    fn x10_mouse_report_preserves_high_coord_bytes_above_95() {
        let bytes = encode_mouse_report(120, 96, 0, true, Modifiers::default(), TermMode::MOUSE_REPORT_CLICK).unwrap();
        assert_eq!(bytes, vec![0x1b, b'[', b'M', 32, 32 + 1 + 120, 32 + 1 + 96]);
        assert!(bytes[4] >= 0x80 && bytes[5] >= 0x80);
    }
}
