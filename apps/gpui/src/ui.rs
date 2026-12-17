use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, size, AnyElement, App, Bounds, Context, Div,
    ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Rgba,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, Textarea};

use crate::icons;
use crate::state::{AppState, DropdownOption, DropdownState, InputRef};
use crate::theme::{self, Palette};
use crate::theme::ThemeKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Normal,
    Primary,
    Ghost,
    Danger,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    p: &Palette,
    kind: BtnKind,
    disabled: bool,
) -> Stateful<Div> {
    let (bg, border, fg, hover_bg): (Option<Rgba>, Rgba, Rgba, Rgba) = match kind {
        BtnKind::Primary => (Some(p.primary_bg), p.primary_bg, p.primary_fg, p.primary_hover),
        BtnKind::Danger => (
            Some(crate::theme::clear()),
            rgba_of(248, 113, 113, 0.35),
            p.crit,
            p.crit_tint,
        ),
        BtnKind::Ghost => (Some(crate::theme::clear()), crate::theme::clear(), p.ink_secondary, p.hover_bg),
        BtnKind::Normal => (Some(crate::theme::clear()), p.hairline_strong, p.ink, p.hover_bg),
    };
    let el = div()
        .id(id)
        .h(px(34.))
        .px(px(13.))
        .rounded(px(11.))
        .border_1()
        .border_color(border)
        .bg(bg.unwrap_or(crate::theme::clear()))
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .whitespace_nowrap()
        .child(label.into())
        .hover(move |style| style.bg(hover_bg));
    if disabled {
        el.opacity(0.5)
    } else {
        el.cursor_pointer()
    }
}

