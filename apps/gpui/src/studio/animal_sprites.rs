//! 8 animal species × 4 head frames (11×18 pixel matrices) and palette helpers.
//! Ported 1:1 from `studio/animal-sprites.ts`.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct AnimalPalette {
    pub coat: &'static str,
    pub coat_shade: &'static str,
    pub inner: &'static str,
    pub dark: &'static str,
    pub accent: &'static str,
    pub beak: &'static str,
    pub cheek: &'static str,
    pub scarf: &'static str,
    pub scarf_shade: &'static str,
    pub paw: &'static str,
    pub bg: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct AnimalHeadSet {
    pub open: [&'static str; 11],
    pub blink: [&'static str; 11],
    pub happy: [&'static str; 11],
    pub alert: [&'static str; 11],
}

#[derive(Clone, Copy, Debug)]
pub struct AnimalSpeciesDef {
    pub id: &'static str,
    pub legacy_id: &'static str,
    pub label: &'static str,
    pub palette: AnimalPalette,
    pub heads: AnimalHeadSet,
}

const OWL_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        ".OOO..........OOO.",
        ".ODcOO......OOcDO.",
        ".OCCCOOOOOOOOCCCO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWWWCCWWWWCCO.",
        ".OCWWeEOCCOWWeECO.",
        ".OCWWEEOBBOEEWWCO.",
        ".OCKWWWWBBWWWWKCO.",
        ".OCCWWWWWWWWWWCCO.",
        "..OCCCCCCCCCCCCO..",
        "..OOcCCCCCCCCcOO..",
    ],
    blink: [
        ".OOO..........OOO.",
        ".ODcOO......OOcDO.",
        ".OCCCOOOOOOOOCCCO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWWWCCWWWWCCO.",
        ".OCWWWWCCCCWWWWCO.",
        ".OCWWOOWBBWOOWWCO.",
        ".OCKWWWWBBWWWWKCO.",
        ".OCCWWWWWWWWWWCCO.",
        "..OCCCCCCCCCCCCO..",
        "..OOcCCCCCCCCcOO..",
    ],
    happy: [
        ".OOO..........OOO.",
        ".ODcOO......OOcDO.",
        ".OCCCOOOOOOOOCCCO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWWWCCWWWWCCO.",
        ".OCWWOOWCCOWOOWCO.",
        ".OCWOWWOBBOWWOWCO.",
        ".OCKWWWWBBWWWWKCO.",
        ".OCCWWWWWWWWWWCCO.",
        "..OCCCCCCCCCCCCO..",
        "..OOcCCCCCCCCcOO..",
    ],
    alert: [
        ".OOO..........OOO.",
        ".ODcOO......OOcDO.",
        ".OCCCOOOOOOOOCCCO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCWWWWWWWWWWWWCO.",
        ".OCWeEOCCCCOEeWCO.",
        ".OCWEEOOBBOOEEWCO.",
        ".OCKWWOOOBOOWWKCO.",
        ".OCCWWWWWWWWWWCCO.",
        "..OCCCCCCCCCCCCO..",
        "..OOcCCCCCCCCcOO..",
    ],
};

const FOX_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "..OO..........OO..",
        ".ODDO........ODDO.",
        ".ODIOO......OOIDO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCeEOCCCCeEOCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCWWCKWWWWKCWWCO.",
        "..OOWWWWBBWWWWOO..",
        "..OCWWWWWWWWWWCO..",
        "...OOcCCCCCCcOO...",
    ],
    blink: [
        "..OO..........OO..",
        ".ODDO........ODDO.",
        ".ODIOO......OOIDO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCWWCKWWWWKCWWCO.",
        "..OOWWWWBBWWWWOO..",
        "..OCWWWWWWWWWWCO..",
        "...OOcCCCCCCcOO...",
    ],
    happy: [
        "..OO..........OO..",
        ".ODDO........ODDO.",
        ".ODIOO......OOIDO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCOCCOCCCCOCCOCO.",
        ".OCWWCKWWWWKCWWCO.",
        "..OOWWWWBBWWWWOO..",
        "..OCWWWWWWWWWWCO..",
        "...OOcCCCCCCcOO...",
    ],
    alert: [
        "..OO..........OO..",
        ".ODDO........ODDO.",
        ".ODIOO......OOIDO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCeEOCCCCCCOeECO.",
        ".OCEEOCCCCCCOOECO.",
        ".OCWWCKWOOOWKWWCO.",
        "..OOWWWOBBOWWWOO..",
        "..OCWWWWWWWWWWCO..",
        "...OOcCCCCCCcOO...",
    ],
};

