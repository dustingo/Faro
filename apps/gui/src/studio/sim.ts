import type {
  BotRecord,
  BotRunProgressEvent,
  BotRunRecord,
  ChainEvent,
  DeliveryTarget,
} from "../api";
import { collectAttentionItems } from "../state";
import {
  avatarPaletteFor,
  buildOrthogonalCable,
  buildWalkPath,
  computeBeaconPylons,
  computeDeskLayout,
  DISPATCH_POS,
  LOUNGE_SLOTS,
  roleForBot,
  seatForDesk,
  shortBotName,
} from "./layout";
import type {
  ActorState,
  BeaconPylon,
  BotActor,
  ConduitPacket,
  DeskSlot,
  LoungeSlot,
  PaperPlane,
} from "./types";

let measureCtx: CanvasRenderingContext2D | null = null;
function measurePillWidth(text: string, font: string, pad = 16): number {
  if (!measureCtx && typeof document !== "undefined") {
    measureCtx = document.createElement("canvas").getContext("2d");
  }
  if (!measureCtx) return Math.ceil(text.length * 11 + pad);
  measureCtx.font = font;
  return Math.ceil(measureCtx.measureText(text).width + pad);
}

const NAME_FONT = '600 10.5px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
const BUBBLE_FONT = '500 11px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';

const SLACK_BUBBLES_COFFEE = ["续杯美式 ☕", "喝口咖啡提提神", "等下一波巡检…"];
const SLACK_BUBBLES_SOFA = ["沙发充电中…", "值班摸鱼中 🐟", "一切风平浪静"];
const SLACK_BUBBLES_WINDOW = ["海港今天很安静", "望望风声…"];

function isIdleActorState(s: ActorState): boolean {
  return s === "idle_nap" || s === "idle_coffee" || s === "idle_lounge" || s === "walking_idle" || s === "sleeping";
}

function loungeKindToState(kind: LoungeSlot["kind"]): ActorState {
  return kind === "coffee" ? "idle_coffee" : "idle_lounge";
}

export class DioramaWorld {
  actors: BotActor[] = [];
  desks: DeskSlot[] = [];
  pylons: BeaconPylon[] = [];
  packets: ConduitPacket[] = [];
  planes: PaperPlane[] = [];
  staticDirty = true;
  timeSec = 0;
  private nextId = 1;
  private latestRunning: Set<string> = new Set();
  private layoutSignature = "";

  syncWorkspace(
    bots: BotRecord[],
    latestRuns: Record<string, BotRunRecord>,
    runningBots: Set<string>,
    deliveryTargets: DeliveryTarget[],
  ): void {
    this.latestRunning = runningBots;
    this.reconcile(bots, latestRuns, runningBots, deliveryTargets);
  }

