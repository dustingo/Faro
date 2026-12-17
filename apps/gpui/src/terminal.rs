use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, Rgb};
use gpui::{
    canvas, div, fill, point, px, quad, size, BorderStyle, Bounds,
    ClipboardItem, Context, ElementInputHandler, EntityInputHandler, FontStyle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Rgba, ScrollEvent, ScrollDelta, SharedString, Styled, TextAlign, TextRun, UTF16Selection, Window,
};

use crate::icons;
use crate::state::AppState;
use crate::theme::{self, Palette};
use crate::terminal_help::terminal_hint_detector;

#[derive(Clone)]
pub struct EventProxy;
impl EventListener for EventProxy {}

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
}

impl TerminalSession {
    fn new(session_id: String, cols: u16, rows: u16) -> Self {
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
        let term = Term::new(config, &dims, EventProxy);
        Self {
            session_id,
            term,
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
        }
    }

    fn feed(&mut self, bytes: &[u8]) -> Option<String> {
        {
            let Self { parser, term, .. } = self;
            parser.advance(term, bytes);
        }
        if !bytes.is_empty() {
            let text = String::from_utf8_lossy(bytes);
            let hint = (self.hint_detector)(&text);
            if !hint.is_empty() {
                self.hint = Some(hint.clone());
                return Some(hint);
            }
        }
        None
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
    }

    fn mode_flags(&self) -> alacritty_terminal::term::TermMode {
        *self.term.mode()
    }

