//! Lighthouse Watch Crew ("灯塔值守小队") minimalist editorial character avatars.
//!
//! 8 personified watch-crew portraits embedded as crisp 128×128 `@2x` PNGs.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use gpui::RenderImage;

#[derive(Clone, Copy, Debug)]
pub struct CrewAvatarDef {
    pub id: &'static str,
    pub label: &'static str,
    pub label_en: &'static str,
    pub bg_hex: &'static str,
    pub eye_y: f32,
    pub eye_gap: f32,
    pub png_bytes: &'static [u8],
}

pub const CREW_AVATARS: &[CrewAvatarDef] = &[
    CrewAvatarDef {
        id: "ink-blue",
        label: "守夜人",
        label_en: "Keeper",
        bg_hex: "#3B93F7",
        eye_y: 0.472,
        eye_gap: 0.122,
        png_bytes: include_bytes!("../assets/avatars/ink-blue.png"),
    },
    CrewAvatarDef {
        id: "warm-terracotta",
        label: "巡检员",
        label_en: "Scout",
        bg_hex: "#F88628",
        eye_y: 0.464,
        eye_gap: 0.123,
        png_bytes: include_bytes!("../assets/avatars/warm-terracotta.png"),
    },
    CrewAvatarDef {
        id: "silver-lilac",
        label: "值班工程师",
        label_en: "Engineer",
        bg_hex: "#9364F5",
        eye_y: 0.497,
        eye_gap: 0.118,
        png_bytes: include_bytes!("../assets/avatars/silver-lilac.png"),
    },
    CrewAvatarDef {
        id: "teal-night",
        label: "分析师",
        label_en: "Analyst",
        bg_hex: "#38D49E",
        eye_y: 0.471,
        eye_gap: 0.146,
        png_bytes: include_bytes!("../assets/avatars/teal-night.png"),
    },
    CrewAvatarDef {
        id: "rose-noon",
        label: "记录官",
        label_en: "Chronicler",
        bg_hex: "#F2608C",
        eye_y: 0.434,
        eye_gap: 0.126,
        png_bytes: include_bytes!("../assets/avatars/rose-noon.png"),
    },
    CrewAvatarDef {
        id: "golden-hour",
        label: "发布员",
        label_en: "Shipper",
        bg_hex: "#F5B62C",
        eye_y: 0.494,
        eye_gap: 0.120,
        png_bytes: include_bytes!("../assets/avatars/golden-hour.png"),
    },
    CrewAvatarDef {
        id: "soft-sage",
        label: "护航员",
        label_en: "Warden",
        bg_hex: "#70C858",
        eye_y: 0.473,
        eye_gap: 0.126,
        png_bytes: include_bytes!("../assets/avatars/soft-sage.png"),
    },
    CrewAvatarDef {
        id: "plum-dusk",
        label: "调度员",
        label_en: "Coordinator",
        bg_hex: "#C55DE6",
        eye_y: 0.457,
        eye_gap: 0.129,
        png_bytes: include_bytes!("../assets/avatars/plum-dusk.png"),
    },
];

pub fn resolve_crew_avatar<'a>(avatar_id: impl Into<Option<&'a str>>) -> &'static CrewAvatarDef {
    let raw = avatar_id.into().unwrap_or("").trim();
    CREW_AVATARS
        .iter()
        .find(|a| a.id == raw)
        .unwrap_or(&CREW_AVATARS[0])
}

static AVATAR_IMAGES: LazyLock<HashMap<&'static str, Arc<RenderImage>>> = LazyLock::new(|| {
    let mut map = HashMap::with_capacity(CREW_AVATARS.len());
    for def in CREW_AVATARS {
        if let Some(img) = crate::assets::decode_image_bytes(def.png_bytes) {
            map.insert(def.id, img);
        }
    }
    map
});

pub fn avatar_render_image(id: &str) -> Option<Arc<RenderImage>> {
    AVATAR_IMAGES.get(id).cloned()
}

pub fn next_default_avatar_id(existing_avatars: &[&str]) -> &'static str {
    let mut counts = [0usize; 8];
    for raw in existing_avatars {
        let resolved = resolve_crew_avatar(Some(*raw));
        if let Some(idx) = CREW_AVATARS.iter().position(|a| a.id == resolved.id) {
            counts[idx] += 1;
        }
    }
    let min_idx = counts
        .iter()
        .enumerate()
        .min_by_key(|&(idx, count)| (*count, idx))
        .map(|(idx, _)| idx)
        .unwrap_or(0);
    CREW_AVATARS[min_idx].id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defines_eight_unique_crew_avatars_with_valid_pngs() {
        assert_eq!(CREW_AVATARS.len(), 8);
        let ids: std::collections::HashSet<&str> = CREW_AVATARS.iter().map(|a| a.id).collect();
        assert_eq!(ids.len(), 8);
        for def in CREW_AVATARS {
            let (w, h, rgba) = crate::assets::decode_rgba_bytes(def.png_bytes)
                .unwrap_or_else(|| panic!("invalid PNG for {}", def.id));
            assert_eq!((w, h), (128, 128), "unexpected size for {}", def.id);
            assert_eq!(rgba.len(), (w * h * 4) as usize);
        }
        assert_eq!(resolve_crew_avatar("teal-night").label, "分析师");
        assert_eq!(resolve_crew_avatar("unknown").id, "ink-blue");
    }

    #[test]
    fn next_default_avatar_id_rotates_and_fills_gaps() {
        let mut seen: Vec<&str> = Vec::new();
        for expected in CREW_AVATARS.iter().map(|a| a.id) {
            let next = next_default_avatar_id(&seen);
            assert_eq!(next, expected);
            seen.push(next);
        }
        // Wraps around once all 8 are used once.
        assert_eq!(next_default_avatar_id(&seen), CREW_AVATARS[0].id);
        // Removing one fills that gap first.
        seen.retain(|&id| id != "teal-night");
        assert_eq!(next_default_avatar_id(&seen), "teal-night");
    }
}
