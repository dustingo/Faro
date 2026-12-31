use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    canvas, div, img, point, px, relative, rgb, Animation, AnimationExt, AnyElement, App, Context,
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
use crate::theme::{self, Palette, ThemeKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind { Normal, Primary, Ghost, Danger }

pub fn rgba_of(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

pub fn hstack(gap: f32) -> Div { div().flex().items_center().gap(px(gap)) }
pub fn vstack(gap: f32) -> Div { div().flex().flex_col().gap(px(gap)) }
pub fn row_between(gap: f32) -> Div { div().flex().items_center().justify_between().gap(px(gap)) }
pub fn divider(p: &Palette) -> Div { div().h(px(1.)).w_full().bg(p.hairline) }

pub fn status_dot(size: f32, color: Rgba) -> Div {
    div().size(px(size)).rounded(px(size * 0.5)).flex_shrink_0().bg(color)
}

pub fn badge_pill(text: impl Into<SharedString>, bg: Rgba, fg: Rgba) -> Div {
    div().px(px(7.)).py(px(2.)).rounded(px(999.)).bg(bg).text_color(fg)
        .text_size(px(11.5)).font_weight(FontWeight::MEDIUM).whitespace_nowrap().child(text.into())
}

pub fn mono_pill(text: impl Into<SharedString>, p: &Palette, color: Option<Rgba>) -> Div {
    div().px(px(6.)).py(px(1.)).rounded(px(5.)).bg(p.pill_bg).text_size(px(12.5))
        .font_family(theme::mono_font()).text_color(color.unwrap_or(p.ink))
        .whitespace_nowrap().child(text.into())
}

pub fn banner(text: impl Into<SharedString>, bg: Rgba, border: Rgba, fg: Rgba) -> Div {
    div().w_full().px(px(12.)).py(px(8.)).rounded(px(8.)).border_1().border_color(border)
        .bg(bg).text_size(px(12.5)).text_color(fg).line_height(px(18.)).child(text.into())
}

pub fn empty_state(title: impl Into<SharedString>, desc: impl Into<SharedString>, p: &Palette) -> Div {
    vstack(6.).w_full().items_center().justify_center().py(px(36.)).px(px(20.))
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.ink).child(title.into()))
        .child(div().text_size(px(12.5)).text_color(p.ink_muted).child(desc.into()))
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    p: &Palette,
    kind: BtnKind,
    disabled: bool,
) -> Stateful<Div> {
    let clear = theme::clear();
    let (bg, border, fg, hover_bg) = match kind {
        BtnKind::Primary => (p.primary_bg, p.primary_bg, p.primary_fg, p.primary_hover),
        BtnKind::Danger => (clear, rgba_of(248, 113, 113, 0.35), p.crit, p.crit_tint),
        BtnKind::Ghost => (clear, clear, p.ink_secondary, p.hover_bg),
        BtnKind::Normal => (clear, p.hairline_strong, p.ink, p.hover_bg),
    };
    let label: SharedString = label.into();
    let el = div().id(id).h(px(34.)).px(px(13.)).rounded(px(11.)).border_1()
        .border_color(border).bg(bg).text_color(fg).text_size(px(13.))
        .font_weight(FontWeight::MEDIUM).flex().items_center().justify_center()
        .gap(px(6.)).whitespace_nowrap().when(!label.is_empty(), |el| el.child(label))
        .hover(move |s| s.bg(hover_bg));
    if disabled { el.opacity(0.5) } else { el.cursor_pointer() }
}

pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: &'static str,
    size: f32,
    p: &Palette,
    color: Option<Rgba>,
) -> Stateful<Div> {
    let (fg, hover_fg, active_bg) = (color.unwrap_or(p.ink_muted), p.ink, p.active_bg);
    div().id(id).size(px(28.)).rounded(px(7.)).flex().items_center().justify_center()
        .flex_shrink_0().cursor_pointer().text_color(fg)
        .hover(move |s| s.bg(active_bg).text_color(hover_fg))
        .child(icons::icon(icon_name, size, fg))
}