  reconcile(
    bots: BotRecord[],
    latestRuns: Record<string, BotRunRecord>,
    runningBots: Set<string>,
    deliveryTargets: DeliveryTarget[],
  ): void {
    const attention = new Set(collectAttentionItems().map(item => item.botId));
    const nextDesks = computeDeskLayout(bots);
    for (const desk of nextDesks) {
      const saved = localStorage.getItem("faro_desk_"+desk.botId);
      if (!saved) continue;
      const [x,y]=saved.split(",").map(Number);
      if (x>=142 && x<=425 && y>=109 && y<=237 &&
          nextDesks.every(d=>d===desk || Math.abs(x-d.x)>=48 || Math.abs(y-d.y)>=41)) {
        desk.x=x; desk.y=y;
      }
    }
    const nextPylons = computeBeaconPylons(deliveryTargets);
    const sig =
      nextDesks.map((d) => `${d.botId}@${d.x},${d.y}<-${d.chainUpstreamId ?? ""}`).join("|") +
      "::" +
      nextPylons.map((p) => `${p.id}:${p.color}`).join("|");

    if (sig !== this.layoutSignature) {
      this.layoutSignature = sig;
      this.desks = nextDesks;
      this.pylons = nextPylons;
      this.staticDirty = true;
    }

    const deskByBot = new Map(this.desks.map((d) => [d.botId, d]));
    const prevById = new Map(this.actors.map((a) => [a.botId, a]));
    const claimedSlots = new Set<string>();
    for (const old of this.actors) {
      if (old.loungeSlotId && bots.some((b) => b.id === old.botId)) {
        claimedSlots.add(old.loungeSlotId);
      }
    }

    const tryClaimLounge = (preferKind?: LoungeSlot["kind"]): LoungeSlot | null => {
      const pool = LOUNGE_SLOTS.filter((s) => !claimedSlots.has(s.id));
      if (!pool.length) return null;
      const picked = (preferKind && pool.find((s) => s.kind === preferKind)) || pool[0];
      claimedSlots.add(picked.id);
      return picked;
    };

    this.actors = bots.map((bot, idx) => {
      const desk = deskByBot.get(bot.id) ?? { botId: bot.id, x: 240, y: 158, role: roleForBot(bot), chainUpstreamId: null };
      const seat = seatForDesk(desk);
      const isRunning = runningBots.has(bot.id);
      const hasAttention = attention.has(bot.id);
      const lastSummary = latestRuns[bot.id]?.output.summary ?? (bot.description || "");
      const shortName = shortBotName(bot.name);
      const prev = prevById.get(bot.id);

      if (prev) {
        prev.name = bot.name;
        if (prev.shortName !== shortName) {
          prev.shortName = shortName;
          prev.labelWidth = measurePillWidth(shortName, NAME_FONT, 14);
        }
        prev.desc = bot.description;
        prev.role = desk.role;
        prev.deskX = desk.x;
        prev.deskY = desk.y;
        if ((prev.seatX!==seat.x || prev.seatY!==seat.y) && !prev.loungeSlotId) {
          if (prev.state==="to_desk") prev.waypoints=buildWalkPath(prev,seat);
          else if (prev.state!=="walking_idle") { prev.x=seat.x; prev.y=seat.y; }
        }
        prev.seatX = seat.x;
        prev.seatY = seat.y;
        prev.avatarId = bot.config.avatar ?? "";
        prev.palette = avatarPaletteFor(bot.config.avatar);
        prev.enabled = bot.enabled;
        prev.hasAttention = hasAttention;
        prev.lastStatus = bot.last_status;
        prev.lastSummary = lastSummary;

        if (!bot.enabled && !isRunning && prev.state !== "sleeping") {
          prev.loungeSlotId = null;
          prev.loungeKind = null;
          prev.waypoints = [];
          prev.state = "sleeping";
          prev.x = seat.x;
          prev.y = seat.y;
        } else if (isRunning && isIdleActorState(prev.state)) {
          this.sendActorToDesk(prev, "收到任务");
        }
        return prev;
      }

      // Fresh arrival mix: spread initial idle ponies across coffee, sofa, and desk-napping!
      let initState: ActorState = "idle_nap";
      let x = seat.x;
      let y = seat.y;
      let loungeSlotId: string | null = null;
      let loungeKind: LoungeSlot["kind"] | null = null;

      if (isRunning) {
        initState = "working";
      } else if (!bot.enabled) {
        initState = "sleeping";
      } else if (idx % 3 === 0) {
        const slot = tryClaimLounge("coffee");
        if (slot) {
          x = slot.x;
          y = slot.y;
          loungeSlotId = slot.id;
          loungeKind = slot.kind;
          initState = loungeKindToState(slot.kind);
        }
      } else if (idx % 3 === 2) {
        const slot = tryClaimLounge("sofa");
        if (slot) {
          x = slot.x;
          y = slot.y;
          loungeSlotId = slot.id;
          loungeKind = slot.kind;
          initState = loungeKindToState(slot.kind);
        }
      }

      return {
        botId: bot.id,
        name: bot.name,
        shortName,
        labelWidth: measurePillWidth(shortName, NAME_FONT, 14),
        desc: bot.description,
        role: desk.role,
        avatarId: bot.config.avatar ?? "",
        palette: avatarPaletteFor(bot.config.avatar),
        enabled: bot.enabled,
        x,
        y,
        waypoints: [],
        deskX: desk.x,
        deskY: desk.y,
        seatX: seat.x,
        seatY: seat.y,
        loungeSlotId,
        loungeKind,
        facing: idx % 2 === 0 ? 1 : -1,
        state: initState,
        pendingRunStart: false,
        phaseOffset: idx * 1.43,
        walkPhase: 0,
        workTimer: 0,
        holdTimer: 0,
        hasAttention,
        lastStatus: bot.last_status,
        lastSummary,
        bubble: isRunning ? this.makeBubble("执行中…", "active", 8000) : null,
        hovered: false,
      };
    });
  }

