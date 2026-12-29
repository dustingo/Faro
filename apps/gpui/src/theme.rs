use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};
use std::time::SystemTime;
use gpui::{px, rgb, rgba, FontWeight, Pixels, Rgba, SharedString};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeKind { Dark, Light }

impl ThemeKind {
    pub fn as_str(self) -> &'static str { match self { Self::Dark => "dark", Self::Light => "light" } }
    pub fn from_str(raw: &str) -> Option<Self> { match raw { "dark" => Some(Self::Dark), "light" => Some(Self::Light), _ => None } }
    pub fn toggled(self) -> Self { match self { Self::Dark => Self::Light, Self::Light => Self::Dark } }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub panel_bg: Rgba, pub sheet_bg: Rgba, pub sheet_elevated: Rgba, pub sheet_border: Rgba,
    pub backdrop_bg: Rgba, pub field_bg: Rgba, pub rail_bg: Rgba, pub canvas_bg: Rgba,
    pub inspector_bg: Rgba, pub well_bg: Rgba, pub hover_bg: Rgba, pub active_bg: Rgba,
    pub hairline: Rgba, pub hairline_strong: Rgba, pub ink: Rgba, pub ink_secondary: Rgba,
    pub ink_muted: Rgba, pub primary_bg: Rgba, pub primary_hover: Rgba, pub primary_fg: Rgba,
    pub pill_bg: Rgba, pub ok: Rgba, pub ok_tint: Rgba, pub amber: Rgba, pub amber_tint: Rgba,
    pub sky: Rgba, pub sky_tint: Rgba, pub crit: Rgba, pub crit_tint: Rgba, pub is_light: bool,
}

#[derive(Clone, Copy)]
pub struct PaletteGuard(pub Palette);

impl Deref for PaletteGuard {
    type Target = Palette;
    fn deref(&self) -> &Self::Target { &self.0 }
}

pub static DARK: LazyLock<Palette> = LazyLock::new(|| Palette {
    panel_bg: rgb(0x545459), sheet_bg: rgb(0x1e1f24), sheet_elevated: rgb(0x26272e),
    sheet_border: rgba(0xffffff1c), backdrop_bg: rgba(0x05070c8f), field_bg: rgb(0x333333),
    rail_bg: rgb(0x1c1c1c), canvas_bg: rgb(0x101013), inspector_bg: rgb(0x1c1c1f),
    well_bg: rgb(0x1f1f23), hover_bg: rgba(0xffffff0e), active_bg: rgba(0xffffff18),
    hairline: rgba(0xffffff13), hairline_strong: rgba(0xffffff29),
    ink: rgb(0xf0f1f4), ink_secondary: rgb(0xc0c0ca), ink_muted: rgb(0xa0a0aa),
    primary_bg: rgb(0xe4e4e4), primary_hover: rgb(0xffffff), primary_fg: rgb(0x191919),
    pill_bg: rgba(0xffffff12), ok: rgb(0x34d399), ok_tint: rgba(0x34d3991a),
    amber: rgb(0xfbbf24), amber_tint: rgba(0xfbbf241a), sky: rgb(0x62adff),
    sky_tint: rgba(0x38bdf817), crit: rgb(0xf87171), crit_tint: rgba(0xf871711c), is_light: false,
});

pub static LIGHT: LazyLock<Palette> = LazyLock::new(|| Palette {
    panel_bg: rgb(0xffffff), sheet_bg: rgb(0xffffff), sheet_elevated: rgb(0xf6f7f9),
    sheet_border: rgba(0x0f172a1a), backdrop_bg: rgba(0x0f172a47), field_bg: rgb(0xf3f3f3),
    rail_bg: rgb(0xf7f7f7), canvas_bg: rgb(0xffffff), inspector_bg: rgb(0xf8f9fb),
    well_bg: rgb(0xf3f4f6), hover_bg: rgba(0x1113180b), active_bg: rgba(0x11131816),
    hairline: rgba(0x11131816), hairline_strong: rgba(0x11131829),
    ink: rgb(0x111318), ink_secondary: rgb(0x4b5563), ink_muted: rgb(0x63636c),
    primary_bg: rgb(0x252525), primary_hover: rgb(0x111111), primary_fg: rgb(0xffffff),
    pill_bg: rgba(0x11131811), ok: rgb(0x087d4c), ok_tint: rgba(0x0596691a),
    amber: rgb(0xb45309), amber_tint: rgba(0xb453091a), sky: rgb(0x0061c9),
    sky_tint: rgba(0x0284c717), crit: rgb(0xdc2626), crit_tint: rgba(0xdc262617), is_light: true,
});

