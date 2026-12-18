//! Pony body/head sprite composition and micro pixel icons.
//! Ported from `studio/pixel-art.ts`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use crate::studio::animal_sprites::{build_color_map, parse_color, resolve_animal_species};
use crate::studio::types::BotRole;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PonyFrameKey {
    Idle0,
    Idle1,
    IdleBlink,
    Walk0,
    Walk1,
    Walk2,
    Walk3,
    Work0,
    Work1,
    Work2,
    Nap0,
    Nap1,
    Coffee0,
    Coffee1,
    Alert0,
    Alert1,
    Celebrate0,
    Celebrate1,
}

impl PonyFrameKey {
    pub fn as_str(self) -> &'static str {
        match self {
            PonyFrameKey::Idle0 => "idle_0",
            PonyFrameKey::Idle1 => "idle_1",
            PonyFrameKey::IdleBlink => "idle_blink",
            PonyFrameKey::Walk0 => "walk_0",
            PonyFrameKey::Walk1 => "walk_1",
            PonyFrameKey::Walk2 => "walk_2",
            PonyFrameKey::Walk3 => "walk_3",
            PonyFrameKey::Work0 => "work_0",
            PonyFrameKey::Work1 => "work_1",
            PonyFrameKey::Work2 => "work_2",
            PonyFrameKey::Nap0 => "nap_0",
            PonyFrameKey::Nap1 => "nap_1",
            PonyFrameKey::Coffee0 => "coffee_0",
            PonyFrameKey::Coffee1 => "coffee_1",
            PonyFrameKey::Alert0 => "alert_0",
            PonyFrameKey::Alert1 => "alert_1",
            PonyFrameKey::Celebrate0 => "celebrate_0",
            PonyFrameKey::Celebrate1 => "celebrate_1",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA pixels (transparent = alpha 0).
    pub pixels: Vec<[u8; 4]>,
}

impl Sprite {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0, 0, 0, 0]; (width * height) as usize],
        }
    }

    pub fn get(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return [0, 0, 0, 0];
        }
        self.pixels[(y as u32 * self.width + x as u32) as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return;
        }
        self.pixels[(y as u32 * self.width + x as u32) as usize] = color;
    }

    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for px in &self.pixels {
            out.extend_from_slice(px);
        }
        out
    }
}

fn compile_sprite(rows: &[String], pal: &HashMap<char, [u8; 4]>) -> Sprite {
    let h = rows.len();
    let w = rows.first().map(|r| r.chars().count()).unwrap_or(1).max(1);
    let mut sprite = Sprite::new(w as u32, h as u32);
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            if ch == '.' || ch == ' ' {
                continue;
            }
            if let Some(color) = pal.get(&ch) {
                sprite.set(x as i32, y as i32, *color);
            }
        }
    }
    sprite
}

fn compile_str_rows(rows: &[&str], pal: &HashMap<char, [u8; 4]>) -> Sprite {
    let owned: Vec<String> = rows.iter().map(|r| (*r).to_string()).collect();
    compile_sprite(&owned, pal)
}

const BODY_IDLE_0: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
    "...OCCCCssCCCCO...",
    "...OCCcCCCCcCCO...",
    "...OCCcCCCCcCCO...",
    "...OFFFFOOFFFFO...",
    "...OOOOO..OOOOO...",
    "..................",
];

const BODY_IDLE_1: [&str; 9] = [
    "..................",
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
    "...OCCCCssCCCCO...",
    "...OCCcCCCCcCCO...",
    "...OFFFFOOFFFFO...",
    "...OOOOO..OOOOO...",
    "..................",
];

const BODY_WALK_0: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
    "...OCCCCssCCCCO...",
    "...OCCcCCCCcCCO...",
    "..OFFFFO..OCCCCO..",
    "..OOOOO....OFFFFO.",
    "...........OOOOO..",
    "..................",
];

const BODY_WALK_2: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
    "...OCCCCssCCCCO...",
    "...OCCcCCCCcCCO...",
    "..OCCCCO..OFFFFO..",
    ".OFFFFO....OOOOO..",
    ".OOOOO............",
    "..................",
];

