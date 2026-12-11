import "./style.css";
import { api, type ChainEvent } from "./api";
import {
  ensureAgentClisLoaded,
  openExploreTerminal,
  refreshWorkspace,
  runBot,
  stopBot,
} from "./actions";
import { esc } from "./bot-fields";
import { startChainReplay } from "./chain-ui";
import { t } from "./i18n";
import { icon, renderBotAvatar } from "./icons";
import {
  bindInspectorEvents,
  initEditDraft,
  renderRightInspector,
} from "./inspector-ui";
import {
  bindModalEvents,
  clampContextMenu,
  ensureGlobalMenuListeners,
  renderConfirmDialog,
  renderContextMenu,
  renderCreateBotModal,
  renderIngestModal,
  renderTerminalDock,
} from "./modals-ui";
import { bindRailEvents, renderLeftRail } from "./rail-ui";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import {
  activeBot,
  applyTheme,
  chainUiContext,
  currentRunFor,
  notify,
  registerRender,
  state,
} from "./state";
import { attachTerminal } from "./terminal";
import { renderBotTimeline, renderRunLogRows, progressStepIndex } from "./timeline-ui";
import {
  bindViewsEvents,
  renderCenterAutomations,
  renderCenterGlobalSettings,
  renderCenterNeedsYou,
  renderCenterSearch,
  renderScheduleModal,
} from "./views-ui";

function renderCenterPane(): string {
  const bot = activeBot();
  const titleLabel =
    state.center.kind === "bot" && bot
      ? bot.name
      : state.center.kind === "search"
        ? t("全局搜索")
        : state.center.kind === "needs_you"
          ? t("待关注")
          : state.center.kind === "automations"
            ? t("定时计划")
            : t("全局设置");

  const tabBar = `
    <div class="tabbar">
      <div class="tab-strip">
        <div class="tab-pill active">
          ${state.center.kind === "bot" && bot ? renderBotAvatar(bot.config.avatar, 18) : icon("radar", 14)}
          <span>${esc(titleLabel)}</span>
        </div>
        ${
          state.center.kind === "bot" && state.selectedSnapshot
            ? `<button id="btn-clear-snapshot" class="tab-pill">
                <span>${esc(state.selectedSnapshot.finished_at.slice(11, 16))}</span>
                ${icon("x", 12)}
              </button>`
            : ""
        }
      </div>
    </div>
  `;

  if (state.loading) {
    return `<section class="canvas">${tabBar}<div class="canvas-scroll"><div class="empty-state">${t("正在初始化工作台...")}</div></div></section>`;
  }

  let bodyHtml = "";
  if (state.center.kind === "bot") {
    bodyHtml = bot ? renderBotTimeline(bot) : `<div class="empty-state">${t("点击左上角 + 新建第一个 Bot。")}</div>`;
  } else if (state.center.kind === "search") {
    bodyHtml = renderCenterSearch();
  } else if (state.center.kind === "needs_you") {
    bodyHtml = renderCenterNeedsYou();
  } else if (state.center.kind === "automations") {
    bodyHtml = renderCenterAutomations();
  } else {
    bodyHtml = renderCenterGlobalSettings();
  }

  return `
    <section class="canvas">
      ${tabBar}
      <div class="canvas-scroll">${bodyHtml}</div>
      ${renderTerminalDock()}
    </section>
  `;
}

