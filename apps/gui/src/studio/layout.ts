import type { BotRecord, DeliveryTarget } from "../api";
import { resolveAnimalSpecies } from "./animal-sprites";
import type {
  AvatarPalette,
  BeaconPylon,
  BotRole,
  DeskSlot,
  LoungeSlot,
  WorldPoint,
} from "./types";

export const WORLD_W = 480;
export const WORLD_H = 270;
export const DISPATCH_POS: WorldPoint = { x: 448, y: 88 };

export const LOUNGE_SLOTS: LoungeSlot[] = [
  { id: "coffee-1", x: 42, y: 117, kind: "coffee" },
  { id: "coffee-2", x: 74, y: 117, kind: "coffee" },
  { id: "sofa-1", x: 60, y: 234, kind: "sofa" },
  { id: "sofa-2", x: 86, y: 234, kind: "sofa" },
  { id: "sofa-3", x: 112, y: 212, kind: "sofa" },
  { id: "win-1", x: 216, y: 102, kind: "window" },
  { id: "win-2", x: 272, y: 102, kind: "window" },
];

export function avatarPaletteFor(avatarId?: string): AvatarPalette {
  const { palette } = resolveAnimalSpecies(avatarId);
  return {
    coat: palette.coat,
    coatShade: palette.coatShade,
    scarf: palette.scarf,
    scarfShade: palette.scarfShade,
    accent: palette.accent,
    cheek: palette.cheek,
  };
}

export function roleForBot(bot: BotRecord): BotRole {
  const sources = bot.spec?.sources ?? [];
  if (
    bot.bot_type === "agent_task" ||
    bot.bot_type === "custom" ||
    sources.some((s) => s.adapter === "agent")
  ) {
    return "writer";
  }
  if (bot.bot_type === "cli_task" || sources.some((s) => s.adapter === "cli")) {
    return "engineer";
  }
  return "scout";
}

export function roleLabel(role: BotRole): string {
  switch (role) {
    case "writer": return "AI 写作台";
    case "engineer": return "脚本终端";
    case "scout": return "观测探针";
  }
}

export function shortBotName(name: string): string {
  return name.length > 10 ? `${name.slice(0, 9)}…` : name;
}

export function channelColor(channel: string): string {
  switch (channel) {
    case "feishu": return "#4f8ff7";
    case "dingtalk": return "#22b8cf";
    case "wecom": return "#37b24d";
    case "generic": return "#e5a93c";
    default: return "#9aa5b5";
  }
}

export interface StudioViewport {
  scale: number;
  offsetX: number;
  offsetY: number;
}

/** Full-bleed edge-to-edge cover mapping keeping north windows & center desks framed. */
export function computeViewport(viewW: number, viewH: number): StudioViewport {
  const scale = Math.max(viewW / WORLD_W, viewH / WORLD_H);
  const drawnW = WORLD_W * scale;
  const drawnH = WORLD_H * scale;
  const offsetX = (viewW - drawnW) * 0.5;
  const offsetY = Math.min(0, Math.max(viewH - drawnH, (viewH - drawnH) * 0.35));
  return { scale, offsetX, offsetY };
}

/** Seat sits behind desk facing south toward the camera so face & typing hooves stay visible. */
export function seatForDesk(desk: Pick<DeskSlot, "x" | "y">): WorldPoint {
  return { x: desk.x, y: desk.y - 6 };
}