const PONY_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "....OO......OO....",
        "...OCHOO..OOCHO...",
        "...OCHHOOOOHHCO...",
        "..OCcCCCCCCCCcCO..",
        "..OCMMMMMMMMMMCO..",
        ".OCMMMMMMMMMMMMCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCeEOCCCCeEOCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCKCCWWWWWWCCKCO.",
        "..OCCCCWWWWCCCCO..",
    ],
    blink: [
        "....OO......OO....",
        "...OCHOO..OOCHO...",
        "...OCHHOOOOHHCO...",
        "..OCcCCCCCCCCcCO..",
        "..OCMMMMMMMMMMCO..",
        ".OCMMMMMMMMMMMMCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCKCCWWWWWWCCKCO.",
        "..OCCCCWWWWCCCCO..",
    ],
    happy: [
        "....OO......OO....",
        "...OCHOO..OOCHO...",
        "...OCHHOOOOHHCO...",
        "..OCcCCCCCCCCcCO..",
        "..OCMMMMMMMMMMCO..",
        ".OCMMMMMMMMMMMMCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCOCCOCCCCOCCOCO.",
        ".OCKCCWWWWWWCCKCO.",
        "..OCCCCWWWWCCCCO..",
    ],
    alert: [
        "....OO......OO....",
        "...OCHOO..OOCHO...",
        "...OCHHOOOOHHCO...",
        "..OCcCCCCCCCCcCO..",
        "..OCMMMMMMMMMMCO..",
        ".OCMMMMMMMMMMMMCO.",
        ".OCCeOCCCCCCOeCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCOOOCWWWWCOOOCCO",
        ".OCKCCWWWWWWCCKCO.",
        "..OCCCCWWWWCCCCO..",
    ],
};

const CAT_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "..OO..........OO..",
        ".OCIO........OICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCeEOCCCCeEOCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCKCCCCBBCCCCKCO.",
        "..OCCCCWWWWCCCCO..",
        "..OCCcCCCCCCcCCO..",
        "...OOOOOOOOOOOO...",
    ],
    blink: [
        "..OO..........OO..",
        ".OCIO........OICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCKCCCCBBCCCCKCO.",
        "..OCCCCWWWWCCCCO..",
        "..OCCcCCCCCCcCCO..",
        "...OOOOOOOOOOOO...",
    ],
    happy: [
        "..OO..........OO..",
        ".OCIO........OICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCOCCOCCCCOCCOCO.",
        ".OCKCCCCBBCCCCKCO.",
        "..OCCCCWWWWCCCCO..",
        "..OCCcCCCCCCcCCO..",
        "...OOOOOOOOOOOO...",
    ],
    alert: [
        "..OO..........OO..",
        ".OCIO........OICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCeEOCCCCCCOeECO.",
        ".OCEEOCCCCCCOECCO.",
        ".OCKCCCOOOOCCCKCO.",
        "..OCCCCWWWWCCCCO..",
        "..OCCcCCCCCCcCCO..",
        "...OOOOOOOOOOOO...",
    ],
};

const SHIBA_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "..OO..........OO..",
        ".OCcO........OcCO.",
        ".OCIOOOOOOOOOOICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWCCCCCCWWCCO.",
        ".OCCeEOCCCCeEOCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCWWCKWBBWKCWWCO.",
        ".OCWWWWWWWWWWWWCO.",
        "..OOWWWWWWWWWWOO..",
        "...OOcCCCCCCcOO...",
    ],
    blink: [
        "..OO..........OO..",
        ".OCcO........OcCO.",
        ".OCIOOOOOOOOOOICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWCCCCCCWWCCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCWWCKWBBWKCWWCO.",
        ".OCWWWWWWWWWWWWCO.",
        "..OOWWWWWWWWWWOO..",
        "...OOcCCCCCCcOO...",
    ],
    happy: [
        "..OO..........OO..",
        ".OCcO........OcCO.",
        ".OCIOOOOOOOOOOICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWCCCCCCWWCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCOCCOCCCCOCCOCO.",
        ".OCWWCKWBBWKCWWCO.",
        ".OCWWWWWWWWWWWWCO.",
        "..OOWWWWWWWWWWOO..",
        "...OOcCCCCCCcOO...",
    ],
    alert: [
        "..OO..........OO..",
        ".OCcO........OcCO.",
        ".OCIOOOOOOOOOOICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCWWCCCCCCWWCCO.",
        ".OCeEOCCCCCCOeECO.",
        ".OCEEOCCCCCCOECCO.",
        ".OCWWCKOOBOOKWWCO.",
        ".OCWWWWWWWWWWWWCO.",
        "..OOWWWWWWWWWWOO..",
        "...OOcCCCCCCcOO...",
    ],
};

