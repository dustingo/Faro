import { editTask } from "./modals-ui";
import { commandPanel } from "./desktop";
import { api, type BotRecord } from "./api";
import {
  ensureAgentClisLoaded,
  openBotContextMenu,
  openCreateBotModal,
  showBot,
} from "./actions";
import { esc } from "./bot-fields";
import { chainWhenLabel, validChainUpstream } from "./chain-ui";
import { t } from "./i18n";
import { botTypeLabel, icon, renderBotAvatar } from "./icons";
import { edits, initEditDraft } from "./inspector-collect";
import { stripMarkdownExcerpt } from "./markdown";
import { buildOrderedBotGroups } from "./rail-sort";
import {
  activeBot,
  collectAttentionItems,
  notify,
  requestRender,
  runStatusLabel,
  state,
} from "./state";

function runStatusLabelSafe(status: string): string {
  return runStatusLabel(status);
}

export function openBotInspector(b: BotRecord): void {
  if (activeBot()?.id !== b.id) {
    state.selectedSnapshot = null;
    state.expandedFindingId = null;
  }
  ensureAgentClisLoaded();
  state.center = { kind: "bot", botId: b.id };
  state.editDraft = structuredClone(edits.get(b.id) ?? initEditDraft(b));
  state.cfgNotifyExpanded = null;
  state.inspectorCollapsed = false;
  requestRender();
  void api
    .getBotMemory(b.id)
    .then((mem) => {
      state.botMemoryCache[b.id] = mem;
      if (!state.inspectorCollapsed && activeBot()?.id === b.id) requestRender();
    })
    .catch(() => {});
}