const BODY_WORK_0: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    ".OOOCCSSssSSCCOOO.",
    ".OFOCCcCCCCcCCOO..",
    ".OO.OCCcCCCcCCO...",
    "....OCCCCcCCCCO...",
    "..................",
    "..................",
    "..................",
];

const BODY_WORK_1: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOOO.",
    "..OCCCcCCCCcCCFO..",
    "...OCCcCCCCcCCOO..",
    "...OCCCCcCCCCO....",
    "..................",
    "..................",
    "..................",
];

const BODY_WORK_2: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    ".OOOCCSSssSSCCOOO.",
    ".OFOCCcCCCCcCCFO..",
    ".OO.OCCcCCCcCCOO..",
    "....OCCCCcCCCCO...",
    "..................",
    "..................",
    "..................",
];

const BODY_COFFEE_0: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
    "...OCCCCssCCCCO...",
    "...OCCcCCOOuUOO...",
    "...OCCcCCOUUUUO...",
    "...OFFFFOOFFFFO...",
    "...OOOOO..OOOOO...",
    "..................",
];

const BODY_COFFEE_1: [&str; 9] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
    "...OCCCCsOOuUOO...",
    "...OCCcCCOUUUUO...",
    "...OCCcCCCCcCCO...",
    "...OFFFFOOFFFFO...",
    "...OOOOO..OOOOO...",
    "..................",
];

const BODY_CELEBRATE_0: [&str; 9] = [
    ".OO.SSSSSSSSSS.OO.",
    "OFOOSSSssssSSSOFO.",
    ".OOOCCSSssSSCCOO..",
    "...OCCCCssCCCCO...",
    "...OCCcCCCCcCCO...",
    "...OCCcCCCCcCCO...",
    "...OFFFFOOFFFFO...",
    "...OOOOO..OOOOO...",
    "..................",
];

fn apply_role_collar_pin(body_rows: &[&str]) -> Vec<String> {
    let mut out: Vec<Vec<char>> = body_rows.iter().map(|r| r.chars().collect()).collect();
    let target_row: i32 = if out
        .get(1)
        .and_then(|r| r.get(4))
        .copied()
        .map(|c| c == 'S')
        .unwrap_or(false)
    {
        1
    } else if out
        .get(2)
        .and_then(|r| r.get(4))
        .copied()
        .map(|c| c == 'S')
        .unwrap_or(false)
    {
        2
    } else {
        -1
    };
    if target_row >= 0 {
        let r = target_row as usize;
        if out.get(r).map(|row| row.len() > 5).unwrap_or(false) {
            out[r][4] = 'P';
            out[r][5] = 'P';
        }
    }
    out.into_iter().map(|chars| chars.into_iter().collect()).collect()
}

fn mirror_rows(rows: &[String]) -> Vec<String> {
    rows.iter()
        .map(|r| r.chars().rev().collect::<String>())
        .collect()
}

fn role_accent_color(role: BotRole) -> &'static str {
    match role {
        BotRole::Scout => "#38bdf8",
        BotRole::Writer => "#f59e0b",
        BotRole::Engineer => "#4ade80",
    }
}