function bindEvents(): void {
  bindRailEvents();
  bindViewsEvents();
  const bot = activeBot();
  bindModalEvents(bot);

  document.querySelectorAll<HTMLElement>("[data-help-toggle]").forEach((el) => {
    el.addEventListener("click", (ev) => {
      ev.preventDefault();
      const id = el.dataset.helpToggle!;
      if (state.helpOpen.has(id)) state.helpOpen.delete(id);
      else state.helpOpen.add(id);
      render();
    });
  });

  document.querySelectorAll<HTMLElement>(".rail-bots, .canvas-scroll, .insp-body").forEach((el) => {
    el.addEventListener("scroll", () => {
      if (state.contextMenu) {
        state.contextMenu = null;
        render();
      }
    }, { passive: true });
  });

  document.getElementById("btn-clear-snapshot")?.addEventListener("click", () => {
    state.selectedSnapshot = null;
    state.expandedFindingId = null;
    render();
  });

  if (bot && state.center.kind === "bot") {
    const openEditor = () => {
      if (!state.inspectorCollapsed) return;
      ensureAgentClisLoaded();
      state.editDraft = initEditDraft(bot);
      state.cfgNotifyExpanded = null;
      state.inspectorCollapsed = false;
      render();
      void api.getBotMemory(bot.id).then((mem) => {
        state.botMemoryCache[bot.id] = mem;
        if (!state.inspectorCollapsed && activeBot()?.id === bot.id) render();
      }).catch(() => {});
    };

    document.getElementById("btn-replay-chain")?.addEventListener("click", () => startChainReplay(bot, chainUiContext()));
    document.getElementById("btn-open-inspector-empty")?.addEventListener("click", openEditor);
    document.getElementById("btn-explore-run")?.addEventListener("click", () => {
      const run = currentRunFor(bot);
      if (run) void openExploreTerminal(bot, run);
    });
    document.getElementById("btn-stop-progress-bot")?.addEventListener("click", () => void stopBot(bot.id));

    document.getElementById("btn-toggle-work")?.addEventListener("click", () => {
      state.workExpanded = !state.workExpanded;
      render();
    });
    document.querySelectorAll<HTMLElement>("[data-toggle-finding]").forEach((el) => {
      el.addEventListener("click", () => {
        const fid = el.dataset.toggleFinding!;
        state.expandedFindingId = state.expandedFindingId === fid ? null : fid;
        render();
      });
    });

    bindInspectorEvents(bot);
  }
}

function render(): void {
  ensureGlobalMenuListeners();
  applyTheme();
  const root = document.getElementById("app");
  if (!root) return;
  const priorInspector = root.querySelector<HTMLElement>(".inspector");
  const inspectorScroll = priorInspector?.querySelector(".insp-body")?.scrollTop ?? 0;
  const advancedOpen = priorInspector?.querySelector<HTMLDetailsElement>(".bot-advanced")?.open ?? false;
  const history = root.querySelector<HTMLDetailsElement>(".bot-run-history");
  const railSecondary = root.querySelector<HTMLDetailsElement>(".rail-secondary");
  const termWasFocused = Boolean(document.activeElement?.closest(".pty-xterm-host"));
  closeAnySelect();

  root.innerHTML = `
    <div class="ide-shell">
      ${renderLeftRail()}
      ${renderCenterPane()}
      ${renderRightInspector()}
    </div>
    ${renderCreateBotModal()}
    ${renderScheduleModal()}
    ${renderIngestModal()}
    ${renderConfirmDialog()}
    ${renderContextMenu()}
  `;

  clampContextMenu();
  enhanceSelectsIn(root);
  if (state.terminalDock) {
    const mountEl = document.getElementById("terminal-mount");
    if (mountEl) attachTerminal(mountEl, state.theme, termWasFocused);
  }
  const inspector = root.querySelector<HTMLElement>(".inspector");
  if (inspector && inspector.dataset.inspectorBot === priorInspector?.dataset.inspectorBot) {
    inspector.querySelector(".insp-body")?.scrollTo(0, inspectorScroll);
    const advanced = inspector.querySelector<HTMLDetailsElement>(".bot-advanced");
    if (advanced) advanced.open = advancedOpen;
  }
  const nextSecondary = root.querySelector<HTMLDetailsElement>(".rail-secondary");
  if (nextSecondary && railSecondary?.open) nextSecondary.open = true;
  const nextHistory = root.querySelector<HTMLDetailsElement>(".bot-run-history");
  if (history && nextHistory && history.dataset.botId === nextHistory.dataset.botId) {
    nextHistory.open = history.open;
  }
  bindEvents();
}

registerRender(render);

window.addEventListener("error", (ev) => notify(`界面错误: ${ev.message || "未知错误"}`));
window.addEventListener("unhandledrejection", (ev) => notify(`异步错误: ${ev.reason ?? "未知错误"}`));