pub fn field_wrap(label: impl Into<SharedString>, p: &Palette, control: impl IntoElement) -> Div {
    vstack(5.).mb(px(12.))
        .child(div().text_size(px(13.)).text_color(p.ink_secondary).child(label.into()))
        .child(control)
}

pub fn hint_text(text: impl Into<SharedString>, p: &Palette) -> Div {
    div().text_size(px(12.)).text_color(p.ink_muted).line_height(px(18.)).child(text.into())
}

pub fn switch_control(id: impl Into<ElementId>, on: bool, p: &Palette) -> Stateful<Div> {
    div().id(id).w(px(32.)).h(px(18.)).flex_shrink_0().rounded(px(9.))
        .bg(if on { p.ok } else { p.hairline_strong }).relative().cursor_pointer()
        .child(div().absolute().left(px(if on { 16.0 } else { 2.0 })).top(px(2.))
            .size(px(14.)).rounded(px(7.))
            .bg(if on { p.canvas_bg } else { p.ink_secondary }))
}

pub fn switch_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    desc: Option<SharedString>,
    on: bool,
    p: &Palette,
) -> Stateful<Div> {
    let mut text = vstack(2.).flex_1().min_w(px(0.))
        .child(div().text_size(px(13.)).text_color(p.ink).child(label.into()));
    if let Some(d) = desc { text = text.child(hint_text(d, p)); }
    div().id(id).w_full().flex().items_center().justify_between().gap(px(12.))
        .cursor_pointer().child(text)
        .child(div().w(px(32.)).h(px(18.)).flex_shrink_0().rounded(px(9.))
            .bg(if on { p.ok } else { p.hairline_strong }).relative()
            .child(div().absolute().left(px(if on { 16.0 } else { 2.0 })).top(px(2.))
                .size(px(14.)).rounded(px(7.))
                .bg(if on { p.canvas_bg } else { p.ink_secondary })))
}

pub fn checkbox_control(
    id: impl Into<ElementId>,
    checked: bool,
    p: &Palette,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let (box_bg, box_fg, border) = if checked {
        (p.primary_bg, p.primary_fg, p.primary_bg)
    } else {
        (theme::clear(), p.ink_muted, p.hairline_strong)
    };
    div().id(id).flex().items_center().gap(px(8.)).cursor_pointer()
        .child(div().size(px(15.)).rounded(px(4.)).border_1().border_color(border).bg(box_bg)
            .flex().items_center().justify_center().text_color(box_fg)
            .when(checked, |this| this.child(icons::icon("check", 11., box_fg))))
        .child(div().text_size(px(13.)).text_color(p.ink_secondary).child(label.into()))
}

pub fn spinner(id: impl Into<ElementId>, size_px: f32, track: Rgba, arc: Rgba) -> AnyElement {
    let elem_id = id.into();
    div().size(px(size_px)).flex_shrink_0().child(
        div().size_full().with_animation(
            elem_id,
            Animation::new(Duration::from_millis(1050)).repeat(),
            move |_el, delta| {
                let tau = std::f32::consts::TAU;
                let phase = delta * tau;
                let start_angle = phase + 0.32 * phase.sin();
                let sweep = tau * (0.28 + 0.18 * (0.5 - 0.5 * phase.cos()));
                div().size_full().child(canvas(|_, _, _| {}, move |bounds, _, window, _| {
                    let dim = bounds.size.width.as_f32().min(bounds.size.height.as_f32());
                    let cx_p = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
                    let cy_p = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                    let stroke_f = (dim * 0.115).clamp(1.35, 1.9);
                    let radius = (dim * 0.5 - stroke_f * 0.65).max(2.0);
                    let stroke_w = px(stroke_f);
                    let pt_at = |a: f32, r: f32, ox: f32, oy: f32| point(px(ox + r * a.cos()), px(oy + r * a.sin()));

                    let mut track_pb = PathBuilder::stroke(stroke_w);
                    for i in 0..=36usize {
                        let p = pt_at((i as f32 / 36.0) * tau, radius, cx_p, cy_p);
                        if i == 0 { track_pb.move_to(p); } else { track_pb.line_to(p); }
                    }
                    if let Ok(path) = track_pb.build() { window.paint_path(path, track); }

                    for seg in 0..12usize {
                        let (f0, f1) = (seg as f32 / 12.0, (seg + 1) as f32 / 12.0);
                        let alpha = arc.a * (0.18 + 0.82 * ((f0 + f1) * 0.5).powf(1.35));
                        let mut pb = PathBuilder::stroke(stroke_w);
                        for k in 0..=3usize {
                            let p = pt_at(start_angle + (f0 + (f1 - f0) * (k as f32 / 3.0)) * sweep, radius, cx_p, cy_p);
                            if k == 0 { pb.move_to(p); } else { pb.line_to(p); }
                        }
                        if let Ok(path) = pb.build() { window.paint_path(path, Rgba { a: alpha, ..arc }); }
                    }
                    let end = start_angle + sweep;
                    let (tx, ty) = (cx_p + radius * end.cos(), cy_p + radius * end.sin());
                    let mut cap = PathBuilder::fill();
                    for i in 0..10usize {
                        let p = pt_at((i as f32 / 10.0) * tau, stroke_f * 0.5, tx, ty);
                        if i == 0 { cap.move_to(p); } else { cap.line_to(p); }
                    }
                    cap.close();
                    if let Ok(path) = cap.build() { window.paint_path(path, arc); }
                }).size_full())
            },
        ),
    ).into_any_element()
}