pub fn rgba_of(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: &'static str,
    size: f32,
    p: &Palette,
    color: Option<Rgba>,
) -> Stateful<Div> {
    let fg = color.unwrap_or(p.ink_muted);
    let hover_fg = p.ink;
    div()
        .id(id)
        .size(px(28.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .text_color(fg)
        .hover(move |style| style.bg(p.active_bg).text_color(hover_fg))
        .child(icons::icon(icon_name, size, fg))
}

pub fn mono_pill(text: impl Into<SharedString>, p: &Palette, color: Option<Rgba>) -> Div {
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(p.pill_bg)
        .text_size(px(12.5))
        .font_family(theme::mono_font())
        .text_color(color.unwrap_or(p.ink))
        .whitespace_nowrap()
        .child(text.into())
}

pub fn field_wrap(label: impl Into<SharedString>, p: &Palette, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .mb(px(12.))
        .child(
            div()
                .text_size(px(13.))
                .text_color(p.ink_secondary)
                .child(label.into()),
        )
        .child(control)
}

pub fn hint_text(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .text_size(px(12.))
        .text_color(p.ink_muted)
        .line_height(px(18.))
        .child(text.into())
}

pub fn switch_control(
    id: impl Into<ElementId>,
    on: bool,
    p: &Palette,
) -> Stateful<Div> {
    let track = if on { p.ok } else { p.hairline_strong };
    let knob_x = if on { 16.0 } else { 2.0 };
    div()
        .id(id)
        .w(px(32.))
        .h(px(18.))
        .flex_shrink_0()
        .rounded(px(9.))
        .bg(track)
        .relative()
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left(px(knob_x))
                .top(px(2.))
                .size(px(14.))
                .rounded(px(7.))
                .bg(if on { p.canvas_bg } else { p.ink_secondary }),
        )
}

pub fn checkbox_control(
    id: impl Into<ElementId>,
    checked: bool,
    p: &Palette,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let box_bg = if checked { p.primary_bg } else { crate::theme::clear() };
    let box_fg = if checked { p.primary_fg } else { p.ink_muted };
    let border = if checked { p.primary_bg } else { p.hairline_strong };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .child(
            div()
                .size(px(15.))
                .rounded(px(4.))
                .border_1()
                .border_color(border)
                .bg(box_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_color(box_fg)
                .when(checked, |this| this.child(icons::icon("check", 11., box_fg))),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(p.ink_secondary)
                .child(label.into()),
        )
}

pub fn divider(p: &Palette) -> Div {
    div().h(px(1.)).w_full().bg(p.hairline)
}

/// Crisp pixel-art animal avatar painted directly with quads (run-length encoded rows).
pub fn avatar(avatar_id: Option<&str>, size_px: f32) -> AnyElement {
    let (w, h, rgba) = crate::studio::render_animal_avatar_rgba(avatar_id);
    let mut spans: Vec<(u32, u32, u32, Rgba)> = Vec::new();
    let wu = w as usize;
    let hu = h as usize;
    for y in 0..hu {
        let mut x = 0usize;
        while x < wu {
            let idx = (y * wu + x) * 4;
            let color = Rgba {
                r: rgba[idx] as f32 / 255.0,
                g: rgba[idx + 1] as f32 / 255.0,
                b: rgba[idx + 2] as f32 / 255.0,
                a: rgba[idx + 3] as f32 / 255.0,
            };
            let mut len = 1usize;
            while x + len < wu {
                let nidx = (y * wu + x + len) * 4;
                if rgba[nidx] == rgba[idx]
                    && rgba[nidx + 1] == rgba[idx + 1]
                    && rgba[nidx + 2] == rgba[idx + 2]
                    && rgba[nidx + 3] == rgba[idx + 3]
                {
                    len += 1;
                } else {
                    break;
                }
            }
            if rgba[idx + 3] > 0 {
                spans.push((x as u32, y as u32, len as u32, color));
            }
            x += len;
        }
    }
    let radius = size_px * 0.28;
    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px(radius))
        .overflow_hidden()
        .flex_shrink_0()
        .child(
            canvas(
                move |_bounds, _window, _cx| {},
                move |bounds, _, window, _| {
                    let cw = bounds.size.width.as_f32() / w as f32;
                    let ch = bounds.size.height.as_f32() / h as f32;
                    for (x, y, len, color) in &spans {
                        let b = Bounds {
                            origin: point(
                                bounds.origin.x + px(*x as f32 * cw),
                                bounds.origin.y + px(*y as f32 * ch),
                            ),
                            size: size(
                                px(*len as f32 * cw + 0.02),
                                px(ch + 0.02),
                            ),
                        };
                        window.paint_quad(fill(b, *color));
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

pub fn render_input_ref(
    input: &InputRef,
    pal: &Palette,
    height: f32,
) -> AnyElement {
    match input {
        InputRef::Single(state) => {
            let el = Input::new(state)
                .appearance(true)
                .bordered(false)
                .cleanable(false)
                .h(px(height))
                .w_full()
                .bg(pal.canvas_bg)
                .text_color(pal.ink)
                .text_size(px(13.))
                .rounded(px(7.));
            div()
                .w_full()
                .rounded(px(7.))
                .border_1()
                .border_color(pal.hairline_strong)
                .bg(pal.canvas_bg)
                .overflow_hidden()
                .child(el)
                .into_any_element()
        }
        InputRef::Multi(state) => {
            let el = Textarea::new(state)
                .appearance(false)
                .bordered(false)
                .h(px(height))
                .w_full()
                .bg(pal.canvas_bg)
                .text_color(pal.ink)
                .text_size(px(13.));
            div()
                .w_full()
                .rounded(px(7.))
                .border_1()
                .border_color(pal.hairline_strong)
                .bg(pal.canvas_bg)
                .p(px(6.))
                .overflow_hidden()
                .child(el)
                .into_any_element()
        }
    }
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn input_widget(
        &mut self,
        key: &str,
        default_value: &str,
        placeholder: &str,
        masked: bool,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = self.single_input(key, default_value, placeholder, masked, window, cx);
        let pal = *theme::palette(self.theme);
        render_input_ref(&InputRef::Single(entity), &pal, height)
    }

    pub fn textarea_widget(
        &mut self,
        key: &str,
        default_value: &str,
        placeholder: &str,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = self.multi_input(key, default_value, placeholder, rows, window, cx);
        let pal = *theme::palette(self.theme);
        let height = rows as f32 * 20.0 + 8.0;
        render_input_ref(&InputRef::Multi(entity), &pal, height)
    }

    /// Opens a dropdown anchored at the mouse position. The callback builds the options.
    pub fn open_dropdown(
        &mut self,
        x: f32,
        y: f32,
        options: Vec<DropdownOption>,
    ) {
        self.dropdown = Some(DropdownState {
            id: String::new(),
            options,
            x,
            y,
        });
    }

    pub fn select_control(
        &mut self,
        id: impl Into<ElementId>,
        current_label: impl Into<SharedString>,
        build_options: impl Fn() -> Vec<DropdownOption> + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pal = *theme::palette(self.theme);
        let label = current_label.into();
        div()
            .id(id)
            .w_full()
            .px(px(10.))
            .py(px(7.))
            .rounded(px(7.))
            .border_1()
            .border_color(pal.hairline_strong)
            .bg(pal.canvas_bg)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .cursor_pointer()
            .hover(move |s| s.border_color(pal.ink_muted))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(13.))
                    .text_color(pal.ink)
                    .child(label),
            )
            .child(icons::icon("chevronDown", 14., pal.ink_muted))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                    let x: f32 = ev.position.x.into();
                    let y: f32 = ev.position.y.into();
                    let options = build_options();
                    this.open_dropdown(x, y, options);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub fn render_dropdown_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let _ = window;
        let pal = *theme::palette(self.theme);
        let dropdown = self.dropdown.as_ref()?;
        let dropdown_x = dropdown.x;
        let dropdown_y = dropdown.y;
        let dropdown_options = dropdown.options.clone();
        let max_h = 288.0;
        let mut menu = div()
            .id("dropdown-menu-panel")
            .absolute()
            .left(px(dropdown_x.max(8.0)))
            .top(px(dropdown_y.max(8.0)))
            .min_w(px(216.))
            .max_w(px(340.))
            .max_h(px(max_h))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_elevated)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(1.))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            });
        for (idx, option) in dropdown_options.into_iter().enumerate() {
            let label = option.label.clone();
            let cb = option.on_select.clone();
            menu = menu.child(
                div()
                    .id(("dd-opt", idx))
                    .w_full()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .text_color(pal.ink)
                    .cursor_pointer()
                    .hover(move |s| s.bg(pal.hover_bg))
                    .child(label)
                    .on_click(cx.listener(move |this, _ev, _window, cx| {
                        this.dropdown = None;
                        cb(this, cx);
                        cx.notify();
                    })),
            );
        }
        Some(menu.into_any_element())
    }
}

