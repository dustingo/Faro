//! Native GPUI renderer for the pixel Watchroom ("studio").

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use gpui::prelude::*;
use gpui::{
    canvas, fill, point, px, quad, rgb, size, App, BorderStyle, Bounds,
    FontWeight, Pixels, Point, RenderImage, Rgba, ShapedLine, SharedString, TextAlign, TextRun,
    Window,
};

use crate::assets::{decode_rgba_bytes, rgba_into_render_image, OFFICE_DARK_BYTES, OFFICE_LIGHT_BYTES};
use crate::studio::layout::{
    build_orthogonal_cable, compute_viewport, seat_for_desk, StudioViewport, WORLD_H, WORLD_W,
};
use crate::studio::pixel_art::{get_micro_icon, get_pony_sprite, PonyFrameKey, Sprite};
use crate::studio::pixel_props::{
    floor_cable_color, floor_cable_node_color, get_pixel_chair_sprite, get_pixel_desk_sprite,
    monitor_rects, server_led_rects,
};
use crate::studio::types::{
    ActorState, BotActor, BotRole, BubbleTone, ConduitPacket, DeskSlot, PaperPlane, StudioTheme,
};
use crate::theme::color4_to_rgba;
use crate::theme::Palette;

#[derive(Clone)]
struct CachedBg {
    theme: StudioTheme,
    image: Arc<RenderImage>,
}

const BG_UPSCALE: usize = 4;

#[derive(Clone)]
struct CachedShapedText {
    text: String,
    font_size_bits: u32,
    weight_bits: u32,
    color: [u32; 4],
    line: ShapedLine,
}

pub struct StudioCanvasCache {
    base: Option<(StudioTheme, Vec<u8>)>,
    cached_bg: Option<CachedBg>,
    backdrop: Option<(StudioTheme, Arc<RenderImage>)>,
    text_cache: Vec<CachedShapedText>,
    pub last_viewport: StudioViewport,
    pub last_bounds: Option<Bounds<Pixels>>,
    pub nameplate_rects: Vec<(String, f32, f32, f32, f32)>,
}

impl StudioCanvasCache {
    pub fn new() -> Self {
        Self {
            base: None,
            cached_bg: None,
            backdrop: None,
            text_cache: Vec::new(),
            last_viewport: compute_viewport(1.0, 1.0),
            last_bounds: None,
            nameplate_rects: Vec::new(),
        }
    }

    fn shape_text_cached(
        &mut self,
        window: &Window,
        text: &str,
        font_size: f32,
        weight: FontWeight,
        color: Rgba,
    ) -> ShapedLine {
        let font_size_bits = font_size.to_bits();
        let weight_bits = weight.0.to_bits();
        let color_bits = [
            color.r.to_bits(),
            color.g.to_bits(),
            color.b.to_bits(),
            color.a.to_bits(),
        ];
        if let Some(cached) = self.text_cache.iter().find(|cached| {
            cached.font_size_bits == font_size_bits
                && cached.weight_bits == weight_bits
                && cached.color == color_bits
                && cached.text == text
        }) {
            return cached.line.clone();
        }
        let line = shape_text(window, text, font_size, weight, color);
        if self.text_cache.len() >= 512 {
            self.text_cache.clear();
        }
        self.text_cache.push(CachedShapedText {
            text: text.to_string(),
            font_size_bits,
            weight_bits,
            color: color_bits,
            line: line.clone(),
        });
        line
    }

    fn base_for(&mut self, theme: StudioTheme) -> Option<&[u8]> {
        let needs_decode = match &self.base {
            Some((cached_theme, _)) => *cached_theme != theme,
            None => true,
        };
        if needs_decode {
            let bytes = match theme {
                StudioTheme::Light => OFFICE_LIGHT_BYTES,
                StudioTheme::Dark => OFFICE_DARK_BYTES,
            };
            // Keep raw RGBA so we can nearest-upscale without decoding twice.
            let (width, height, rgba) = decode_rgba_bytes(bytes)?;
            if width != WORLD_W as u32 || height != WORLD_H as u32 {
                return None;
            }
            self.base = Some((theme, rgba));
        }
        self.base.as_ref().map(|(_, rgba)| rgba.as_slice())
    }

    pub fn ensure_backdrop(&mut self, theme: StudioTheme) -> Option<Arc<RenderImage>> {
        if let Some((t, img)) = &self.backdrop {
            if *t == theme {
                return Some(img.clone());
            }
        }
        let base = self.base_for(theme)?.to_vec();
        let image = rgba_into_render_image(WORLD_W as u32, WORLD_H as u32, base)?;
        self.backdrop = Some((theme, image.clone()));
        Some(image)
    }

    fn ensure_bg(&mut self, theme: StudioTheme) -> Option<Arc<RenderImage>> {
        if let Some(bg) = &self.cached_bg {
            if bg.theme == theme {
                return Some(bg.image.clone());
            }
        }
        let w = WORLD_W as usize;
        let h = WORLD_H as usize;
        let k = BG_UPSCALE;
        let kw = w * k;
        let kh = h * k;
        let up = {
            let base = self.base_for(theme)?;
            let mut up = vec![0u8; kw * kh * 4];
            let mut row = vec![0u8; kw * 4];
            for sy in 0..h {
                for sx in 0..w {
                    let si = (sy * w + sx) * 4;
                    let pixel = &base[si..si + 4];
                    for dx in 0..k {
                        let off = (sx * k + dx) * 4;
                        row[off..off + 4].copy_from_slice(pixel);
                    }
                }
                for dy in 0..k {
                    let start = (sy * k + dy) * kw * 4;
                    up[start..start + kw * 4].copy_from_slice(&row);
                }
            }
            up
        };
        let image = rgba_into_render_image(kw as u32, kh as u32, up)?;
        self.cached_bg = Some(CachedBg {
            theme,
            image: image.clone(),
        });
        Some(image)
    }
}