pub fn spinner_opt(id: impl Into<ElementId>, size_px: f32, track: Rgba, arc: Rgba, reduced_motion: bool) -> AnyElement {
    if reduced_motion {
        let stroke = (size_px * 0.14).clamp(1.35, 1.9);
        return div().size(px(size_px)).rounded(px(size_px * 0.5)).flex_shrink_0()
            .border(px(stroke)).border_color(track).flex().items_center().justify_center()
            .child(div().size(px((size_px * 0.36).max(3.5))).rounded(px(size_px * 0.25)).bg(arc))
            .into_any_element();
    }
    spinner(id, size_px, track, arc)
}

pub enum AvatarBadge {
    Count(i64),
    Error(i64),
    Running(SharedString, Rgba),
    Done(SharedString, bool),
}

pub fn avatar(avatar_id: Option<&str>, size_px: f32) -> AnyElement {
    let crew = crate::avatars::resolve_crew_avatar(avatar_id);
    let radius = size_px * 0.28;
    if let Some(image) = crate::avatars::avatar_render_image(crew.id) {
        img(image).size(px(size_px)).rounded(px(radius)).flex_shrink_0().into_any_element()
    } else {
        div().size(px(size_px)).rounded(px(radius))
            .bg(theme::rgba_from_hex(crew.bg_hex, theme::clear()))
            .flex_shrink_0().into_any_element()
    }
}

pub fn thinking_dots(anim_id: impl Into<SharedString>, dot_sz: f32, reduced_motion: bool) -> AnyElement {
    let colors = [rgb(0xb589f7), rgb(0x5ae0b2), rgb(0xf77ca6)];
    let gap = (dot_sz * 0.42).max(1.5);
    let hop_max = (dot_sz * 0.55).clamp(1.6, 3.0);
    if reduced_motion {
        return ui_dots_row(colors, dot_sz, gap, [0.0; 3]).into_any_element();
    }
    let id_str: SharedString = anim_id.into();
    div().flex().items_end().h(px(dot_sz + hop_max)).with_animation(
        id_str,
        Animation::new(Duration::from_millis(960)).repeat(),
        move |d, t| {
            let mut offsets = [0.0_f32; 3];
            for (i, phase_off) in [0.0_f32, 0.135, 0.27].iter().enumerate() {
                let p = (t - phase_off).rem_euclid(1.0);
                // Hop during first 44% of each dot's cycle, calm rest for the remaining 56%.
                offsets[i] = if p < 0.44 { -hop_max * (p / 0.44 * std::f32::consts::PI).sin() } else { 0.0 };
            }
            d.child(ui_dots_row(colors, dot_sz, gap, offsets))
        },
    ).into_any_element()
}

