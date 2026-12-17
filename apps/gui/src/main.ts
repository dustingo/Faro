import "./style.css";
import "./simple.css";
import { setupModelPickers } from "./model-picker";
import { editCurrent, showMore } from "./result-controls";
import { setupDesktop, desktopSync } from "./desktop";
import { setupConnectionTest } from "./execution-ui";
import "./results.css";
import { renderInbox, setupResults } from "./results-ui";
import { bindLearningCenter, renderLearningCenter, syncLearning } from "./learning-ui";
import { api, specOf, type ChainEvent } from "./api";
import {
  ensureAgentClisLoaded,
  openBotSchedule,
  refreshWorkspace,
  runBot,
  stopBot,
} from "./actions";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { icon, renderBotAvatar } from "./icons";
import {
  bindInspectorEvents,
  renderRightInspector,
} from "./inspector-ui";
import {
  bindModalEvents,
  bindMenuEvents,
  clampContextMenu,
  ensureGlobalMenuListeners,
  renderConfirmDialog,
  renderContextMenu,
  renderCreateBotModal,
} from "./modals-ui";
import { bindRailEvents, bindBotLinks, openBotInspector, openReports, renderLeftRail } from "./rail-ui";

import {
  activeBot,
  applyTheme,
  botScheduleLabel,
  currentRunFor,
  markBotRunning,
  markBotStopped,
  notify,
  registerRender,
  rememberNonSettingsCenter,
  state,
} from "./state";
import { syncFollowUp } from "./follow-up";
import {
  mountStudio,
  renderCenterStudio,
  setStudioWindowVisible,
  studioPushChain,
  studioPushProgress,
  studioSyncState,
  unmountStudio,
} from "./studio-ui";
import { openCompare } from "./compare-ui";
import { renderBotTimeline, renderRunLogRows, progressStepIndex, progressPhaseLabel, formatElapsedSeconds, extractRunErrorText } from "./timeline-ui";
import {
  bindViewsEvents,
  bindScheduleEvents,
  renderCenterAutomations,
  renderCenterGlobalSettings,
  renderScheduleModal,
} from "./views-ui";

import { updateRegion, syncSheet, animateIn, setRailOpen, setupNavigation } from "./workspace";

function renderToolbar(): string {
  const bot = activeBot();
  const kind = state.center.kind;
  const title = bot?.name ?? ({
    bot: "Faro",
    inbox: t("收件箱", "Inbox"),
    learning: t("学习中心", "Learning Center"),
    studio: t("值班室"),
    automations: t("定时计划"),
    settings: t("设置", "Settings"),
  })[kind];
  const running = Boolean(bot && state.runningBots.has(bot.id));
  const stopping = Boolean(bot && state.stoppingBots.has(bot.id));
  const canRun = Boolean(bot?.enabled && specOf(bot).sources.some((source) => source.enabled));
  const hasRunOrPreview = Boolean(bot && currentRunFor(bot));
  const showToolbarRunBtn = Boolean(bot && (running || hasRunOrPreview || !canRun));

  return `
    <header class="tabbar">
      <button type="button" class="icon-btn compact-nav" aria-label="${esc(t("显示侧栏", "Show sidebar"))}">${icon("panelRight", 20)}</button>
      <div class="page-title">
        ${bot ? renderBotAvatar(bot.config.avatar, 30) : ""}
        <h1 title="${esc(title)}" tabindex="0">${esc(title)}</h1>
      </div>
      ${bot ? `<div class="bot-actions">
        <button id="btn-schedule-bot" class="btn btn-ghost" title="${esc(t("定时计划"))} · ${esc(botScheduleLabel(bot.id))}">
          ${icon("clock", 16)}<span>${esc(botScheduleLabel(bot.id))}</span>
        </button>
        ${
          running
            ? `<button id="btn-stop-bot" class="btn btn-danger-ghost" ${stopping ? "disabled" : ""} title="${esc(stopping ? t("正在停止…") : t("停止运行"))}">
                 ${icon("square", 14)}<span>${stopping ? t("正在停止…") : t("停止运行")}</span>
               </button>`
            : showToolbarRunBtn
              ? `<button id="btn-run-bot" class="btn btn-primary" ${!canRun ? "disabled" : ""}
                   title="${esc(!bot.enabled ? t("已暂停") : !canRun ? t("请先启用数据源", "Enable a source first") : t("立即运行"))}">
                   ${icon("play", 16)}<span>${t("立即运行")}</span>
                 </button>`
              : ""
        }
        <button id="btn-more" class="icon-btn" aria-label="${esc(t("更多操作", "More actions"))}" aria-haspopup="menu" title="${esc(t("更多操作", "More actions"))}">•••</button>
      </div>` : ""}
    </header>`;
}