#[derive(Clone)]
pub struct StudioSnapshot {
    pub desks: Vec<DeskSlot>,
    pub actors: Vec<BotActor>,
    pub pylons: Vec<crate::studio::types::BeaconPylon>,
    pub packets: Vec<ConduitPacket>,
    pub planes: Vec<PaperPlane>,
    pub time_sec: f64,
    pub theme: StudioTheme,
    pub selected_bot_id: Option<String>,
    pub unread: HashSet<String>,
    pub palette: Palette,
}

impl StudioSnapshot {
    pub fn empty(theme: StudioTheme) -> Self {
        let kind = if theme.is_light() {
            crate::theme::ThemeKind::Light
        } else {
            crate::theme::ThemeKind::Dark
        };
        Self {
            desks: Vec::new(),
            actors: Vec::new(),
            pylons: Vec::new(),
            packets: Vec::new(),
            planes: Vec::new(),
            time_sec: 0.0,
            theme,
            selected_bot_id: None,
            unread: HashSet::new(),
            palette: *crate::theme::palette(kind),
        }
    }
}

fn choose_pony_frame(actor: &BotActor, time_sec: f64) -> PonyFrameKey {
    let t = time_sec + actor.phase_offset as f64;
    match actor.state {
        ActorState::WalkingIdle | ActorState::ToDesk => match (actor.walk_phase.floor() as i64).rem_euclid(4) {
            0 => PonyFrameKey::Walk0,
            1 => PonyFrameKey::Walk1,
            2 => PonyFrameKey::Walk2,
            _ => PonyFrameKey::Walk3,
        },
        ActorState::Working | ActorState::Judging | ActorState::Notifying => {
            let rate = match actor.state {
                ActorState::Judging => 3.5,
                ActorState::Notifying => 5.5,
                _ => 5.0,
            };
            match (t * rate).floor() as i64 % 3 {
                0 => PonyFrameKey::Work0,
                1 => PonyFrameKey::Work1,
                _ => PonyFrameKey::Work2,
            }
        }
        ActorState::IdleCoffee => {
            if (t * 1.4).floor() as i64 % 4 == 0 {
                PonyFrameKey::Coffee1
            } else {
                PonyFrameKey::Coffee0
            }
        }
        ActorState::IdleNap | ActorState::Sleeping => {
            if (t * 1.3).floor() as i64 % 2 == 0 {
                PonyFrameKey::Nap0
            } else {
                PonyFrameKey::Nap1
            }
        }
        ActorState::Celebrating => {
            if (t * 4.0).floor() as i64 % 2 == 0 {
                PonyFrameKey::Celebrate0
            } else {
                PonyFrameKey::Celebrate1
            }
        }
        ActorState::Repairing => {
            if (t * 4.0).floor() as i64 % 2 == 0 {
                PonyFrameKey::Alert0
            } else {
                PonyFrameKey::Alert1
            }
        }
        _ => {
            let blink_cycle = t % 4.8;
            if blink_cycle > 4.62 {
                PonyFrameKey::IdleBlink
            } else if (t * 1.5).floor() as i64 % 2 == 0 {
                PonyFrameKey::Idle0
            } else {
                PonyFrameKey::Idle1
            }
        }
    }
}

fn packet_point(pkt: &ConduitPacket) -> (f32, f32) {
    let segs = pkt.path.len().saturating_sub(1);
    if segs == 0 {
        return pkt
            .path
            .first()
            .map(|p| (p.x, p.y))
            .unwrap_or((0.0, 0.0));
    }
    let scaled = (pkt.progress * segs as f32)
        .min(segs as f32 - 0.0001)
        .max(0.0);
    let i = scaled.floor() as usize;
    let frac = scaled - i as f32;
    let a = &pkt.path[i.min(segs)];
    let b = &pkt.path[(i + 1).min(segs)];
    (
        a.x + (b.x - a.x) * frac,
        a.y + (b.y - a.y) * frac,
    )
}

static SPRITE_IMAGES: LazyLock<Mutex<HashMap<usize, (Arc<Sprite>, Arc<RenderImage>)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const SPRITE_IMAGE_UPSCALE: usize = 4;

fn sprite_render_image(sprite: &Arc<Sprite>) -> Option<Arc<RenderImage>> {
    let key = Arc::as_ptr(sprite) as usize;
    if let Some((_, image)) = SPRITE_IMAGES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return Some(image.clone());
    }
    let w = sprite.width as usize;
    let h = sprite.height as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let k = SPRITE_IMAGE_UPSCALE;
    let sw = w * k;
    let sh = h * k;
    let mut rgba = vec![0u8; sw * sh * 4];
    let mut row = vec![0u8; sw * 4];
    for y in 0..h {
        for x in 0..w {
            let pixel = sprite.pixels[y * w + x];
            for dx in 0..k {
                let off = (x * k + dx) * 4;
                row[off..off + 4].copy_from_slice(&pixel);
            }
        }
        for dy in 0..k {
            let start = (y * k + dy) * sw * 4;
            rgba[start..start + sw * 4].copy_from_slice(&row);
        }
    }
    let image = rgba_into_render_image(sw as u32, sh as u32, rgba)?;
    SPRITE_IMAGES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, (sprite.clone(), image.clone()));
    Some(image)
}

