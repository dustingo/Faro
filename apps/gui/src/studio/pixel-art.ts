import { buildColorMap, resolveAnimalSpecies } from "./animal-sprites";
import type { BotRole } from "./types";

const cache = new Map<string, HTMLCanvasElement>();
const MAX_SPRITE_CACHE = 256;

function cacheSprite(key: string, sprite: HTMLCanvasElement): void {
  if (cache.size >= MAX_SPRITE_CACHE) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
  cache.set(key, sprite);
}

export function clearSpriteCache(): void {
  cache.clear();
}

function compileSprite(rows: string[], pal: Record<string, string>): HTMLCanvasElement {
  const h = rows.length;
  const w = rows[0]?.length ?? 1;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;
  for (let y = 0; y < h; y++) {
    const row = rows[y];
    for (let x = 0; x < w; x++) {
      const ch = row[x];
      if (ch === "." || ch === " ") continue;
      const color = pal[ch];
      if (!color) continue;
      ctx.fillStyle = color;
      ctx.fillRect(x, y, 1, 1);
    }
  }
  return canvas;
}

export type PonyFrameKey =
  | "idle_0"
  | "idle_1"
  | "idle_blink"
  | "walk_0"
  | "walk_1"
  | "walk_2"
  | "walk_3"
  | "work_0"
  | "work_1"
  | "work_2"
  | "nap_0"
  | "nap_1"
  | "coffee_0"
  | "coffee_1"
  | "alert_0"
  | "alert_1"
  | "celebrate_0"
  | "celebrate_1";

export interface PonyPaletteInput {
  coat: string;
  coatShade: string;
  scarf: string;
  scarfShade: string;
  accent: string;
  cheek: string;
}

const BODY_IDLE_0 = [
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

const BODY_IDLE_1 = [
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

const BODY_WALK_0 = [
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

const BODY_WALK_2 = [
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

const BODY_WORK_0 = [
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

const BODY_WORK_1 = [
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

const BODY_WORK_2 = [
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

const BODY_COFFEE_0 = [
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

const BODY_COFFEE_1 = [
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

const BODY_CELEBRATE_0 = [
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

function applyRoleCollarPin(bodyRows: string[]): string[] {
  const out = bodyRows.map((r) => r.split(""));
  // Small crisp 2px role pin on the scarf collar (row 1 of body, or row 2 when bobbed)
  const targetRow = out[1]?.[4] === "S" ? 1 : out[2]?.[4] === "S" ? 2 : -1;
  if (targetRow >= 0) {
    out[targetRow][4] = "P";
    out[targetRow][5] = "P";
  }
  return out.map((chars) => chars.join(""));
}

function mirrorRows(rows: string[]): string[] {
  return rows.map((r) => r.split("").reverse().join(""));
}

function roleAccentColor(role: BotRole): string {
  switch (role) {
    case "scout": return "#38bdf8";
    case "writer": return "#f59e0b";
    case "engineer": return "#4ade80";
  }
}

export function getPonySprite(
  avatarId: string,
  role: BotRole,
  frame: PonyFrameKey,
  facing: -1 | 1,
  _palInput?: PonyPaletteInput,
): HTMLCanvasElement {
  const species = resolveAnimalSpecies(avatarId);
  const key = `animal:${species.id}:${role}:${frame}:${facing}`;
  const existing = cache.get(key);
  if (existing) return existing;

  let head = species.heads.open;
  let body = BODY_IDLE_0;

  switch (frame) {
    case "idle_0":
      head = species.heads.open;
      body = BODY_IDLE_0;
      break;
    case "idle_1":
      head = species.heads.open;
      body = BODY_IDLE_1;
      break;
    case "idle_blink":
      head = species.heads.blink;
      body = BODY_IDLE_0;
      break;
    case "walk_0":
      head = species.heads.open;
      body = BODY_WALK_0;
      break;
    case "walk_1":
    case "walk_3":
      head = species.heads.open;
      body = BODY_IDLE_1;
      break;
    case "walk_2":
      head = species.heads.open;
      body = BODY_WALK_2;
      break;
    case "work_0":
      head = species.heads.open;
      body = BODY_WORK_0;
      break;
    case "work_1":
      head = species.heads.open;
      body = BODY_WORK_1;
      break;
    case "work_2":
      head = species.heads.open;
      body = BODY_WORK_2;
      break;
    case "nap_0":
      head = species.heads.blink;
      body = BODY_IDLE_0;
      break;
    case "nap_1":
      head = species.heads.blink;
      body = BODY_IDLE_1;
      break;
    case "coffee_0":
      head = species.heads.open;
      body = BODY_COFFEE_0;
      break;
    case "coffee_1":
      head = species.heads.happy;
      body = BODY_COFFEE_1;
      break;
    case "alert_0":
    case "alert_1":
      head = species.heads.alert;
      body = BODY_IDLE_0;
      break;
    case "celebrate_0":
      head = species.heads.happy;
      body = BODY_CELEBRATE_0;
      break;
    case "celebrate_1":
      head = species.heads.happy;
      body = BODY_IDLE_1;
      break;
  }

  let rows = [...head, ...applyRoleCollarPin(body)];
  if (facing < 0) rows = mirrorRows(rows);

  const pal = buildColorMap(species.palette, roleAccentColor(role));
  const sprite = compileSprite(rows, pal);
  cacheSprite(key, sprite);
  return sprite;
}

export function getMicroIcon(name: "z" | "alert" | "check" | "envelope" | "coffee_steam"): HTMLCanvasElement {
  const key = `icon:${name}`;
  const existing = cache.get(key);
  if (existing) return existing;

  let rows: string[];
  let pal: Record<string, string>;

  if (name === "z") {
    rows = [
      "OOOOO",
      "OAAA.",
      "..AO.",
      ".AO..",
      "OAAAO",
      "OOOOO",
    ];
    pal = { O: "#182032", A: "#bfd8ff" };
  } else if (name === "alert") {
    rows = [
      ".OOO.",
      "ORRRO",
      "ORWRO",
      "ORWRO",
      "ORRRO",
      ".ORO.",
      "ORWRO",
      ".OOO.",
    ];
    pal = { O: "#1a1212", R: "#ef4444", W: "#fff7ed" };
  } else if (name === "check") {
    rows = [
      ".OOOOOO.",
      "OGGGGGGO",
      "OGGGGWWG",
      "OGWWGGWG",
      "OGGWWGGO",
      "OGGGGGGO",
      ".OOOOOO.",
    ];
    pal = { O: "#122117", G: "#22c55e", W: "#ffffff" };
  } else if (name === "envelope") {
    rows = [
      "OOOOOOOO",
      "OWWWWWWO",
      "OWOYYOWO",
      "OWWOOWWO",
      "OWWWWWWO",
      "OOOOOOOO",
    ];
    pal = { O: "#1a1814", W: "#fff8eb", Y: "#f59e0b" };
  } else {
    rows = [
      ".S.",
      "S..",
      ".S.",
      "..S",
    ];
    pal = { S: "#e5ded2" };
  }

  const sprite = compileSprite(rows, pal);
  cache.set(key, sprite);
  return sprite;
}