/** Place chained bots next to each other in neat orthographic horizontal rows in the center zone. */
export function computeDeskLayout(bots: BotRecord[]): DeskSlot[] {
  const byId = new Map(bots.map((b) => [b.id, b]));
  const upstreamOf = (b: BotRecord): string | null => {
    const ct = b.config.chain_trigger;
    if (ct?.enabled && ct.upstream_bot_id && ct.upstream_bot_id !== b.id && byId.has(ct.upstream_bot_id)) {
      return ct.upstream_bot_id;
    }
    return null;
  };

  const ordered: Array<{ bot: BotRecord; upstreamId: string | null }> = [];
  const visited = new Set<string>();
  const childrenByParent = new Map<string, BotRecord[]>();
  const roots: BotRecord[] = [];

  for (const b of bots) {
    const up = upstreamOf(b);
    if (up) {
      const list = childrenByParent.get(up) ?? [];
      list.push(b);
      childrenByParent.set(up, list);
    } else {
      roots.push(b);
    }
  }

  const dfs = (b: BotRecord, up: string | null) => {
    if (visited.has(b.id)) return;
    visited.add(b.id);
    ordered.push({ bot: b, upstreamId: up });
    for (const child of childrenByParent.get(b.id) ?? []) {
      dfs(child, b.id);
    }
  };
  for (const r of roots) dfs(r, null);
  for (const b of bots) dfs(b, upstreamOf(b));

  const count = ordered.length;
  if (count === 0) return [];

  let rowYs: number[];
  let maxPerRow: number;
  let stepX: number;
  let minX = 154;
  let maxX = 412;

  if (count <= 3) {
    rowYs = [158];
    maxPerRow = count;
    stepX = 80;
  } else if (count <= 8) {
    rowYs = [126, 192];
    maxPerRow = 4;
    stepX = 72;
  } else if (count <= 12) {
    rowYs = [114, 166, 218];
    maxPerRow = 4;
    stepX = 72;
  } else {
    rowYs = [110, 152, 194, 232];
    maxPerRow = Math.max(5, Math.ceil(count / rowYs.length));
    minX = 142;
    maxX = 422;
    stepX = Math.floor((maxX - minX) / Math.max(1, maxPerRow - 1));
  }

  const centerSpanX = (minX + maxX) * 0.5;
  return ordered.map((entry, idx) => {
    const rowIdx = Math.min(rowYs.length - 1, Math.floor(idx / maxPerRow));
    const colIdx = idx % maxPerRow;
    const itemsInRow = rowIdx === rowYs.length - 1
      ? Math.max(1, Math.min(maxPerRow, count - rowIdx * maxPerRow))
      : Math.min(maxPerRow, count - rowIdx * maxPerRow);
    const totalRowW = (itemsInRow - 1) * stepX;
    const x = Math.round(centerSpanX - totalRowW * 0.5 + colIdx * stepX);
    const y = rowYs[rowIdx];
    return {
      botId: entry.bot.id,
      x,
      y,
      role: roleForBot(entry.bot),
      chainUpstreamId: entry.upstreamId,
    };
  });
}

/** Orthogonal 90-degree floor cable connecting upstream and downstream desks. */
export function buildOrthogonalCable(from: DeskSlot, to: DeskSlot): WorldPoint[] {
  const p0: WorldPoint = { x: from.x, y: from.y + 8 };
  const pEnd: WorldPoint = { x: to.x, y: to.y + 8 };
  if (Math.abs(p0.y - pEnd.y) <= 2) {
    return [p0, { x: p0.x, y: p0.y + 14 }, { x: pEnd.x, y: p0.y + 14 }, pEnd];
  }
  const midY = Math.round((p0.y + pEnd.y) * 0.5);
  return [p0, { x: p0.x, y: midY }, { x: pEnd.x, y: midY }, pEnd];
}

/** Build an aisle-friendly orthogonal path so walking ponies step around desk rows cleanly. */
export function buildWalkPath(from: WorldPoint, to: WorldPoint): WorldPoint[] {
  const dist = Math.hypot(to.x - from.x, to.y - from.y);
  if (dist < 28) return [{ ...to }];
  const corridorX = 128;
  // Route cleanly through main corridor aisles (top aisle y=104 or lower hallway y=202) to avoid slicing through desks
  const crossesZone = (from.x < corridorX) !== (to.x < corridorX);
  const hallY = to.y > 170 || from.y > 170 ? 202 : 108;
  if (crossesZone) {
    return [
      { x: corridorX, y: Math.round(from.y) },
      { x: corridorX, y: hallY },
      { x: Math.round(to.x), y: hallY },
      { x: Math.round(to.x), y: Math.round(to.y) },
    ];
  }
  return [
    { x: Math.round(from.x), y: hallY },
    { x: Math.round(to.x), y: hallY },
    { x: Math.round(to.x), y: Math.round(to.y) },
  ];
}

export function computeBeaconPylons(targets: DeliveryTarget[]): BeaconPylon[] {
  const enabled = targets.filter((t) => t.enabled && t.url.trim());
  const list = enabled.length
    ? enabled.slice(0, 4).map((t) => ({ id: t.id, channel: t.channel, label: t.name || t.id }))
    : [{ id: "file", channel: "file", label: "本地存档" }];
  return list.map((item, idx) => ({
    id: item.id,
    channel: item.channel,
    label: item.label,
    color: channelColor(item.channel),
    x: DISPATCH_POS.x - 12 + idx * 8,
    y: DISPATCH_POS.y,
    pulse: 0,
  }));
}