async function init(): Promise<void> {
  render();
  try {
    await refreshWorkspace();
    const initialBot = activeBot();
    if (initialBot) {
      state.botRunsCache[initialBot.id] = await api.getBotRuns(initialBot.id, 15);
    }
    state.loading = false;
    render();

    await api.onTrayRunNow(() => {
      const b = activeBot();
      if (b) void runBot(b.id);
    });
    await api.onBotRunProgress((ev) => {
      const next = [...(state.runLogs[ev.bot_id] ?? []), ev].slice(-100);
      state.runLogs[ev.bot_id] = next;
      if (state.center.kind === "bot" && activeBot()?.id === ev.bot_id) {
        const logEl = document.getElementById("bot-run-log");
        if (logEl) {
          logEl.innerHTML = renderRunLogRows(next);
          logEl.scrollTop = logEl.scrollHeight;
          const capEl = document.getElementById("bot-run-caption");
          if (capEl) capEl.textContent = ev.message;
          const stepIdx = progressStepIndex(next);
          document.querySelectorAll<HTMLElement>(".bot-run-progress-steps span").forEach((el, idx) => {
            el.classList.toggle("active", idx <= stepIdx);
          });
        } else {
          render();
        }
      }
    });
    await api.onBotChainEvent(async (ev: ChainEvent) => {
      const edgeKey = `${ev.from_bot_id}->${ev.to_bot_id}`;
      const ts = Date.now();
      if (ev.kind === "handoff_start") {
        state.activeRelays[edgeKey] = { fromBotId: ev.from_bot_id, toBotId: ev.to_bot_id, phase: "relaying", reason: ev.reason, itemCount: ev.item_count, ts };
        state.nodePulse[ev.from_bot_id] = { phase: "sending", ts };
        state.nodePulse[ev.to_bot_id] = { phase: "receiving", ts };
        state.runningBots.add(ev.to_bot_id);
        state.runLogs[ev.to_bot_id] = [];
        notify(`⚡ 「${ev.from_bot_name}」→「${ev.to_bot_name}」：${ev.reason}`);
        render();
        window.setTimeout(() => {
          const cur = state.activeRelays[edgeKey];
          if (cur && cur.ts === ts && cur.phase === "relaying") {
            cur.phase = "streaming";
            if (state.nodePulse[ev.from_bot_id]?.ts === ts) delete state.nodePulse[ev.from_bot_id];
            render();
          }
        }, 1450);
      } else if (ev.kind === "handoff_skipped") {
        state.activeRelays[edgeKey] = { fromBotId: ev.from_bot_id, toBotId: ev.to_bot_id, phase: "skipped", reason: ev.reason, itemCount: 0, ts };
        render();
        window.setTimeout(() => {
          if (state.activeRelays[edgeKey]?.ts === ts) {
            delete state.activeRelays[edgeKey];
            render();
          }
        }, 3500);
      } else if (ev.kind === "bot_started") {
        state.runningBots.add(ev.to_bot_id);
        render();
      } else if (ev.kind === "bot_finished") {
        state.runningBots.delete(ev.to_bot_id);
        state.stoppingBots.delete(ev.to_bot_id);
        state.activeRelays[edgeKey] = { fromBotId: ev.from_bot_id, toBotId: ev.to_bot_id, phase: "done", reason: ev.reason, itemCount: ev.item_count, ts };
        state.nodePulse[ev.to_bot_id] = { phase: "done", ts };
        await refreshWorkspace();
        if (ev.to_bot_id) state.botRunsCache[ev.to_bot_id] = await api.getBotRuns(ev.to_bot_id, 25);
        render();
        window.setTimeout(() => {
          if (state.activeRelays[edgeKey]?.ts === ts) delete state.activeRelays[edgeKey];
          if (state.nodePulse[ev.to_bot_id]?.ts === ts) delete state.nodePulse[ev.to_bot_id];
          render();
        }, 4200);
      } else if (ev.kind === "chain_completed") {
        await refreshWorkspace();
        const cur = activeBot();
        if (cur) state.botRunsCache[cur.id] = await api.getBotRuns(cur.id, 25);
        render();
      }
    });
    await api.onSchedulerEvent(async (event) => {
      if (event.health_findings) {
        state.healthFindings = event.health_findings;
        render();
        return;
      }
      state.botRunsCache = {};
      await refreshWorkspace();
      const b = activeBot();
      if (b) state.botRunsCache[b.id] = await api.getBotRuns(b.id, 15);
      if (event.error) notify(`定时计划执行失败：${event.error}`);
      else if (event.status === "failed") notify("定时计划失败，请查看计划状态");
      else if (event.status === "partial") notify("定时计划部分完成，请查看运行记录");
      else if (event.status === "ok") notify("定时计划已自动执行并更新最新结果");
      render();
    });

  } catch (err) {
    state.loading = false;
    notify(`初始化失败: ${err}`);
  }
}

void init();