function renderContent(): string {
  const bot = activeBot();
  if (state.loading) return `<div class="empty-state">${t("正在初始化工作台...")}</div>`;
  if (state.center.kind === "studio") return renderCenterStudio();
  if (state.center.kind === "inbox") return renderInbox();
  if (state.center.kind === "learning") return renderLearningCenter();
  let bodyHtml = "";
  if (state.center.kind === "bot") {
    bodyHtml = bot ? renderBotTimeline(bot) : `<div class="empty-state">${t("点击左上角 + 新建第一个 Bot。")}</div>`;
  } else if (state.center.kind === "automations") {
    bodyHtml = renderCenterAutomations();
  } else if (state.center.kind === "settings") {
    // Settings is a modal sheet. Keep the existing canvas mounted underneath it.
    bodyHtml = "";
  } else {
    bodyHtml = renderCenterGlobalSettings();
  }

  return bodyHtml;
}

function bindToolbar(): void {
  document.querySelector(".compact-nav")?.addEventListener("click", () => setRailOpen(true));
  const bot = activeBot();
  if (!bot) return;
  document.getElementById("btn-run-bot")?.addEventListener("click", () => void runBot(bot.id));
  document.getElementById("btn-stop-bot")?.addEventListener("click", () => void stopBot(bot.id));
  document.getElementById("btn-more")?.addEventListener("click", (ev) => showMore(activeBot() ?? bot, ev.currentTarget as HTMLElement));
  document.getElementById("btn-schedule-bot")?.addEventListener("click", () => openBotSchedule(activeBot() ?? bot));
}

function bindContent(content: HTMLElement): void {
  bindBotLinks(content);
  bindViewsEvents();
  document.getElementById("btn-open-reports-2")?.addEventListener("click", openReports);
  const bot = activeBot();
  if (bot) {
    document.getElementById("btn-run-bot-empty")?.addEventListener("click", () => void runBot(bot.id));
    document.getElementById("btn-open-inspector-empty")?.addEventListener("click", () => editCurrent(activeBot() ?? bot));
    document.getElementById("hide-details")?.addEventListener("click", () => {
      document.getElementById("execution-details")!.hidden = true;
    });
    document.getElementById("btn-copy-run-error")?.addEventListener("click", async () => {
      const curRun = currentRunFor(bot);
      if (!curRun) return;
      try {
        await navigator.clipboard.writeText(extractRunErrorText(curRun).full);
        notify(t("已复制错误信息", "Error copied"));
      } catch (err) {
        notify(`${t("复制失败", "Copy failed")}: ${err}`);
      }
    });
    document.getElementById("btn-compare-last-ok")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget as HTMLElement;
      const runId = Number(btn.dataset.compareRun);
      const baseId = Number(btn.dataset.compareBase);
      if (Number.isFinite(runId) && Number.isFinite(baseId)) {
        openCompare(runId, baseId);
      }
    });

    document.querySelectorAll<HTMLElement>("[data-toggle-finding]").forEach((el) => {
      el.addEventListener("click", () => {
        const fid = el.dataset.toggleFinding!;
        state.expandedFindingId = state.expandedFindingId === fid ? null : fid;
        render();
      });
    });
  }
}