fn ui_dots_row(colors: [Rgba; 3], dot_sz: f32, gap: f32, offsets: [f32; 3]) -> gpui::Div {
    let mut row = div().flex().items_end().gap(px(gap));
    for i in 0..3 {
        row = row.child(
            div().mb(px(-offsets[i].min(0.0)))
                .size(px(dot_sz)).rounded(px(dot_sz * 0.5)).bg(colors[i]),
        );
    }
    row
}

pub fn avatar_cluster(avatar_ids: &[Option<&str>], size_px: f32, ring_bg: Rgba, pal: &Palette) -> AnyElement {
    if avatar_ids.len() <= 1 {
        return avatar(avatar_ids.first().copied().flatten(), size_px);
    }
    let count = avatar_ids.len();
    let face = (size_px * 0.56).round();
    let max_pos = (size_px - face).max(0.0);
    let mid = max_pos * 0.5;
    let mut wrap = div().relative().size(px(size_px)).flex_shrink_0();
    let place = |av: Option<&str>, x: f32, y: f32| {
        div().absolute().left(px(x)).top(px(y)).size(px(face))
            .rounded(px(face * 0.28)).border_1().border_color(ring_bg)
            .overflow_hidden().flex().items_center().justify_center()
            .child(avatar(av, (face - 2.0).max(8.0)))
    };
    match count {
        2 => {
            wrap = wrap
                .child(place(avatar_ids[0], 0.0, mid))
                .child(place(avatar_ids[1], max_pos, mid));
        }
        3 => {
            wrap = wrap
                .child(place(avatar_ids[0], 0.0, 0.0))
                .child(place(avatar_ids[1], max_pos, 0.0))
                .child(place(avatar_ids[2], mid, max_pos));
        }
        4 => {
            wrap = wrap
                .child(place(avatar_ids[0], 0.0, 0.0))
                .child(place(avatar_ids[1], max_pos, 0.0))
                .child(place(avatar_ids[2], 0.0, max_pos))
                .child(place(avatar_ids[3], max_pos, max_pos));
        }
        _ => {
            let overflow = count - 3;
            let pill_h = (size_px * 0.44).clamp(14.0, 18.0);
            let plum_bg = if pal.is_light { rgb(0x7c3aed) } else { rgb(0x6d4c9f) };
            wrap = wrap
                .child(place(avatar_ids[0], 0.0, 0.0))
                .child(place(avatar_ids[1], max_pos, 0.0))
                .child(place(avatar_ids[2], 0.0, max_pos))
                .child(
                    div().absolute().right(px(-1.)).bottom(px(-1.))
                        .min_w(px(pill_h)).h(px(pill_h)).px(px(3.5)).rounded(px(pill_h * 0.5))
                        .bg(plum_bg).border(px(1.5)).border_color(ring_bg)
                        .flex().items_center().justify_center()
                        .text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(rgba_of(255, 255, 255, 1.0))
                        .child(format!("+{overflow}")),
                );
        }
    }
    wrap.into_any_element()
}

