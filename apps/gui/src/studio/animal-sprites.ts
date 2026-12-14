export interface AnimalPalette {
  coat: string;
  coatShade: string;
  inner: string;
  dark: string;
  accent: string;
  beak: string;
  cheek: string;
  scarf: string;
  scarfShade: string;
  paw: string;
  bg: string;
}

export interface AnimalHeadSet {
  open: string[];
  blink: string[];
  happy: string[];
  alert: string[];
}

export interface AnimalSpeciesDef {
  id: string;
  legacyId: string;
  label: string;
  palette: AnimalPalette;
  heads: AnimalHeadSet;
}

// Strict 18x11 pixel head matrices for 8 species.
// Legend:
//  . = transparent, O = #161412 dark outline,
//  C = coat, c = coatShade, W = white/cream muzzle/face,
//  I = inner ear, D = dark species marking, H = horn gold,
//  M = mane/accent, B = beak/nose, E = #141214 eye,
//  e = #ffffff eye shine, K = cheek blush.

const OWL_HEADS: AnimalHeadSet = {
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

const FOX_HEADS: AnimalHeadSet = {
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

const PONY_HEADS: AnimalHeadSet = {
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

const CAT_HEADS: AnimalHeadSet = {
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

const SHIBA_HEADS: AnimalHeadSet = {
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

const BUNNY_HEADS: AnimalHeadSet = {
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

const BEAR_HEADS: AnimalHeadSet = {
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

const PANDA_HEADS: AnimalHeadSet = {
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

export const ANIMAL_SPECIES: AnimalSpeciesDef[] = [
  {
    id: "ink-blue",
    legacyId: "owl",
    label: "猫头鹰",
    palette: {
      coat: "#4e6488",
      coatShade: "#374966",
      inner: "#8aa0c4",
      dark: "#2d3b54",
      accent: "#a8c7e8",
      beak: "#ebb248",
      cheek: "#d48b90",
      scarf: "#4c7eb8",
      scarfShade: "#325884",
      paw: "#232936",
      bg: "#263348",
    },
    heads: OWL_HEADS,
  },
  {
    id: "warm-terracotta",
    legacyId: "fox",
    label: "小狐狸",
    palette: {
      coat: "#d97a45",
      coatShade: "#ae592d",
      inner: "#f5ccb0",
      dark: "#3b2822",
      accent: "#f4c5ad",
      beak: "#261c19",
      cheek: "#e88a78",
      scarf: "#bd583a",
      scarfShade: "#8a3c25",
      paw: "#2e201c",
      bg: "#3f2922",
    },
    heads: FOX_HEADS,
  },
  {
    id: "silver-lilac",
    legacyId: "bot",
    label: "小马",
    palette: {
      coat: "#575269",
      coatShade: "#3d394d",
      inner: "#d8d1eb",
      dark: "#2c2838",
      accent: "#c4b8f0",
      beak: "#d9b675",
      cheek: "#db93ad",
      scarf: "#8d82ba",
      scarfShade: "#63598c",
      paw: "#23202b",
      bg: "#302c40",
    },
    heads: PONY_HEADS,
  },
  {
    id: "teal-night",
    legacyId: "cat",
    label: "黑猫",
    palette: {
      coat: "#3b424c",
      coatShade: "#272c34",
      inner: "#e696a4",
      dark: "#1f2329",
      accent: "#9ee5de",
      beak: "#ea95a4",
      cheek: "#d48594",
      scarf: "#39918b",
      scarfShade: "#256662",
      paw: "#1b1e24",
      bg: "#213336",
    },
    heads: CAT_HEADS,
  },
  {
    id: "rose-noon",
    legacyId: "shiba",
    label: "柴犬",
    palette: {
      coat: "#d89c52",
      coatShade: "#af7835",
      inner: "#f2d6b6",
      dark: "#754c24",
      accent: "#f5ccd4",
      beak: "#261d18",
      cheek: "#ea8f9a",
      scarf: "#c96879",
      scarfShade: "#944553",
      paw: "#5c4028",
      bg: "#422b31",
    },
    heads: SHIBA_HEADS,
  },
  {
    id: "golden-hour",
    legacyId: "bunny",
    label: "小兔",
    palette: {
      coat: "#ede6d8",
      coatShade: "#cfc5b4",
      inner: "#f2a9b5",
      dark: "#a69882",
      accent: "#f7dfb0",
      beak: "#e88b9b",
      cheek: "#ee9da6",
      scarf: "#cf943e",
      scarfShade: "#996923",
      paw: "#bfb39f",
      bg: "#403421",
    },
    heads: BUNNY_HEADS,
  },
  {
    id: "soft-sage",
    legacyId: "bear",
    label: "小熊",
    palette: {
      coat: "#8d6245",
      coatShade: "#69452e",
      inner: "#d4ab87",
      dark: "#4f3220",
      accent: "#c4e5c8",
      beak: "#241914",
      cheek: "#d68d85",
      scarf: "#5d9168",
      scarfShade: "#3f6948",
      paw: "#472f21",
      bg: "#26382b",
    },
    heads: BEAR_HEADS,
  },
  {
    id: "plum-dusk",
    legacyId: "panda",
    label: "熊猫",
    palette: {
      coat: "#edeae4",
      coatShade: "#cdc7be",
      inner: "#c4bdb3",
      dark: "#262328",
      accent: "#ebc8de",
      beak: "#1e1b20",
      cheek: "#df8fa2",
      scarf: "#965d83",
      scarfShade: "#683b59",
      paw: "#221f24",
      bg: "#382736",
    },
    heads: PANDA_HEADS,
  },
];

export function resolveAnimalSpecies(avatarId?: string): AnimalSpeciesDef {
  const id = avatarId?.trim();
  return ANIMAL_SPECIES.find((s) => s.id === id || s.legacyId === id) ?? ANIMAL_SPECIES[0];
}

export function buildColorMap(pal: AnimalPalette, roleAccent = "#60a5fa"): Record<string, string> {
  return {
    O: "#161412",
    C: pal.coat,
    c: pal.coatShade,
    W: "#f2ece1",
    I: pal.inner,
    D: pal.dark,
    H: "#edd492",
    M: pal.accent,
    B: pal.beak,
    E: "#141214",
    e: "#ffffff",
    K: pal.cheek,
    S: pal.scarf,
    s: pal.scarfShade,
    F: pal.paw,
    P: roleAccent,
    U: "#f3ede2",
    u: "#6f4428",
  };
}

const AVATAR_COLLAR = [
  "..OOSSSSSSSSSSOO..",
  "..OSSSSssssSSSSO..",
  "..OOCCSSssSSCCOO..",
];

const svgCache = new Map<string, string>();

/** Crisp close-up 18x18 pixel-art SVG avatar matching the exact Watchroom animal species. */
export function renderAnimalAvatarSvg(avatarId?: string): string {
  const species = resolveAnimalSpecies(avatarId);
  const cached = svgCache.get(species.id);
  if (cached) return cached;

  const palMap = buildColorMap(species.palette);
  const rows = [...species.heads.open, ...AVATAR_COLLAR];
  const offsetY = 2; // 2 + 14 + 2 = 18

  const rects: string[] = [
    `<rect width="18" height="18" fill="${species.palette.bg}"/>`,
  ];

  for (let y = 0; y < rows.length; y++) {
    const row = rows[y];
    let x = 0;
    while (x < row.length) {
      const ch = row[x];
      if (ch === "." || ch === " ") {
        x++;
        continue;
      }
      const color = palMap[ch];
      if (!color) {
        x++;
        continue;
      }
      let span = 1;
      while (x + span < row.length && row[x + span] === ch) {
        span++;
      }
      rects.push(`<rect x="${x}" y="${y + offsetY}" width="${span}" height="1" fill="${color}"/>`);
      x += span;
    }
  }

  const svg = `<svg viewBox="0 0 18 18" shape-rendering="crispEdges" aria-hidden="true">${rects.join("")}</svg>`;
  svgCache.set(species.id, svg);
  return svg;
}