pub fn sync_component_theme(pal: &Palette, kind: ThemeKind, cx: &mut App) {
    let mode = match kind {
        ThemeKind::Dark => gpui_component::ThemeMode::Dark,
        ThemeKind::Light => gpui_component::ThemeMode::Light,
    };
    gpui_component::Theme::change(mode, None, cx);
    let ink: Hsla = pal.ink.into();
    let ink_muted: Hsla = pal.ink_muted.into();
    let canvas: Hsla = pal.canvas_bg.into();
    let border: Hsla = pal.hairline_strong.into();
    let sky: Hsla = pal.sky.into();
    let well: Hsla = pal.well_bg.into();
    let soft_bg: Hsla = pal.hover_bg.into();
    gpui_component::Theme::update(cx, move |theme| {
        theme.font_family = ".SystemUIFont".into();
        theme.mono_font_family = "Menlo".into();
        theme.font_size = px(14.);
        theme.radius = px(7.);
        theme.radius_lg = px(12.);
        theme.shadow = true;
        theme.focus_ring = false;
        theme.colors.background = canvas;
        theme.colors.foreground = ink;
        theme.colors.border = border;
        theme.colors.input = border;
        theme.colors.muted = well;
        theme.colors.muted_foreground = ink_muted;
        theme.colors.accent = soft_bg;
        theme.colors.accent_foreground = ink;
        theme.colors.caret = sky;
        theme.colors.selection = crate::theme::palette(kind).sky_tint.into();
        theme.colors.ring = sky;
        theme.colors.primary = crate::theme::palette(kind).primary_bg.into();
        theme.colors.primary_foreground = crate::theme::palette(kind).primary_fg.into();
        theme.colors.primary_hover = crate::theme::palette(kind).primary_hover.into();
        theme.colors.danger = crate::theme::palette(kind).crit.into();
        theme.colors.danger_foreground = rgb_white();
    });
}

fn rgb_white() -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 1.0,
        a: 1.0,
    }
}