    pub fn copy_selection(&self) -> Option<String> {
        let sel = self.selection?;
        let grid = self.term.grid();
        let (start, end) = if (sel.start.line.0, sel.start.column.0)
            <= (sel.end.line.0, sel.end.column.0)
        {
            (sel.start, sel.end)
        } else {
            (sel.end, sel.start)
        };
        let mut out = String::new();
        for line_idx in start.line.0..=end.line.0 {
            let line = Line(line_idx);
            let row = &grid[line];
            let col_start = if line_idx == start.line.0 {
                start.column.0
            } else {
                0
            };
            let col_end = if line_idx == end.line.0 {
                end.column.0
            } else {
                grid.columns().saturating_sub(1)
            };
            let mut line_text = String::new();
            for c in col_start..=col_end.min(grid.columns().saturating_sub(1)) {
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
            if line_idx != end.line.0 {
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
    pub pending_resize: Option<(String, u16, u16)>,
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
            pending_resize: None,
            last_bounds: None,
            cell_w: 8.4,
            line_h: 17.6,
            pad: 10.0,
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

    pub fn feed(&mut self, session_id: &str, bytes: &[u8]) -> Option<String> {
        self.dirty = true;
        let session = self.sessions.get_mut(session_id)?;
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
            let _ = session.feed(b"\r\n\x1b[2m[\xe8\xbf\x9b\xe7\xa8\x8b\xe5\xb7\xb2\xe9\x80\x80\xe5\x87\xba]\x1b[0m");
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

fn ansi_rgb(index: u8) -> Rgba {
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
        return Rgba {
            r: c[0] as f32 / 255.0,
            g: c[1] as f32 / 255.0,
            b: c[2] as f32 / 255.0,
            a: 1.0,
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
        return Rgba {
            r: cv(r) as f32 / 255.0,
            g: cv(g) as f32 / 255.0,
            b: cv(b) as f32 / 255.0,
            a: 1.0,
        };
    }
    let level = index - 232;
    let v = 8 + level * 10;
    Rgba {
        r: v as f32 / 255.0,
        g: v as f32 / 255.0,
        b: v as f32 / 255.0,
        a: 1.0,
    }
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
}

fn term_colors(_pal: &Palette, is_light: bool) -> TermColors {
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
        }
    }
}

fn resolve_color(color: Color, colors: &TermColors, term_colors_table: &alacritty_terminal::term::color::Colors, is_fg: bool) -> Rgba {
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
                    if is_fg { colors.fg } else { colors.bg }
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

pub fn terminal_element(
    app: &mut AppState,
    run_id: i64,
    _window: &mut Window,
    cx: &mut Context<AppState>,
) -> gpui::AnyElement {
    let pal = *theme::palette(app.theme);
    let is_light = app.theme == theme::ThemeKind::Light;
    let font_size = if (11.0..=22.0).contains(&app.prefs.terminal_font_size) {
        app.prefs.terminal_font_size
    } else {
        14.0
    };
    let focus_handle = app.terminal_focus.clone();
    let ui = app.terminal_ui.clone();
    let entity = cx.entity();
    let colors = term_colors(&pal, is_light);

    let canvas_el = canvas(
        move |_bounds, _window, _cx| {},
        move |bounds, _, window, cx| {
            // Register IME input handler when focused.
            window.handle_input(
                &focus_handle,
                ElementInputHandler::new(bounds, entity.clone()),
                cx,
            );

            // Paint background.
            window.paint_quad(fill(bounds, colors.bg));

            let cell_w = font_size * 0.6;
            let line_h = font_size * 1.26;
            let pad = 10.0_f32;
            let avail_w = (bounds.size.width.as_f32() - pad * 2.0).max(40.0);
            let avail_h = (bounds.size.height.as_f32() - pad * 2.0).max(40.0);
            let cols = ((avail_w / cell_w).floor() as u16).max(20);
            let rows = ((avail_h / line_h).floor() as u16).max(4);

            let mut ui_mut = ui.borrow_mut();
            ui_mut.last_bounds = Some(bounds);
            ui_mut.cell_w = cell_w;
            ui_mut.line_h = line_h;
            ui_mut.pad = pad;
            let sid_for_run = ui_mut.run_sessions.get(&run_id).cloned().unwrap_or_default();
            let ui_ref = &mut *ui_mut;
            if let Some(session) = ui_ref.sessions.get_mut(sid_for_run.as_str()) {
                if cols != session.cols || rows != session.rows {
                    session.resize(cols, rows);
                    let sid = session.session_id.clone();
                    ui_ref.pending_resize = Some((sid, cols, rows));
                    window.refresh();
                }
                let term = &session.term;
                let grid = term.grid();
                let display_offset = grid.display_offset() as i32;
                let colors_table = term.colors();
                let mode = term.mode();
                let cursor = term.renderable_content().cursor;
                let cursor_shape = cursor.shape;
                let cursor_point = cursor.point;
                let selection = session.selection;
                let preedit = session.preedit.clone();
                let rows_n = session.rows as usize;
                let cols_n = session.cols as usize;

                for r in 0..rows_n {
                    let line = Line(r as i32 - display_offset);
                    let row = &grid[line];
                    let y = bounds.origin.y.as_f32() + pad + r as f32 * line_h;
                    let mut text = String::new();
                    let mut runs: Vec<TextRun> = Vec::new();
                    let mut run_len = 0usize;
                    let mut last_style: Option<(Rgba, bool, bool)> = None;

                    for c in 0..cols_n {
                        let cell: &Cell = &row[Column(c)];
                        let flags = cell.flags;
                        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                            continue;
                        }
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
                            let bx = bounds.origin.x.as_f32() + pad + c as f32 * cell_w;
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(px(bx), px(y)),
                                    size: size(px(cell_w + 0.02), px(line_h + 0.02)),
                                },
                                bg_final,
                            ));
                        }
                        let ch = if cell.c == '\0' || flags.contains(Flags::HIDDEN) {
                            ' '
                        } else {
                            cell.c
                        };
                        let bold = flags.intersects(Flags::BOLD | Flags::BOLD_ITALIC);
                        let italic = flags.intersects(Flags::ITALIC | Flags::BOLD_ITALIC);
                        let style_key = (fg, bold, italic);
                        if last_style != Some(style_key) {
                            if let Some((prev_fg, prev_bold, prev_italic)) = last_style {
                                if run_len > 0 {
                                    runs.push(TextRun {
                                        len: run_len,
                                        font: gpui::Font {
                                            family: "Menlo".into(),
                                            weight: if prev_bold {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::NORMAL
                                            },
                                            style: if prev_italic {
                                                FontStyle::Italic
                                            } else {
                                                FontStyle::Normal
                                            },
                                            ..Default::default()
                                        },
                                        color: prev_fg.into(),
                                        ..Default::default()
                                    });
                                }
                            }
                            run_len = 0;
                            last_style = Some(style_key);
                        }
                        text.push(ch);
                        run_len += ch.len_utf8();
                        if let Some(extra) = cell.zerowidth() {
                            for zc in extra {
                                text.push(*zc);
                                run_len += zc.len_utf8();
                            }
                        }
                        if flags.intersects(Flags::ALL_UNDERLINES) {
                            let bx = bounds.origin.x.as_f32() + pad + c as f32 * cell_w;
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(px(bx), px(y + line_h - 2.0)),
                                    size: size(px(cell_w + 0.02), px(1.5)),
                                },
                                fg,
                            ));
                        }
                        if flags.contains(Flags::STRIKEOUT) {
                            let bx = bounds.origin.x.as_f32() + pad + c as f32 * cell_w;
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(px(bx), px(y + line_h * 0.5)),
                                    size: size(px(cell_w + 0.02), px(1.0)),
                                },
                                fg,
                            ));
                        }
                    }
                    if let Some((prev_fg, prev_bold, prev_italic)) = last_style {
                        if run_len > 0 {
                            runs.push(TextRun {
                                len: run_len,
                                font: gpui::Font {
                                    family: "Menlo".into(),
                                    weight: if prev_bold {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    },
                                    style: if prev_italic {
                                        FontStyle::Italic
                                    } else {
                                        FontStyle::Normal
                                    },
                                    ..Default::default()
                                },
                                color: prev_fg.into(),
                                ..Default::default()
                            });
                        }
                    }
                    if !text.is_empty() {
                        let shaped = window.text_system().shape_line(
                            SharedString::from(text),
                            px(font_size),
                            &runs,
                            None,
                        );
                        let _ = shaped.paint(
                            point(bounds.origin.x + px(pad), px(y)),
                            px(line_h),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }

                // Cursor
                if mode.contains(alacritty_terminal::term::TermMode::SHOW_CURSOR)
                    && cursor_shape != CursorShape::Hidden
                {
                    let display_line = cursor_point.line.0 + display_offset;
                    if display_line >= 0 && (display_line as usize) < rows_n {
                        let cx_pos = bounds.origin.x.as_f32()
                            + pad
                            + cursor_point.column.0 as f32 * cell_w;
                        let cy_pos = bounds.origin.y.as_f32() + pad + display_line as f32 * line_h;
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
                                        size: size(px(cell_w), px(2.0)),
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
                                        size: size(px(cell_w), px(line_h)),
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

                // IME preedit overlay at cursor
                if !preedit.is_empty() {
                    let display_line = cursor_point.line.0 + display_offset;
                    if display_line >= 0 && (display_line as usize) < rows_n {
                        let px_pos = bounds.origin.x.as_f32()
                            + pad
                            + cursor_point.column.0 as f32 * cell_w;
                        let py_pos = bounds.origin.y.as_f32() + pad + display_line as f32 * line_h;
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
            } else {
                // No session yet: still draw background.
            }
        },
    )
    .size_full();

    let _ = pal;
    let _ = icons::icon("spark", 16., pal.ink);

    div()
        .id("terminal-mount")
        .track_focus(&app.terminal_focus)
        .key_context("Terminal")
        .size_full()
        .relative()
        .overflow_hidden()
        .child(canvas_el)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                window.focus(&this.terminal_focus, cx);
                this.terminal_begin_selection(ev, cx);
            }),
        )
        .on_mouse_move(
            cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.terminal_update_selection(ev, cx);
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                let mut ui = this.terminal_ui.borrow_mut();
                if let Some(run_id) = this.terminal_dock.as_ref().map(|d| d.run_id) {
                    if let Some(session) = ui.session_for_run_mut(run_id) {
                        session.selecting = false;
                    }
                }
                cx.notify();
            }),
        )
        .on_scroll(cx.listener(|this, ev: &ScrollEvent, _window, cx| {
            let delta_lines = match ev.delta {
                ScrollDelta::Lines(p) => p.y,
                ScrollDelta::Pixels(p) => p.y.as_f32() / this.terminal_ui.borrow().line_h.max(8.0),
            };
            let lines = delta_lines.round() as i32;
            if lines == 0 {
                return;
            }
            let mut ui = this.terminal_ui.borrow_mut();
            if let Some(run_id) = this.terminal_dock.as_ref().map(|d| d.run_id) {
                if let Some(session) = ui.session_for_run_mut(run_id) {
                    session
                        .term
                        .scroll_display(Scroll::Delta(-lines.signum() * lines.abs()));
                    session.selection = None;
                    ui.mark_dirty();
                    cx.notify();
                }
            }
        }))
        .on_action(cx.listener(|this, _: &crate::app::TerminalEscapeAction, _window, cx| {
            this.write_pty("\x1b");
            this.terminal_ui.borrow_mut().mark_dirty();
            cx.notify();
        }))
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            this.handle_terminal_key_down(ev, window, cx);
        }))
        .into_any_element()
}