let helpListenersBound = false;
let helpHideTimer: number | null = null;
let helpPopoverEl: HTMLDivElement | null = null;

function clearHelpHideTimer(): void {
  if (helpHideTimer !== null) {
    window.clearTimeout(helpHideTimer);
    helpHideTimer = null;
  }
}

function hideHelpPopover(): void {
  clearHelpHideTimer();
  if (helpPopoverEl) helpPopoverEl.hidden = true;
}

function scheduleHideHelpPopover(): void {
  clearHelpHideTimer();
  helpHideTimer = window.setTimeout(() => {
    if (helpPopoverEl) helpPopoverEl.hidden = true;
    helpHideTimer = null;
  }, 120);
}

function showHelpPopover(trigger: HTMLElement): void {
  const tpl = trigger.querySelector<HTMLTemplateElement>("template.help-tpl");
  if (!tpl) return;
  if (!helpPopoverEl) {
    helpPopoverEl = document.createElement("div");
    helpPopoverEl.id = "faro-help-popover";
    helpPopoverEl.className = "help-popover";
    helpPopoverEl.setAttribute("role", "tooltip");
    helpPopoverEl.hidden = true;
    helpPopoverEl.addEventListener("mouseenter", clearHelpHideTimer);
    helpPopoverEl.addEventListener("mouseleave", scheduleHideHelpPopover);
    document.body.appendChild(helpPopoverEl);
  }
  clearHelpHideTimer();
  helpPopoverEl.replaceChildren(tpl.content.cloneNode(true));
  helpPopoverEl.hidden = false;
  const rect = trigger.getBoundingClientRect();
  const popW = helpPopoverEl.offsetWidth;
  const popH = helpPopoverEl.offsetHeight;
  const top =
    rect.top - popH - 8 >= 8
      ? rect.top - popH - 8
      : Math.min(window.innerHeight - popH - 8, rect.bottom + 8);
  const centeredLeft = rect.left + rect.width / 2 - popW / 2;
  const left = Math.min(Math.max(10, window.innerWidth - popW - 10), Math.max(10, centeredLeft));
  helpPopoverEl.style.top = `${Math.round(top)}px`;
  helpPopoverEl.style.left = `${Math.round(left)}px`;
}

function ensureHelpPopoverListeners(): void {
  if (helpListenersBound) return;
  helpListenersBound = true;
  document.addEventListener("mouseover", (ev) => {
    const trigger = (ev.target as HTMLElement | null)?.closest<HTMLElement>(".help-toggle");
    if (trigger) showHelpPopover(trigger);
  });
  document.addEventListener("mouseout", (ev) => {
    const trigger = (ev.target as HTMLElement | null)?.closest<HTMLElement>(".help-toggle");
    if (!trigger) return;
    const related = ev.relatedTarget as Node | null;
    if (related && (trigger.contains(related) || helpPopoverEl?.contains(related))) return;
    scheduleHideHelpPopover();
  });
  document.addEventListener("focusin", (ev) => {
    const trigger = (ev.target as HTMLElement | null)?.closest<HTMLElement>(".help-toggle");
    if (trigger) showHelpPopover(trigger);
  });
  document.addEventListener("focusout", (ev) => {
    const trigger = (ev.target as HTMLElement | null)?.closest<HTMLElement>(".help-toggle");
    if (!trigger) return;
    const related = ev.relatedTarget as Node | null;
    if (related && helpPopoverEl?.contains(related)) return;
    scheduleHideHelpPopover();
  });
  window.addEventListener("scroll", hideHelpPopover, true);
  window.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") hideHelpPopover();
  });
}

// Keep the scroll surface, canvas, terminal and editors mounted across unrelated events.
let previousPage = "";
let mountedContentPage = "";
let mountedContentLang = "";
let previousResult = "";
let previousEditor: string | undefined;
let previousSheet = "";
let previousForm = "";