pub fn avatar_badge_overlay(
    base: AnyElement, size_px: f32, badge: Option<AvatarBadge>,
    ring_bg: Rgba, pal: &Palette, reduced_motion: bool,
) -> AnyElement {
    let Some(badge) = badge else {
        return div().relative().size(px(size_px)).flex_shrink_0().child(base).into_any_element();
    };
    let white = rgba_of(255, 255, 255, 1.0);
    let badge_el: AnyElement = match badge {
        AvatarBadge::Count(n) => {
            let bg = if pal.is_light { rgb(0x7c3aed) } else { rgb(0x6d4c9f) };
            div().absolute().right(px(-3.)).bottom(px(-2.))
                .min_w(px(17.)).h(px(17.)).px(px(4.)).rounded(px(9.))
                .bg(bg).border(px(2.)).border_color(ring_bg)
                .flex().items_center().justify_center()
                .text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(white)
                .child(n.max(1).to_string()).into_any_element()
        }
        AvatarBadge::Error(n) => {
            let fg = if pal.is_light { white } else { pal.canvas_bg };
            let txt = if n > 1 { n.to_string() } else { "!".into() };
            div().absolute().right(px(-3.)).bottom(px(-2.))
                .min_w(px(17.)).h(px(17.)).px(px(3.5)).rounded(px(9.))
                .bg(pal.crit).border(px(2.)).border_color(ring_bg)
                .flex().items_center().justify_center()
                .text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(fg)
                .child(txt).into_any_element()
        }
        AvatarBadge::Running(id, _color) => {
            div().absolute().right(px(-4.)).bottom(px(-2.))
                .h(px(15.)).px(px(5.)).rounded(px(8.))
                .bg(pal.sheet_elevated).border(px(2.)).border_color(ring_bg)
                .flex().items_center().justify_center()
                .child(thinking_dots(id, 4.2, reduced_motion))
                .into_any_element()
        }
        AvatarBadge::Done(id, settled) => {
            let fg = if pal.is_light { white } else { pal.canvas_bg };
            let chk = div().size(px(16.)).rounded(px(8.)).bg(pal.ok)
                .border(px(2.)).border_color(ring_bg)
                .flex().items_center().justify_center()
                .child(icons::icon("check", 8.5, fg)).into_any_element();
            let anim = if settled { chk } else { animate_one_shot_settle(id, chk, 2.0, reduced_motion) };
            div().absolute().right(px(-2.)).bottom(px(-2.)).child(anim).into_any_element()
        }
    };
    div().relative().size(px(size_px)).flex_shrink_0().child(base).child(badge_el).into_any_element()
}

pub fn avatar_with_status(avatar_id: Option<&str>, size_px: f32, status: &str, ring_bg: Rgba, pal: &Palette) -> AnyElement {
    let (badge_bg, icon_name) = match status {
        "ok" => (pal.ok, "check"),
        "partial" => (pal.amber, "alertTriangle"),
        "skipped" => (pal.ink_muted, "minus"),
        _ => (pal.crit, "x"),
    };
    let icon_fg = if pal.is_light { rgba_of(255, 255, 255, 1.0) } else { pal.canvas_bg };
    let outer = (size_px * 0.44).clamp(14.0, 17.0);
    let inner = (outer - 3.0).max(10.0);
    let icon_sz = (inner * 0.72).clamp(7.5, 9.5);
    div().relative().size(px(size_px)).flex_shrink_0()
        .child(avatar(avatar_id, size_px))
        .child(div().absolute().right(px(-2.)).bottom(px(-2.)).size(px(outer)).rounded(px(outer * 0.5))
            .bg(ring_bg).flex().items_center().justify_center()
            .child(div().size(px(inner)).rounded(px(inner * 0.5)).bg(badge_bg)
                .flex().items_center().justify_center()
                .child(icons::icon(icon_name, icon_sz, icon_fg))))
        .into_any_element()
}

pub fn animate_one_shot_settle(id: impl Into<ElementId>, el: AnyElement, y_offset: f32, reduced_motion: bool) -> AnyElement {
    if reduced_motion {
        return el;
    }
    div().child(el).with_animation(
        id,
        Animation::new(Duration::from_millis(200)).with_easing(gpui::ease_out_quint()),
        move |d, t| d.opacity(0.45 + 0.55 * t).mt(px(y_offset * (1.0 - t))),
    ).into_any_element()
}