  private makeBubble(
    text: string,
    tone: "normal" | "active" | "warn" | "crit" | "ok",
    durationMs: number,
  ) {
    const clean = text.length > 22 ? `${text.slice(0, 21)}…` : text;
    return {
      text: clean,
      width: measurePillWidth(clean, BUBBLE_FONT, 18),
      tone,
      untilMs: performance.now() + durationMs,
    };
  }

  private sendActorToDesk(actor: BotActor, msg?: string): void {
    actor.loungeSlotId = null;
    actor.loungeKind = null;
    const dist = Math.hypot(actor.seatX - actor.x, actor.seatY - actor.y);
    if (dist <= 3) {
      actor.x = actor.seatX;
      actor.y = actor.seatY;
      actor.waypoints = [];
      actor.pendingRunStart = false;
      actor.state = "working";
    } else {
      actor.pendingRunStart = true;
      actor.state = "to_desk";
      actor.waypoints = buildWalkPath({ x: actor.x, y: actor.y }, { x: actor.seatX, y: actor.seatY });
    }
    if (msg) {
      actor.bubble = this.makeBubble(msg, "active", 5500);
    }
  }

  handleProgressEvent(ev: BotRunProgressEvent): void {
    const actor = this.actors.find((a) => a.botId === ev.bot_id);
    if (!actor) return;
    const msg = ev.message.trim();

    if (ev.phase === "prepare") {
      this.sendActorToDesk(actor, msg || "收到任务");
      return;
    }
    if (ev.phase === "observe") {
      actor.loungeSlotId = null;
      actor.loungeKind = null;
      if (Math.hypot(actor.seatX - actor.x, actor.seatY - actor.y) > 4) {
        actor.pendingRunStart = true;
        actor.state = "to_desk";
        actor.waypoints = buildWalkPath({ x: actor.x, y: actor.y }, { x: actor.seatX, y: actor.seatY });
      } else {
        actor.x = actor.seatX;
        actor.y = actor.seatY;
        actor.waypoints = [];
        actor.state = "working";
      }
      actor.bubble = this.makeBubble(msg || (actor.role === "writer" ? "撰写报告中…" : "任务执行中…"), "active", 9000);
      return;
    }
    if (ev.phase === "judge") {
      actor.x = actor.seatX;
      actor.y = actor.seatY;
      actor.waypoints = [];
      actor.state = "judging";
      actor.bubble = this.makeBubble(msg || "研判分析中…", "active", 5500);
      return;
    }
    if (ev.phase === "notify") {
      actor.state = "notifying";
      if (msg.includes("静默")) {
        actor.bubble = this.makeBubble("无变化 · 静默跳过", "ok", 4200);
      } else {
        actor.bubble = this.makeBubble(msg || "投递结论中…", "active", 4800);
        this.launchDispatchEnvelopes(actor);
      }
      return;
    }
    if (ev.phase === "finished") {
      actor.pendingRunStart = false;
      const failed = msg.includes("失败") || actor.lastStatus === "failed";
      actor.state = failed ? "repairing" : "celebrating";
      actor.holdTimer = 3.0;
      actor.bubble = this.makeBubble(failed ? "执行异常！" : msg || "完成 ✓", failed ? "crit" : "ok", 4200);
    }
  }