static ACTIVE_CUSTOM: LazyLock<RwLock<Option<Palette>>> = LazyLock::new(|| RwLock::new(None));

pub fn apply_custom_theme(palette: Option<Palette>) {
    if let Ok(mut g) = ACTIVE_CUSTOM.write() { *g = palette; }
}

pub fn palette(kind: ThemeKind) -> PaletteGuard {
    if let Ok(g) = ACTIVE_CUSTOM.read() {
        if let Some(p) = *g { return PaletteGuard(p); }
    }
    PaletteGuard(match kind { ThemeKind::Dark => *DARK, ThemeKind::Light => *LIGHT })
}

#[derive(Clone, Debug)]
pub struct LoadedCustomTheme {
    pub id: String, pub name: String, pub base: ThemeKind,
    pub palette: Palette, pub path: PathBuf, pub mtime: Option<SystemTime>,
}

pub fn themes_dir(data_dir: &Path) -> PathBuf { data_dir.join("themes") }

pub fn parse_custom_theme_json(id: &str, raw: &str, path: PathBuf, mtime: Option<SystemTime>) -> Result<LoadedCustomTheme, String> {
    let val: Value = serde_json::from_str(raw).map_err(|e| format!("{id}: {e}"))?;
    let obj = val.as_object().ok_or_else(|| format!("{id}: root must be JSON object"))?;
    let base = obj.get("base").and_then(Value::as_str).and_then(ThemeKind::from_str).unwrap_or(ThemeKind::Dark);
    let name = obj.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(id).to_string();
    let colors = obj.get("colors").and_then(Value::as_object).unwrap_or(obj);
    let mut p = match base { ThemeKind::Dark => *DARK, ThemeKind::Light => *LIGHT };
    let apply = |key: &str, slot: &mut Rgba| {
        if let Some(c) = colors.get(key).and_then(Value::as_str).and_then(parse_hex_color) {
            *slot = color4_to_rgba(c);
        }
    };
    apply("panel_bg", &mut p.panel_bg); apply("sheet_bg", &mut p.sheet_bg);
    apply("sheet_elevated", &mut p.sheet_elevated); apply("sheet_border", &mut p.sheet_border);
    apply("backdrop_bg", &mut p.backdrop_bg); apply("field_bg", &mut p.field_bg);
    apply("rail_bg", &mut p.rail_bg); apply("canvas_bg", &mut p.canvas_bg);
    apply("inspector_bg", &mut p.inspector_bg); apply("well_bg", &mut p.well_bg);
    apply("hover_bg", &mut p.hover_bg); apply("active_bg", &mut p.active_bg);
    apply("hairline", &mut p.hairline); apply("hairline_strong", &mut p.hairline_strong);
    apply("ink", &mut p.ink); apply("ink_secondary", &mut p.ink_secondary);
    apply("ink_muted", &mut p.ink_muted); apply("primary_bg", &mut p.primary_bg);
    apply("primary_hover", &mut p.primary_hover); apply("primary_fg", &mut p.primary_fg);
    apply("pill_bg", &mut p.pill_bg); apply("ok", &mut p.ok); apply("ok_tint", &mut p.ok_tint);
    apply("amber", &mut p.amber); apply("amber_tint", &mut p.amber_tint);
    apply("sky", &mut p.sky); apply("sky_tint", &mut p.sky_tint);
    apply("crit", &mut p.crit); apply("crit_tint", &mut p.crit_tint);
    Ok(LoadedCustomTheme { id: id.to_string(), name, base, palette: p, path, mtime })
}

pub fn load_custom_themes(data_dir: &Path) -> (Vec<LoadedCustomTheme>, Vec<String>) {
    let dir = themes_dir(data_dir);
    let Ok(rd) = std::fs::read_dir(&dir) else { return (Vec::new(), Vec::new()) };
    let (mut themes, mut warnings) = (Vec::new(), Vec::new());
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if fname.starts_with('.') || !fname.ends_with(".json") { continue; }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() || meta.len() > 262_144 { continue; }
        let id = fname.trim_end_matches(".json").to_string();
        if id.is_empty() { continue; }
        match std::fs::read_to_string(&path) {
            Ok(raw) => match parse_custom_theme_json(&id, &raw, path.clone(), meta.modified().ok()) {
                Ok(t) => themes.push(t),
                Err(e) => warnings.push(e),
            },
            Err(e) => warnings.push(format!("{id}: {e}")),
        }
    }
    themes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    (themes, warnings)
}

