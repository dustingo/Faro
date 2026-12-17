import officeDarkUrl from "./assets/office-dark.webp";
import officeLightUrl from "./assets/office-light.webp";
import {
  buildOrthogonalCable,
  computeViewport,
  seatForDesk,
  type StudioViewport,
  WORLD_H,
  WORLD_W,
} from "./layout";
import { getMicroIcon, getPonySprite, type PonyFrameKey } from "./pixel-art";
import {
  drawFloorCable,
  drawPixelMonitor,
  drawServerConsoleLeds,
  getPixelChairSprite,
  getPixelDeskSprite,
} from "./pixel-props";
import type { DioramaWorld } from "./sim";
import type { BotActor, ConduitPacket, DeskSlot } from "./types";

function packetPoint(pkt: ConduitPacket): { x: number; y: number } {
  const segs = pkt.path.length - 1;
  if (segs <= 0) return pkt.path[0] ?? { x: 0, y: 0 };
  const scaled = Math.min(segs - 0.0001, Math.max(0, pkt.progress * segs));
  const i = Math.floor(scaled);
  const frac = scaled - i;
  const a = pkt.path[i];
  const b = pkt.path[i + 1];
  return { x: a.x + (b.x - a.x) * frac, y: a.y + (b.y - a.y) * frac };
}

function choosePonyFrame(actor: BotActor, timeSec: number): PonyFrameKey {
  const t = timeSec + actor.phaseOffset;
  switch (actor.state) {
    case "walking_idle":
    case "to_desk": {
      const idx = Math.floor(actor.walkPhase) % 4;
      return (`walk_${idx}`) as PonyFrameKey;
    }
    case "working":
    case "judging":
    case "notifying": {
      // Let the body, monitor and tiny status cues breathe together instead of flickering at a fixed rate.
      const rate = actor.state === "judging" ? 3.5 : actor.state === "notifying" ? 5.5 : 5;
      const idx = Math.floor(t * rate) % 3;
      return (`work_${idx}`) as PonyFrameKey;
    }
    case "idle_coffee":
      return Math.floor(t * 1.4) % 4 === 0 ? "coffee_1" : "coffee_0";
    case "idle_nap":
    case "sleeping":
      return Math.floor(t * 1.3) % 2 === 0 ? "nap_0" : "nap_1";
    case "celebrating":
      return Math.floor(t * 4) % 2 === 0 ? "celebrate_0" : "celebrate_1";
    case "repairing":
      return Math.floor(t * 4) % 2 === 0 ? "alert_0" : "alert_1";
    default: {
      const blinkCycle = t % 4.8;
      if (blinkCycle > 4.62) return "idle_blink";
      return Math.floor(t * 1.5) % 2 === 0 ? "idle_0" : "idle_1";
    }
  }
}

function drawRoundedPill(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
): void {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}

export class DioramaRenderer {
  private pixelCanvas: HTMLCanvasElement | null = null;
  private staticCanvas: HTMLCanvasElement | null = null;
  private staticKey = "";
  private darkBg: HTMLImageElement;
  private lightBg: HTMLImageElement;
  private darkBgRequested = false;
  private lightBgRequested = false;
  private deskById = new Map<string, DeskSlot>();
  private actorById = new Map<string, BotActor>();
  private placed: Array<{ x: number; y: number; w: number; h: number }> = [];
  private lastVp: StudioViewport = { scale: 1, offsetX: 0, offsetY: 0 };
  private nameplateRects: Array<{ botId: string; x: number; y: number; w: number; h: number }> = [];
  private onAssetLoadCallback: (() => void) | null = null;

  constructor() {
    this.darkBg = new Image();
    this.lightBg = new Image();
    const fire = () => {
      this.staticKey = "";
      this.onAssetLoadCallback?.();
    };
    this.darkBg.onload = fire;
    this.lightBg.onload = fire;
  }