pub fn paint_sprite(
    window: &mut Window,
    sprite: &Arc<Sprite>,
    origin_x: f32,
    origin_y: f32,
    scale: f32,
    canvas_origin: Point<Pixels>,
) {
    let Some(image) = sprite_render_image(sprite) else {
        return;
    };
    let bounds = Bounds {
        origin: point(
            canvas_origin.x + px(origin_x * scale),
            canvas_origin.y + px(origin_y * scale),
        ),
        size: size(
            px(sprite.width as f32 * scale),
            px(sprite.height as f32 * scale),
        ),
    };
    let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), image, 0, false);
}

#[allow(clippy::too_many_arguments)]
fn paint_world_rect(
    window: &mut Window,
    canvas_origin: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    color: [u8; 4],
) {
    if color[3] == 0 {
        return;
    }
    let bounds = Bounds {
        origin: point(
            canvas_origin.x + px(x * scale),
            canvas_origin.y + px(y * scale),
        ),
        size: size(px(w * scale + 0.02), px(h * scale + 0.02)),
    };
    window.paint_quad(fill(bounds, color4_to_rgba(color)));
}

#[allow(clippy::too_many_arguments)]
fn paint_world_rect_rgba(
    window: &mut Window,
    canvas_origin: Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    color: Rgba,
) {
    let bounds = Bounds {
        origin: point(
            canvas_origin.x + px(x * scale),
            canvas_origin.y + px(y * scale),
        ),
        size: size(px(w * scale + 0.02), px(h * scale + 0.02)),
    };
    window.paint_quad(fill(bounds, color));
}

fn shape_text(
    window: &Window,
    text: &str,
    font_size: f32,
    weight: FontWeight,
    color: Rgba,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: gpui::Font {
            family: ".SystemUIFont".into(),
            weight,
            ..Default::default()
        },
        color: color.into(),
        ..Default::default()
    };
    window.text_system().shape_line(
        SharedString::from(text.to_string()),
        px(font_size),
        &[run],
        None,
    )
}

fn paint_text(
    cache: &mut StudioCanvasCache,
    window: &mut Window,
    cx: &mut App,
    text: &str,
    origin: Point<Pixels>,
    font_size: f32,
    line_height: Pixels,
    weight: FontWeight,
    color: Rgba,
    align: TextAlign,
    align_width: Option<Pixels>,
) {
    if text.is_empty() {
        return;
    }
    let line = cache.shape_text_cached(window, text, font_size, weight, color);
    let _ = line.paint(origin, line_height, align, align_width, window, cx);
}

fn paint_pill(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    fill_color: Rgba,
    border_color: Rgba,
) {
    window.paint_quad(quad(
        bounds,
        px(radius),
        fill_color,
        px(1.0),
        border_color,
        BorderStyle::Solid,
    ));
}

fn paint_dot(window: &mut Window, center_x: f32, center_y: f32, radius: f32, color: Rgba) {
    let bounds = Bounds {
        origin: point(px(center_x - radius), px(center_y - radius)),
        size: size(px(radius * 2.0), px(radius * 2.0)),
    };
    window.paint_quad(quad(
        bounds,
        px(radius),
        color,
        px(0.0),
        crate::theme::clear(),
        BorderStyle::Solid,
    ));
}

fn to_screen(vp: &StudioViewport, origin: Point<Pixels>, wx: f32, wy: f32) -> (f32, f32) {
    (
        origin.x.as_f32() + vp.offset_x + wx * vp.scale,
        origin.y.as_f32() + vp.offset_y + wy * vp.scale,
    )
}