function render(): void {
  ensureGlobalMenuListeners();
  ensureHelpPopoverListeners();
  hideHelpPopover();
  applyTheme();
  rememberNonSettingsCenter(state.center);
  const bot = activeBot();
  const page = state.loading ? "loading" : bot ? `bot:${bot.id}` : state.center.kind;
  const result = bot ? state.runningBots.has(bot.id) ? "running" : String(currentRunFor(bot)?.id ?? "") : "";
  const settingsOpen = state.center.kind === "settings";
  if (settingsOpen) ensureAgentClisLoaded();
  const navigating = page !== previousPage;
  const contentChanged = !settingsOpen && (page !== mountedContentPage || state.language !== mountedContentLang);
  if (page === "learning") syncLearning(contentChanged);
  const studio = page === "studio";
  const content = document.getElementById("content")!;
  if (navigating) setRailOpen(false);
  const rail = document.querySelector(".rail-bots");
  const scroll = rail?.scrollTop ?? 0;
  if (updateRegion("sidebar", renderLeftRail())) {
    bindRailEvents();
    document.querySelector(".rail-bots")!.scrollTop = scroll;
  }
  if (!(settingsOpen && mountedContentPage)) {
    if (updateRegion("toolbar", renderToolbar(), contentChanged)) bindToolbar();
    content.className = studio ? "canvas-studio-host" : "canvas-scroll";
    if ((!studio || contentChanged) && updateRegion("content", settingsOpen ? "" : renderContent(), contentChanged)) {
      if (mountedContentPage === "studio") unmountStudio();
      if (studio) mountStudio();
      else if (!settingsOpen) {
        bindContent(content);
        if (state.center.kind === "learning") bindLearningCenter();
      }
      if (contentChanged || previousResult !== result) {
        content.scrollTop = 0;
        if (mountedContentPage) animateIn(content, "page");
      }
    } else if (studio) studioSyncState();
    mountedContentPage = settingsOpen ? "" : page;
    mountedContentLang = state.language;
  }

  const editor = state.inspectorCollapsed ? undefined : bot?.id;
  const inspectorScroll = document.querySelector(".insp-body")?.scrollTop ?? 0;
  const inspectorDetailsOpen = Array.from(
    document.querySelectorAll<HTMLDetailsElement>(".insp-body details"),
    (el) => el.open,
  );
  if (updateRegion("editor", renderRightInspector())) {
    if (editor && bot) {
      bindInspectorEvents(bot);
      if (previousEditor === editor) {
        const nextDetails = document.querySelectorAll<HTMLDetailsElement>(".insp-body details");
        inspectorDetailsOpen.forEach((isOpen, idx) => {
          if (isOpen && nextDetails[idx]) nextDetails[idx].open = true;
        });
        const inspBody = document.querySelector<HTMLElement>(".insp-body");
        if (inspBody) inspBody.scrollTop = inspectorScroll;
      } else animateIn(document.querySelector(".inspector"), "drawer");
    }
  }
  syncFollowUp();
  const sheet = settingsOpen ? "settings" : state.createDraft ? "create" : state.scheduleModal ? "schedule"
    : state.confirmDialog ? "confirm" : "";
  const draft = state.createDraft;
  const formState = JSON.stringify([
    sheet,
    draft?.editing,
    draft?.mode,
    draft?.daily,
    draft?.customSchedule,
    draft?.pending,
    draft?.error,
  ]);
  if ((!draft || formState !== previousForm) &&
      updateRegion("sheets", (settingsOpen ? renderCenterGlobalSettings() : "") + renderCreateBotModal() + renderScheduleModal() + renderConfirmDialog())) {
    bindModalEvents();
    bindScheduleEvents();
    if (settingsOpen) bindViewsEvents();
    syncSheet(previousSheet, sheet);
  }
  if (updateRegion("menu", renderContextMenu())) {
    bindMenuEvents();
    clampContextMenu();
  }
  desktopSync();
  syncElapsedTimer();
  previousPage = page;
  if (!settingsOpen || !mountedContentPage) previousResult = result;
  previousEditor = editor;
  previousSheet = sheet;
  previousForm = formState;
}

