import { openCreateBotModal, openContextMenu, showBot } from "./actions";
import type { BotRunProgressEvent, ChainEvent } from "./api";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { openBotInspector } from "./rail-ui";
import { notify, state } from "./state";
import { partitionStudioFloors } from "./studio/floors";
import { DioramaRenderer } from "./studio/scene";
import { DioramaWorld } from "./studio/sim";

const world = new DioramaWorld();
let moveDesk = "";
let focusedBotId: string | null = null;
let unread = new Set<string>();
let lightTimer:number|undefined;
function lighting(){
  const hour=new Date().getHours();
  const phase=hour<6 || hour>=20 ? "night" : hour>=17 ? "dusk" : "day";
  const host=document.getElementById("studio-root");
  if(host && host.dataset.phase!==phase) { host.dataset.phase=phase; wakeStudio(); }
  return phase;
}
const renderer = new DioramaRenderer();
renderer.setOnAssetLoad(wakeStudio);

let rafId: number | null = null;
let lastFrameMs = 0;
let resizeObs: ResizeObserver | null = null;
let idleStrollTimer: number | null = null;
let idleWake: number | null = null;
let windowVisible = true;
const reduced = matchMedia("(prefers-reduced-motion: reduce)");

function wakeStudio(): void {
  if (idleWake !== null) window.clearTimeout(idleWake);
  idleWake = null;
  if (!windowVisible || rafId !== null || document.hidden || !document.getElementById("faro-studio-canvas")) return;
  rafId = requestAnimationFrame(tick);
}

function startIdleStrollTimer(): void {
  if (idleStrollTimer !== null) return;
  idleStrollTimer = window.setInterval(() => {
    if (!windowVisible || document.hidden || reduced.matches || !document.getElementById("faro-studio-canvas")) return;
    if (!world.hasUrgentMotion() && world.triggerIdleStroll()) {
      wakeStudio();
    }
  }, 7000);
}

function stopIdleTimers(): void {
  if (idleWake !== null) {
    window.clearTimeout(idleWake);
    idleWake = null;
  }
  if (rafId !== null) {
    cancelAnimationFrame(rafId);
    rafId = null;
  }
  if (idleStrollTimer !== null) {
    window.clearInterval(idleStrollTimer);
    idleStrollTimer = null;
  }
}

export function setStudioWindowVisible(visible: boolean): void {
  windowVisible = visible;
  if (!visible) {
    lastFrameMs = 0;
    stopIdleTimers();
    return;
  }
  if (document.getElementById("faro-studio-canvas")) {
    startIdleStrollTimer();
    wakeStudio();
  }
}

function visibilityChanged(): void {
  lastFrameMs = 0;
  if (rafId !== null) cancelAnimationFrame(rafId);
  rafId = null;
  wakeStudio();
}

function drawOnce(canvas: HTMLCanvasElement): void {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const w = canvas.width / dpr;
  const h = canvas.height / dpr;
  ctx.save();
  ctx.scale(dpr, dpr);
  renderer.render(ctx, world, w, h, dpr, lighting()==="night"?"dark":"light", focusedBotId, unread);
  ctx.restore();
}

function tick(nowMs: number): void {
  rafId = null;
  const canvas = document.getElementById("faro-studio-canvas") as HTMLCanvasElement | null;
  if (!canvas || !windowVisible || document.hidden) return;

  // Integrate elapsed time in bounded steps, including after a low-rate idle tick.
  let remaining = lastFrameMs ? Math.min(0.2, (nowMs - lastFrameMs) / 1000) : 0;
  lastFrameMs = nowMs;
  while (remaining > 0.0001) {
    world.step(Math.min(remaining, 0.05));
    remaining -= 0.05;
  }
  drawOnce(canvas);
  if (world.hasUrgentMotion()) {
    // Walking and moving packets track the display. Stationary sprites have few poses.
    const moving = world.packets.length || world.planes.length ||
      world.actors.some(actor => actor.state === "walking_idle" || actor.state === "to_desk");
    if (reduced.matches || !moving) idleWake = window.setTimeout(wakeStudio, reduced.matches ? 100 : 50);
    else wakeStudio();
  } else if (!reduced.matches && world.hasIdleLivingAnim()) {
    idleWake = window.setTimeout(wakeStudio, 135);
  }
}