pub fn themes_dir_signature(data_dir: &Path) -> Vec<(String, u64, u128)> {
    let dir = themes_dir(data_dir);
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut sig = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else { continue };
        if fname.starts_with('.') || !fname.ends_with(".json") { continue; }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() { continue; }
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        sig.push((fname.to_string(), meta.len(), mtime));
    }
    sig.sort();
    sig
}

pub fn ensure_sample_theme_file(data_dir: &Path) -> Result<PathBuf, String> {
    let dir = themes_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let has_json = std::fs::read_dir(&dir).ok().is_some_and(|rd| {
        rd.flatten().any(|e| e.path().file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.starts_with('.') && n.ends_with(".json")))
    });
    if !has_json {
        let sample = r##"{
  "name": "Nord Night",
  "base": "dark",
  "colors": {
    "rail_bg": "#242933",
    "canvas_bg": "#1e222a",
    "inspector_bg": "#242933",
    "well_bg": "#2a303c",
    "sheet_bg": "#262c36",
    "sheet_elevated": "#2e3440",
    "ink": "#eceff4",
    "ink_secondary": "#cbd3e1",
    "ink_muted": "#8f9bb3",
    "sky": "#88c0d0",
    "ok": "#a3be8c",
    "amber": "#ebcb8b",
    "crit": "#bf616a"
  }
}
"##;
        std::fs::write(dir.join("nord-night.json"), sample).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

pub const fn clear() -> Rgba { Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } }
pub const FS_LG: f32 = 17.0;
pub const FS_BASE: f32 = 14.0;
pub const FS_SM: f32 = 13.0;
pub fn sans_font() -> SharedString { ".SystemUIFont".into() }
pub fn mono_font() -> SharedString { "Menlo".into() }
pub fn weight_semibold() -> FontWeight { FontWeight::SEMIBOLD }
pub fn weight_medium() -> FontWeight { FontWeight::MEDIUM }
pub fn line_h(size: Pixels) -> Pixels { px(size.as_f32() * 1.5) }

pub fn parse_hex_color(raw: &str) -> Option<[u8; 4]> {
    let s = raw.trim().trim_start_matches('#');
    let p = |sl: &str| u8::from_str_radix(sl, 16).ok();
    match s.len() {
        6 => Some([p(&s[0..2])?, p(&s[2..4])?, p(&s[4..6])?, 255]),
        8 => Some([p(&s[0..2])?, p(&s[2..4])?, p(&s[4..6])?, p(&s[6..8])?]),
        3 => Some([p(&s[0..1])? * 17, p(&s[1..2])? * 17, p(&s[2..3])? * 17, 255]),
        _ => None,
    }
}

pub fn color4_to_rgba(c: [u8; 4]) -> Rgba {
    Rgba { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a: c[3] as f32 / 255.0 }
}

pub fn rgba_from_hex(raw: &str, fallback: Rgba) -> Rgba { parse_hex_color(raw).map(color4_to_rgba).unwrap_or(fallback) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_theme_json_merges_partial_overrides_and_falls_back_safely() {
        let raw = r##"{"name":"Solar","base":"light","colors":{"canvas_bg":"#fdf6e3","sky":"not-a-color"}}"##;
        let t = parse_custom_theme_json("solar", raw, PathBuf::from("solar.json"), None).unwrap();
        assert_eq!(t.name, "Solar");
        assert_eq!(t.base, ThemeKind::Light);
        assert!(t.palette.is_light);
        assert_eq!(t.palette.canvas_bg, color4_to_rgba([0xfd, 0xf6, 0xe3, 0xff]));
        assert_eq!(t.palette.sky, LIGHT.sky);
    }

    #[test]
    fn load_custom_themes_skips_broken_files_without_failing() {
        let dir = tempfile::tempdir().unwrap();
        let tdir = themes_dir(dir.path());
        std::fs::create_dir_all(&tdir).unwrap();
        std::fs::write(tdir.join("good.json"), r##"{"name":"Good","colors":{"sky":"#123456"}}"##).unwrap();
        std::fs::write(tdir.join("bad.json"), "{not json").unwrap();
        std::fs::write(tdir.join(".hidden.json"), r##"{"name":"Hidden"}"##).unwrap();
        let (themes, warnings) = load_custom_themes(dir.path());
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].id, "good");
        assert_eq!(warnings.len(), 1);
        assert!(!themes_dir_signature(dir.path()).is_empty());
    }
}