  private ensureBg(theme: "dark" | "light"): HTMLImageElement {
    if (theme === "light") {
      if (!this.lightBgRequested) {
        this.lightBgRequested = true;
        this.lightBg.src = officeLightUrl;
      }
      return this.lightBg;
    }
    if (!this.darkBgRequested) {
      this.darkBgRequested = true;
      this.darkBg.src = officeDarkUrl;
    }
    return this.darkBg;
  }

  disposeBuffers(): void {
    if (this.pixelCanvas) {
      this.pixelCanvas.width = 0;
      this.pixelCanvas.height = 0;
      this.pixelCanvas = null;
    }
    if (this.staticCanvas) {
      this.staticCanvas.width = 0;
      this.staticCanvas.height = 0;
      this.staticCanvas = null;
    }
    this.staticKey = "";
    this.nameplateRects.length = 0;
  }

  setOnAssetLoad(cb: () => void): void {
    this.onAssetLoadCallback = cb;
  }

  hitTestActor(world: DioramaWorld, sx: number, sy: number): BotActor | null {
    // 1. Check visible nameplates top-to-bottom first so clicking a visible label always matches that Bot.
    for (let i = this.nameplateRects.length - 1; i >= 0; i--) {
      const r = this.nameplateRects[i];
      if (sx >= r.x && sx <= r.x + r.w && sy >= r.y && sy <= r.y + r.h) {
        const hit = world.actors.find((a) => a.botId === r.botId);
        if (hit) return hit;
      }
    }
    // 2. Check actor sprites, preferring the closest sprite center when walking/crowded.
    const vp = this.lastVp;
    const wx = (sx - vp.offsetX) / vp.scale;
    const wy = (sy - vp.offsetY) / vp.scale;
    const sorted = world.actors.slice().sort((a, b) => b.y - a.y);
    let best: BotActor | null = null;
    let bestDist = Infinity;
    for (const actor of sorted) {
      if (Math.abs(wx - actor.x) <= 13 && wy >= actor.y - 18 && wy <= actor.y + 10) {
        const dist = Math.hypot(wx - actor.x, wy - (actor.y - 4));
        if (dist < bestDist) {
          bestDist = dist;
          best = actor;
        }
      }
    }
    return best;
  }