impl AppState {
    fn terminal_point_from_event(&self, x: f32, y: f32, run_id: i64) -> Option<GridPoint> {
        let ui = self.terminal_ui.borrow();
        let bounds = ui.last_bounds?;
        let session = ui.session_for_run(run_id)?;
        let col = ((x - bounds.origin.x.as_f32() - ui.pad) / ui.cell_w.max(1.0))
            .floor()
            .clamp(0.0, (session.cols.saturating_sub(1)) as f32) as usize;
        let row = ((y - bounds.origin.y.as_f32() - ui.pad) / ui.line_h.max(1.0))
            .floor()
            .clamp(0.0, (session.rows.saturating_sub(1)) as f32) as usize;
        let display_offset = session.term.grid().display_offset() as i32;
        let line = Line(row as i32 - display_offset);
        Some(GridPoint::new(line, Column(col)))
    }

    fn terminal_begin_selection(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else {
            return;
        };
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();
        let point = self.terminal_point_from_event(x, y, run_id);
        if let Some(point) = point {
            let mut ui = self.terminal_ui.borrow_mut();
            if let Some(session) = ui.session_for_run_mut(run_id) {
                session.selection = Some(TermSelection {
                    start: point,
                    end: point,
                });
                session.selecting = true;
                ui.mark_dirty();
            }
        }
        cx.notify();
    }