/// Renders the studio canvas. Returns the canvas element (sized full) and updates the cache.
pub fn studio_canvas(
    snapshot: Rc<RefCell<StudioSnapshot>>,
    cache: Rc<RefCell<StudioCanvasCache>>,
    seed_time: f64,
) -> impl IntoElement {
    let cache_pre = cache.clone();
    let snapshot_paint = snapshot.clone();
    let cache_paint = cache;
    canvas(
        move |bounds, _window, _cx| {
            let view_w = bounds.size.width.as_f32().max(1.0);
            let view_h = bounds.size.height.as_f32().max(1.0);
            let vp = compute_viewport(view_w, view_h);
            let snapshot = snapshot.borrow();
            let bg = {
                let mut cache = cache_pre.borrow_mut();
                cache.last_viewport = vp;
                cache.last_bounds = Some(bounds);
                cache.nameplate_rects.clear();
                cache.ensure_bg(snapshot.theme)
            };
            (vp, bg, bounds)
        },
        move |bounds, prepaint, window, cx| {
            let (vp, bg, prepared_bounds) = prepaint;
            let _ = bounds;
            let origin = prepared_bounds.origin;
            let view_w = prepared_bounds.size.width.as_f32().max(1.0);
            let view_h = prepared_bounds.size.height.as_f32().max(1.0);
            let snapshot_guard = snapshot_paint.borrow();
            let s = &*snapshot_guard;
            let scale = vp.scale;
            let is_light = s.theme.is_light();
            let p = &s.palette;

            // 1. Background fill + pre-upscaled office illustration
            let base_fill = if is_light {
                rgb(0xded5c4)
            } else {
                rgb(0x222026)
            };
            window.paint_quad(fill(prepared_bounds, base_fill));
            if let Some(bg) = bg {
                let world_bounds = Bounds {
                    origin: point(
                        origin.x + px(vp.offset_x),
                        origin.y + px(vp.offset_y),
                    ),
                    size: size(px(WORLD_W * scale), px(WORLD_H * scale)),
                };
                let _ = window.paint_image(
                    world_bounds,
                    world_bounds,
                    gpui::Corners::default(),
                    bg,
                    0,
                    false,
                );
            }

            // 2. Floor cables connecting chained desks
            let desk_by_id: std::collections::HashMap<&str, &DeskSlot> = s
                .desks
                .iter()
                .map(|d| (d.bot_id.as_str(), d))
                .collect();
            let cable_color = color4_to_rgba(floor_cable_color(s.theme));
            let node_color = color4_to_rgba(floor_cable_node_color(s.theme));
            for desk in &s.desks {
                if let Some(up_id) = desk.chain_upstream_id.as_deref() {
                    if let Some(up) = desk_by_id.get(up_id) {
                        let pts = build_orthogonal_cable(up, desk);
                        for pair in pts.windows(2) {
                            let (x0, y0) = (pair[0].x.round(), pair[0].y.round());
                            let (x1, y1) = (pair[1].x.round(), pair[1].y.round());
                            if (y0 - y1).abs() < 1.0 {
                                let left = x0.min(x1);
                                let w = (x1 - x0).abs();
                                paint_world_rect_rgba(
                                    window, origin, left, y0 - 1.0, w, 2.0, scale, cable_color,
                                );
                            } else {
                                let top = y0.min(y1);
                                let h = (y1 - y0).abs();
                                paint_world_rect_rgba(
                                    window, origin, x0 - 1.0, top, 2.0, h, scale, cable_color,
                                );
                            }
                        }
                        if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
                            paint_world_rect_rgba(
                                window,
                                origin,
                                first.x.round() - 1.0,
                                first.y.round() - 1.0,
                                3.0,
                                3.0,
                                scale,
                                node_color,
                            );
                            paint_world_rect_rgba(
                                window,
                                origin,
                                last.x.round() - 1.0,
                                last.y.round() - 1.0,
                                3.0,
                                3.0,
                                scale,
                                node_color,
                            );
                        }
                    }
                }
            }

            // 3. Server rack LEDs
            for (x, y, w, h, color) in server_led_rects(&s.pylons, s.time_sec) {
                paint_world_rect(window, origin, x, y, w, h, scale, color);
            }

            // 4. Conduit packets
            let env_icon = get_micro_icon("envelope");
            for pkt in &s.packets {
                let (px_w, py_w) = packet_point(pkt);
                paint_world_rect(
                    window,
                    origin,
                    px_w.round() - 6.0,
                    py_w.round() - 5.0,
                    12.0,
                    10.0,
                    scale,
                    [245, 158, 11, 82],
                );
                paint_sprite(
                    window,
                    &env_icon,
                    px_w.round() - 4.0,
                    py_w.round() - 3.0,
                    scale,
                    origin,
                );
            }

            // 5. Y-sorted chairs, desks, ponies
            enum Item {
                Chair(f32, f32),
                Desk {
                    x: f32,
                    y: f32,
                    role: BotRole,
                    active: bool,
                    error: bool,
                },
                Actor(usize),
            }
            let mut queue: Vec<(f32, Item)> = Vec::new();
            let actor_pos_by_bot: std::collections::HashMap<&str, usize> = s
                .actors
                .iter()
                .enumerate()
                .map(|(i, a)| (a.bot_id.as_str(), i))
                .collect();
            for desk in &s.desks {
                let seat = seat_for_desk(desk);
                let actor = actor_pos_by_bot
                    .get(desk.bot_id.as_str())
                    .and_then(|i| s.actors.get(*i));
                let is_working = actor
                    .map(|a| a.state.is_work())
                    .unwrap_or(false);
                let is_error = actor
                    .map(|a| {
                        a.state == ActorState::Repairing
                            || (!is_working && a.last_status.as_deref() == Some("failed"))
                    })
                    .unwrap_or(false);
                queue.push((seat.y - 4.0, Item::Chair(seat.x, seat.y)));
                queue.push((
                    desk.y + 3.0,
                    Item::Desk {
                        x: desk.x,
                        y: desk.y,
                        role: desk.role,
                        active: is_working,
                        error: is_error,
                    },
                ));
            }
            for (idx, actor) in s.actors.iter().enumerate() {
                queue.push((actor.y, Item::Actor(idx)));
            }
            queue.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let chair_sprite = get_pixel_chair_sprite(s.theme);
            for (_, item) in queue {
                match item {
                    Item::Chair(x, y) => {
                        paint_sprite(
                            window,
                            &chair_sprite,
                            (x - 8.0).round(),
                            (y - 6.0).round(),
                            scale,
                            origin,
                        );
                    }
                    Item::Desk {
                        x,
                        y,
                        role,
                        active,
                        error,
                    } => {
                        let desk_sprite = get_pixel_desk_sprite(s.theme, role);
                        paint_sprite(
                            window,
                            &desk_sprite,
                            (x - 23.0).round(),
                            (y - 6.0).round(),
                            scale,
                            origin,
                        );
                        for (rx, ry, rw, rh, color) in
                            monitor_rects(x, y, role, active, error, s.time_sec)
                        {
                            paint_world_rect(window, origin, rx, ry, rw, rh, scale, color);
                        }
                    }
                    Item::Actor(idx) => {
                        let actor = &s.actors[idx];
                        let frame = choose_pony_frame(actor, s.time_sec);
                        let sprite = get_pony_sprite(
                            if actor.avatar_id.is_empty() {
                                None
                            } else {
                                Some(actor.avatar_id.as_str())
                            },
                            actor.role,
                            frame,
                            actor.facing,
                        );
                        let ax = (actor.x - 9.0).round();
                        let t = s.time_sec + actor.phase_offset as f64;
                        let motion_y = if matches!(
                            actor.state,
                            ActorState::Working | ActorState::Judging
                        ) {
                            (t * 3.2).sin().mul_add(0.7, 0.0).round() as f32
                        } else if actor.state == ActorState::Celebrating {
                            (t * 7.0).sin().mul_add(1.4, 0.0).round() as f32
                        } else {
                            0.0
                        };
                        let ay = (actor.y - 14.0 + motion_y).round();
                        if !actor.state.is_work()
                            && !matches!(actor.state, ActorState::IdleNap | ActorState::Sleeping)
                        {
                            let shadow_width = if actor.state == ActorState::Celebrating {
                                10.0
                            } else {
                                12.0
                            };
                            paint_world_rect(
                                window,
                                origin,
                                (actor.x - shadow_width / 2.0).round(),
                                (actor.y + 4.0).round(),
                                shadow_width,
                                3.0,
                                scale,
                                [0, 0, 0, 51],
                            );
                        }
                        if actor.state == ActorState::Celebrating {
                            let burst = (t * 1.6).rem_euclid(1.0) as f32;
                            let spread = (2.0 + burst * 9.0).round();
                            let c1 = if burst < 0.5 {
                                rgb(0xfbbf24)
                            } else {
                                rgb(0x60a5fa)
                            };
                            let c2 = if burst < 0.5 {
                                rgb(0x34d399)
                            } else {
                                rgb(0xf472b6)
                            };
                            paint_world_rect_rgba(
                                window,
                                origin,
                                (actor.x - spread).round(),
                                (ay - 4.0 + burst * 8.0).round(),
                                2.0,
                                2.0,
                                scale,
                                c1,
                            );
                            paint_world_rect_rgba(
                                window,
                                origin,
                                (actor.x + spread - 1.0).round(),
                                (ay - 2.0 + burst * 6.0).round(),
                                2.0,
                                2.0,
                                scale,
                                c2,
                            );
                        }
                        paint_sprite(window, &sprite, ax, ay, scale, origin);
                        if s.unread.contains(&actor.bot_id) {
                            paint_sprite(window, &env_icon, ax - 4.0, ay - 5.0, scale, origin);
                        }
                        if actor.last_status.as_deref() == Some("failed")
                            && actor.state != ActorState::Repairing
                        {
                            paint_sprite(
                                window,
                                &get_micro_icon("alert"),
                                ax + 14.0,
                                ay - 5.0,
                                scale,
                                origin,
                            );
                        }
                        match actor.state {
                            ActorState::IdleNap | ActorState::Sleeping => {
                                let z_icon = get_micro_icon("z");
                                let bob1 = (t * 0.9).rem_euclid(1.0) as f32;
                                let bob2 = (t * 0.9 + 0.5).rem_euclid(1.0) as f32;
                                paint_sprite(
                                    window,
                                    &z_icon,
                                    (actor.x + 5.0).round(),
                                    (ay - 2.0 - bob1 * 6.0).round(),
                                    scale,
                                    origin,
                                );
                                paint_sprite(
                                    window,
                                    &z_icon,
                                    (actor.x + 10.0).round(),
                                    (ay - 5.0 - bob2 * 6.0).round(),
                                    scale,
                                    origin,
                                );
                            }
                            ActorState::IdleCoffee => {
                                let steam = get_micro_icon("coffee_steam");
                                let rise = (t * 1.1).rem_euclid(1.0) as f32;
                                paint_sprite(
                                    window,
                                    &steam,
                                    (actor.x + 5.0).round(),
                                    (ay + 11.0 - rise * 5.0).round(),
                                    scale,
                                    origin,
                                );
                            }
                            ActorState::Repairing => {
                                let alert = get_micro_icon("alert");
                                let pulse_y = (t * 6.0).sin().round();
                                paint_sprite(
                                    window,
                                    &alert,
                                    (actor.x + 5.0).round(),
                                    (ay - 6.0 + pulse_y as f32).round(),
                                    scale,
                                    origin,
                                );
                            }
                            ActorState::Celebrating => {
                                let ok = get_micro_icon("check");
                                paint_sprite(
                                    window,
                                    &ok,
                                    (actor.x - 4.0).round(),
                                    (ay - 9.0).round(),
                                    scale,
                                    origin,
                                );
                            }
                            _ => {
                                if actor.has_attention {
                                    let alert = get_micro_icon("alert");
                                    let pulse_y = (t * 4.0).sin().round();
                                    paint_sprite(
                                        window,
                                        &alert,
                                        (actor.x + 7.0).round(),
                                        (ay - 4.0 + pulse_y as f32).round(),
                                        scale,
                                        origin,
                                    );
                                }
                            }
                        }
                    }
                }
            }

            // 6. Flying dispatch envelopes
            for pl in &s.planes {
                if pl.progress < 0.0 || pl.progress > 1.0 {
                    continue;
                }
                let prog = pl.progress;
                let px_w = pl.from.x + (pl.to.x - pl.from.x) * prog;
                let py_w = pl.from.y
                    + (pl.to.y - pl.from.y) * prog
                    - (prog * std::f32::consts::PI).sin() * 26.0;
                let rx = px_w.round();
                let ry = py_w.round();
                let prev_p = (prog - 0.08).max(0.0);
                let tx = pl.from.x + (pl.to.x - pl.from.x) * prev_p;
                let ty = pl.from.y
                    + (pl.to.y - pl.from.y) * prev_p
                    - (prev_p * std::f32::consts::PI).sin() * 26.0;
                let trail = color4_to_rgba(pl.color);
                paint_world_rect_rgba(
                    window,
                    origin,
                    tx.round() - 1.0,
                    ty.round() - 1.0,
                    3.0,
                    3.0,
                    scale,
                    trail,
                );
                paint_sprite(window, &env_icon, rx - 4.0, ry - 3.0, scale, origin);
            }

            // 7. HiDPI vector layer: selection/hover rings
            for actor in &s.actors {
                let (ax, ay) = to_screen(&vp, origin, actor.x, actor.y);
                let is_selected = s
                    .selected_bot_id
                    .as_deref()
                    .map(|id| id == actor.bot_id)
                    .unwrap_or(false);
                if actor.hovered || is_selected {
                    let color: Rgba = if is_selected {
                        if is_light {
                            rgb(0x2563eb)
                        } else {
                            rgb(0x60a5fa)
                        }
                    } else if is_light {
                        Rgba {
                            r: 37.0 / 255.0,
                            g: 99.0 / 255.0,
                            b: 235.0 / 255.0,
                            a: 0.55,
                        }
                    } else {
                        Rgba {
                            r: 148.0 / 255.0,
                            g: 163.0 / 255.0,
                            b: 184.0 / 255.0,
                            a: 0.7,
                        }
                    };
                    let line_w = if is_selected { 2.0 } else { 1.5 };
                    let bounds = Bounds {
                        origin: point(
                            px(ax - 12.0 * scale + vp.offset_x * 0.0),
                            px(ay - 16.0 * scale),
                        ),
                        size: size(px(24.0 * scale), px(24.0 * scale)),
                    };
                    window.paint_quad(quad(
                        bounds,
                        px(6.0),
                        crate::theme::clear(),
                        px(line_w),
                        color,
                        BorderStyle::Solid,
                    ));
                }
            }

            // 8. Nameplates
            #[derive(Clone)]
            struct Placed {
                x: f32,
                y: f32,
                w: f32,
                h: f32,
            }
            let mut placed: Vec<Placed> = Vec::new();
            let overlaps = |placed: &[Placed], x: f32, y: f32, w: f32, h: f32| -> bool {
                placed.iter().any(|p| {
                    x < p.x + p.w + 4.0
                        && x + w + 4.0 > p.x
                        && y < p.y + p.h + 3.0
                        && y + h + 3.0 > p.y
                })
            };
            let is_always_visible = |actor: &BotActor| -> bool {
                s.selected_bot_id
                    .as_deref()
                    .map(|id| id == actor.bot_id)
                    .unwrap_or(false)
                    || matches!(
                        actor.state,
                        ActorState::Working
                            | ActorState::Judging
                            | ActorState::Notifying
                            | ActorState::Repairing
                    )
            };
            let mut visible_actors: Vec<&BotActor> = s
                .actors
                .iter()
                .filter(|a| is_always_visible(a) || a.hovered)
                .collect();
            visible_actors.sort_by(|a, b| {
                let a_top = a.hovered
                    || s.selected_bot_id
                        .as_deref()
                        .map(|id| id == a.bot_id)
                        .unwrap_or(false);
                let b_top = b.hovered
                    || s.selected_bot_id
                        .as_deref()
                        .map(|id| id == b.bot_id)
                        .unwrap_or(false);
                (a_top as i32)
                    .cmp(&(b_top as i32))
                    .then(a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal))
                    .then(a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
            });
            let mut new_rects: Vec<(String, f32, f32, f32, f32)> = Vec::new();
            let mut canvas_cache = cache_paint.borrow_mut();
            for actor in visible_actors {
                let near_own_desk = actor.state != ActorState::WalkingIdle
                    && actor.state != ActorState::ToDesk
                    && ((actor.x - actor.seat_x).powi(2) + (actor.y - actor.seat_y).powi(2))
                        .sqrt()
                        < 6.0;
                let (plate_x, plate_y) = if near_own_desk {
                    to_screen(&vp, origin, actor.desk_x, actor.desk_y + 17.0)
                } else {
                    to_screen(&vp, origin, actor.x, actor.y + 11.0)
                };
                let is_selected = s
                    .selected_bot_id
                    .as_deref()
                    .map(|id| id == actor.bot_id)
                    .unwrap_or(false);
                let show_full = actor.hovered || is_selected;
                let display_name: &str = if show_full {
                    actor.name.as_str()
                } else {
                    actor.short_name.as_str()
                };
                let text_color: Rgba = if is_selected {
                    rgb(0xffffff)
                } else if is_light {
                    rgb(0x1e1b18)
                } else {
                    rgb(0xeef2f7)
                };
                let name_line = canvas_cache.shape_text_cached(
                    window,
                    display_name,
                    10.5,
                    FontWeight::SEMIBOLD,
                    text_color,
                );
                let max_label_w = (view_w - 36.0).max(80.0);
                let measured_w = name_line.width.as_f32().ceil().min(max_label_w);
                let pw = (actor.label_width + 10.0).max(measured_w + 22.0);
                let ph = 18.0;
                let local_x = (plate_x - origin.x.as_f32()).clamp(6.0, (view_w - pw - 6.0).max(6.0));
                let mut px_loc = (plate_x - origin.x.as_f32() - pw * 0.5)
                    .min(view_w - pw - 6.0)
                    .max(6.0);
                let mut py_loc = (plate_y - origin.y.as_f32()).min(view_h - ph - 6.0).max(46.0);
                let _ = local_x;
                if overlaps(&placed, px_loc, py_loc, pw, ph) {
                    let offsets = [
                        (0.0, -(ph + 4.0)),
                        (0.0, ph + 4.0),
                        (0.0, -(ph + 4.0) * 2.0),
                        (0.0, (ph + 4.0) * 2.0),
                        (pw * 0.55, 0.0),
                        (-pw * 0.55, 0.0),
                    ];
                    for (dx, dy) in offsets {
                        let cx_pos =
                            (px_loc + dx).clamp(6.0, (view_w - pw - 6.0).max(6.0));
                        let cy_pos =
                            (py_loc + dy).clamp(46.0, (view_h - ph - 6.0).max(46.0));
                        if !overlaps(&placed, cx_pos, cy_pos, pw, ph) {
                            px_loc = cx_pos;
                            py_loc = cy_pos;
                            break;
                        }
                    }
                }
                placed.push(Placed {
                    x: px_loc,
                    y: py_loc,
                    w: pw,
                    h: ph,
                });
                new_rects.push((
                    actor.bot_id.clone(),
                    origin.x.as_f32() + px_loc,
                    origin.y.as_f32() + py_loc,
                    pw,
                    ph,
                ));
                let bounds = Bounds {
                    origin: point(origin.x + px(px_loc), origin.y + px(py_loc)),
                    size: size(px(pw), px(ph)),
                };
                let fill_color = if is_selected {
                    Rgba {
                        r: 37.0 / 255.0,
                        g: 99.0 / 255.0,
                        b: 235.0 / 255.0,
                        a: 0.94,
                    }
                } else if is_light {
                    Rgba {
                        r: 252.0 / 255.0,
                        g: 250.0 / 255.0,
                        b: 245.0 / 255.0,
                        a: 0.94,
                    }
                } else {
                    Rgba {
                        r: 20.0 / 255.0,
                        g: 23.0 / 255.0,
                        b: 31.0 / 255.0,
                        a: 0.90,
                    }
                };
                let border_color: Rgba = if is_selected {
                    Rgba {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.45,
                    }
                } else if actor.state == ActorState::Repairing {
                    Rgba {
                        r: 239.0 / 255.0,
                        g: 68.0 / 255.0,
                        b: 68.0 / 255.0,
                        a: 0.55,
                    }
                } else if is_light {
                    Rgba {
                        r: 32.0 / 255.0,
                        g: 28.0 / 255.0,
                        b: 22.0 / 255.0,
                        a: 0.18,
                    }
                } else {
                    Rgba {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.16,
                    }
                };
                paint_pill(window, bounds, 9.0, fill_color, border_color);
                let dot_color: Rgba = if is_selected {
                    rgb(0xffffff)
                } else if matches!(
                    actor.state,
                    ActorState::Working | ActorState::Judging | ActorState::Notifying
                ) {
                    rgb(0x3b82f6)
                } else if actor.state == ActorState::Repairing {
                    rgb(0xef4444)
                } else if actor.state == ActorState::Celebrating {
                    rgb(0x22c55e)
                } else if actor.enabled {
                    rgb(0x94a3b8)
                } else {
                    rgb(0x64748b)
                };
                paint_dot(
                    window,
                    origin.x.as_f32() + px_loc + 8.0,
                    origin.y.as_f32() + py_loc + ph * 0.5,
                    2.5,
                    dot_color,
                );
                let _ = name_line.paint(
                    point(origin.x + px(px_loc + 14.0), origin.y + px(py_loc)),
                    px(ph),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            canvas_cache.nameplate_rects = new_rects;

            // 9. Speech bubbles
            let mut bubbles: Vec<(&BotActor, &crate::studio::types::SpeechBubble)> = s
                .actors
                .iter()
                .filter_map(|a| a.bubble.as_ref().map(|b| (a, b)))
                .collect();
            bubbles.sort_by(|a, b| {
                let (hx, _) = to_screen(&vp, origin, a.0.x, a.0.y - 18.0);
                let (hx2, _) = to_screen(&vp, origin, b.0.x, b.0.y - 18.0);
                hx.partial_cmp(&hx2)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(
                        a.0.y
                            .partial_cmp(&b.0.y)
                            .unwrap_or(std::cmp::Ordering::Equal),
                    )
            });
            for (actor, bubble) in bubbles {
                let (head_x, head_y) = to_screen(&vp, origin, actor.x, actor.y - 18.0);
                let bw = bubble.width;
                let bh = 22.0;
                let bx = ((head_x - origin.x.as_f32()) - bw * 0.5)
                    .min(view_w - bw - 8.0)
                    .max(8.0);
                let mut by = ((head_y - origin.y.as_f32()) - bh - 4.0).max(54.0);
                let init_y = by;
                while overlaps(&placed, bx, by, bw, bh) && by - (bh + 4.0) >= 50.0 {
                    by -= bh + 4.0;
                }
                if overlaps(&placed, bx, by, bw, bh) {
                    by = init_y;
                    while overlaps(&placed, bx, by, bw, bh) && by + bh + 4.0 <= view_h - bh - 12.0
                    {
                        by += bh + 4.0;
                    }
                }
                placed.push(Placed {
                    x: bx,
                    y: by,
                    w: bw,
                    h: bh,
                });
                let (fill_c, border_c): (Rgba, Rgba) = match bubble.tone {
                    BubbleTone::Crit => (
                        if is_light {
                            Rgba { r: 254.0 / 255.0, g: 242.0 / 255.0, b: 242.0 / 255.0, a: 0.96 }
                        } else {
                            Rgba { r: 69.0 / 255.0, g: 18.0 / 255.0, b: 23.0 / 255.0, a: 0.94 }
                        },
                        rgb(0xef4444),
                    ),
                    BubbleTone::Warn => (
                        if is_light {
                            Rgba { r: 1.0, g: 251.0 / 255.0, b: 235.0 / 255.0, a: 0.96 }
                        } else {
                            Rgba { r: 64.0 / 255.0, g: 42.0 / 255.0, b: 14.0 / 255.0, a: 0.94 }
                        },
                        rgb(0xf59e0b),
                    ),
                    BubbleTone::Ok => (
                        if is_light {
                            Rgba { r: 240.0 / 255.0, g: 253.0 / 255.0, b: 244.0 / 255.0, a: 0.96 }
                        } else {
                            Rgba { r: 18.0 / 255.0, g: 52.0 / 255.0, b: 32.0 / 255.0, a: 0.94 }
                        },
                        rgb(0x22c55e),
                    ),
                    BubbleTone::Active => (
                        if is_light {
                            Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.96 }
                        } else {
                            Rgba { r: 23.0 / 255.0, g: 27.0 / 255.0, b: 36.0 / 255.0, a: 0.94 }
                        },
                        rgb(0x3b82f6),
                    ),
                    BubbleTone::Normal => (
                        if is_light {
                            Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.96 }
                        } else {
                            Rgba { r: 23.0 / 255.0, g: 27.0 / 255.0, b: 36.0 / 255.0, a: 0.94 }
                        },
                        if is_light {
                            Rgba { r: 32.0 / 255.0, g: 28.0 / 255.0, b: 22.0 / 255.0, a: 0.16 }
                        } else {
                            Rgba { r: 1.0, g: 1.0, b: 1.0, a: 0.16 }
                        },
                    ),
                };
                let bounds = Bounds {
                    origin: point(origin.x + px(bx), origin.y + px(by)),
                    size: size(px(bw), px(bh)),
                };
                paint_pill(window, bounds, 8.0, fill_c, border_c);
                let text_color: Rgba = if is_light {
                    rgb(0x1e1b18)
                } else {
                    rgb(0xf1f5f9)
                };
                paint_text(
                    &mut canvas_cache,
                    window,
                    cx,
                    &bubble.text,
                    point(origin.x + px(bx), origin.y + px(by)),
                    11.0,
                    px(bh),
                    FontWeight::MEDIUM,
                    text_color,
                    TextAlign::Center,
                    Some(px(bw)),
                );
            }

            let _ = seed_time;
            let _ = p;
        },
    )
    .size_full()
}