const BUNNY_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "...OOO......OOO...",
        "...OCIO....OICO...",
        "...OCIO....OICO...",
        "...OCIOOOOOOICO...",
        "..OCcCCCCCCCCcCO..",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCeEOCCCCeEOCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCKCCCCBBCCCCKCO.",
        "..OCCCWWWWWWCCCO..",
        "...OOcCCCCCCcOO...",
    ],
    blink: [
        "...OOO......OOO...",
        "...OCIO....OICO...",
        "...OCIO....OICO...",
        "...OCIOOOOOOICO...",
        "..OCcCCCCCCCCcCO..",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCKCCCCBBCCCCKCO.",
        "..OCCCWWWWWWCCCO..",
        "...OOcCCCCCCcOO...",
    ],
    happy: [
        "...OOO......OOO...",
        "...OCIO....OICO...",
        "...OCIO....OICO...",
        "...OCIOOOOOOICO...",
        "..OCcCCCCCCCCcCO..",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCOCCOCCCCOCCOCO.",
        ".OCKCCCCBBCCCCKCO.",
        "..OCCCWWWWWWCCCO..",
        "...OOcCCCCCCcOO...",
    ],
    alert: [
        "...OOO......OOO...",
        "...OCIO....OICO...",
        "...OCIO....OICO...",
        "...OCIOOOOOOICO...",
        "..OCcCCCCCCCCcCO..",
        ".OCCCCCCCCCCCCCCO.",
        ".OCeEOCCCCCCOeECO.",
        ".OCEEOCCCCCCOECCO.",
        ".OCKCCCOOOOCCCKCO.",
        "..OCCCWWWWWWCCCO..",
        "...OOcCCCCCCcOO...",
    ],
};