type PonyCacheKey = (&'static str, BotRole, PonyFrameKey, bool);
static PONY_SPRITE_CACHE: LazyLock<Mutex<HashMap<PonyCacheKey, Arc<Sprite>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static MICRO_ICON_CACHE: LazyLock<Mutex<HashMap<&'static str, Arc<Sprite>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn get_pony_sprite<'a>(
    avatar_id: impl Into<Option<&'a str>>,
    role: BotRole,
    frame: PonyFrameKey,
    facing: i8,
) -> Arc<Sprite> {
    let species = resolve_animal_species(avatar_id);
    let key = (species.id, role, frame, facing < 0);
    if let Some(cached) = PONY_SPRITE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return cached;
    }
    let (head, body): ([&str; 11], [&str; 9]) = match frame {
        PonyFrameKey::Idle0 => (species.heads.open, BODY_IDLE_0),
        PonyFrameKey::Idle1 => (species.heads.open, BODY_IDLE_1),
        PonyFrameKey::IdleBlink => (species.heads.blink, BODY_IDLE_0),
        PonyFrameKey::Walk0 => (species.heads.open, BODY_WALK_0),
        PonyFrameKey::Walk1 => (species.heads.open, BODY_IDLE_1),
        PonyFrameKey::Walk3 => (species.heads.open, BODY_IDLE_1),
        PonyFrameKey::Walk2 => (species.heads.open, BODY_WALK_2),
        PonyFrameKey::Work0 => (species.heads.open, BODY_WORK_0),
        PonyFrameKey::Work1 => (species.heads.open, BODY_WORK_1),
        PonyFrameKey::Work2 => (species.heads.open, BODY_WORK_2),
        PonyFrameKey::Nap0 => (species.heads.blink, BODY_IDLE_0),
        PonyFrameKey::Nap1 => (species.heads.blink, BODY_IDLE_1),
        PonyFrameKey::Coffee0 => (species.heads.open, BODY_COFFEE_0),
        PonyFrameKey::Coffee1 => (species.heads.happy, BODY_COFFEE_1),
        PonyFrameKey::Alert0 => (species.heads.alert, BODY_IDLE_0),
        PonyFrameKey::Alert1 => (species.heads.alert, BODY_IDLE_0),
        PonyFrameKey::Celebrate0 => (species.heads.happy, BODY_CELEBRATE_0),
        PonyFrameKey::Celebrate1 => (species.heads.happy, BODY_IDLE_1),
    };

    let mut rows: Vec<String> = head.iter().map(|r| (*r).to_string()).collect();
    rows.extend(apply_role_collar_pin(&body));

    if facing < 0 {
        rows = mirror_rows(&rows);
    }

    let pal = build_color_map(&species.palette, role_accent_color(role));
    let sprite = Arc::new(compile_sprite(&rows, &pal));
    PONY_SPRITE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, sprite.clone());
    sprite
}

pub fn get_micro_icon(name: &'static str) -> Arc<Sprite> {
    if let Some(cached) = MICRO_ICON_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(name)
        .cloned()
    {
        return cached;
    }
    let (rows, pal_raw): (&[&str], &[(&str, &str)]) = match name {
        "z" => (
            &[
                "OOOOO", "OAAA.", "..AO.", ".AO..", "OAAAO", "OOOOO",
            ],
            &[("O", "#182032"), ("A", "#bfd8ff")],
        ),
        "alert" => (
            &[
                ".OOO.", "ORRRO", "ORWRO", "ORWRO", "ORRRO", ".ORO.", "ORWRO", ".OOO.",
            ],
            &[("O", "#1a1212"), ("R", "#ef4444"), ("W", "#fff7ed")],
        ),
        "check" => (
            &[
                ".OOOOOO.", "OGGGGGGO", "OGGGGWWG", "OGWWGGWG", "OGGWWGGO", "OGGGGGGO",
                ".OOOOOO.",
            ],
            &[("O", "#122117"), ("G", "#22c55e"), ("W", "#ffffff")],
        ),
        "envelope" => (
            &[
                "OOOOOOOO", "OWWWWWWO", "OWOYYOWO", "OWWOOWWO", "OWWWWWWO", "OOOOOOOO",
            ],
            &[("O", "#1a1814"), ("W", "#fff8eb"), ("Y", "#f59e0b")],
        ),
        _ => (
            &[".S.", "S..", ".S.", "..S"],
            &[("S", "#e5ded2")],
        ),
    };
    let mut pal: HashMap<char, [u8; 4]> = HashMap::new();
    for (k, v) in pal_raw {
        pal.insert(k.chars().next().unwrap(), parse_color(v));
    }
    let sprite = Arc::new(compile_str_rows(rows, &pal));
    MICRO_ICON_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name, sprite.clone());
    sprite
}
