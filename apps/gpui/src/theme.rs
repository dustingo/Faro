use std::sync::LazyLock;
use gpui::{px, rgb, rgba, FontWeight, Pixels, Rgba, SharedString};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeKind {
    Dark,
    Light,
}

impl ThemeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ThemeKind::Dark => "dark",
            ThemeKind::Light => "light",
        }
    }
    pub fn from_str(raw: &str) -> Option<Self> {
        match raw {
            "dark" => Some(ThemeKind::Dark),
            "light" => Some(ThemeKind::Light),
            _ => None,
        }
    }
    pub fn toggled(self) -> Self {
        match self {
            ThemeKind::Dark => ThemeKind::Light,
            ThemeKind::Light => ThemeKind::Dark,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub panel_bg: Rgba,
    pub sheet_bg: Rgba,
    pub sheet_elevated: Rgba,
    pub sheet_border: Rgba,
    pub backdrop_bg: Rgba,
    pub field_bg: Rgba,
    pub rail_bg: Rgba,
    pub canvas_bg: Rgba,
    pub inspector_bg: Rgba,
    pub well_bg: Rgba,
    pub hover_bg: Rgba,
    pub active_bg: Rgba,
    pub hairline: Rgba,
    pub hairline_strong: Rgba,
    pub ink: Rgba,
    pub ink_secondary: Rgba,
    pub ink_muted: Rgba,
    pub primary_bg: Rgba,
    pub primary_hover: Rgba,
    pub primary_fg: Rgba,
    pub pill_bg: Rgba,
    pub ok: Rgba,
    pub ok_tint: Rgba,
    pub amber: Rgba,
    pub amber_tint: Rgba,
    pub sky: Rgba,
    pub sky_tint: Rgba,
    pub crit: Rgba,
    pub crit_tint: Rgba,
    pub is_light: bool,
}

pub static DARK: LazyLock<Palette> = LazyLock::new(|| Palette {
    panel_bg: rgb(0x545459),
    sheet_bg: rgb(0x1e1f24),
    sheet_elevated: rgb(0x26272e),
    sheet_border: rgba(0xffffff1c),
    backdrop_bg: rgba(0x05070c8f),
    field_bg: rgb(0x333333),
    rail_bg: rgb(0x1c1c1c),
    canvas_bg: rgb(0x101013),
    inspector_bg: rgb(0x1c1c1f),
    well_bg: rgb(0x1f1f23),
    hover_bg: rgba(0xffffff0e),
    active_bg: rgba(0xffffff18),
    hairline: rgba(0xffffff13),
    hairline_strong: rgba(0xffffff29),
    ink: rgb(0xf0f1f4),
    ink_secondary: rgb(0xc0c0ca),
    ink_muted: rgb(0xa0a0aa),
    primary_bg: rgb(0xe4e4e4),
    primary_hover: rgb(0xffffff),
    primary_fg: rgb(0x191919),
    pill_bg: rgba(0xffffff12),
    ok: rgb(0x34d399),
    ok_tint: rgba(0x34d3991a),
    amber: rgb(0xfbbf24),
    amber_tint: rgba(0xfbbf241a),
    sky: rgb(0x62adff),
    sky_tint: rgba(0x38bdf817),
    crit: rgb(0xf87171),
    crit_tint: rgba(0xf871711c),
    is_light: false,
});

pub static LIGHT: LazyLock<Palette> = LazyLock::new(|| Palette {
    panel_bg: rgb(0xffffff),
    sheet_bg: rgb(0xffffff),
    sheet_elevated: rgb(0xf6f7f9),
    sheet_border: rgba(0x0f172a1a),
    backdrop_bg: rgba(0x0f172a47),
    field_bg: rgb(0xf3f3f3),
    rail_bg: rgb(0xf7f7f7),
    canvas_bg: rgb(0xffffff),
    inspector_bg: rgb(0xf8f9fb),
    well_bg: rgb(0xf3f4f6),
    hover_bg: rgba(0x1113180b),
    active_bg: rgba(0x11131816),
    hairline: rgba(0x11131816),
    hairline_strong: rgba(0x11131829),
    ink: rgb(0x111318),
    ink_secondary: rgb(0x4b5563),
    ink_muted: rgb(0x63636c),
    primary_bg: rgb(0x252525),
    primary_hover: rgb(0x111111),
    primary_fg: rgb(0xffffff),
    pill_bg: rgba(0x11131811),
    ok: rgb(0x087d4c),
    ok_tint: rgba(0x0596691a),
    amber: rgb(0xb45309),
    amber_tint: rgba(0xb453091a),
    sky: rgb(0x0061c9),
    sky_tint: rgba(0x0284c717),
    crit: rgb(0xdc2626),
    crit_tint: rgba(0xdc262617),
    is_light: true,
});

pub fn palette(kind: ThemeKind) -> &'static Palette {
    match kind {
        ThemeKind::Dark => &DARK,
        ThemeKind::Light => &LIGHT,
    }
}

pub const fn clear() -> Rgba {
    Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    }
}

pub const FS_LG: f32 = 17.0;
pub const FS_BASE: f32 = 14.0;
pub const FS_SM: f32 = 13.0;

pub fn sans_font() -> SharedString {
    ".SystemUIFont".into()
}

pub fn mono_font() -> SharedString {
    "Menlo".into()
}

pub fn weight_semibold() -> FontWeight {
    FontWeight::SEMIBOLD
}

pub fn weight_medium() -> FontWeight {
    FontWeight::MEDIUM
}

pub fn line_h(size: Pixels) -> Pixels {
    px(size.as_f32() * 1.5)
}

/// Parse `#rrggbb` or `#rrggbbaa` hex color strings used by art data.
pub fn parse_hex_color(raw: &str) -> Option<[u8; 4]> {
    let s = raw.trim().trim_start_matches('#');
    let parse = |slice: &str| u8::from_str_radix(slice, 16).ok();
    match s.len() {
        6 => Some([parse(&s[0..2])?, parse(&s[2..4])?, parse(&s[4..6])?, 255]),
        8 => Some([
            parse(&s[0..2])?,
            parse(&s[2..4])?,
            parse(&s[4..6])?,
            parse(&s[6..8])?,
        ]),
        3 => Some([
            parse(&s[0..1])? * 17,
            parse(&s[1..2])? * 17,
            parse(&s[2..3])? * 17,
            255,
        ]),
        _ => None,
    }
}

pub fn color4_to_rgba(c: [u8; 4]) -> Rgba {
    Rgba {
        r: c[0] as f32 / 255.0,
        g: c[1] as f32 / 255.0,
        b: c[2] as f32 / 255.0,
        a: c[3] as f32 / 255.0,
    }
}

pub fn rgba_from_hex(raw: &str, fallback: Rgba) -> Rgba {
    parse_hex_color(raw).map(color4_to_rgba).unwrap_or(fallback)
}

pub fn parse_color4(raw: &str) -> Rgba {
    color4_to_rgba(crate::animal_sprites::parse_color(raw))
}