    fn terminal_update_selection(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) else {
            return;
        };
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();
        let point = self.terminal_point_from_event(x, y, run_id);
        if let Some(point) = point {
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
        cx.notify();
    }

    fn active_session_id(&self) -> Option<String> {
        let dock = self.terminal_dock.as_ref()?;
        if dock.layout == crate::models::TerminalLayout::Fold {
            return None;
        }
        dock.session_id.clone()
    }

    fn write_pty(&self, data: &str) {
        if let Some(session_id) = self.active_session_id() {
            self.bridge.pty_write(session_id, data.to_string());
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
        let key = ev.keystroke.key.as_str();
        let mods = ev.keystroke.modifiers;
        let is_primary = mods.platform || mods.control;

        // Font zoom shortcuts (Cmd/Ctrl + =/-/0)
        if is_primary && !mods.alt && matches!(key, "+" | "=" | "-" | "0") {
            let next = if key == "0" {
                14.0
            } else {
                (self.prefs.terminal_font_size
                    + if key == "-" { -1.0 } else { 1.0 })
                .clamp(11.0, 22.0)
            };
            self.prefs.terminal_font_size = next;
            self.save_prefs();
            cx.stop_propagation();
            cx.notify();
            return;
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
            cx.stop_propagation();
            return;
        }

        let app_cursor = self
            .terminal_ui
            .borrow()
            .session_for_run(self.terminal_dock.as_ref().map(|d| d.run_id).unwrap_or(-1))
            .map(|s| {
                s.mode_flags()
                    .contains(alacritty_terminal::term::TermMode::APP_CURSOR)
            })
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
            self.write_pty(&data);
            cx.stop_propagation();
            self.terminal_ui.borrow_mut().mark_dirty();
            cx.notify();
        }
    }

    pub fn paste_into_terminal(&mut self, text: &str, _cx: &mut Context<Self>) {
        let bracketed = self
            .terminal_ui
            .borrow()
            .session_for_run(self.terminal_dock.as_ref().map(|d| d.run_id).unwrap_or(-1))
            .map(|s| {
                s.mode_flags()
                    .contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE)
            })
            .unwrap_or(false);
        let payload = if bracketed {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        self.write_pty(&payload);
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
        None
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
            if let Some(session) = self.terminal_ui.borrow_mut().session_for_run_mut(run_id) {
                if !session.preedit.is_empty() {
                    session.preedit.clear();
                    self.terminal_ui.borrow_mut().mark_dirty();
                }
            }
        }
        window.notify_text_input_changed(&self.terminal_focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(run_id) = self.terminal_dock.as_ref().map(|d| d.run_id) {
            if let Some(session) = self.terminal_ui.borrow_mut().session_for_run_mut(run_id) {
                session.preedit.clear();
                self.terminal_ui.borrow_mut().mark_dirty();
            }
        }
        if !new_text.is_empty() {
            self.write_pty(new_text);
        }
        self.terminal_ui.borrow_mut().mark_dirty();
        window.notify_text_input_changed(&self.terminal_focus);
        cx.notify();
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
            if let Some(session) = self.terminal_ui.borrow_mut().session_for_run_mut(run_id) {
                session.preedit = new_text.to_string();
                self.terminal_ui.borrow_mut().mark_dirty();
            }
        }
        window.notify_text_input_changed(&self.terminal_focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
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
        let x = bounds.origin.x.as_f32() + ui.pad + cursor.column.0 as f32 * ui.cell_w;
        let y = bounds.origin.y.as_f32() + ui.pad + display_line as f32 * ui.line_h;
        Some(Bounds {
            origin: point(px(x), px(y + ui.line_h)),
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
