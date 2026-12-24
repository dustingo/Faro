use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    canvas, div, img, point, px, relative, Animation, AnimationExt, AnyElement, App, Context,
    CursorStyle, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, PathBuilder, Rgba, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window,
};
use gpui_component::input::{Input, Textarea};
use gpui_component::scroll::ScrollableElement;
use gpui_component::skeleton::Skeleton;
use gpui_component::tooltip::Tooltip;

use crate::icons;
use crate::state::{
    clamp_textarea_height, ActiveDrag, AppState, DropdownOption, DropdownState, InputRef,
};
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

/// Animated fine-ring spinner with smooth breathing sweep and tapered tail.
pub fn spinner(id: impl Into<ElementId>, size_px: f32, track: Rgba, arc: Rgba) -> AnyElement {
    let elem_id = id.into();
    div()
        .size(px(size_px))
        .flex_shrink_0()
        .child(
            div()
                .size_full()
                .with_animation(
                    elem_id,
                    Animation::new(Duration::from_millis(1050)).repeat(),
                    move |_el, delta| {
                        let tau = std::f32::consts::TAU;
                        let phase = delta * tau;
                        let start_angle = phase + 0.32 * phase.sin();
                        let sweep = tau * (0.28 + 0.18 * (0.5 - 0.5 * phase.cos()));
                        div().size_full().child(
                            canvas(
                                move |_bounds, _window, _cx| {},
                                move |bounds, _, window, _| {
                                    let dim = bounds
                                        .size
                                        .width
                                        .as_f32()
                                        .min(bounds.size.height.as_f32());
                                    let cx_p = bounds.origin.x.as_f32()
                                        + bounds.size.width.as_f32() * 0.5;
                                    let cy_p = bounds.origin.y.as_f32()
                                        + bounds.size.height.as_f32() * 0.5;
                                    let stroke_f = (dim * 0.115).clamp(1.35, 1.9);
                                    let radius = (dim * 0.5 - stroke_f * 0.65).max(2.0);
                                    let stroke_w = px(stroke_f);

                                    let mut track_pb = PathBuilder::stroke(stroke_w);
                                    let steps = 36usize;
                                    for i in 0..=steps {
                                        let a = (i as f32 / steps as f32) * tau;
                                        let pt = point(
                                            px(cx_p + radius * a.cos()),
                                            px(cy_p + radius * a.sin()),
                                        );
                                        if i == 0 {
                                            track_pb.move_to(pt);
                                        } else {
                                            track_pb.line_to(pt);
                                        }
                                    }
                                    if let Ok(path) = track_pb.build() {
                                        window.paint_path(path, track);
                                    }

                                    // Draw tapered arc in smooth overlapping micro-segments
                                    let segs = 12usize;
                                    let sub = 3usize;
                                    for seg in 0..segs {
                                        let f0 = seg as f32 / segs as f32;
                                        let f1 = (seg + 1) as f32 / segs as f32;
                                        let frac = (f0 + f1) * 0.5;
                                        let alpha = arc.a * (0.18 + 0.82 * frac.powf(1.35));
                                        let mut seg_pb = PathBuilder::stroke(stroke_w);
                                        for k in 0..=sub {
                                            let f = f0 + (f1 - f0) * (k as f32 / sub as f32);
                                            let a = start_angle + f * sweep;
                                            let pt = point(
                                                px(cx_p + radius * a.cos()),
                                                px(cy_p + radius * a.sin()),
                                            );
                                            if k == 0 {
                                                seg_pb.move_to(pt);
                                            } else {
                                                seg_pb.line_to(pt);
                                            }
                                        }
                                        if let Ok(path) = seg_pb.build() {
                                            window.paint_path(path, Rgba { a: alpha, ..arc });
                                        }
                                    }

                                    // Rounded leading tip cap
                                    let end_angle = start_angle + sweep;
                                    let tip_x = cx_p + radius * end_angle.cos();
                                    let tip_y = cy_p + radius * end_angle.sin();
                                    let cap_r = stroke_f * 0.5;
                                    let mut cap_pb = PathBuilder::fill();
                                    let cap_steps = 10usize;
                                    for i in 0..cap_steps {
                                        let a = (i as f32 / cap_steps as f32) * tau;
                                        let pt = point(
                                            px(tip_x + cap_r * a.cos()),
                                            px(tip_y + cap_r * a.sin()),
                                        );
                                        if i == 0 {
                                            cap_pb.move_to(pt);
                                        } else {
                                            cap_pb.line_to(pt);
                                        }
                                    }
                                    cap_pb.close();
                                    if let Ok(path) = cap_pb.build() {
                                        window.paint_path(path, arc);
                                    }
                                },
                            )
                            .size_full(),
                        )
                    },
                ),
        )
        .into_any_element()
}

