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
    let body = plush_body_layer(crew, size_px);
    div().relative().size(px(size_px)).flex_shrink_0()
        .child(body)
        .child(paint_plush_eyes(plush_idle_face(), crew.eye_y, crew.eye_gap, size_px))
        .into_any_element()
}

fn plush_body_layer(crew: &'static crate::avatars::CrewAvatarDef, size_px: f32) -> AnyElement {
    if let Some(image) = crate::avatars::avatar_render_image(crew.id) {
        img(image).size(px(size_px)).object_fit(gpui::ObjectFit::Contain).flex_shrink_0().into_any_element()
    } else {
        let radius = size_px * 0.28;
        div().size(px(size_px)).rounded(px(radius))
            .bg(theme::rgba_from_hex(crew.bg_hex, theme::clear()))
            .flex_shrink_0().into_any_element()
    }
}

pub fn plush_thinking_dots(anim_id: impl Into<SharedString>, dot_sz: f32, reduced_motion: bool) -> AnyElement {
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
            .child(avatar(av, face))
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
                .child(plush_thinking_dots(id, 4.2, reduced_motion))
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AvatarMood {
    Idle,
    Working,
    Relaying,
    Waiting,
    Done,
    Failed,
    Paused,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EyeKind {
    Pill,
    HappyArc,
    SleepArc,
    SadLid,
    SquintChevron,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SingleEyePose {
    pub dx: f32,
    pub dy: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub tilt_deg: f32,
    pub kind: EyeKind,
}

impl SingleEyePose {
    pub const fn neutral() -> Self {
        Self { dx: 0.0, dy: 0.0, scale_x: 1.0, scale_y: 1.0, tilt_deg: 0.0, kind: EyeKind::Pill }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceFrame {
    pub left: SingleEyePose,
    pub right: SingleEyePose,
}

fn ease_io(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn ease_back_out(u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0) - 1.0;
    let c1 = 1.70158_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

fn lerp(a: f32, b: f32, u: f32) -> f32 { a + (b - a) * u }

fn eye_lerp(a: SingleEyePose, b: SingleEyePose, u: f32) -> SingleEyePose {
    SingleEyePose {
        dx: lerp(a.dx, b.dx, u),
        dy: lerp(a.dy, b.dy, u),
        scale_x: lerp(a.scale_x, b.scale_x, u).max(0.1),
        scale_y: lerp(a.scale_y, b.scale_y, u).max(0.08),
        tilt_deg: lerp(a.tilt_deg, b.tilt_deg, u),
        kind: if u < 0.5 { a.kind } else { b.kind },
    }
}

pub fn plush_idle_face() -> FaceFrame {
    FaceFrame { left: SingleEyePose::neutral(), right: SingleEyePose::neutral() }
}

/// Bold, mischievous reading/thinking gaze scan + "aha!" asymmetry + double-blink (3200ms loop).
pub fn plush_working_face(t: f32) -> FaceFrame {
    let t = t.clamp(0.0, 1.0);
    let n = SingleEyePose::neutral();
    let up_left = SingleEyePose { dx: -1.05, dy: -0.75, scale_x: 1.02, scale_y: 0.88, tilt_deg: -8.0, kind: EyeKind::Pill };
    let up_right = SingleEyePose { dx: 1.05, dy: -0.65, scale_x: 1.02, scale_y: 0.90, tilt_deg: 8.0, kind: EyeKind::Pill };
    let aha_l = SingleEyePose { dx: -0.18, dy: -0.92, scale_x: 1.06, scale_y: 1.18, tilt_deg: -6.0, kind: EyeKind::Pill };
    let aha_r = SingleEyePose { dx: 0.12, dy: -0.52, scale_x: 1.06, scale_y: 0.76, tilt_deg: 10.0, kind: EyeKind::Pill };
    let blink = SingleEyePose { dx: 0.0, dy: 0.0, scale_x: 1.06, scale_y: 0.10, tilt_deg: 0.0, kind: EyeKind::Pill };

    if t < 0.12 {
        let u = ease_back_out(t / 0.12);
        FaceFrame { left: eye_lerp(n, up_left, u), right: eye_lerp(n, up_left, u) }
    } else if t < 0.24 {
        FaceFrame { left: up_left, right: up_left }
    } else if t < 0.36 {
        let u = ease_back_out((t - 0.24) / 0.12);
        FaceFrame { left: eye_lerp(up_left, up_right, u), right: eye_lerp(up_left, up_right, u) }
    } else if t < 0.48 {
        FaceFrame { left: up_right, right: up_right }
    } else if t < 0.58 {
        let u = ease_back_out((t - 0.48) / 0.10);
        FaceFrame { left: eye_lerp(up_right, aha_l, u), right: eye_lerp(up_right, aha_r, u) }
    } else if t < 0.70 {
        FaceFrame { left: aha_l, right: aha_r }
    } else if t < 0.78 {
        let u = ease_io((t - 0.70) / 0.08);
        FaceFrame { left: eye_lerp(aha_l, n, u), right: eye_lerp(aha_r, n, u) }
    } else if t < 0.82 {
        let u = ease_io((t - 0.78) / 0.04);
        FaceFrame { left: eye_lerp(n, blink, u), right: eye_lerp(n, blink, u) }
    } else if t < 0.86 {
        let u = ease_io((t - 0.82) / 0.04);
        FaceFrame { left: eye_lerp(blink, n, u), right: eye_lerp(blink, n, u) }
    } else if t < 0.90 {
        let u = ease_io((t - 0.86) / 0.04);
        FaceFrame { left: eye_lerp(n, blink, u), right: eye_lerp(n, blink, u) }
    } else if t < 0.94 {
        let u = ease_io((t - 0.90) / 0.04);
        FaceFrame { left: eye_lerp(blink, n, u), right: eye_lerp(blink, n, u) }
    } else {
        plush_idle_face()
    }
}

/// Eager far-right handoff gaze with cheeky `<` SquintChevron wink (1400ms loop).
pub fn plush_relaying_face(t: f32) -> FaceFrame {
    let t = t.clamp(0.0, 1.0);
    let left = SingleEyePose { dx: 1.12, dy: -0.18, scale_x: 1.04, scale_y: 1.16, tilt_deg: -6.0, kind: EyeKind::Pill };
    let right = if (0.48..0.80).contains(&t) {
        SingleEyePose { dx: 1.08, dy: -0.14, scale_x: 1.14, scale_y: 1.06, tilt_deg: 0.0, kind: EyeKind::SquintChevron }
    } else {
        SingleEyePose { dx: 1.12, dy: -0.18, scale_x: 1.02, scale_y: 1.08, tilt_deg: 0.0, kind: EyeKind::Pill }
    };
    FaceFrame { left, right }
}

/// Big inquisitive asymmetric gaze when awaiting approval (2800ms loop).
pub fn plush_waiting_face(t: f32) -> FaceFrame {
    let t = t.clamp(0.0, 1.0);
    let blink = if (0.82..0.86).contains(&t) {
        lerp(1.0, 0.10, ease_io((t - 0.82) / 0.04))
    } else if (0.86..0.90).contains(&t) {
        lerp(0.10, 1.0, ease_io((t - 0.86) / 0.04))
    } else {
        1.0
    };
    let wander = (t * std::f32::consts::TAU).sin() * 0.65;
    FaceFrame {
        left: SingleEyePose { dx: wander, dy: -0.55, scale_x: 1.06, scale_y: 1.22 * blink, tilt_deg: -8.0, kind: EyeKind::Pill },
        right: SingleEyePose { dx: wander, dy: 0.05, scale_x: 1.02, scale_y: 0.72 * blink, tilt_deg: 10.0, kind: EyeKind::Pill },
    }
}

/// Joyful big smiling crescent eyes on completion (1050ms, returns to neutral Pill at t=0.0 and t=1.0).
pub fn plush_done_face(t: f32) -> FaceFrame {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.001 || t >= 0.999 { return plush_idle_face(); }
    let kind = if (0.08..=0.82).contains(&t) { EyeKind::HappyArc } else { EyeKind::Pill };
    let bob = if kind == EyeKind::HappyArc { ((t - 0.08) / 0.74 * std::f32::consts::PI * 2.0).sin() * -0.10 } else { 0.0 };
    let (sx, sy) = if t < 0.08 {
        let u = ease_io(t / 0.08);
        (lerp(1.0, 1.22, u), lerp(1.0, 0.18, u))
    } else if t > 0.82 {
        let u = ease_io((t - 0.82) / 0.18);
        (lerp(1.22, 1.0, u), lerp(0.18, 1.0, u))
    } else {
        (1.22, 1.0)
    };
    let dy = if kind == EyeKind::HappyArc { -0.30 + bob } else { 0.0 };
    let eye = SingleEyePose { dx: 0.0, dy, scale_x: sx, scale_y: sy, tilt_deg: 0.0, kind };
    FaceFrame { left: eye, right: eye }
}

/// Expressive drooped sad eyes on failure (static, 0% CPU).
pub fn plush_failed_face() -> FaceFrame {
    FaceFrame {
        left: SingleEyePose { dx: -0.14, dy: 0.42, scale_x: 1.08, scale_y: 0.68, tilt_deg: -16.0, kind: EyeKind::SadLid },
        right: SingleEyePose { dx: 0.14, dy: 0.42, scale_x: 1.08, scale_y: 0.68, tilt_deg: 16.0, kind: EyeKind::SadLid },
    }
}

/// Peaceful curved sleeping eyes when paused (static, 0% CPU).
pub fn plush_paused_face() -> FaceFrame {
    let eye = SingleEyePose { dx: 0.0, dy: 0.28, scale_x: 1.16, scale_y: 1.0, tilt_deg: 0.0, kind: EyeKind::SleepArc };
    FaceFrame { left: eye, right: eye }
}

/// One-shot bold playful eye expression on hover enter (920ms, cycles 6 mischievous variants).
/// Strictly returns neutral `Pill` at `t=0.0` and `t=1.0`.
pub fn plush_hover_face(t: f32, variant: u64) -> FaceFrame {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.001 || t >= 0.999 { return plush_idle_face(); }
    let n = SingleEyePose::neutral();
    match variant % 6 {
        0 => {
            // Cheeky Wink & Side-Eye: right eye snaps into `<` SquintChevron, left eye peeks wide right-up.
            let left_peek = SingleEyePose { dx: 0.92, dy: -0.35, scale_x: 1.08, scale_y: 1.24, tilt_deg: -10.0, kind: EyeKind::Pill };
            let right_wink = SingleEyePose { dx: 0.22, dy: -0.05, scale_x: 1.16, scale_y: 1.10, tilt_deg: 0.0, kind: EyeKind::SquintChevron };
            if t < 0.16 {
                let u = ease_back_out(t / 0.16);
                FaceFrame { left: eye_lerp(n, left_peek, u), right: eye_lerp(n, SingleEyePose { scale_y: 0.16, ..n }, u) }
            } else if t < 0.78 {
                FaceFrame { left: left_peek, right: right_wink }
            } else {
                let u = ease_io((t - 0.78) / 0.22);
                FaceFrame { left: eye_lerp(left_peek, n, u), right: eye_lerp(SingleEyePose { scale_y: 0.16, ..n }, n, u) }
            }
        }
        1 => {
            // Double-take hard Left -> hard Right dart + quick blink back to center.
            let left_dart = SingleEyePose { dx: -1.08, dy: -0.30, scale_x: 1.05, scale_y: 1.08, tilt_deg: -10.0, kind: EyeKind::Pill };
            let right_dart = SingleEyePose { dx: 1.08, dy: -0.25, scale_x: 1.05, scale_y: 1.08, tilt_deg: 10.0, kind: EyeKind::Pill };
            let blink = SingleEyePose { dx: 0.0, dy: 0.0, scale_x: 1.08, scale_y: 0.10, tilt_deg: 0.0, kind: EyeKind::Pill };
            if t < 0.14 {
                let u = ease_back_out(t / 0.14);
                FaceFrame { left: eye_lerp(n, left_dart, u), right: eye_lerp(n, left_dart, u) }
            } else if t < 0.36 {
                FaceFrame { left: left_dart, right: left_dart }
            } else if t < 0.50 {
                let u = ease_back_out((t - 0.36) / 0.14);
                FaceFrame { left: eye_lerp(left_dart, right_dart, u), right: eye_lerp(left_dart, right_dart, u) }
            } else if t < 0.72 {
                FaceFrame { left: right_dart, right: right_dart }
            } else if t < 0.84 {
                let u = ease_io((t - 0.72) / 0.12);
                FaceFrame { left: eye_lerp(right_dart, blink, u), right: eye_lerp(right_dart, blink, u) }
            } else {
                let u = ease_io((t - 0.84) / 0.16);
                FaceFrame { left: eye_lerp(blink, n, u), right: eye_lerp(blink, n, u) }
            }
        }
        2 => {
            // Big Surprise Pop + quick cute double-blink back to neutral.
            let wide_l = SingleEyePose { dx: 0.0, dy: -0.62, scale_x: 1.28, scale_y: 1.38, tilt_deg: -12.0, kind: EyeKind::Pill };
            let wide_r = SingleEyePose { dx: 0.0, dy: -0.62, scale_x: 1.28, scale_y: 1.38, tilt_deg: 12.0, kind: EyeKind::Pill };
            let blink = SingleEyePose { dx: 0.0, dy: -0.10, scale_x: 1.12, scale_y: 0.10, tilt_deg: 0.0, kind: EyeKind::Pill };
            if t < 0.14 {
                let u = ease_back_out(t / 0.14);
                FaceFrame { left: eye_lerp(n, wide_l, u), right: eye_lerp(n, wide_r, u) }
            } else if t < 0.52 {
                FaceFrame { left: wide_l, right: wide_r }
            } else if t < 0.62 {
                let u = ease_io((t - 0.52) / 0.10);
                FaceFrame { left: eye_lerp(wide_l, blink, u), right: eye_lerp(wide_r, blink, u) }
            } else if t < 0.72 {
                let u = ease_io((t - 0.62) / 0.10);
                FaceFrame { left: eye_lerp(blink, wide_l, u), right: eye_lerp(blink, wide_r, u) }
            } else if t < 0.84 {
                let u = ease_io((t - 0.72) / 0.12);
                FaceFrame { left: eye_lerp(wide_l, blink, u), right: eye_lerp(wide_r, blink, u) }
            } else {
                let u = ease_io((t - 0.84) / 0.16);
                FaceFrame { left: eye_lerp(blink, n, u), right: eye_lerp(blink, n, u) }
            }
        }
        3 => {
            // Big joyful smile arches (^ ^) lifting playfully.
            let kind = if (0.08..=0.80).contains(&t) { EyeKind::HappyArc } else { EyeKind::Pill };
            let (sx, sy) = if t < 0.08 {
                let u = ease_io(t / 0.08);
                (lerp(1.0, 1.24, u), lerp(1.0, 0.18, u))
            } else if t > 0.80 {
                let u = ease_io((t - 0.80) / 0.20);
                (lerp(1.24, 1.0, u), lerp(0.18, 1.0, u))
            } else {
                (1.24, 1.0)
            };
            let dy = if kind == EyeKind::HappyArc { -0.34 } else { 0.0 };
            let eye = SingleEyePose { dx: 0.0, dy, scale_x: sx, scale_y: sy, tilt_deg: 0.0, kind };
            FaceFrame { left: eye, right: eye }
        }
        4 => {
            // Sly plotting side-eye sliding slowly far right, holding, blinking innocent back to center.
            let sly_l = SingleEyePose { dx: 1.10, dy: 0.22, scale_x: 1.18, scale_y: 0.54, tilt_deg: 10.0, kind: EyeKind::Pill };
            let sly_r = SingleEyePose { dx: 1.10, dy: 0.22, scale_x: 1.18, scale_y: 0.54, tilt_deg: -10.0, kind: EyeKind::Pill };
            let blink = SingleEyePose { dx: 0.25, dy: 0.0, scale_x: 1.05, scale_y: 0.10, tilt_deg: 0.0, kind: EyeKind::Pill };
            if t < 0.28 {
                let u = ease_io(t / 0.28);
                FaceFrame { left: eye_lerp(n, sly_l, u), right: eye_lerp(n, sly_r, u) }
            } else if t < 0.72 {
                FaceFrame { left: sly_l, right: sly_r }
            } else if t < 0.84 {
                let u = ease_io((t - 0.72) / 0.12);
                FaceFrame { left: eye_lerp(sly_l, blink, u), right: eye_lerp(sly_r, blink, u) }
            } else {
                let u = ease_io((t - 0.84) / 0.16);
                FaceFrame { left: eye_lerp(blink, n, u), right: eye_lerp(blink, n, u) }
            }
        }
        _ => {
            // Mischievous `> <` scrunch pulling inward, then popping wide open back to neutral.
            let scrunch_l = SingleEyePose { dx: 0.22, dy: 0.0, scale_x: 1.18, scale_y: 1.12, tilt_deg: 0.0, kind: EyeKind::SquintChevron };
            let scrunch_r = SingleEyePose { dx: -0.22, dy: 0.0, scale_x: 1.18, scale_y: 1.12, tilt_deg: 0.0, kind: EyeKind::SquintChevron };
            let pop = SingleEyePose { dx: 0.0, dy: -0.18, scale_x: 1.16, scale_y: 1.22, tilt_deg: 0.0, kind: EyeKind::Pill };
            if t < 0.14 {
                let u = ease_io(t / 0.14);
                FaceFrame { left: eye_lerp(n, SingleEyePose { scale_y: 0.18, ..n }, u), right: eye_lerp(n, SingleEyePose { scale_y: 0.18, ..n }, u) }
            } else if t < 0.62 {
                FaceFrame { left: scrunch_l, right: scrunch_r }
            } else if t < 0.78 {
                let u = ease_back_out((t - 0.62) / 0.16);
                FaceFrame { left: eye_lerp(scrunch_l, pop, u), right: eye_lerp(scrunch_r, pop, u) }
            } else {
                let u = ease_io((t - 0.78) / 0.22);
                FaceFrame { left: eye_lerp(pop, n, u), right: eye_lerp(pop, n, u) }
            }
        }
    }
}

fn fill_capsule(w: &mut Window, cx: f32, cy: f32, rx: f32, ry: f32, tilt_deg: f32, color: Rgba) {
    let rx = rx.max(0.5);
    let ry = ry.max(0.4);
    let cap_r = rx.min(ry);
    let straight = (ry - cap_r).max(0.0);
    let rad = tilt_deg.to_radians();
    let (sn, cs) = rad.sin_cos();
    let rot = |lx: f32, ly: f32| point(px(cx + lx * cs - ly * sn), px(cy + lx * sn + ly * cs));
    let mut pb = PathBuilder::fill();
    let segs = 10usize;
    for i in 0..=segs {
        let a = std::f32::consts::PI + (i as f32 / segs as f32) * std::f32::consts::PI;
        let p = rot(cap_r * a.cos(), -straight + cap_r * a.sin());
        if i == 0 { pb.move_to(p); } else { pb.line_to(p); }
    }
    for i in 0..=segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::PI;
        pb.line_to(rot(cap_r * a.cos(), straight + cap_r * a.sin()));
    }
    pb.close();
    if let Ok(path) = pb.build() { w.paint_path(path, color); }
}

fn stroke_chevron(w: &mut Window, cx: f32, cy: f32, half: (f32, f32), stroke_w: f32, point_right: bool, color: Rgba) {
    let (half_w, half_h) = half;
    let mut pb = PathBuilder::stroke(px(stroke_w));
    let (x_back, x_tip) = if point_right { (cx - half_w, cx + half_w) } else { (cx + half_w, cx - half_w) };
    pb.move_to(point(px(x_back), px(cy - half_h)));
    pb.line_to(point(px(x_tip), px(cy)));
    pb.line_to(point(px(x_back), px(cy + half_h)));
    if let Ok(path) = pb.build() { w.paint_path(path, color); }
}

fn stroke_eye_arc(w: &mut Window, cx: f32, cy: f32, half_w: f32, bend_y: f32, stroke_w: f32, color: Rgba) {
    let mut pb = PathBuilder::stroke(px(stroke_w));
    let segs = 14usize;
    let (x0, y0) = (cx - half_w, cy);
    let (x1, y1) = (cx, cy + bend_y);
    let (x2, y2) = (cx + half_w, cy);
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let inv = 1.0 - u;
        let x = inv * inv * x0 + 2.0 * inv * u * x1 + u * u * x2;
        let y = inv * inv * y0 + 2.0 * inv * u * y1 + u * u * y2;
        let p = point(px(x), px(y));
        if i == 0 { pb.move_to(p); } else { pb.line_to(p); }
    }
    if let Ok(path) = pb.build() { w.paint_path(path, color); }
}

fn paint_single_eye(w: &mut Window, base_x: f32, base_y: f32, size_px: f32, pose: SingleEyePose, side_sign: f32) {
    let shift_x = size_px * 0.105;
    let shift_y = size_px * 0.095;
    let cx = base_x + pose.dx * shift_x;
    let cy = base_y + pose.dy * shift_y;
    let rx = (size_px * 0.036 * pose.scale_x).max(1.05);
    let ry = (size_px * 0.060 * pose.scale_y).max(0.6);
    let eye_white = rgba_of(250, 251, 253, 1.0);
    let recess = rgba_of(18, 16, 26, 0.24);
    let shadow_dy = (size_px * 0.015).clamp(0.45, 1.4);

    match pose.kind {
        EyeKind::Pill => {
            fill_capsule(w, cx, cy + shadow_dy, rx, ry, pose.tilt_deg, recess);
            fill_capsule(w, cx, cy, rx, ry, pose.tilt_deg, eye_white);
        }
        EyeKind::HappyArc => {
            let sw = (size_px * 0.050).clamp(1.35, 3.0);
            let hw = (size_px * 0.050 * pose.scale_x).max(2.2);
            let bend = -(size_px * 0.095);
            stroke_eye_arc(w, cx, cy + shadow_dy, hw, bend, sw, recess);
            stroke_eye_arc(w, cx, cy, hw, bend, sw, eye_white);
        }
        EyeKind::SleepArc => {
            let sw = (size_px * 0.044).clamp(1.25, 2.7);
            let hw = (size_px * 0.050 * pose.scale_x).max(2.2);
            let bend = size_px * 0.072;
            stroke_eye_arc(w, cx, cy + shadow_dy * 0.8, hw, bend, sw, rgba_of(18, 16, 26, 0.18));
            stroke_eye_arc(w, cx, cy, hw, bend, sw, rgba_of(250, 251, 253, 0.92));
        }
        EyeKind::SquintChevron => {
            let sw = (size_px * 0.048).clamp(1.35, 3.0);
            let hw = (size_px * 0.044 * pose.scale_x).max(2.0);
            let hh = (size_px * 0.046 * pose.scale_y).max(1.8);
            let point_right = side_sign < 0.0;
            stroke_chevron(w, cx, cy + shadow_dy, (hw, hh), sw, point_right, recess);
            stroke_chevron(w, cx, cy, (hw, hh), sw, point_right, eye_white);
        }
        EyeKind::SadLid => {
            let sry = (ry * 0.85).max(0.95);
            fill_capsule(w, cx, cy + shadow_dy, rx, sry, pose.tilt_deg, recess);
            fill_capsule(w, cx, cy, rx, sry, pose.tilt_deg, rgba_of(250, 251, 253, 0.94));
            let sw = (size_px * 0.036).clamp(1.1, 2.2);
            let mut pb = PathBuilder::stroke(px(sw));
            let lx = cx - rx * 1.25;
            let r_x = cx + rx * 1.25;
            let y_in = cy - sry * 1.35;
            let y_out = cy - sry * 0.35;
            if side_sign < 0.0 {
                pb.move_to(point(px(lx), px(y_out))); pb.line_to(point(px(r_x), px(y_in)));
            } else {
                pb.move_to(point(px(lx), px(y_in))); pb.line_to(point(px(r_x), px(y_out)));
            }
            if let Ok(path) = pb.build() { w.paint_path(path, rgba_of(250, 251, 253, 0.85)); }
        }
    }
}

fn paint_plush_eyes(face: FaceFrame, eye_y: f32, eye_gap: f32, size_px: f32) -> AnyElement {
    div().absolute().inset_0().child(
        canvas(|_, _, _| {}, move |bounds, _, w, _| {
            let ox = bounds.origin.x.as_f32();
            let oy = bounds.origin.y.as_f32();
            let bw = bounds.size.width.as_f32();
            let bh = bounds.size.height.as_f32();
            let eff = size_px.max(bw.min(bh));
            let cx = ox + bw * 0.5;
            let cy = oy + bh * eye_y;
            let dx = bw * eye_gap;
            paint_single_eye(w, cx - dx, cy, eff, face.left, -1.0);
            paint_single_eye(w, cx + dx, cy, eff, face.right, 1.0);
        }).size_full(),
    ).into_any_element()
}

/// 2-layer OpenBot-style living plush avatar: rock-solid still eyeless body PNG + dynamic Canvas eyes.
#[allow(clippy::too_many_arguments)]
pub fn animated_avatar(
    anim_id: impl Into<SharedString>,
    avatar_id: Option<&str>,
    size_px: f32,
    mood: AvatarMood,
    _pal: &Palette,
    reduced_motion: bool,
    hover_nonce: Option<u64>,
) -> AnyElement {
    let id_str: SharedString = anim_id.into();
    let crew = crate::avatars::resolve_crew_avatar(avatar_id);
    let (eye_y, eye_gap) = (crew.eye_y, crew.eye_gap);
    let wrap = |eyes: AnyElement, opacity: f32| {
        div().relative().size(px(size_px)).flex_shrink_0()
            .when(opacity < 0.99, |el| el.opacity(opacity))
            .child(plush_body_layer(crew, size_px))
            .child(eyes)
            .into_any_element()
    };

    match mood {
        AvatarMood::Working => {
            if reduced_motion { return wrap(paint_plush_eyes(plush_idle_face(), eye_y, eye_gap, size_px), 1.0); }
            let eyes = div().absolute().inset_0().with_animation(
                id_str,
                Animation::new(Duration::from_millis(3200)).repeat(),
                move |d, t| d.child(paint_plush_eyes(plush_working_face(t), eye_y, eye_gap, size_px)),
            ).into_any_element();
            wrap(eyes, 1.0)
        }
        AvatarMood::Relaying => {
            if reduced_motion { return wrap(paint_plush_eyes(plush_relaying_face(0.1), eye_y, eye_gap, size_px), 1.0); }
            let eyes = div().absolute().inset_0().with_animation(
                id_str,
                Animation::new(Duration::from_millis(1400)).repeat(),
                move |d, t| d.child(paint_plush_eyes(plush_relaying_face(t), eye_y, eye_gap, size_px)),
            ).into_any_element();
            wrap(eyes, 1.0)
        }
        AvatarMood::Waiting => {
            if reduced_motion { return wrap(paint_plush_eyes(plush_waiting_face(0.0), eye_y, eye_gap, size_px), 1.0); }
            let eyes = div().absolute().inset_0().with_animation(
                id_str,
                Animation::new(Duration::from_millis(2800)).repeat(),
                move |d, t| d.child(paint_plush_eyes(plush_waiting_face(t), eye_y, eye_gap, size_px)),
            ).into_any_element();
            wrap(eyes, 1.0)
        }
        AvatarMood::Done => {
            if reduced_motion { return wrap(paint_plush_eyes(plush_done_face(0.4), eye_y, eye_gap, size_px), 1.0); }
            let eyes = div().absolute().inset_0().with_animation(
                id_str,
                Animation::new(Duration::from_millis(1050)),
                move |d, t| d.child(paint_plush_eyes(plush_done_face(t), eye_y, eye_gap, size_px)),
            ).into_any_element();
            wrap(eyes, 1.0)
        }
        AvatarMood::Failed => wrap(paint_plush_eyes(plush_failed_face(), eye_y, eye_gap, size_px), 1.0),
        AvatarMood::Paused => wrap(paint_plush_eyes(plush_paused_face(), eye_y, eye_gap, size_px), 0.78),
        AvatarMood::Idle => {
            if let Some(nonce) = hover_nonce.filter(|_| !reduced_motion) {
                let h_id = SharedString::from(format!("{id_str}-h-{nonce}"));
                let eyes = div().absolute().inset_0().with_animation(
                    h_id,
                    Animation::new(Duration::from_millis(920)),
                    move |d, t| d.child(paint_plush_eyes(plush_hover_face(t, nonce), eye_y, eye_gap, size_px)),
                ).into_any_element();
                return wrap(eyes, 1.0);
            }
            wrap(paint_plush_eyes(plush_idle_face(), eye_y, eye_gap, size_px), 1.0)
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plush_eye_expressions_cover_all_moods_and_settle_cleanly() {
        let check = |name: &str, f: FaceFrame| {
            for e in [f.left, f.right] {
                assert!(e.dx.is_finite() && e.dy.is_finite() && e.dx.abs() <= 1.5 && e.dy.abs() <= 1.5, "{name} offset");
                assert!(e.scale_x.is_finite() && e.scale_y.is_finite() && e.scale_x > 0.05 && e.scale_y > 0.05, "{name} scale");
                assert!(e.tilt_deg.is_finite() && e.tilt_deg.abs() <= 20.0, "{name} tilt");
            }
        };
        check("idle", plush_idle_face());
        check("failed", plush_failed_face());
        check("paused", plush_paused_face());
        assert_eq!(plush_failed_face().left.kind, EyeKind::SadLid);
        assert_eq!(plush_paused_face().left.kind, EyeKind::SleepArc);
        let mut max_work_dx = 0.0_f32;
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let wf = plush_working_face(t);
            max_work_dx = max_work_dx.max(wf.left.dx.abs());
            check("working", wf);
            check("relaying", plush_relaying_face(t));
            check("waiting", plush_waiting_face(t));
            check("done", plush_done_face(t));
            for v in 0..6 {
                check("hover", plush_hover_face(t, v));
            }
        }
        assert!(max_work_dx >= 1.0, "working gaze should sweep boldly");
        assert_eq!(plush_done_face(0.0), plush_idle_face());
        assert_eq!(plush_done_face(1.0), plush_idle_face());
        for v in 0..6 {
            assert_eq!(plush_hover_face(0.0, v), plush_idle_face());
            assert_eq!(plush_hover_face(1.0, v), plush_idle_face());
        }
        // Variant 0: cheeky wink with `<` SquintChevron; variant 5: double `> <` scrunch.
        let wink = plush_hover_face(0.45, 0);
        assert_eq!(wink.left.kind, EyeKind::Pill);
        assert_eq!(wink.right.kind, EyeKind::SquintChevron);
        let scrunch = plush_hover_face(0.40, 5);
        assert_eq!(scrunch.left.kind, EyeKind::SquintChevron);
        assert_eq!(scrunch.right.kind, EyeKind::SquintChevron);
    }
}