  handleChainEvent(
    ev: Pick<ChainEvent, "kind" | "from_bot_id" | "to_bot_id" | "reason">,
  ): void {
    const fromDesk = this.desks.find((d) => d.botId === ev.from_bot_id);
    const toDesk = this.desks.find((d) => d.botId === ev.to_bot_id);
    const toActor = this.actors.find((a) => a.botId === ev.to_bot_id);
    if (ev.kind === "handoff_start" && fromDesk && toDesk && toActor) {
      const path = buildOrthogonalCable(fromDesk, toDesk);
      this.packets.push({
        id: this.nextId++,
        path,
        progress: 0,
        speed: 1.15,
        color: "#f59e0b",
        onArrive: () => {
          this.sendActorToDesk(toActor, `⚡ 接棒：${ev.reason}`);
          toActor.bubble = this.makeBubble(`⚡ 接棒：${ev.reason}`, "warn", 5200);
        },
      });
    } else if (ev.kind === "handoff_skipped" && toActor) {
      toActor.bubble = this.makeBubble("上游无变动 · 静默", "normal", 3600);
    }
  }

  private launchDispatchEnvelopes(actor: BotActor): void {
    const targets = this.pylons.length
      ? this.pylons
      : [{ id: "file", color: "#94a3b8", x: DISPATCH_POS.x, y: DISPATCH_POS.y } as BeaconPylon];
    targets.forEach((pylon, idx) => {
      this.planes.push({
        id: this.nextId++,
        from: { x: actor.deskX, y: actor.deskY - 6 },
        to: { x: pylon.x, y: pylon.y },
        progress: -idx * 0.14,
        speed: 0.95,
        color: pylon.color,
        onArrive: () => {
          const hit = this.pylons.find((p) => p.id === pylon.id);
          if (hit) hit.pulse = 1.0;
        },
      });
    });
  }

  triggerIdleStroll(): boolean {
    const idleBots = this.actors.filter(
      (a) => a.enabled && (a.state === "idle_nap" || a.state === "idle_coffee" || a.state === "idle_lounge"),
    );
    if (!idleBots.length) return false;
    const actor = idleBots[Math.floor(Math.random() * idleBots.length)];

    // If currently in lounge, sometimes return to desk nap; otherwise stroll to a free lounge spot
    if (actor.loungeSlotId && Math.random() < 0.42) {
      actor.loungeSlotId = null;
      actor.loungeKind = null;
      actor.pendingRunStart = false;
      actor.state = "walking_idle";
      actor.waypoints = buildWalkPath({ x: actor.x, y: actor.y }, { x: actor.seatX, y: actor.seatY });
      return true;
    }

    const used = new Set(this.actors.map((a) => a.loungeSlotId).filter(Boolean));
    const freeSlots = LOUNGE_SLOTS.filter((s) => !used.has(s.id));
    if (!freeSlots.length) {
      // Pop a short playful Marvis-style micro-bubble on a slacking pony
      const pool = actor.state === "idle_coffee" ? SLACK_BUBBLES_COFFEE : SLACK_BUBBLES_SOFA;
      actor.bubble = this.makeBubble(pool[Math.floor(Math.random() * pool.length)], "normal", 2800);
      return true;
    }
    const slot = freeSlots[Math.floor(Math.random() * freeSlots.length)];
    actor.loungeSlotId = slot.id;
    actor.loungeKind = slot.kind;
    actor.pendingRunStart = false;
    actor.state = "walking_idle";
    actor.waypoints = buildWalkPath({ x: actor.x, y: actor.y }, { x: slot.x, y: slot.y });
    if (Math.random() < 0.45) {
      const pool = slot.kind === "coffee"
        ? SLACK_BUBBLES_COFFEE
        : slot.kind === "window"
          ? SLACK_BUBBLES_WINDOW
          : SLACK_BUBBLES_SOFA;
      actor.bubble = this.makeBubble(pool[Math.floor(Math.random() * pool.length)], "normal", 3000);
    }
    return true;
  }