pub fn render_input_ref(input: &InputRef, pal: &Palette, height: f32) -> AnyElement {
    let shell = div().w_full().rounded(px(7.)).border_1().border_color(pal.hairline_strong)
        .bg(pal.canvas_bg).overflow_hidden();
    match input {
        InputRef::Single(state) => shell.child(
            Input::new(state).appearance(true).bordered(false).cleanable(false)
                .h(px(height)).w_full().bg(pal.canvas_bg).text_color(pal.ink)
                .text_size(px(13.)).rounded(px(7.)),
        ),
        InputRef::Multi(state) => shell.p(px(6.)).child(
            Textarea::new(state).appearance(false).bordered(false)
                .h(px(height)).w_full().bg(pal.canvas_bg).text_color(pal.ink).text_size(px(13.)),
        ),
    }.into_any_element()
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn input_widget(
        &mut self, key: &str, default_value: &str, placeholder: &str,
        masked: bool, height: f32, window: &mut Window, cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = self.single_input(key, default_value, placeholder, masked, window, cx);
        render_input_ref(&InputRef::Single(entity), &theme::palette(self.theme), height)
    }

    pub fn textarea_widget(
        &mut self, key: &str, default_value: &str, placeholder: &str,
        rows: usize, window: &mut Window, cx: &mut Context<Self>,
    ) -> AnyElement {
        let entity = self.multi_input(key, default_value, placeholder, rows, window, cx);
        let pal = *theme::palette(self.theme);
        let min_height = 52.0_f32;
        let default_height = (rows as f32 * 22.0 + 16.0).max(60.0);
        let height = self.textarea_heights.get(key).copied()
            .map(|h| clamp_textarea_height(h, min_height)).unwrap_or(default_height);
        let is_dragging = matches!(&self.active_drag, Some(ActiveDrag::TextareaHeight { key: k, .. }) if k == key);
        let key_owned = key.to_string();
        let (grip_color, bar_color) = if is_dragging { (pal.sky, pal.sky) } else { (pal.ink_muted, pal.hairline_strong) };
        let editor = Textarea::new(&entity).appearance(false).bordered(false)
            .h(px(height)).w_full().bg(pal.canvas_bg).text_color(pal.ink).text_size(px(13.));
        let resize_handle = with_tooltip(
            div().id(SharedString::from(format!("ta-resize-{key}"))).w_full().h(px(12.)).relative()
                .flex().items_center().justify_center().border_t_1().border_color(pal.hairline)
                .bg(pal.well_bg).cursor(CursorStyle::ResizeRow)
                .hover(move |s| s.bg(pal.hover_bg))
                .child(div().w(px(32.)).h(px(3.)).rounded(px(2.)).bg(bar_color))
                .child(div().absolute().right(px(5.)).top(px(1.)).bottom(px(1.)).w(px(10.)).child(
                    canvas(|_, _, _| {}, move |bounds, _, window, _| {
                        let (r, b) = (bounds.origin.x.as_f32() + bounds.size.width.as_f32(), bounds.origin.y.as_f32() + bounds.size.height.as_f32());
                        let mut pb = PathBuilder::stroke(px(1.1));
                        pb.move_to(point(px(r - 7.0), px(b - 1.5))); pb.line_to(point(px(r - 1.5), px(b - 7.0)));
                        pb.move_to(point(px(r - 4.0), px(b - 1.5))); pb.line_to(point(px(r - 1.5), px(b - 4.0)));
                        if let Ok(path) = pb.build() { window.paint_path(path, grip_color); }
                    }).size_full(),
                ))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        this.textarea_heights.remove(&key_owned);
                        this.active_drag = None;
                    } else {
                        this.active_drag = Some(ActiveDrag::TextareaHeight {
                            key: key_owned.clone(), start_y: ev.position.y.into(),
                            start_height: height, min_height,
                        });
                    }
                    cx.stop_propagation();
                    cx.notify();
                })),
            crate::i18n::t_en(self.language, "拖动调整输入框高度（双击重置）", "Drag to resize height (double-click to reset)"),
        );
        div().w_full().rounded(px(7.)).border_1()
            .border_color(if is_dragging { pal.sky } else { pal.hairline_strong })
            .bg(pal.canvas_bg).overflow_hidden().flex().flex_col()
            .child(div().w_full().p(px(6.)).child(editor))
            .child(resize_handle)
            .into_any_element()
    }

    pub fn open_dropdown(&mut self, x: f32, y: f32, options: Vec<DropdownOption>) {
        self.dropdown = Some(DropdownState { id: String::new(), options, x, y });
    }

    pub fn select_control(
        &mut self, id: impl Into<ElementId>, current_label: impl Into<SharedString>,
        build_options: impl Fn() -> Vec<DropdownOption> + 'static, cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pal = *theme::palette(self.theme);
        div().id(id).w_full().px(px(10.)).py(px(7.)).rounded(px(7.)).border_1()
            .border_color(pal.hairline_strong).bg(pal.canvas_bg).flex().items_center()
            .justify_between().gap(px(8.)).cursor_pointer()
            .hover(move |s| s.border_color(pal.ink_muted))
            .child(div().flex_1().min_w(px(0.)).overflow_hidden().text_ellipsis()
                .whitespace_nowrap().text_size(px(13.)).text_color(pal.ink).child(current_label.into()))
            .child(icons::icon("chevronDown", 14., pal.ink_muted))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                this.open_dropdown(ev.position.x.into(), ev.position.y.into(), build_options());
                cx.stop_propagation();
                cx.notify();
            }))
    }

    pub fn render_dropdown_overlay(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pal = *theme::palette(self.theme);
        let dd = self.dropdown.as_ref()?;
        let (dx, dy) = (dd.x, dd.y);
        let mut list = vstack(1.).w_full().max_h(px(288.)).p(px(4.));
        for (idx, opt) in dd.options.iter().cloned().enumerate() {
            let cb = opt.on_select;
            list = list.child(
                div().id(("dd-opt", idx)).w_full().px(px(10.)).py(px(6.)).rounded(px(6.))
                    .text_size(px(13.)).text_color(pal.ink).cursor_pointer()
                    .hover(move |s| s.bg(pal.hover_bg)).child(opt.label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.dropdown = None;
                        cb(this, cx);
                        cx.notify();
                    })),
            );
        }
        Some(div().id("dropdown-menu-panel").absolute().left(px(dx.max(8.0))).top(px(dy.max(8.0)))
            .min_w(px(216.)).max_w(px(340.)).rounded(px(10.)).border_1()
            .border_color(pal.sheet_border).bg(pal.sheet_elevated).shadow_lg()
            .overflow_hidden().occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(list.overflow_y_scrollbar().id("dropdown-menu-scroll"))
            .into_any_element())
    }
}