  render(
    ctx: CanvasRenderingContext2D,
    world: DioramaWorld,
    viewW: number,
    viewH: number,
    _dpr: number,
    theme: "dark" | "light",
    selectedBotId: string | null,
    unread: ReadonlySet<string>,
  ): void {
    if (!this.pixelCanvas) {
      this.pixelCanvas = document.createElement("canvas");
      this.pixelCanvas.width = WORLD_W;
      this.pixelCanvas.height = WORLD_H;
    }
    const pctx = this.pixelCanvas.getContext("2d");
    if (!pctx) return;
    pctx.imageSmoothingEnabled = false;

    const vp = computeViewport(viewW, viewH);
    this.lastVp = vp;
    const isLight = theme === "light";

    // 1–2. Static room backdrop + orthogonal floor cables (cached offscreen unless layout/theme changes)
    const bgImg = this.ensureBg(theme);
    const bgLoaded = bgImg.complete && bgImg.naturalWidth > 0 ? 1 : 0;
    let cableSig = `${theme}:${bgLoaded}:`;
    this.deskById.clear();
    for (const desk of world.desks) {
      this.deskById.set(desk.botId, desk);
      cableSig += `${desk.botId}@${desk.x},${desk.y}>${desk.chainUpstreamId ?? ""};`;
    }
    if (!this.staticCanvas) {
      this.staticCanvas = document.createElement("canvas");
      this.staticCanvas.width = WORLD_W;
      this.staticCanvas.height = WORLD_H;
    }
    if (this.staticKey !== cableSig) {
      const sctx = this.staticCanvas.getContext("2d");
      if (sctx) {
        sctx.imageSmoothingEnabled = false;
        sctx.fillStyle = isLight ? "#ded5c4" : "#222026";
        sctx.fillRect(0, 0, WORLD_W, WORLD_H);
        if (bgLoaded) {
          sctx.drawImage(bgImg, 0, 0, WORLD_W, WORLD_H);
        }
        for (const desk of world.desks) {
          if (desk.chainUpstreamId) {
            const up = this.deskById.get(desk.chainUpstreamId);
            if (up) {
              drawFloorCable(sctx, buildOrthogonalCable(up, desk), theme);
            }
          }
        }
        this.staticKey = cableSig;
      }
    }
    pctx.drawImage(this.staticCanvas, 0, 0);

    // 3. Server rack LEDs in upper-right console
    drawServerConsoleLeds(pctx, world.pylons, world.timeSec);

    // 4. Chain conduit packets (moving pixel envelope along floor cable)
    const envIcon = getMicroIcon("envelope");
    for (const pkt of world.packets) {
      const pt = packetPoint(pkt);
      const px = Math.round(pt.x);
      const py = Math.round(pt.y);
      pctx.fillStyle = "rgba(245, 158, 11, 0.32)";
      pctx.fillRect(px - 6, py - 5, 12, 10);
      pctx.drawImage(envIcon, px - 4, py - 3);
    }

    // 5. Y-sorted Chairs, Ponies, and Desks
    this.actorById.clear();
    for (const actor of world.actors) {
      this.actorById.set(actor.botId, actor);
    }
    const actorById = this.actorById;
    const chairSprite = getPixelChairSprite(theme);

    interface DrawItem {
      sortY: number;
      draw: () => void;
    }
    const queue: DrawItem[] = [];

    for (const desk of world.desks) {
      const seat = seatForDesk(desk);
      const actor = actorById.get(desk.botId);
      const isWorking = actor
        ? actor.state === "working" || actor.state === "judging" || actor.state === "notifying"
        : false;
      const isError = actor ? (actor.state === "repairing" || (!isWorking && actor.lastStatus==="failed")) : false;

      // Swivel chair behind seated pony
      queue.push({
        sortY: seat.y - 4,
        draw: () => {
          pctx.drawImage(chairSprite, Math.round(seat.x - 8), Math.round(seat.y - 6));
        },
      });

      // Desk in front of seated pony's legs (occupies desk.y - 5 .. desk.y + 15)
      queue.push({
        sortY: desk.y + 3,
        draw: () => {
          const deskSprite = getPixelDeskSprite(theme, desk.role);
          pctx.drawImage(deskSprite, Math.round(desk.x - 23), Math.round(desk.y - 6));
          drawPixelMonitor(pctx, desk.x, desk.y, desk.role, isWorking, isError, world.timeSec);
        },
      });
    }

    for (const actor of world.actors) {
      queue.push({
        sortY: actor.y,
        draw: () => {
          const frame = choosePonyFrame(actor, world.timeSec);
          const sprite = getPonySprite(actor.avatarId, actor.role, frame, actor.facing, actor.palette);
          const ax = Math.round(actor.x - 9);
          const t = world.timeSec + actor.phaseOffset;
          const motionY = actor.state === "working" || actor.state === "judging"
            ? Math.round(Math.sin(t * 3.2) * 0.7)
            : actor.state === "celebrating"
              ? Math.round(Math.sin(t * 7) * 1.4)
              : 0;
          const ay = Math.round(actor.y - 14 + motionY);
          // Subtle floor shadow under wandering or lounging ponies
          if (!actor.state.startsWith("work") && actor.state !== "idle_nap" && actor.state !== "sleeping") {
            pctx.fillStyle = "rgba(0,0,0,0.20)";
            const shadowWidth = actor.state === "celebrating" ? 10 : 12;
            pctx.fillRect(Math.round(actor.x - shadowWidth / 2), Math.round(actor.y + 4), shadowWidth, 3);
          }

          if (actor.state === "celebrating") {
            const burst = (t * 1.6) % 1;
            const spread = Math.round(2 + burst * 9);
            pctx.fillStyle = burst < 0.5 ? "#fbbf24" : "#60a5fa";
            pctx.fillRect(Math.round(actor.x - spread), Math.round(ay - 4 + burst * 8), 2, 2);
            pctx.fillStyle = burst < 0.5 ? "#34d399" : "#f472b6";
            pctx.fillRect(Math.round(actor.x + spread - 1), Math.round(ay - 2 + burst * 6), 2, 2);
          }
          pctx.drawImage(sprite, ax, ay);
          if(unread.has(actor.botId)) pctx.drawImage(envIcon,ax-4,ay-5);
          if(actor.lastStatus==="failed" && actor.state!=="repairing") pctx.drawImage(getMicroIcon("alert"), ax+14,ay-5);

          // Micro pixel status icons above head
          if (actor.state === "idle_nap" || actor.state === "sleeping") {
            const zIcon = getMicroIcon("z");
            const bob1 = (t * 0.9) % 1;
            const bob2 = (t * 0.9 + 0.5) % 1;
            pctx.drawImage(zIcon, Math.round(actor.x + 5), Math.round(ay - 2 - bob1 * 6));
            pctx.drawImage(zIcon, Math.round(actor.x + 10), Math.round(ay - 5 - bob2 * 6));
          } else if (actor.state === "idle_coffee") {
            const steam = getMicroIcon("coffee_steam");
            const rise = (t * 1.1) % 1;
            pctx.drawImage(steam, Math.round(actor.x + 5), Math.round(ay + 11 - rise * 5));
          } else if (actor.state === "repairing") {
            const alertIcon = getMicroIcon("alert");
            const pulseY = Math.round(Math.sin(t * 6));
            pctx.drawImage(alertIcon, Math.round(actor.x + 5), Math.round(ay - 6 + pulseY));
          } else if (actor.state === "celebrating") {
            const okIcon = getMicroIcon("check");
            pctx.drawImage(okIcon, Math.round(actor.x - 4), Math.round(ay - 9));
          } else if (actor.hasAttention) {
            const alertIcon = getMicroIcon("alert");
            const pulseY = Math.round(Math.sin(t * 4));
            pctx.drawImage(alertIcon, Math.round(actor.x + 7), Math.round(ay - 4 + pulseY));
          }
        },
      });
    }

    queue.sort((a, b) => a.sortY - b.sortY);
    for (const item of queue) item.draw();

    // 6. Flying dispatch envelopes to top-right server console
    for (const pl of world.planes) {
      if (pl.progress < 0 || pl.progress > 1) continue;
      const p = pl.progress;
      const px = pl.from.x + (pl.to.x - pl.from.x) * p;
      const py = pl.from.y + (pl.to.y - pl.from.y) * p - Math.sin(p * Math.PI) * 26;
      const rx = Math.round(px);
      const ry = Math.round(py);
      // Colored pixel trail dot
      const prevP = Math.max(0, p - 0.08);
      const tx = Math.round(pl.from.x + (pl.to.x - pl.from.x) * prevP);
      const ty = Math.round(pl.from.y + (pl.to.y - pl.from.y) * prevP - Math.sin(prevP * Math.PI) * 26);
      pctx.fillStyle = pl.color;
      pctx.fillRect(tx - 1, ty - 1, 3, 3);
      pctx.drawImage(envIcon, rx - 4, ry - 3);
    }

    // 7. Blit pixel canvas to screen with strict nearest-neighbor scaling
    ctx.save();
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(
      this.pixelCanvas,
      Math.round(vp.offsetX),
      Math.round(vp.offsetY),
      Math.round(WORLD_W * vp.scale),
      Math.round(WORLD_H * vp.scale),
    );
    ctx.restore();

    // 8. Layer 2: Crisp HiDPI CJK nameplates, selection ring, and speech bubbles
    const toScreen = (wx: number, wy: number) => ({
      x: vp.offsetX + wx * vp.scale,
      y: vp.offsetY + wy * vp.scale,
    });

    const placed = this.placed;
    placed.length = 0;
    const overlaps = (x: number, y: number, w: number, h: number) =>
      placed.some(
        (p) => x < p.x + p.w + 4 && x + w + 4 > p.x && y < p.y + p.h + 3 && y + h + 3 > p.y,
      );

    // Draw selection/hover rings first
    for (const actor of world.actors) {
      const anchor = toScreen(actor.x, actor.y);
      const isSelected = actor.botId === selectedBotId;
      if (actor.hovered || isSelected) {
        ctx.save();
        ctx.strokeStyle = isSelected
          ? (isLight ? "#2563eb" : "#60a5fa")
          : (isLight ? "rgba(37, 99, 235, 0.55)" : "rgba(148, 163, 184, 0.7)");
        ctx.lineWidth = isSelected ? 2 : 1.5;
        ctx.beginPath();
        ctx.roundRect(
          anchor.x - 12 * vp.scale,
          anchor.y - 16 * vp.scale,
          24 * vp.scale,
          24 * vp.scale,
          6,
        );
        ctx.stroke();
        ctx.restore();
      }
    }

    // Only always-show nameplates for active/abnormal/selected actors; idle actors reveal on hover/keyboard focus.
    const isAlwaysVisible = (actor: BotActor) =>
      actor.botId === selectedBotId ||
      actor.state === "working" ||
      actor.state === "judging" ||
      actor.state === "notifying" ||
      actor.state === "repairing";

    const visibleActors = world.actors
      .filter((actor) => isAlwaysVisible(actor) || actor.hovered)
      .sort((a, b) => {
        const aTop = a.hovered || a.botId === selectedBotId ? 1 : 0;
        const bTop = b.hovered || b.botId === selectedBotId ? 1 : 0;
        return aTop - bTop || a.y - b.y || a.x - b.x;
      });

    this.nameplateRects = [];
    ctx.save();
    ctx.font = '600 10.5px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
    for (const actor of visibleActors) {
      const nearOwnDesk =
        actor.state !== "walking_idle" &&
        actor.state !== "to_desk" &&
        Math.hypot(actor.x - actor.seatX, actor.y - actor.seatY) < 6;
      const plateAnchor = nearOwnDesk
        ? toScreen(actor.deskX, actor.deskY + 17)
        : toScreen(actor.x, actor.y + 11);
      const isSelected = actor.botId === selectedBotId;
      const showFull = actor.hovered || isSelected;
      const displayName = showFull ? actor.name : actor.shortName;
      const maxLabelW = Math.max(80, viewW - 36);
      const measuredW = Math.min(maxLabelW, Math.ceil(ctx.measureText(displayName).width));
      const pw = Math.max(actor.labelWidth + 10, measuredW + 22);
      const ph = 18;
      let px = Math.min(viewW - pw - 6, Math.max(6, plateAnchor.x - pw * 0.5));
      let py = Math.min(viewH - ph - 6, Math.max(46, plateAnchor.y));

      // Stagger vertically/horizontally when colliding with an existing nameplate
      if (overlaps(px, py, pw, ph)) {
        const offsets = [
          [0, -(ph + 4)],
          [0, ph + 4],
          [0, -(ph + 4) * 2],
          [0, (ph + 4) * 2],
          [pw * 0.55, 0],
          [-pw * 0.55, 0],
        ];
        for (const [dx, dy] of offsets) {
          const cx = Math.min(viewW - pw - 6, Math.max(6, px + dx));
          const cy = Math.min(viewH - ph - 6, Math.max(46, py + dy));
          if (!overlaps(cx, cy, pw, ph)) {
            px = cx;
            py = cy;
            break;
          }
        }
      }

      placed.push({ x: px, y: py, w: pw, h: ph });
      this.nameplateRects.push({ botId: actor.botId, x: px, y: py, w: pw, h: ph });

      ctx.save();
      ctx.fillStyle = isSelected
        ? (isLight ? "rgba(37, 99, 235, 0.94)" : "rgba(37, 99, 235, 0.92)")
        : (isLight ? "rgba(252, 250, 245, 0.94)" : "rgba(20, 23, 31, 0.90)");
      ctx.strokeStyle = isSelected
        ? "rgba(255,255,255,0.45)"
        : actor.state === "repairing"
          ? "rgba(239, 68, 68, 0.55)"
          : (isLight ? "rgba(32, 28, 22, 0.18)" : "rgba(255, 255, 255, 0.16)");
      ctx.lineWidth = 1;
      drawRoundedPill(ctx, px, py, pw, ph, 9);
      ctx.fill();
      ctx.stroke();

      const dotColor =
        actor.state === "working" || actor.state === "judging" || actor.state === "notifying"
          ? "#3b82f6"
          : actor.state === "repairing"
            ? "#ef4444"
            : actor.state === "celebrating"
              ? "#22c55e"
              : actor.enabled
                ? "#94a3b8"
                : "#64748b";
      ctx.fillStyle = isSelected ? "#ffffff" : dotColor;
      ctx.beginPath();
      ctx.arc(px + 8, py + ph * 0.5, 2.5, 0, Math.PI * 2);
      ctx.fill();

      ctx.font = '600 10.5px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
      ctx.fillStyle = isSelected ? "#ffffff" : (isLight ? "#1e1b18" : "#eef2f7");
      ctx.textBaseline = "middle";
      ctx.textAlign = "left";
      ctx.fillText(displayName, px + 14, py + ph * 0.5 + 0.5, pw - 20);
      ctx.restore();
    }
    ctx.restore();

    // Speech bubbles drawn last with automatic vertical staggering to avoid neighbor overlaps
    const bubbles = world.actors
      .filter((a): a is BotActor & { bubble: NonNullable<BotActor["bubble"]> } => a.bubble !== null)
      .map((actor) => {
        const head = toScreen(actor.x, actor.y - 18);
        const bw = actor.bubble.width;
        const bh = 22;
        const bx = Math.min(viewW - bw - 8, Math.max(8, head.x - bw * 0.5));
        const by = Math.max(54, head.y - bh - 4);
        return { actor, bubble: actor.bubble, bx, by, bw, bh };
      })
      .sort((a, b) => a.bx - b.bx || a.actor.y - b.actor.y);

    for (const item of bubbles) {
      let { bx, by } = item;
      const { bw, bh, bubble } = item;
      const initY = by;
      while (overlaps(bx, by, bw, bh) && by - (bh + 4) >= 50) {
        by -= bh + 4;
      }
      if (overlaps(bx, by, bw, bh)) {
        by = initY;
        while (overlaps(bx, by, bw, bh) && by + bh + 4 <= viewH - bh - 12) {
          by += bh + 4;
        }
      }
      placed.push({ x: bx, y: by, w: bw, h: bh });

      ctx.save();
      const tone = bubble.tone;
      ctx.fillStyle =
        tone === "crit"
          ? (isLight ? "rgba(254, 242, 242, 0.96)" : "rgba(69, 18, 23, 0.94)")
          : tone === "warn"
            ? (isLight ? "rgba(255, 251, 235, 0.96)" : "rgba(64, 42, 14, 0.94)")
            : tone === "ok"
              ? (isLight ? "rgba(240, 253, 244, 0.96)" : "rgba(18, 52, 32, 0.94)")
              : (isLight ? "rgba(255, 255, 255, 0.96)" : "rgba(23, 27, 36, 0.94)");
      ctx.strokeStyle =
        tone === "crit"
          ? "#ef4444"
          : tone === "warn"
            ? "#f59e0b"
            : tone === "ok"
              ? "#22c55e"
              : tone === "active"
                ? "#3b82f6"
                : (isLight ? "rgba(32, 28, 22, 0.16)" : "rgba(255, 255, 255, 0.16)");
      ctx.lineWidth = 1;
      drawRoundedPill(ctx, bx, by, bw, bh, 8);
      ctx.fill();
      ctx.stroke();

      ctx.font = '500 11px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
      ctx.fillStyle = isLight ? "#1e1b18" : "#f1f5f9";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(bubble.text, bx + bw * 0.5, by + bh * 0.5 + 0.5);
      ctx.restore();
    }
  }
}