setupNavigation();
setupResults();
setupDesktop();
setupModelPickers();
setupConnectionTest();
registerRender(render);

let elapsedTimer: number | null = null;
function syncElapsedTimer(): void {
  if (state.runningBots.size === 0) {
    if (elapsedTimer !== null) {
      window.clearInterval(elapsedTimer);
      elapsedTimer = null;
    }
    return;
  }
  if (elapsedTimer !== null) return;
  elapsedTimer = window.setInterval(() => {
    if (state.runningBots.size === 0) {
      syncElapsedTimer();
      return;
    }
    const el = document.getElementById("bot-run-elapsed");
    if (!el) return;
    const startedAt = Number(el.dataset.startedAt);
    if (Number.isFinite(startedAt) && startedAt > 0) {
      el.textContent = formatElapsedSeconds(startedAt);
    }
  }, 1000);
}

window.addEventListener("error", (ev) => notify(`界面错误: ${ev.message || "未知错误"}`));
window.addEventListener("unhandledrejection", (ev) => notify(`异步错误: ${ev.reason ?? "未知错误"}`));

function startLaunch(launch: HTMLElement): Promise<void> {
  const label = t("正在准备工作台…", "Preparing workspace…");
  launch.setAttribute("aria-label", label);
  // The native window starts hidden. Count the intro from its first frame after load.
  return new Promise(resolve => {
    const start = () => requestAnimationFrame(() => {
      launch.classList.add("is-visible");
      window.setTimeout(() => {
        const status = launch.querySelector("#launch-status");
        if (state.loading && status) status.textContent = label;
        resolve();
      }, 1100);
    });
    if (document.readyState === "complete") start();
    else window.addEventListener("load", start, { once: true });
  });
}