  hasUrgentMotion(): boolean {
    if (this.packets.length > 0 || this.planes.length > 0) return true;
    if (this.pylons.some((p) => p.pulse > 0.01)) return true;
    return this.actors.some(
      (a) =>
        a.state === "walking_idle" ||
        a.state === "to_desk" ||
        a.state === "working" ||
        a.state === "judging" ||
        a.state === "notifying" ||
        a.state === "celebrating" ||
        a.state === "repairing",
    );
  }

  /** Even when completely idle, subtle living pixel animations (Zzz, coffee steam, blinking) run gently at low fps. */
  hasIdleLivingAnim(): boolean {
    return this.actors.length > 0;
  }

  step(dtSec: number): void {
    const dt = Math.min(0.05, Math.max(0.001, dtSec));
    this.timeSec += dt;

    const nowMs = performance.now();
    for (const actor of this.actors) {
      if (actor.bubble && nowMs > actor.bubble.untilMs) {
        actor.bubble = null;
      }

      if (actor.state === "to_desk" || actor.state === "walking_idle") {
        const nextWp = actor.waypoints[0];
        if (!nextWp) {
          actor.state = actor.pendingRunStart
            ? "working"
            : actor.loungeKind
              ? loungeKindToState(actor.loungeKind)
              : "idle_nap";
          actor.pendingRunStart = false;
        } else {
          const dx = nextWp.x - actor.x;
          const dy = nextWp.y - actor.y;
          const dist = Math.hypot(dx, dy);
          const speed = actor.state === "to_desk" ? 108 : 54;
          if (dist <= speed * dt) {
            actor.x = nextWp.x;
            actor.y = nextWp.y;
            actor.waypoints.shift();
            if (actor.waypoints.length === 0) {
              actor.state = actor.pendingRunStart
                ? "working"
                : actor.loungeKind
                  ? loungeKindToState(actor.loungeKind)
                  : "idle_nap";
              actor.pendingRunStart = false;
            }
          } else {
            actor.x += (dx / dist) * speed * dt;
            actor.y += (dy / dist) * speed * dt;
            if (Math.abs(dx) > 1.5) actor.facing = dx >= 0 ? 1 : -1;
            actor.walkPhase += dt * (actor.state === "to_desk" ? 12 : 8);
          }
        }
      } else if (actor.state === "celebrating" || actor.state === "repairing") {
        actor.holdTimer -= dt;
        if (actor.holdTimer <= 0 && !this.latestRunning.has(actor.botId)) {
          const used = new Set(this.actors.map((a) => a.loungeSlotId).filter(Boolean));
          const slot = LOUNGE_SLOTS.find((s) => !used.has(s.id));
          actor.pendingRunStart = false;
          if (slot) {
            actor.loungeSlotId = slot.id;
            actor.loungeKind = slot.kind;
            actor.state = "walking_idle";
            actor.waypoints = buildWalkPath({ x: actor.x, y: actor.y }, { x: slot.x, y: slot.y });
          } else {
            actor.loungeSlotId = null;
            actor.loungeKind = null;
            actor.state = "idle_nap";
            actor.x = actor.seatX;
            actor.y = actor.seatY;
          }
        }
      }
    }

    this.packets = this.packets.filter((pkt) => {
      pkt.progress += pkt.speed * dt;
      if (pkt.progress >= 1) {
        pkt.onArrive?.();
        return false;
      }
      return true;
    });

    this.planes = this.planes.filter((pl) => {
      pl.progress += pl.speed * dt;
      if (pl.progress >= 1) {
        pl.onArrive?.();
        return false;
      }
      return true;
    });

    for (const py of this.pylons) {
      if (py.pulse > 0) py.pulse = Math.max(0, py.pulse - dt * 0.9);
    }
  }
}
