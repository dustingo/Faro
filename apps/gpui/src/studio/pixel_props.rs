//! Pixel furniture (desk, chair) sprites and dynamic props (monitor, LEDs, cables).
//! Ported from `studio/pixel-props.ts`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::studio::animal_sprites::parse_color;
use crate::studio::pixel_art::Sprite;
use crate::studio::types::{BeaconPylon, BotRole, StudioTheme};

fn blend_pixel(dst: &mut [u8; 4], src: [u8; 4]) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    if sa == 255 {
        *dst = src;
        return;
    }
    let da = dst[3] as u32;
    let inv = 255 - sa;
    let out_a = sa + (da * inv) / 255;
    if out_a == 0 {
        *dst = [0, 0, 0, 0];
        return;
    }
    let r = (src[0] as u32 * sa + dst[0] as u32 * da * inv / 255) / out_a;
    let g = (src[1] as u32 * sa + dst[1] as u32 * da * inv / 255) / out_a;
    let b = (src[2] as u32 * sa + dst[2] as u32 * da * inv / 255) / out_a;
    *dst = [r as u8, g as u8, b as u8, out_a as u8];
}

fn fill_rect(sprite: &mut Sprite, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
    let x0 = x as i32;
    let y0 = y as i32;
    let x1 = (x + w) as i32;
    let y1 = (y + h) as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            if px >= 0 && py >= 0 && (px as u32) < sprite.width && (py as u32) < sprite.height {
                let idx = (py as u32 * sprite.width + px as u32) as usize;
                let mut dst = sprite.pixels[idx];
                blend_pixel(&mut dst, color);
                sprite.pixels[idx] = dst;
            }
        }
    }
}

fn hex(raw: &str) -> [u8; 4] {
    parse_color(raw)
}

const fn hex6(v: u32) -> [u8; 4] {
    [(v >> 16) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8, 255]
}

type DeskCacheKey = (bool, BotRole);
static DESK_SPRITE_CACHE: LazyLock<Mutex<HashMap<DeskCacheKey, Arc<Sprite>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static CHAIR_SPRITE_CACHE: LazyLock<Mutex<HashMap<bool, Arc<Sprite>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 3/4 top-down pixel desk (`46 x 22` logical px).
pub fn get_pixel_desk_sprite(theme: StudioTheme, role: BotRole) -> Arc<Sprite> {
    let key = (theme.is_light(), role);
    if let Some(cached) = DESK_SPRITE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return cached;
    }
    let sprite = Arc::new(build_pixel_desk_sprite(theme, role));
    DESK_SPRITE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, sprite.clone());
    sprite
}

fn build_pixel_desk_sprite(theme: StudioTheme, role: BotRole) -> Sprite {
    let mut s = Sprite::new(46, 22);
    let is_light = theme.is_light();
    let outline = hex("#161412");
    let top_wood = hex(if is_light { "#cfa97e" } else { "#5e4637" });
    let top_hi = hex(if is_light { "#dfc09a" } else { "#705543" });
    let front_wood = hex(if is_light { "#ab8259" } else { "#423025" });
    let leg_wood = hex(if is_light { "#7c5c40" } else { "#2b1f18" });

    // Soft floor shadow
    fill_rect(&mut s, 2.0, 18.0, 42.0, 4.0, parse_color("rgba(0,0,0,0.22)"));

    // Desk legs (front left & right)
    fill_rect(&mut s, 3.0, 15.0, 4.0, 6.0, outline);
    fill_rect(&mut s, 39.0, 15.0, 4.0, 6.0, outline);
    fill_rect(&mut s, 4.0, 15.0, 2.0, 5.0, leg_wood);
    fill_rect(&mut s, 40.0, 15.0, 2.0, 5.0, leg_wood);

    // Outer frame
    fill_rect(&mut s, 1.0, 3.0, 44.0, 14.0, outline);

    // Top surface
    fill_rect(&mut s, 2.0, 4.0, 42.0, 8.0, top_wood);
    fill_rect(&mut s, 2.0, 4.0, 42.0, 2.0, top_hi);

    // Front beveled edge
    fill_rect(&mut s, 2.0, 12.0, 42.0, 1.0, outline);
    fill_rect(&mut s, 2.0, 13.0, 42.0, 3.0, front_wood);
    // Subtle drawer handles
    fill_rect(&mut s, 8.0, 14.0, 4.0, 1.0, top_hi);
    fill_rect(&mut s, 34.0, 14.0, 4.0, 1.0, top_hi);

    // Keyboard & mouse pad
    fill_rect(&mut s, 17.0, 6.0, 12.0, 4.0, hex("#222630"));
    fill_rect(&mut s, 18.0, 7.0, 10.0, 2.0, hex("#485164"));
    fill_rect(&mut s, 30.0, 7.0, 4.0, 4.0, hex("#2e3645"));
    fill_rect(&mut s, 31.0, 8.0, 2.0, 2.0, hex("#8a94a8"));

    // Role personal prop on right corner of desk
    match role {
        BotRole::Scout => {
            fill_rect(&mut s, 36.0, 4.0, 6.0, 6.0, outline);
            fill_rect(&mut s, 37.0, 7.0, 4.0, 2.0, hex("#b8744c"));
            fill_rect(&mut s, 37.0, 5.0, 4.0, 2.0, hex("#4d8a59"));
            fill_rect(&mut s, 38.0, 4.0, 2.0, 2.0, hex("#76b87f"));
        }
        BotRole::Writer => {
            fill_rect(&mut s, 35.0, 5.0, 7.0, 5.0, hex("#e6dfd2"));
            fill_rect(&mut s, 38.0, 6.0, 1.0, 3.0, hex("#94a3b8"));
            fill_rect(&mut s, 37.0, 7.0, 1.0, 1.0, hex("#d99b52"));
        }
        BotRole::Engineer => {
            fill_rect(&mut s, 35.0, 5.0, 6.0, 5.0, hex("#252c38"));
            fill_rect(&mut s, 36.0, 6.0, 2.0, 1.0, hex("#4ade80"));
            fill_rect(&mut s, 38.0, 8.0, 2.0, 2.0, hex("#e5dfd3"));
        }
    }

    s
}