pub fn animate_modal_card(id: impl Into<ElementId>, card: AnyElement, reduced_motion: bool) -> AnyElement {
    if reduced_motion {
        return card;
    }
    div().child(card).with_animation(id, Animation::new(Duration::from_millis(160)), |el, t| {
        let e = 1.0 - (1.0 - t).powi(3);
        el.opacity(0.2 + 0.8 * e).mt(px(8.0 * (1.0 - e)))
    }).into_any_element()
}

pub fn with_tooltip<E: StatefulInteractiveElement>(el: E, label: impl Into<SharedString>) -> E {
    let text = label.into();
    el.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
}

pub fn report_skeleton(_pal: &Palette) -> AnyElement {
    vstack(10.).w_full().py(px(6.))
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
    let pal = *pal;
    gpui_component::Theme::update(cx, move |theme| {
        theme.font_family = ".SystemUIFont".into();
        theme.mono_font_family = "Menlo".into();
        theme.font_size = px(14.);
        theme.radius = px(7.);
        theme.radius_lg = px(12.);
        theme.shadow = true;
        theme.focus_ring = false;
        let c = &mut theme.colors;
        c.background = pal.canvas_bg.into();
        c.foreground = pal.ink.into();
        c.border = pal.hairline_strong.into();
        c.input = pal.hairline_strong.into();
        c.muted = pal.well_bg.into();
        c.muted_foreground = pal.ink_muted.into();
        c.skeleton = pal.well_bg.into();
        c.popover = pal.sheet_elevated.into();
        c.popover_foreground = pal.ink.into();
        c.title_bar = pal.rail_bg.into();
        c.title_bar_border = pal.hairline.into();
        c.accent = pal.hover_bg.into();
        c.accent_foreground = pal.ink.into();
        c.caret = pal.sky.into();
        c.selection = pal.sky_tint.into();
        c.ring = pal.sky.into();
        c.primary = pal.primary_bg.into();
        c.primary_foreground = pal.primary_fg.into();
        c.primary_hover = pal.primary_hover.into();
        c.danger = pal.crit.into();
        c.danger_foreground = Hsla { h: 0.0, s: 0.0, l: 1.0, a: 1.0 };
    });
}