impl crate::state::AppState {
    pub fn studio_hit_test(&self, window_x: f32, window_y: f32) -> Option<String> {
        let cache = self.studio.canvas.borrow();
        for (bot_id, x, y, w, h) in cache.nameplate_rects.iter().rev() {
            if window_x >= *x
                && window_x <= x + w
                && window_y >= *y
                && window_y <= y + h
                && self.studio.world.actors.iter().any(|a| &a.bot_id == bot_id)
            {
                return Some(bot_id.clone());
            }
        }
        let bounds = cache.last_bounds?;
        let vp = &cache.last_viewport;
        let sx = window_x - bounds.origin.x.as_f32();
        let sy = window_y - bounds.origin.y.as_f32();
        let wx = (sx - vp.offset_x) / vp.scale;
        let wy = (sy - vp.offset_y) / vp.scale;
        let mut sorted: Vec<&BotActor> = self.studio.world.actors.iter().collect();
        sorted.sort_by(|a, b| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal));
        let mut best: Option<String> = None;
        let mut best_dist = f32::INFINITY;
        for actor in sorted {
            if (wx - actor.x).abs() <= 13.0 && wy >= actor.y - 18.0 && wy <= actor.y + 10.0 {
                let dist = ((wx - actor.x).powi(2) + (wy - (actor.y - 4.0)).powi(2)).sqrt();
                if dist < best_dist {
                    best_dist = dist;
                    best = Some(actor.bot_id.clone());
                }
            }
        }
        best
    }

    pub fn studio_world_to_viewport(&self, _window_x: f32, _window_y: f32) -> Option<(f32, f32, f32, f32)> {
        let cache = self.studio.canvas.borrow();
        let bounds = cache.last_bounds?;
        Some((
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32(),
        ))
    }
}