/// Swivel chair placed directly behind the pony `(seatX, seatY)`.
pub fn get_pixel_chair_sprite(theme: StudioTheme) -> Arc<Sprite> {
    let key = theme.is_light();
    if let Some(cached) = CHAIR_SPRITE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return cached;
    }
    let sprite = Arc::new(build_pixel_chair_sprite(theme));
    CHAIR_SPRITE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, sprite.clone());
    sprite
}

fn build_pixel_chair_sprite(theme: StudioTheme) -> Sprite {
    let mut s = Sprite::new(16, 16);
    let is_light = theme.is_light();
    let outline = hex("#161412");
    let cushion = hex(if is_light { "#596579" } else { "#2f3747" });
    let cushion_hi = hex(if is_light { "#728099" } else { "#404b60" });

    fill_rect(&mut s, 3.0, 1.0, 10.0, 10.0, outline);
    fill_rect(&mut s, 4.0, 2.0, 8.0, 8.0, cushion);
    fill_rect(&mut s, 4.0, 2.0, 8.0, 2.0, cushion_hi);
    s
}

pub type Rect = (f32, f32, f32, f32, [u8; 4]);

/// Pixel monitor drawing instructions (in logical world pixels), matching `drawPixelMonitor`.
pub fn monitor_rects(
    desk_x: f32,
    desk_y: f32,
    role: BotRole,
    active: bool,
    error: bool,
    time_sec: f64,
) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    let mx = (desk_x - 20.0).round();
    let my = (desk_y - 12.0).round();

    let glow_color = if error {
        hex6(0xef4444)
    } else {
        match role {
            BotRole::Scout => hex6(0x38bdf8),
            BotRole::Writer => hex6(0xf59e0b),
            BotRole::Engineer => hex6(0x4ade80),
        }
    };

    // Monitor stand
    out.push((mx + 6.0, my + 12.0, 4.0, 3.0, hex6(0x161412)));
    out.push((mx + 4.0, my + 14.0, 8.0, 2.0, hex6(0x161412)));
    // Monitor frame
    out.push((mx + 1.0, my + 1.0, 14.0, 11.0, hex6(0x161412)));
    out.push((mx + 2.0, my + 2.0, 12.0, 9.0, hex6(0x313847)));
    // Screen interior
    let interior = if active {
        hex6(0x111827)
    } else if error {
        hex6(0x2a1215)
    } else {
        hex6(0x1a1f29)
    };
    out.push((mx + 3.0, my + 3.0, 10.0, 7.0, interior));

    if error {
        let blink = ((time_sec * 4.0).floor() as i64) % 2 == 0;
        out.push((
            mx + 4.0,
            my + 5.0,
            8.0,
            3.0,
            if blink { hex6(0xef4444) } else { hex6(0x991b1b) },
        ));
    } else if active {
        let step = (time_sec * 6.0).floor() as i64;
        let w1 = (4 + ((step * 3) % 5)) as f32;
        out.push((mx + 4.0, my + 4.0, w1, 1.0, glow_color));
        let w2 = (3 + (((step + 2) * 5) % 6)) as f32;
        out.push((mx + 4.0, my + 6.0, w2, 1.0, [255, 255, 255, 191]));
        let w3 = (2 + (((step + 1) * 4) % 7)) as f32;
        out.push((mx + 4.0, my + 8.0, w3, 1.0, glow_color));

        let cast = match role {
            BotRole::Scout => [56, 189, 248, 36],
            BotRole::Writer => [245, 158, 11, 36],
            BotRole::Engineer => [74, 222, 128, 36],
        };
        out.push((mx + 3.0, my + 12.0, 14.0, 6.0, cast));
    } else {
        out.push((mx + 11.0, my + 8.0, 1.0, 1.0, hex6(0x64748b)));
    }

    out
}

/// Overlay pulsing LED indicators on the top-right dispatch server rack.
pub fn server_led_rects(pylons: &[BeaconPylon], time_sec: f64) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for (i, py) in pylons.iter().enumerate() {
        let lx = py.x.round();
        let ly = py.y.round();
        let active_pulse = py.pulse > 0.02;
        let idle_twinkle =
            (((time_sec * 1.5 + i as f64 * 1.7).floor() as i64) % 3 + 3) % 3 == 0;
        let color = if active_pulse || idle_twinkle {
            py.color
        } else {
            hex6(0x334155)
        };
        out.push((lx, ly, 3.0, 2.0, color));
        if active_pulse {
            out.push((lx - 1.0, ly - 1.0, 5.0, 4.0, [255, 255, 255, 179]));
            out.push((lx, ly, 3.0, 2.0, py.color));
        }
    }
    out
}

pub fn floor_cable_color(theme: StudioTheme) -> [u8; 4] {
    if theme.is_light() {
        [59, 130, 246, 87]
    } else {
        [96, 165, 250, 77]
    }
}

pub fn floor_cable_node_color(theme: StudioTheme) -> [u8; 4] {
    if theme.is_light() {
        hex6(0x3b82f6)
    } else {
        hex6(0x60a5fa)
    }
}