/// Minimalist editorial crew portrait rendered as a GPU-rounded RenderImage.
pub fn avatar(avatar_id: Option<&str>, size_px: f32) -> AnyElement {
    let crew = crate::avatars::resolve_crew_avatar(avatar_id);
    let radius = size_px * 0.28;
    if let Some(image) = crate::avatars::avatar_render_image(crew.id) {
        img(image)
            .size(px(size_px))
            .rounded(px(radius))
            .flex_shrink_0()
            .into_any_element()
    } else {
        let bg = crate::theme::rgba_from_hex(crew.bg_hex, crate::theme::clear());
        div()
            .size(px(size_px))
            .rounded(px(radius))
            .bg(bg)
            .flex_shrink_0()
            .into_any_element()
    }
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
        let min_height = 52.0_f32;
        let default_height = (rows as f32 * 22.0 + 16.0).max(60.0);
        let height = self
            .textarea_heights
            .get(key)
            .copied()
            .map(|h| clamp_textarea_height(h, min_height))
            .unwrap_or(default_height);
        let is_dragging = matches!(
            &self.active_drag,
            Some(ActiveDrag::TextareaHeight { key: k, .. }) if k == key
        );
        let key_owned = key.to_string();
        let grip_color = if is_dragging { pal.sky } else { pal.ink_muted };
        let bar_color = if is_dragging {
            pal.sky
        } else {
            pal.hairline_strong
        };
        let editor = Textarea::new(&entity)
            .appearance(false)
            .bordered(false)
            .h(px(height))
            .w_full()
            .bg(pal.canvas_bg)
            .text_color(pal.ink)
            .text_size(px(13.));
        let resize_handle = with_tooltip(
            div()
                .id(SharedString::from(format!("ta-resize-{key}")))
                .w_full()
                .h(px(12.))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .border_t_1()
                .border_color(pal.hairline)
                .bg(pal.well_bg)
                .cursor(CursorStyle::ResizeRow)
                .hover(move |s| s.bg(pal.hover_bg))
                .child(
                    div()
                        .w(px(32.))
                        .h(px(3.))
                        .rounded(px(2.))
                        .bg(bar_color),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(5.))
                        .top(px(1.))
                        .bottom(px(1.))
                        .w(px(10.))
                        .child(
                            canvas(
                                |_, _, _| {},
                                move |bounds, _, window, _| {
                                    let r = bounds.origin.x.as_f32() + bounds.size.width.as_f32();
                                    let b = bounds.origin.y.as_f32() + bounds.size.height.as_f32();
                                    let mut pb = PathBuilder::stroke(px(1.1));
                                    pb.move_to(point(px(r - 7.0), px(b - 1.5)));
                                    pb.line_to(point(px(r - 1.5), px(b - 7.0)));
                                    pb.move_to(point(px(r - 4.0), px(b - 1.5)));
                                    pb.line_to(point(px(r - 1.5), px(b - 4.0)));
                                    if let Ok(path) = pb.build() {
                                        window.paint_path(path, grip_color);
                                    }
                                },
                            )
                            .size_full(),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _window, cx| {
                        if ev.click_count >= 2 {
                            this.textarea_heights.remove(&key_owned);
                            this.active_drag = None;
                        } else {
                            this.active_drag = Some(ActiveDrag::TextareaHeight {
                                key: key_owned.clone(),
                                start_y: ev.position.y.into(),
                                start_height: height,
                                min_height,
                            });
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
            crate::i18n::t_en(
                self.language,
                "拖动调整输入框高度（双击重置）",
                "Drag to resize height (double-click to reset)",
            ),
        );

        div()
            .w_full()
            .rounded(px(7.))
            .border_1()
            .border_color(if is_dragging {
                pal.sky
            } else {
                pal.hairline_strong
            })
            .bg(pal.canvas_bg)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(div().w_full().p(px(6.)).child(editor))
            .child(resize_handle)
            .into_any_element()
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
        let mut menu_list = div()
            .w_full()
            .max_h(px(max_h))
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(1.));
        for (idx, option) in dropdown_options.into_iter().enumerate() {
            let label = option.label.clone();
            let cb = option.on_select.clone();
            menu_list = menu_list.child(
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
        let menu = div()
            .id("dropdown-menu-panel")
            .absolute()
            .left(px(dropdown_x.max(8.0)))
            .top(px(dropdown_y.max(8.0)))
            .min_w(px(216.))
            .max_w(px(340.))
            .rounded(px(10.))
            .border_1()
            .border_color(pal.sheet_border)
            .bg(pal.sheet_elevated)
            .shadow_lg()
            .overflow_hidden()
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _window, cx| {
                cx.stop_propagation();
            })
            .child(menu_list.overflow_y_scrollbar().id("dropdown-menu-scroll"));
        Some(menu.into_any_element())
    }
}

pub fn animate_modal_card(id: impl Into<ElementId>, card: AnyElement) -> AnyElement {
    div()
        .child(card)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(160)),
            |el, t| {
                let e = 1.0 - (1.0 - t).powi(3);
                el.opacity(0.2 + 0.8 * e).mt(px(8.0 * (1.0 - e)))
            },
        )
        .into_any_element()
}

pub fn with_tooltip<E: StatefulInteractiveElement>(
    el: E,
    label: impl Into<SharedString>,
) -> E {
    let text = label.into();
    el.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
}

pub fn report_skeleton(_pal: &Palette) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .py(px(6.))
        .child(Skeleton::new().w(px(220.)).h(px(18.)).rounded(px(6.)))
        .child(Skeleton::new().w_full().h(px(14.)).rounded(px(5.)))
        .child(Skeleton::new().secondary().w(relative(0.90)).h(px(14.)).rounded(px(5.)))
        .child(Skeleton::new().secondary().w(relative(0.72)).h(px(14.)).rounded(px(5.)))
        .into_any_element()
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
    let title_bar_bg: Hsla = pal.rail_bg.into();
    let title_bar_border: Hsla = pal.hairline.into();
    let popover_bg: Hsla = pal.sheet_elevated.into();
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
        theme.colors.skeleton = well;
        theme.colors.popover = popover_bg;
        theme.colors.popover_foreground = ink;
        theme.colors.title_bar = title_bar_bg;
        theme.colors.title_bar_border = title_bar_border;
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