export function renderLeftRail(): string {
  const attention = collectAttentionItems();
  const excerpts = new Map<string, string>();
  for (const row of state.entries) if (!excerpts.has(row.bot_id)) excerpts.set(row.bot_id, row.summary);
  const currentCounts = new Map<string, number>();
  const histUnreadCounts = new Map<string, number>();
  for (const item of attention) {
    if (item.runId) {
      histUnreadCounts.set(item.botId, (histUnreadCounts.get(item.botId) ?? 0) + 1);
    } else {
      currentCounts.set(item.botId, (currentCounts.get(item.botId) ?? 0) + 1);
    }
  }
  const activeBotId = state.center.kind === "bot" ? activeBot()?.id : null;

  const botMap = new Map(state.bots.map((b) => [b.id, b]));
  const { runningRoots, idleRoots, childrenByParent } = buildOrderedBotGroups(
    state.bots,
    state.runningBots,
    state.runningStartedAt,
    state.activeRelays,
    state.groupRunStartedAt,
  );

  const renderRailBotNode = (b: BotRecord, depth: number, visited: Set<string>): string => {
    if (visited.has(b.id)) return "";
    visited.add(b.id);
    const isSelected = activeBotId === b.id;
    const isRunning = state.runningBots.has(b.id);
    const currentAttn = currentCounts.get(b.id) ?? 0;
    const histAttn = histUnreadCounts.get(b.id) ?? 0;
    const latest = state.latestRuns[b.id];
    const upId = validChainUpstream(b, botMap);
    const relay = upId ? state.activeRelays[`${upId}->${b.id}`] : undefined;
    const pulse = state.nodePulse[b.id];
    const isRelayActive = relay?.phase === "relaying" || relay?.phase === "streaming";
    const hasCurrentIssue = currentAttn > 0 || b.last_status === "failed" || b.last_status === "partial";
    const railState = !b.enabled && !isRunning
      ? "paused"
      : pulse?.phase === "sending"
        ? "sending"
        : pulse?.phase === "receiving"
          ? "receiving"
          : pulse?.phase === "done"
            ? "done"
            : isRunning
              ? "running"
              : hasCurrentIssue
                ? "attention"
                : "idle";
    const railStateLabel = railState === "running"
      ? t("执行中")
      : railState === "sending"
        ? t("发送中", "Sending")
        : railState === "receiving"
          ? t("接收中", "Receiving")
          : railState === "done"
            ? t("刚刚完成", "Just finished")
            : railState === "attention"
              ? t("当前异常", "Current issue")
              : railState === "paused"
                ? t("已暂停")
                : t("待命");
    const plainExcerpt = latest
      ? stripMarkdownExcerpt(latest.error || excerpts.get(b.id) || latest.output.summary)
      : "";
    const subText = isRunning
      ? t("运行中")
      : currentAttn > 0
        ? (state.language === "en-US" ? `${currentAttn} current issue${currentAttn > 1 ? "s" : ""}` : `当前 ${currentAttn} 项异常`)
        : histAttn > 0
          ? (state.language === "en-US" ? `${histAttn} unread past error${histAttn > 1 ? "s" : ""}` : `${histAttn} 条历史异常未读`)
          : latest
            ? (plainExcerpt || runStatusLabelSafe(latest.status))
            : botTypeLabel(b.bot_type) === b.name ? t("尚未运行", "No runs yet") : botTypeLabel(b.bot_type);
    const subCls = isRunning
      ? "bot-sub working"
      : currentAttn > 0
        ? "bot-sub attention"
        : histAttn > 0
          ? "bot-sub hist-attention"
          : "bot-sub";
    const showLiveDot = isRunning || railState === "sending" || railState === "receiving";
    const histBadgeHtml = !isRunning && histAttn > 0
      ? `<span class="rail-hist-badge num" title="${esc(state.language === "en-US" ? `${histAttn} unread historical failure(s)` : `${histAttn} 条未读历史异常`)}">${histAttn}</span>`
      : "";

    const childBots = (childrenByParent.get(b.id) ?? []).filter((c) => !visited.has(c.id));
    const chainChildrenHtml = childBots.length
      ? `<div class="bot-chain-children ${depth >= 2 ? "flat-indent" : ""}">
          ${childBots.map((c) => renderRailBotNode(c, depth + 1, visited)).join("")}
        </div>`
      : "";

    const itemClasses = [
      "bot-item",
      isSelected ? "active" : "",
      railState === "paused" ? "paused" : "",
      `rail-state-${railState}`,
      isRelayActive ? `is-${relay!.phase}` : "",
      pulse ? `pulse-${pulse.phase}` : "",
    ]
      .filter(Boolean)
      .join(" ");

    return `
      <div class="bot-node ${upId ? "is-chained-child" : ""}">
        ${
          upId
            ? `<div class="chain-rail-elbow ${isRelayActive ? `is-${relay!.phase}` : ""}" aria-hidden="true">
                 <span class="chain-rail-drop"></span>
               </div>`
            : ""
        }
        <button class="${itemClasses}" aria-current="${isSelected}" data-select-bot="${esc(b.id)}" title="${esc(b.name)}" aria-label="${esc(b.name)}">
          ${renderBotAvatar(b.config.avatar, 35, `rail-avatar rail-avatar-${railState}`)}
          <span class="bot-info">
            <div class="bot-name-line">
              <span class="bot-name" title="${esc(b.name)}">${esc(b.name)}</span>
              ${upId ? `<span class="chain-mini-badge">${esc(chainWhenLabel(b.config.chain_trigger?.when, state.language))}</span>` : ""}
              ${showLiveDot ? `<span class="status-dot-sm ${railState}" role="img" aria-label="${esc(railStateLabel)}" title="${esc(railStateLabel)}"></span>` : histBadgeHtml}
            </div>
            <div class="${subCls} num">${esc(railState === "paused" ? railStateLabel : subText)}</div>
          </span>
        </button>
        ${chainChildrenHtml}
      </div>
    `;
  };

  const renderedVisited = new Set<string>();
  const runningHtml = runningRoots.map((b) => renderRailBotNode(b, 0, renderedVisited)).join("");
  const idleHtml = idleRoots.map((b) => renderRailBotNode(b, 0, renderedVisited)).join("");
  const sepHtml =
    runningRoots.length > 0 && idleRoots.length > 0
      ? `<div class="rail-running-sep" aria-hidden="true"></div>`
      : "";
  const leftoverHtml = state.bots
    .filter((b) => !renderedVisited.has(b.id))
    .map((b) => renderRailBotNode(b, 0, renderedVisited))
    .join("");
  const botTreeHtml = !state.botsExpanded
    ? ""
    : state.bots.length === 0
      ? `<div class="empty-state" style="padding:18px 8px">${t("用 + 新建 Bot", "Click + in the upper-right corner to create a Bot")}</div>`
      : `${runningHtml}${sepHtml}${idleHtml}${leftoverHtml}`;

  return `
    <aside class="rail">
      <div class="rail-top">
        <div class="brand">Faro</div>
        <button id="btn-commands" class="icon-btn" title="${esc(t("命令面板 (⌘K)", "Command palette (⌘K)"))}" aria-label="${esc(t("命令面板", "Command palette"))}">${icon("search", 16)}</button>
        <button id="btn-theme" class="icon-btn" title="${esc(t("切换深色或浅色主题"))}">
          ${icon(state.theme === "dark" ? "sun" : "moon", 15)}
        </button>
      </div>

      <div class="rail-studio-wrap">
        <button class="rail-studio-tile ${state.center.kind === "inbox" ? "active" : ""}" data-center="inbox">
          <span class="rail-studio-title">${icon("inbox", 19)}${t("收件箱", "Inbox")}</span>
          <span class="rail-entry-meta num">${state.entries.filter(r => !r.read).length || ""}</span>
        </button>
        <button class="rail-studio-tile ${state.center.kind === "studio" ? "active" : ""}" data-center="studio">
          <span class="rail-studio-title">${icon("radar", 19)}${t("值班室")}</span>
          ${state.runningBots.size > 0
            ? `<span class="rail-studio-running"><span class="studio-dot live"></span><span class="num">${state.runningBots.size}</span></span>`
            : ""}
        </button>
        <button class="rail-studio-tile ${state.center.kind === "learning" ? "active" : ""}" data-center="learning">
          <span class="rail-studio-title">${icon("spark", 19)}${t("学习中心", "Learning Center")}</span>
        </button>
      </div>

      <div class="bots-head">
        <button id="btn-toggle-bots-list" class="bots-head-title">
          ${icon(state.botsExpanded ? "chevronDown" : "chevronRight", 13)}
          <span>${t("Bots")}</span>
        </button>
        <button id="btn-open-create-bot" class="icon-btn" title="${t("新建 Bot")}" aria-label="${t("新建 Bot")}">${icon("plus",19)}</button>
      </div>

      <div class="rail-bots">${botTreeHtml}</div>

      <div class="rail-footer">
        <button class="rail-entry ${["settings","automations"].includes(state.center.kind) ? "active" : ""}" data-center="settings">
          <span class="rail-entry-left">${icon("sliders", 16)}<span>${t("设置","Settings")}</span></span>
        </button>
      </div>
    </aside>
  `;
}