function currentStudioPartition() {
  const partition = partitionStudioFloors(
    state.bots,
    state.runningBots,
    state.runningStartedAt,
    state.activeRelays,
    state.groupRunStartedAt,
  );
  if (partition.floors.length === 0) {
    state.studioFloorIndex = 0;
  } else if (state.studioFloorIndex >= partition.floors.length) {
    state.studioFloorIndex = partition.floors.length - 1;
  } else if (state.studioFloorIndex < 0) {
    state.studioFloorIndex = 0;
  }
  const floor = partition.floors[state.studioFloorIndex] ?? null;
  return { partition, floor };
}

function renderFloorTabsHtml(): string {
  const { partition } = currentStudioPartition();
  if (partition.floors.length <= 1) return "";
  return partition.floors
    .map((f) => {
      const active = f.floorIndex === state.studioFloorIndex ? "active" : "";
      const dot = f.hasRunning ? `<span class="studio-floor-dot"></span>` : "";
      return `<button type="button" class="studio-floor-btn ${active}" data-studio-floor="${f.floorIndex}">${dot}<span>${esc(f.label)}</span></button>`;
    })
    .join("");
}

function studioStatusSummary(): string {
  const { partition } = currentStudioPartition();
  const running = state.runningBots.size;
  const parts = [state.language === "en-US" ? `${partition.activeCount} on duty` : `${partition.activeCount} 在岗`];
  if (running > 0) parts.push(state.language === "en-US" ? `${running} running` : `${running} 运行中`);
  if (partition.pausedCount > 0) parts.push(state.language === "en-US" ? `${partition.pausedCount} paused` : `${partition.pausedCount} 已暂停`);
  return parts.join(" · ");
}

export function studioSyncState(): void {
  const { floor } = currentStudioPartition();
  const visibleBots = floor ? floor.bots : [];
  if (!visibleBots.some((bot) => bot.id === moveDesk)) moveDesk = "";
  if (focusedBotId && !visibleBots.some((bot) => bot.id === focusedBotId)) focusedBotId = null;
  unread = new Set(state.entries.filter(r=>!r.read).map(r=>r.bot_id));
  world.syncWorkspace(
    visibleBots,
    state.latestRuns,
    state.runningBots,
    state.settings?.delivery_targets ?? [],
  );
  updateStudioHud();
  wakeStudio();
}

export function studioPushProgress(ev: BotRunProgressEvent): void {
  world.handleProgressEvent(ev);
  updateStudioHud();
  wakeStudio();
}

export function studioPushChain(ev: ChainEvent): void {
  world.handleChainEvent(ev);
  updateStudioHud();
  wakeStudio();
}

function updateStudioHud(): void {
  const pill = document.getElementById("studio-status-text");
  if (!pill) return;
  pill.textContent = studioStatusSummary();
  pill.previousElementSibling?.classList.toggle("live",state.runningBots.size>0);
  const tabs = document.getElementById("studio-floor-tabs")!;
  tabs.innerHTML = renderFloorTabsHtml();
  tabs.style.display = tabs.childElementCount ? "inline-flex" : "none";
}

