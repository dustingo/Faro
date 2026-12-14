import type { BeaconPylon, BotRole } from "./types";

const deskCache = new Map<string, HTMLCanvasElement>();
const chairCache = new Map<string, HTMLCanvasElement>();

function makePixelCanvas(w: number, h: number): [HTMLCanvasElement, CanvasRenderingContext2D | null] {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return [c, c.getContext("2d")];
}

/**
 * 3/4 top-down pixel desk (`46 x 22` logical px).
 * Drawn in front of the seated pony's legs (`sortY = desk.y + 4`), with
 * an angled sleek monitor on one corner + keyboard & role prop on the desktop,
 * keeping the center-top open so the pony's face & typing hooves stay visible!
 */
export function getPixelDeskSprite(theme: "dark" | "light", role: BotRole): HTMLCanvasElement {
  const key = `${theme}:${role}`;
  const existing = deskCache.get(key);
  if (existing) return existing;

  const [c, ctx] = makePixelCanvas(46, 22);
  if (!ctx) return c;

  const isLight = theme === "light";
  const outline = "#161412";
  const topWood = isLight ? "#cfa97e" : "#5e4637";
  const topHi = isLight ? "#dfc09a" : "#705543";
  const frontWood = isLight ? "#ab8259" : "#423025";
  const legWood = isLight ? "#7c5c40" : "#2b1f18";

  // Soft floor shadow
  ctx.fillStyle = "rgba(0,0,0,0.22)";
  ctx.fillRect(2, 18, 42, 4);

  // Desk legs (front left & right)
  ctx.fillStyle = outline;
  ctx.fillRect(3, 15, 4, 6);
  ctx.fillRect(39, 15, 4, 6);
  ctx.fillStyle = legWood;
  ctx.fillRect(4, 15, 2, 5);
  ctx.fillRect(40, 15, 2, 5);

  // Outer frame
  ctx.fillStyle = outline;
  ctx.fillRect(1, 3, 44, 14);

  // Top surface
  ctx.fillStyle = topWood;
  ctx.fillRect(2, 4, 42, 8);
  ctx.fillStyle = topHi;
  ctx.fillRect(2, 4, 42, 2);

  // Front beveled edge
  ctx.fillStyle = outline;
  ctx.fillRect(2, 12, 42, 1);
  ctx.fillStyle = frontWood;
  ctx.fillRect(2, 13, 42, 3);
  // Subtle drawer handles
  ctx.fillStyle = topHi;
  ctx.fillRect(8, 14, 4, 1);
  ctx.fillRect(34, 14, 4, 1);

  // Keyboard & mouse pad centered slightly toward top-middle where pony hooves type
  ctx.fillStyle = "#222630";
  ctx.fillRect(17, 6, 12, 4);
  ctx.fillStyle = "#485164";
  ctx.fillRect(18, 7, 10, 2);
  // Mouse pad + tiny mouse
  ctx.fillStyle = "#2e3645";
  ctx.fillRect(30, 7, 4, 4);
  ctx.fillStyle = "#8a94a8";
  ctx.fillRect(31, 8, 2, 2);

  // Role personal prop on right corner of desk (leaves x 3..16 free for monitor!)
  if (role === "scout") {
    // Mini desk plant / radar dish accent
    ctx.fillStyle = outline;
    ctx.fillRect(36, 4, 6, 6);
    ctx.fillStyle = "#b8744c";
    ctx.fillRect(37, 7, 4, 2);
    ctx.fillStyle = "#4d8a59";
    ctx.fillRect(37, 5, 4, 2);
    ctx.fillStyle = "#76b87f";
    ctx.fillRect(38, 4, 2, 2);
  } else if (role === "writer") {
    // Open notebook + warm brass mini mug
    ctx.fillStyle = "#e6dfd2";
    ctx.fillRect(35, 5, 7, 5);
    ctx.fillStyle = "#94a3b8";
    ctx.fillRect(38, 6, 1, 3);
    ctx.fillStyle = "#d99b52";
    ctx.fillRect(37, 7, 1, 1);
  } else {
    // Engineer dual small drive/mug
    ctx.fillStyle = "#252c38";
    ctx.fillRect(35, 5, 6, 5);
    ctx.fillStyle = "#4ade80";
    ctx.fillRect(36, 6, 2, 1);
    ctx.fillStyle = "#e5dfd3";
    ctx.fillRect(38, 8, 2, 2);
  }

  deskCache.set(key, c);
  return c;
}