export function bindRailEvents(): void {
  document.getElementById("btn-commands")?.addEventListener("click",commandPanel);
  document.getElementById("btn-theme")?.addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    requestRender();
  });
  bindBotLinks(document.getElementById("sidebar")!);
  document.getElementById("btn-toggle-bots-list")?.addEventListener("click", () => {
    state.botsExpanded = !state.botsExpanded;
    requestRender();
  });
  document.getElementById("btn-open-create-bot")?.addEventListener("click", openCreateBotModal);

  document.querySelectorAll<HTMLButtonElement>("[data-center]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const kind = btn.dataset.center as "studio" | "inbox" | "learning" | "settings";
      state.center = { kind };
      state.inspectorCollapsed = true;
      state.editDraft = null;
      requestRender();
    });
  });
}

export async function openReports(): Promise<void> {
  try {
    const dir = await api.openReportsFolder();
    notify(`已打开报告目录: ${dir}`);
  } catch (err) {
    notify(`打开失败: ${err}`);
  }
}

export function bindBotLinks(root: ParentNode): void {
  root.querySelectorAll<HTMLElement>("[data-select-bot]").forEach((el) => {
    el.addEventListener("click", () => void showBot(el.dataset.selectBot!));
    el.addEventListener("contextmenu", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const b = state.bots.find((x) => x.id === el.dataset.selectBot!);
      if (b) openBotContextMenu(b, ev.clientX, ev.clientY, () => editTask(b,()=>openBotInspector(b)));
    });
  });
}