export function renderCenterStudio(): string {
  const running = state.runningBots.size;
  const { partition } = currentStudioPartition();
  const floorTabsHtml = renderFloorTabsHtml();
  let emptyBanner = "";
  if (state.bots.length === 0) {
    emptyBanner = `
      <div class="studio-empty-pill">
        <span>${t("选择 AI 任务或本机脚本，创建后点「立即运行」试跑。", "Create an AI or script Bot, then click Run now to try it.")}</span>
        <button type="button" id="btn-studio-new-bot" class="btn btn-primary" style="height:26px;padding:0 10px">${t("新建第一个 Bot", "Create first Bot")}</button>
      </div>`;
  } else if (partition.activeCount === 0) {
    emptyBanner = `
      <div class="studio-empty-pill">
        <span>${state.language === "en-US" ? `All ${partition.pausedCount} Bots are paused. Enable one to join the Watchroom.` : `当前 ${partition.pausedCount} 个 Bot 均已暂停，启用后即进入值班室`}</span>
      </div>`;
  }

  return `
    <div class="studio-root" id="studio-root">
      <canvas id="faro-studio-canvas" class="studio-canvas" tabindex="0" aria-label="${esc(t("值班室画布，方向键切换 Bot，回车打开", "Watchroom canvas, use arrow keys to focus Bots and Enter to open"))}"></canvas>
      <div class="studio-hud">
        <div class="studio-hud-left">
          <div class="studio-pill">
            <span class="studio-dot ${running > 0 ? "live" : ""}"></span>
            <span id="studio-status-text">${esc(studioStatusSummary())}</span>
          </div>
          <div id="studio-floor-tabs" class="studio-floor-tabs" style="display:${floorTabsHtml ? "inline-flex" : "none"}">${floorTabsHtml}</div>
        </div>
      </div>
      ${emptyBanner}
    </div>
  `;
}

function cancelDesk(ev: KeyboardEvent) {
  if(ev.key==="Escape" && moveDesk) {
    moveDesk="";
    notify("已取消移动");
  }
}