/** Draw live pixel monitor on the left corner of the desk `(deskX - 18, deskY - 9)` so pony's face isn't occluded. */
export function drawPixelMonitor(
  ctx: CanvasRenderingContext2D,
  deskX: number,
  deskY: number,
  role: BotRole,
  active: boolean,
  error: boolean,
  timeSec: number,
): void {
  const mx = Math.round(deskX - 20);
  const my = Math.round(deskY - 12);

  const glowColor = error
    ? "#ef4444"
    : role === "scout"
      ? "#38bdf8"
      : role === "writer"
        ? "#f59e0b"
        : "#4ade80";

  // Monitor stand
  ctx.fillStyle = "#161412";
  ctx.fillRect(mx + 6, my + 12, 4, 3);
  ctx.fillRect(mx + 4, my + 14, 8, 2);

  // Monitor frame
  ctx.fillStyle = "#161412";
  ctx.fillRect(mx + 1, my + 1, 14, 11);
  ctx.fillStyle = "#313847";
  ctx.fillRect(mx + 2, my + 2, 12, 9);

  // Screen interior
  ctx.fillStyle = active ? "#111827" : error ? "#2a1215" : "#1a1f29";
  ctx.fillRect(mx + 3, my + 3, 10, 7);

  if (error) {
    const blink = Math.floor(timeSec * 4) % 2 === 0;
    ctx.fillStyle = blink ? "#ef4444" : "#991b1b";
    ctx.fillRect(mx + 4, my + 5, 8, 3);
  } else if (active) {
    // Animated scrolling pixel code/bars
    const step = Math.floor(timeSec * 6);
    ctx.fillStyle = glowColor;
    ctx.fillRect(mx + 4, my + 4, 4 + ((step * 3) % 5), 1);
    ctx.fillStyle = "rgba(255,255,255,0.75)";
    ctx.fillRect(mx + 4, my + 6, 3 + (((step + 2) * 5) % 6), 1);
    ctx.fillStyle = glowColor;
    ctx.fillRect(mx + 4, my + 8, 2 + (((step + 1) * 4) % 7), 1);

    // Subtle soft screen cast onto keyboard area
    ctx.fillStyle = role === "scout"
      ? "rgba(56, 189, 248, 0.14)"
      : role === "writer"
        ? "rgba(245, 158, 11, 0.14)"
        : "rgba(74, 222, 128, 0.14)";
    ctx.fillRect(mx + 3, my + 12, 14, 6);
  } else {
    // Standby LED pixel
    ctx.fillStyle = "#64748b";
    ctx.fillRect(mx + 11, my + 8, 1, 1);
  }
}

/** Swivel chair placed directly behind the pony `(seatX, seatY)`. */
export function getPixelChairSprite(theme: "dark" | "light"): HTMLCanvasElement {
  const existing = chairCache.get(theme);
  if (existing) return existing;
  const [c, ctx] = makePixelCanvas(16, 16);
  if (!ctx) return c;
  const isLight = theme === "light";
  const outline = "#161412";
  const cushion = isLight ? "#596579" : "#2f3747";
  const cushionHi = isLight ? "#728099" : "#404b60";

  ctx.fillStyle = outline;
  ctx.fillRect(3, 1, 10, 10);
  ctx.fillStyle = cushion;
  ctx.fillRect(4, 2, 8, 8);
  ctx.fillStyle = cushionHi;
  ctx.fillRect(4, 2, 8, 2);
  chairCache.set(theme, c);
  return c;
}

/** Orthogonal floor cable connecting chained upstream/downstream desks. */
export function drawFloorCable(
  ctx: CanvasRenderingContext2D,
  pts: Array<{ x: number; y: number }>,
  theme: "dark" | "light",
): void {
  if (pts.length < 2) return;
  ctx.save();
  ctx.strokeStyle = theme === "light" ? "rgba(59, 130, 246, 0.34)" : "rgba(96, 165, 250, 0.30)";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(Math.round(pts[0].x), Math.round(pts[0].y));
  for (let i = 1; i < pts.length; i++) {
    ctx.lineTo(Math.round(pts[i].x), Math.round(pts[i].y));
  }
  ctx.stroke();

  // Junction socket dots at endpoints
  ctx.fillStyle = theme === "light" ? "#3b82f6" : "#60a5fa";
  const p0 = pts[0];
  const pN = pts[pts.length - 1];
  ctx.fillRect(Math.round(p0.x) - 1, Math.round(p0.y) - 1, 3, 3);
  ctx.fillRect(Math.round(pN.x) - 1, Math.round(pN.y) - 1, 3, 3);
  ctx.restore();
}

/** Overlay pulsing LED indicators on the top-right dispatch server rack when notifying. */
export function drawServerConsoleLeds(
  ctx: CanvasRenderingContext2D,
  pylons: BeaconPylon[],
  timeSec: number,
): void {
  for (let i = 0; i < pylons.length; i++) {
    const py = pylons[i];
    const lx = Math.round(py.x);
    const ly = Math.round(py.y);
    const activePulse = py.pulse > 0.02;
    const idleTwinkle = Math.floor(timeSec * 1.5 + i * 1.7) % 3 === 0;
    ctx.fillStyle = activePulse ? py.color : idleTwinkle ? py.color : "#334155";
    ctx.fillRect(lx, ly, 3, 2);
    if (activePulse) {
      ctx.fillStyle = "rgba(255,255,255,0.7)";
      ctx.fillRect(lx - 1, ly - 1, 5, 4);
      ctx.fillStyle = py.color;
      ctx.fillRect(lx, ly, 3, 2);
    }
  }
}