async function revealWorkspace(launch: HTMLElement, intro: Promise<void>): Promise<void> {
  const app = document.getElementById("app")!;
  const finish = () => {
    launch.remove();
    app.inert = false;
  };
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  if (!reduced.matches) await intro;
  if (reduced.matches) {
    finish();
    return;
  }
  // Clear the logo before the details of the workspace come into view.
  launch.querySelector(".launch-brand")!.animate(
    [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(-10px) scale(.96)" }],
    { duration: 320, easing: "ease-in-out", fill: "forwards" },
  );
  const reveal = { delay: 80, duration: 680, easing: "cubic-bezier(.35,0,.25,1)" };
  app.animate([{ transform: "translateY(10px)" }, { transform: "none" }], reveal);
  const fade = launch.animate([{ opacity: 1 }, { opacity: 0 }], { ...reveal, fill: "forwards" });
  fade.onfinish = fade.oncancel = finish;
}

async function init(): Promise<void> {
  const launch = document.getElementById("launch")!;
  try {
    applyTheme();
    const intro = startLaunch(launch);
    await refreshWorkspace();
    state.loading = false;
    render();
    void revealWorkspace(launch, intro);
  } catch (err) {
    const message = document.createElement("p");
    message.textContent = `${t("初始化失败", "Initialization failed")}: ${err}`;
    const retry = document.createElement("button");
    retry.className = "btn btn-primary";
    retry.textContent = t("重试", "Retry");
    retry.onclick = () => location.reload();
    launch.removeAttribute("aria-label");
    launch.replaceChildren(message, retry);
    retry.focus();
    return;
  }

  try {
    await api.onWindowVisibility((visible) => {
      document.body.classList.toggle("window-hidden", !visible);
      setStudioWindowVisible(visible);
    });
    await api.onTrayRunNow(() => {
      const b = activeBot();
      if (b) void runBot(b.id);
    });
    await api.onBotRunProgress((ev) => {
      if (ev.phase === "prepare" && !state.runningBots.has(ev.bot_id)) {
        markBotRunning(ev.bot_id);
        render();
      } else if (ev.phase === "finished" && state.runningBots.has(ev.bot_id)) {
        markBotStopped(ev.bot_id);
        render();
      }
      studioPushProgress(ev);
      const next = [...(state.runLogs[ev.bot_id] ?? []), ev].slice(-100);
      state.runLogs[ev.bot_id] = next;
      if (state.center.kind === "bot" && activeBot()?.id === ev.bot_id) {
        const logEl = document.getElementById("bot-run-log");
        if (logEl) {
          const atEnd = logEl.scrollHeight - logEl.clientHeight - logEl.scrollTop < 24;
          logEl.querySelector(".bot-run-log-empty")?.remove();
          logEl.insertAdjacentHTML("beforeend", renderRunLogRows([ev]));
          while (logEl.childElementCount > 100) logEl.firstElementChild?.remove();
          if (atEnd) logEl.scrollTop = logEl.scrollHeight;
          const capEl = document.getElementById("bot-run-caption");
          if (capEl) capEl.textContent = ev.message;
          const stepIdx = progressStepIndex(next);
          const phaseEl = document.getElementById("bot-run-phase");
          if (phaseEl) phaseEl.textContent = progressPhaseLabel(stepIdx);
          const countEl = document.getElementById("bot-run-log-count");
          if (countEl) countEl.textContent = String(next.length);
          const elapsedEl = document.getElementById("bot-run-elapsed");
          if (elapsedEl) elapsedEl.textContent = formatElapsedSeconds(state.runningStartedAt[ev.bot_id]);
          const stepsEl = document.querySelector<HTMLElement>(".bot-run-progress-steps");
          if (stepsEl && Number(stepsEl.dataset.stepIdx ?? "-1") !== stepIdx) {
            stepsEl.dataset.stepIdx = String(stepIdx);
            stepsEl.querySelectorAll<HTMLElement>("span").forEach((el, idx) => {
              el.classList.toggle("active", idx <= stepIdx);
            });
          }
        } else if (!state.selectedSnapshot) {
          render();
        }
      }
    });
    await api.onBotChainEvent(async (ev: ChainEvent) => {
      studioPushChain(ev);
      const edgeKey = `${ev.from_bot_id}->${ev.to_bot_id}`;
      const ts = Date.now();
      if (ev.kind === "handoff_start") {
        state.activeRelays[edgeKey] = { fromBotId: ev.from_bot_id, toBotId: ev.to_bot_id, phase: "relaying", reason: ev.reason, itemCount: ev.item_count, ts };
        state.nodePulse[ev.from_bot_id] = { phase: "sending", ts };
        state.nodePulse[ev.to_bot_id] = { phase: "receiving", ts };
        markBotRunning(ev.to_bot_id, ts);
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
        markBotRunning(ev.to_bot_id, ts);
        render();
      } else if (ev.kind === "bot_finished") {
        markBotStopped(ev.to_bot_id);
        state.activeRelays[edgeKey] = { fromBotId: ev.from_bot_id, toBotId: ev.to_bot_id, phase: "done", reason: ev.reason, itemCount: ev.item_count, ts };
        state.nodePulse[ev.to_bot_id] = { phase: "done", ts };
        await refreshWorkspace();
        render();
        window.setTimeout(() => {
          if (state.activeRelays[edgeKey]?.ts === ts) delete state.activeRelays[edgeKey];
          if (state.nodePulse[ev.to_bot_id]?.ts === ts) delete state.nodePulse[ev.to_bot_id];
          render();
        }, 4200);
      } else if (ev.kind === "chain_completed") {
        await refreshWorkspace();
        render();
      }
    });
    await api.onSchedulerEvent(async (event) => {
      await refreshWorkspace();
      if (event.error) notify(`定时计划执行失败：${event.error}`);
      else if (event.status === "failed") notify("定时计划失败，请查看计划状态");
      else if (event.status === "partial") notify("定时计划部分完成，请查看运行记录");
      else if (event.status === "ok") notify("定时计划已自动执行并更新最新结果");
      render();
    });

  } catch (err) {
    notify(`初始化失败: ${err}`);
  }
}

void init();