const BEAR_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "..OOOO......OOOO..",
        ".OCIIOO....OOIICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCeEOCCCCeEOCCO.",
        ".OCCEECCCCCCEECCO.",
        ".OCKCCWWBBWWCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
    blink: [
        "..OOOO......OOOO..",
        ".OCIIOO....OOIICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCKCCWWBBWWCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
    happy: [
        "..OOOO......OOOO..",
        ".OCIIOO....OOIICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCCOOCCCCCCOOCCO.",
        ".OCOCCOCCCCOCCOCO.",
        ".OCKCCWWBBWWCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
    alert: [
        "..OOOO......OOOO..",
        ".OCIIOO....OOIICO.",
        ".OCIIOOOOOOOOIICO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCeEOCCCCCCOeECO.",
        ".OCEEOCCCCCCOECCO.",
        ".OCKCCWOOOOWCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
};

const PANDA_HEADS: AnimalHeadSet = AnimalHeadSet {
    open: [
        "..OOOO......OOOO..",
        ".ODDDDO....ODDDDO.",
        ".ODDDDOOOOOODDDDO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCDDDeCCCCeDDDCO.",
        ".OCDDDECCCCEDDDCO.",
        ".OCKCCCDDBBDCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
    blink: [
        "..OOOO......OOOO..",
        ".ODDDDO....ODDDDO.",
        ".ODDDDOOOOOODDDDO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCDDDDCCCCDDDDCO.",
        ".OCDOODCCCCDOODCO.",
        ".OCKCCCDDBBDCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
    happy: [
        "..OOOO......OOOO..",
        ".ODDDDO....ODDDDO.",
        ".ODDDDOOOOOODDDDO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCDOODCCCCDOODCO.",
        ".OCDMODCCCCDMDDCO.",
        ".OCKCCCDDBBDCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
    alert: [
        "..OOOO......OOOO..",
        ".ODDDDO....ODDDDO.",
        ".ODDDDOOOOOODDDDO.",
        ".OCcCCCCCCCCCCcCO.",
        ".OCCCCCCCCCCCCCCO.",
        ".OCDeEDCCCCDeEDCO.",
        ".OCDDECCCCCCEDDCO.",
        ".OCKCCCOOOBOCCKCO.",
        ".OCCCCWWWWWWCCCCO.",
        "..OCCcWWWWWWcCCO..",
        "...OOCCCCCCCCOO...",
    ],
};

pub const ANIMAL_SPECIES: &[AnimalSpeciesDef] = &[
    AnimalSpeciesDef {
        id: "ink-blue",
        legacy_id: "owl",
        label: "猫头鹰",
        palette: AnimalPalette {
            coat: "#4e6488",
            coat_shade: "#374966",
            inner: "#8aa0c4",
            dark: "#2d3b54",
            accent: "#a8c7e8",
            beak: "#ebb248",
            cheek: "#d48b90",
            scarf: "#4c7eb8",
            scarf_shade: "#325884",
            paw: "#232936",
            bg: "#263348",
        },
        heads: OWL_HEADS,
    },
    AnimalSpeciesDef {
        id: "warm-terracotta",
        legacy_id: "fox",
        label: "小狐狸",
        palette: AnimalPalette {
            coat: "#d97a45",
            coat_shade: "#ae592d",
            inner: "#f5ccb0",
            dark: "#3b2822",
            accent: "#f4c5ad",
            beak: "#261c19",
            cheek: "#e88a78",
            scarf: "#bd583a",
            scarf_shade: "#8a3c25",
            paw: "#2e201c",
            bg: "#3f2922",
        },
        heads: FOX_HEADS,
    },
    AnimalSpeciesDef {
        id: "silver-lilac",
        legacy_id: "bot",
        label: "小马",
        palette: AnimalPalette {
            coat: "#575269",
            coat_shade: "#3d394d",
            inner: "#d8d1eb",
            dark: "#2c2838",
            accent: "#c4b8f0",
            beak: "#d9b675",
            cheek: "#db93ad",
            scarf: "#8d82ba",
            scarf_shade: "#63598c",
            paw: "#23202b",
            bg: "#302c40",
        },
        heads: PONY_HEADS,
    },
    AnimalSpeciesDef {
        id: "teal-night",
        legacy_id: "cat",
        label: "黑猫",
        palette: AnimalPalette {
            coat: "#3b424c",
            coat_shade: "#272c34",
            inner: "#e696a4",
            dark: "#1f2329",
            accent: "#9ee5de",
            beak: "#ea95a4",
            cheek: "#d48594",
            scarf: "#39918b",
            scarf_shade: "#256662",
            paw: "#1b1e24",
            bg: "#213336",
        },
        heads: CAT_HEADS,
    },
    AnimalSpeciesDef {
        id: "rose-noon",
        legacy_id: "shiba",
        label: "柴犬",
        palette: AnimalPalette {
            coat: "#d89c52",
            coat_shade: "#af7835",
            inner: "#f2d6b6",
            dark: "#754c24",
            accent: "#f5ccd4",
            beak: "#261d18",
            cheek: "#ea8f9a",
            scarf: "#c96879",
            scarf_shade: "#944553",
            paw: "#5c4028",
            bg: "#422b31",
        },
        heads: SHIBA_HEADS,
    },
    AnimalSpeciesDef {
        id: "golden-hour",
        legacy_id: "bunny",
        label: "小兔",
        palette: AnimalPalette {
            coat: "#ede6d8",
            coat_shade: "#cfc5b4",
            inner: "#f2a9b5",
            dark: "#a69882",
            accent: "#f7dfb0",
            beak: "#e88b9b",
            cheek: "#ee9da6",
            scarf: "#cf943e",
            scarf_shade: "#996923",
            paw: "#bfb39f",
            bg: "#403421",
        },
        heads: BUNNY_HEADS,
    },
    AnimalSpeciesDef {
        id: "soft-sage",
        legacy_id: "bear",
        label: "小熊",
        palette: AnimalPalette {
            coat: "#8d6245",
            coat_shade: "#69452e",
            inner: "#d4ab87",
            dark: "#4f3220",
            accent: "#c4e5c8",
            beak: "#241914",
            cheek: "#d68d85",
            scarf: "#5d9168",
            scarf_shade: "#3f6948",
            paw: "#472f21",
            bg: "#26382b",
        },
        heads: BEAR_HEADS,
    },
    AnimalSpeciesDef {
        id: "plum-dusk",
        legacy_id: "panda",
        label: "熊猫",
        palette: AnimalPalette {
            coat: "#edeae4",
            coat_shade: "#cdc7be",
            inner: "#c4bdb3",
            dark: "#262328",
            accent: "#ebc8de",
            beak: "#1e1b20",
            cheek: "#df8fa2",
            scarf: "#965d83",
            scarf_shade: "#683b59",
            paw: "#221f24",
            bg: "#382736",
        },
        heads: PANDA_HEADS,
    },
];

pub fn resolve_animal_species<'a>(
    avatar_id: impl Into<Option<&'a str>>,
) -> &'static AnimalSpeciesDef {
    let avatar_id = avatar_id.into();
    let id = avatar_id.map(|s| s.trim()).unwrap_or("");
    ANIMAL_SPECIES
        .iter()
        .find(|s| s.id == id || s.legacy_id == id)
        .unwrap_or(&ANIMAL_SPECIES[0])
}

/// Parse `#rrggbb` into RGBA bytes (alpha = 255).
pub fn parse_hex_color(hex: &str) -> [u8; 4] {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() >= 6 {
        let r = u8::from_str_radix(&trimmed[0..2], 16).unwrap_or(0);
        let g = u8::from_str_radix(&trimmed[2..4], 16).unwrap_or(0);
        let b = u8::from_str_radix(&trimmed[4..6], 16).unwrap_or(0);
        [r, g, b, 255]
    } else if trimmed.len() >= 3 {
        let r = u8::from_str_radix(&trimmed[0..1], 16).unwrap_or(0) * 17;
        let g = u8::from_str_radix(&trimmed[1..2], 16).unwrap_or(0) * 17;
        let b = u8::from_str_radix(&trimmed[2..3], 16).unwrap_or(0) * 17;
        [r, g, b, 255]
    } else {
        [0, 0, 0, 255]
    }
}

/// Parse `#rrggbb` or `rgba(r, g, b, a)` into RGBA bytes.
pub fn parse_color(raw: &str) -> [u8; 4] {
    let s = raw.trim();
    if s.starts_with('#') {
        return parse_hex_color(s);
    }
    if let Some(rest) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")) {
        let body = rest.trim_end_matches(')');
        let mut parts = body.split(',').map(str::trim);
        if let (Some(r), Some(g), Some(b)) = (parts.next(), parts.next(), parts.next()) {
            let r = r.parse::<f32>().unwrap_or(0.0).clamp(0.0, 255.0) as u8;
            let g = g.parse::<f32>().unwrap_or(0.0).clamp(0.0, 255.0) as u8;
            let b = b.parse::<f32>().unwrap_or(0.0).clamp(0.0, 255.0) as u8;
            let a = parts
                .next()
                .map(|v| {
                    (v.parse::<f32>().unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8
                })
                .unwrap_or(255);
            return [r, g, b, a];
        }
    }
    [0, 0, 0, 255]
}

pub fn build_color_map(
    pal: &AnimalPalette,
    role_accent: &str,
) -> HashMap<char, [u8; 4]> {
    let mut map = HashMap::new();
    let default_accent = "#60a5fa";
    let accent = if role_accent.trim().is_empty() {
        default_accent
    } else {
        role_accent
    };
    map.insert('O', parse_color("#161412"));
    map.insert('C', parse_color(pal.coat));
    map.insert('c', parse_color(pal.coat_shade));
    map.insert('W', parse_color("#f2ece1"));
    map.insert('I', parse_color(pal.inner));
    map.insert('D', parse_color(pal.dark));
    map.insert('H', parse_color("#edd492"));
    map.insert('M', parse_color(pal.accent));
    map.insert('B', parse_color(pal.beak));
    map.insert('E', parse_color("#141214"));
    map.insert('e', parse_color("#ffffff"));
    map.insert('K', parse_color(pal.cheek));
    map.insert('S', parse_color(pal.scarf));
    map.insert('s', parse_color(pal.scarf_shade));
    map.insert('F', parse_color(pal.paw));
    map.insert('P', parse_color(accent));
    map.insert('U', parse_color("#f3ede2"));
    map.insert('u', parse_color("#6f4428"));
    map
}

const AVATAR_COLLAR: [&str; 3] = [
    "..OOSSSSSSSSSSOO..",
    "..OSSSSSssssSSSSO..",
    "..OOCCSSssSSCCOO..",
];

/// Crisp close-up 18x18 pixel-art SVG avatar matching the exact Watchroom animal species.
pub fn render_animal_avatar_svg<'a>(avatar_id: impl Into<Option<&'a str>>) -> String {
    let species = resolve_animal_species(avatar_id);
    let pal_map = build_color_map(&species.palette, "#60a5fa");
    let mut rows: Vec<&str> = species.heads.open.to_vec();
    rows.extend_from_slice(&AVATAR_COLLAR);
    let offset_y = 2usize;

    let mut rects: Vec<String> = vec![format!(
        "<rect width=\"18\" height=\"18\" fill=\"{}\"/>",
        species.palette.bg
    )];

    for (y, row) in rows.iter().enumerate() {
        let bytes = row.as_bytes();
        let mut x = 0usize;
        while x < bytes.len() {
            let ch = bytes[x] as char;
            if ch == '.' || ch == ' ' {
                x += 1;
                continue;
            }
            let Some(color) = pal_map.get(&ch) else {
                x += 1;
                continue;
            };
            let mut span = 1usize;
            while x + span < bytes.len() && bytes[x + span] as char == ch {
                span += 1;
            }
            rects.push(format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"1\" fill=\"#{:02x}{:02x}{:02x}\"/>",
                x,
                y + offset_y,
                span,
                color[0],
                color[1],
                color[2]
            ));
            x += span;
        }
    }

    format!(
        "<svg viewBox=\"0 0 18 18\" shape-rendering=\"crispEdges\" aria-hidden=\"true\">{}</svg>",
        rects.join("")
    )
}

/// Render the 18x18 close-up avatar into raw RGBA bytes (row-major, 4 bytes per pixel).
pub fn render_animal_avatar_rgba<'a>(avatar_id: impl Into<Option<&'a str>>) -> (u32, u32, Vec<u8>) {
    let species = resolve_animal_species(avatar_id);
    let pal_map = build_color_map(&species.palette, "#60a5fa");
    let bg = parse_color(species.palette.bg);
    let w = 18usize;
    let h = 18usize;
    let mut pixels = vec![bg; w * h];

    let mut rows: Vec<&str> = species.heads.open.to_vec();
    rows.extend_from_slice(&AVATAR_COLLAR);
    let offset_y = 2usize;
    for (y, row) in rows.iter().enumerate() {
        let bytes = row.as_bytes();
        for x in 0..w {
            if x >= bytes.len() {
                break;
            }
            let ch = bytes[x] as char;
            if ch == '.' || ch == ' ' {
                continue;
            }
            if let Some(color) = pal_map.get(&ch) {
                let py = y + offset_y;
                if py < h {
                    pixels[py * w + x] = *color;
                }
            }
        }
    }

    let mut out = Vec::with_capacity(w * h * 4);
    for px in pixels {
        out.extend_from_slice(&px);
    }
    (w as u32, h as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defines_eight_distinct_species_with_unique_ids_and_legacy_ids() {
        assert_eq!(ANIMAL_SPECIES.len(), 8);
        let ids: std::collections::HashSet<&str> = ANIMAL_SPECIES.iter().map(|s| s.id).collect();
        let legacy: std::collections::HashSet<&str> =
            ANIMAL_SPECIES.iter().map(|s| s.legacy_id).collect();
        assert_eq!(ids.len(), 8);
        assert_eq!(legacy.len(), 8);
    }

    #[test]
    fn keeps_every_head_frame_strictly_11_rows_by_18_columns() {
        for species in ANIMAL_SPECIES {
            for (frame_name, rows) in [
                ("open", species.heads.open),
                ("blink", species.heads.blink),
                ("happy", species.heads.happy),
                ("alert", species.heads.alert),
            ] {
                assert_eq!(rows.len(), 11, "{}.{} row count", species.id, frame_name);
                for (idx, row) in rows.iter().enumerate() {
                    assert_eq!(
                        row.len(),
                        18,
                        "{}.{}[{}] width",
                        species.id,
                        frame_name,
                        idx
                    );
                }
            }
        }
    }

    #[test]
    fn resolves_primary_and_legacy_ids_and_renders_crisp_svg() {
        assert_eq!(resolve_animal_species("fox").id, "warm-terracotta");
        assert_eq!(resolve_animal_species("panda").label, "熊猫");
        assert_eq!(resolve_animal_species("unknown-id").id, "ink-blue");

        for species in ANIMAL_SPECIES {
            let svg = render_animal_avatar_svg(species.id);
            assert!(svg.starts_with(
                "<svg viewBox=\"0 0 18 18\" shape-rendering=\"crispEdges\""
            ));
            assert!(svg.contains(species.palette.bg));
            assert_eq!(render_animal_avatar_svg(species.legacy_id), svg);
        }
    }
}