export function mountStudio(): void {
  lighting();
  lightTimer=window.setInterval(lighting,60000);
  document.addEventListener("keydown",cancelDesk);
  const root = document.getElementById("studio-root");
  const canvas = document.getElementById("faro-studio-canvas") as HTMLCanvasElement | null;
  if (!root || !canvas) return;

  studioSyncState();

  const resize = () => {
    const rect = canvas.getBoundingClientRect();
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const w = Math.max(1, Math.round(rect.width));
    const h = Math.max(1, Math.round(rect.height));
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    wakeStudio();
  };
  resize();
  resizeObs?.disconnect();
  resizeObs = new ResizeObserver(resize);
  resizeObs.observe(canvas);

  canvas.addEventListener("keydown", (ev) => {
    if (!world.actors.length) return;
    if (ev.key === "ArrowRight" || ev.key === "ArrowDown" || ev.key === "ArrowLeft" || ev.key === "ArrowUp") {
      ev.preventDefault();
      const ordered = world.actors.slice().sort((a, b) => a.y - b.y || a.x - b.x);
      const curIdx = focusedBotId ? ordered.findIndex((a) => a.botId === focusedBotId) : -1;
      const step = ev.key === "ArrowRight" || ev.key === "ArrowDown" ? 1 : -1;
      const nextIdx = curIdx === -1 ? (step > 0 ? 0 : ordered.length - 1) : (curIdx + step + ordered.length) % ordered.length;
      focusedBotId = ordered[nextIdx]?.botId ?? null;
      wakeStudio();
    } else if ((ev.key === "Enter" || ev.key === " ") && focusedBotId) {
      ev.preventDefault();
      void showBot(focusedBotId);
    } else if (ev.key === "Escape" && focusedBotId) {
      focusedBotId = null;
      wakeStudio();
    }
  });
  canvas.addEventListener("blur", () => {
    if (focusedBotId) {
      focusedBotId = null;
      wakeStudio();
    }
  });

  canvas.addEventListener("mousemove", (ev) => {
    const rect = canvas.getBoundingClientRect();
    const hit = renderer.hitTestActor(world, ev.clientX - rect.left, ev.clientY - rect.top);
    const hoverId = hit?.botId ?? null;
    let changed = false;
    for (const a of world.actors) {
      const next = a.botId === hoverId;
      if (a.hovered !== next) {
        a.hovered = next;
        changed = true;
      }
    }
    canvas.style.cursor = moveDesk ? "crosshair" : hoverId ? "pointer" : "default";
    if (changed) wakeStudio();
  });

  canvas.addEventListener("mouseleave", () => {
    let changed = false;
    for (const a of world.actors) {
      if (a.hovered) {
        a.hovered = false;
        changed = true;
      }
    }
    canvas.style.cursor = "default";
    if (changed) wakeStudio();
  });

  canvas.addEventListener("click", (ev) => {
    const rect = canvas.getBoundingClientRect();
    if(moveDesk) {
      const x=Math.round((ev.clientX-rect.left)*480/rect.width);
      const y=Math.round((ev.clientY-rect.top)*270/rect.height);
      if(x<142||x>425||y<109||y>237||world.desks.some(d=>d.botId!==moveDesk && Math.abs(x-d.x)<48 && Math.abs(y-d.y)<41)){
        notify("请选择办公区内不与其他工位重叠的空位");return;
      }
      localStorage.setItem("faro_desk_"+moveDesk,[x,y].join(","));
      moveDesk="";
      notify("工位已保存");
      studioSyncState();
      return;
    }
    const hit = renderer.hitTestActor(world, ev.clientX - rect.left, ev.clientY - rect.top);
    if (hit) void showBot(hit.botId);
  });

  canvas.addEventListener("contextmenu",ev=>{
    ev.preventDefault();
    const rect=canvas.getBoundingClientRect();
    const hit=renderer.hitTestActor(world,ev.clientX-rect.left,ev.clientY-rect.top);
    const bot=state.bots.find(b=>b.id===hit?.botId);
    if(!bot) return;
    openContextMenu({x:ev.clientX,y:ev.clientY,headerTitle:bot.name,headerSub:"",items:[
      {kind:"action",label:"名字与形象",iconName:"sliders",onSelect:()=>{
        openBotInspector(bot);
        const advanced=document.querySelector<HTMLDetailsElement>(".bot-advanced");
        if(advanced)advanced.open=true;
        document.getElementById("edit-bot-name")?.focus();
      }},
      {kind:"action",label:"移动工位",iconName:"panelRight",onSelect:()=>{
        moveDesk=bot.id;
        notify("点击办公区空位摆放工位，按 Esc 取消");
      }},
      {kind:"action",label:"恢复自动布局",iconName:"history",onSelect:()=>{
        localStorage.removeItem("faro_desk_"+bot.id);
        studioSyncState();
      }}
    ]});
  });
  document.getElementById("studio-floor-tabs")?.addEventListener("click", (ev) => {
    const btn = (ev.target as HTMLElement | null)?.closest<HTMLElement>("[data-studio-floor]");
    if (!btn) return;
    const idx = Number(btn.dataset.studioFloor);
    if (!Number.isFinite(idx) || idx === state.studioFloorIndex) return;
    moveDesk="";
    state.studioFloorIndex = idx;
    studioSyncState();
  });
  document.getElementById("btn-studio-new-bot")?.addEventListener("click", openCreateBotModal);
  document.addEventListener("visibilitychange", visibilityChanged);
  reduced.addEventListener("change", visibilityChanged);

  if (windowVisible) startIdleStrollTimer();

  wakeStudio();
}

export function unmountStudio(): void {
  moveDesk="";
  focusedBotId = null;
  window.clearInterval(lightTimer);
  document.removeEventListener("keydown",cancelDesk);
  document.removeEventListener("visibilitychange", visibilityChanged);
  reduced.removeEventListener("change", visibilityChanged);
  lastFrameMs = 0;
  stopIdleTimers();
  resizeObs?.disconnect();
  resizeObs = null;
  const canvas = document.getElementById("faro-studio-canvas") as HTMLCanvasElement | null;
  if (canvas) {
    canvas.width = 0;
    canvas.height = 0;
  }
  renderer.disposeBuffers();
}
