import { api, specOf, type BotRecord } from "./api";
import {
  ensureAgentClisLoaded,
  openBotContextMenu,
  openBotSchedule,
  openCreateBotModal,
  openRunContextMenu,
  runBot,
  stopBot,
} from "./actions";
import { esc } from "./bot-fields";
import { chainWhenLabel, validChainUpstream } from "./chain-ui";
import { languageLabel, setLanguage, t } from "./i18n";
import { botTypeLabel, icon, renderBotAvatar } from "./icons";
import { initEditDraft } from "./inspector-collect";
import {
  activeBot,
  botAttentionCount,
  botScheduleLabel,
  collectAttentionItems,
  notify,
  pad2,
  requestRender,
  state,
} from "./state";

function openBotInspector(b: BotRecord): void {
  ensureAgentClisLoaded();
  state.center = { kind: "bot", botId: b.id };
  state.editDraft = initEditDraft(b);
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
  const attentionTotal = collectAttentionItems().length;
  const enabledScheds = state.schedules.filter((s) => s.enabled);
  const nextSched = enabledScheds
    .slice()
    .sort((a, b) => a.next_run_at.localeCompare(b.next_run_at))[0];
  const activeBotId = state.center.kind === "bot" ? activeBot()?.id : null;

  const botMap = new Map(state.bots.map((b) => [b.id, b]));
  const childrenByParent = new Map<string, BotRecord[]>();
  const rootBots: BotRecord[] = [];
  for (const b of state.bots) {
    const up = validChainUpstream(b, botMap);
    if (up) {
      const list = childrenByParent.get(up) ?? [];
      list.push(b);
      childrenByParent.set(up, list);
    } else {
      rootBots.push(b);
    }
  }

  const renderRailBotNode = (b: BotRecord, depth: number, visited: Set<string>): string => {
    if (visited.has(b.id)) return "";
    visited.add(b.id);
    const isSelected = activeBotId === b.id;
    const histOpen = state.expandedHistoryBots.has(b.id);
    const isRunning = state.runningBots.has(b.id);
    const isStopping = state.stoppingBots.has(b.id);
    const hasEnabledSource = specOf(b).sources.some((s) => s.enabled);
    const attn = botAttentionCount(b.id);
    const latest = state.latestRuns[b.id];
    const upId = validChainUpstream(b, botMap);
    const relay = upId ? state.activeRelays[`${upId}->${b.id}`] : undefined;
    const pulse = state.nodePulse[b.id];
    const isRelayActive = relay?.phase === "relaying" || relay?.phase === "streaming";
    const subText = isRunning
      ? t("正在执行...")
      : attn > 0
        ? (state.language === "en-US" ? `${attn} attention` : `${attn} 项待关注`)
        : latest
          ? latest.output.summary
          : botTypeLabel(b.bot_type);
    const subCls = isRunning
      ? "bot-sub working"
      : attn > 0
        ? "bot-sub attention"
        : "bot-sub";
    const runs = state.botRunsCache[b.id] ?? (latest ? [latest] : []);

    const historyHtml =
      runs.length > 0
        ? `<div class="bot-children">
            <button class="history-fold" data-toggle-history="${esc(b.id)}">
              ${icon(histOpen ? "chevronDown" : "chevronRight", 12)}
              <span>${t("历史记录", "History")} (${runs.length})</span>
            </button>
            ${
              histOpen
                ? runs
                    .slice(0, 12)
                    .map((r) => {
                      const snapActive = isSelected && state.selectedSnapshot?.id === r.id;
                      const trigLabel = r.trigger_type === "schedule" ? t("定时") : r.trigger_type === "chain" ? t("协同") : t("手动");
                      return `
                        <button class="tree-row ${snapActive ? "active" : ""}" data-select-run="${r.id}" data-bot-id="${esc(b.id)}">
                          <span class="tree-row-left">
                            <span class="status-dot-sm ${esc(r.status)}"></span>
                            <span>${esc(trigLabel)} · ${esc(r.finished_at.slice(5, 16).replace("T", " "))}</span>
                          </span>
                          <span class="num" style="color:var(--ink-muted)">${r.focus_count}</span>
                        </button>
                      `;
                    })
                    .join("")
                : ""
            }
          </div>`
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
      b.enabled ? "" : "paused",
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
        <div class="bot-row ${isSelected ? "active" : ""} ${isRunning ? "is-running" : ""}" data-bot-row="${esc(b.id)}">
          <button class="${itemClasses}" data-select-bot="${esc(b.id)}">
            ${renderBotAvatar(b.config.avatar)}
            <span class="bot-info">
              <div class="bot-name-line">
                <span class="bot-name">${esc(b.name)}</span>
                ${upId ? `<span class="chain-mini-badge">${esc(chainWhenLabel(b.config.chain_trigger?.when, state.language))}</span>` : ""}
                <span class="status-dot-sm ${isRunning ? "running" : b.enabled ? (b.last_status ?? "") : ""}"></span>
              </div>
              <div class="${subCls} num">${esc(b.enabled ? subText : t("已暂停"))}</div>
            </span>
          </button>
          <div class="bot-row-actions">
            ${
              isRunning
                ? `<button type="button" class="rail-act-btn danger" data-rail-stop="${esc(b.id)}" title="${esc(isStopping ? t("正在停止…") : t("停止运行"))}" aria-label="${esc(t("停止运行"))}" ${isStopping ? "disabled" : ""}>${icon("square", 12)}</button>`
                : `<button type="button" class="rail-act-btn" data-rail-run="${esc(b.id)}" title="${esc(t("立即运行"))}" aria-label="${esc(t("立即运行"))}" ${!b.enabled || !hasEnabledSource ? "disabled" : ""}>${icon("play", 12)}</button>`
            }
            <button type="button" class="rail-act-btn" data-rail-schedule="${esc(b.id)}" title="${esc(botScheduleLabel(b.id))}" aria-label="${esc(t("定时计划"))}">${icon("clock", 12)}</button>
            <button type="button" class="rail-act-btn" data-rail-edit="${esc(b.id)}" title="${esc(t("编辑配置"))}" aria-label="${esc(t("编辑配置"))}">${icon("sliders", 12)}</button>
          </div>
        </div>
        ${historyHtml}
        ${chainChildrenHtml}
      </div>
    `;
  };

  const renderedVisited = new Set<string>();
  const botTreeHtml = !state.botsExpanded
    ? ""
    : state.bots.length === 0
      ? `<div class="empty-state" style="padding:18px 8px">${t("点击右上角 + 创建 Bot", "Click + in the upper-right corner to create a Bot")}</div>`
      : [
          ...rootBots.map((b) => renderRailBotNode(b, 0, renderedVisited)),
          ...state.bots.filter((b) => !renderedVisited.has(b.id)).map((b) => renderRailBotNode(b, 0, renderedVisited)),
        ].join("");

  return `
    <aside class="rail">
      <div class="rail-top">
        <div class="brand">
          ${icon("faro", 16)}
          <span>Faro</span>
        </div>
        <button id="btn-language" class="icon-btn" title="${languageLabel(state.language)}" aria-label="${languageLabel(state.language)}">${state.language === "zh-CN" ? "EN" : "中"}</button>
        <button id="btn-theme" class="icon-btn" title="${esc(t("切换深色或浅色主题"))}">
          ${icon(state.theme === "dark" ? "sun" : "moon", 15)}
        </button>
      </div>

      <div class="bots-head">
        <button id="btn-toggle-bots-list" class="bots-head-title">
          ${icon(state.botsExpanded ? "chevronDown" : "chevronRight", 13)}
          <span>${t("Bots")}</span>
        </button>
        <button id="btn-open-create-bot" class="btn btn-ghost">
          ${icon("plus", 14)}<span>${t("新建 Bot")}</span>
        </button>
      </div>

      <div class="rail-bots">${botTreeHtml}</div>

      <details class="rail-secondary" ${state.center.kind === "bot" ? "" : "open"}>
        <summary>
          <span class="rail-secondary-label">${icon("chevronRight", 12)}<span>${t("更多功能")}</span></span>
          ${attentionTotal > 0 ? `<span class="rail-entry-meta sky num">${attentionTotal}</span>` : ""}
        </summary>
        <div class="rail-global">
          <button class="rail-entry ${state.center.kind === "needs_you" ? "active" : ""}" data-center="needs_you">
            <span class="rail-entry-left">${icon("bell", 15)}<span>${t("待关注")}</span></span>
            ${attentionTotal > 0 ? `<span class="rail-entry-meta sky num">${attentionTotal}</span>` : ""}
          </button>
          <button class="rail-entry ${state.center.kind === "automations" ? "active" : ""}" data-center="automations">
            <span class="rail-entry-left">${icon("clock", 15)}<span>${t("定时计划")}</span></span>
            <span class="rail-entry-meta num">${nextSched ? `${pad2(nextSched.hour)}:${pad2(nextSched.minute)}` : `${enabledScheds.length}`}</span>
          </button>
          <button class="rail-entry ${state.center.kind === "search" ? "active" : ""}" data-center="search">
            <span class="rail-entry-left">${icon("search", 15)}<span>${t("全局搜索")}</span></span>
          </button>
        </div>
      </details>
      <div class="rail-footer">
        <button class="rail-entry ${state.center.kind === "settings" ? "active" : ""}" data-center="settings">
          <span class="rail-entry-left">${icon("sliders", 15)}<span>${t("全局设置")}</span></span>
        </button>
        <button id="btn-open-reports" class="rail-entry">
          <span class="rail-entry-left">${icon("folder", 15)}<span>${t("报告目录")}</span></span>
          <span class="rail-entry-meta">${icon("external", 13)}</span>
        </button>
      </div>
    </aside>
  `;
}

export function bindRailEvents(): void {
  document.getElementById("btn-theme")?.addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    requestRender();
  });
  document.getElementById("btn-language")?.addEventListener("click", () => {
    state.language = state.language === "zh-CN" ? "en-US" : "zh-CN";
    setLanguage(state.language);
    requestRender();
  });

  const openReports = async () => {
    try {
      const dir = await api.openReportsFolder();
      notify(`已打开报告目录: ${dir}`);
    } catch (err) {
      notify(`打开失败: ${err}`);
    }
  };
  document.getElementById("btn-open-reports")?.addEventListener("click", openReports);
  document.getElementById("btn-open-reports-2")?.addEventListener("click", openReports);

  document.getElementById("btn-toggle-bots-list")?.addEventListener("click", () => {
    state.botsExpanded = !state.botsExpanded;
    requestRender();
  });
  document.getElementById("btn-open-create-bot")?.addEventListener("click", openCreateBotModal);

  document.querySelectorAll<HTMLButtonElement>("[data-center]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const kind = btn.dataset.center as "search" | "needs_you" | "automations" | "settings";
      state.center = { kind };
      state.inspectorCollapsed = true;
      state.editDraft = null;
      requestRender();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-select-bot]").forEach((el) => {
    el.addEventListener("click", async () => {
      const id = el.dataset.selectBot!;
      state.center = { kind: "bot", botId: id };
      state.selectedSnapshot = null;
      state.previewDigest = null;
      state.expandedFindingId = null;
      state.inspectorCollapsed = true;
      state.editDraft = null;
      state.contextMenu = null;
      state.cfgNotifyExpanded = null;
      if (!state.botRunsCache[id]) {
        state.botRunsCache[id] = await api.getBotRuns(id, 25);
      }
      requestRender();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-bot-row]").forEach((el) => {
    el.addEventListener("contextmenu", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const b = state.bots.find((x) => x.id === el.dataset.botRow!);
      if (b) openBotContextMenu(b, ev.clientX, ev.clientY, () => openBotInspector(b));
    });
  });

  document.querySelectorAll<HTMLElement>("[data-rail-run]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      void runBot(btn.dataset.railRun!);
    });
  });
  document.querySelectorAll<HTMLElement>("[data-rail-stop]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      void stopBot(btn.dataset.railStop!);
    });
  });
  document.querySelectorAll<HTMLElement>("[data-rail-schedule]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const b = state.bots.find((x) => x.id === btn.dataset.railSchedule!);
      if (b) openBotSchedule(b);
    });
  });
  document.querySelectorAll<HTMLElement>("[data-rail-edit]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const b = state.bots.find((x) => x.id === btn.dataset.railEdit!);
      if (b) openBotInspector(b);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-toggle-history]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const bid = btn.dataset.toggleHistory!;
      if (state.expandedHistoryBots.has(bid)) {
        state.expandedHistoryBots.delete(bid);
      } else {
        state.expandedHistoryBots.add(bid);
        if (!state.botRunsCache[bid]) {
          state.botRunsCache[bid] = await api.getBotRuns(bid, 25);
        }
      }
      requestRender();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-select-run]").forEach((el) => {
    el.addEventListener("click", async () => {
      const rid = Number(el.dataset.selectRun);
      const bid = el.dataset.botId!;
      if (!state.botRunsCache[bid]) {
        state.botRunsCache[bid] = await api.getBotRuns(bid, 20);
      }
      const rec = (state.botRunsCache[bid] ?? []).find((r) => r.id === rid) ?? state.latestRuns[bid] ?? null;
      state.center = { kind: "bot", botId: bid };
      state.selectedSnapshot = rec;
      state.previewDigest = null;
      state.expandedFindingId = null;
      state.inspectorCollapsed = true;
      requestRender();
    });
    el.addEventListener("contextmenu", async (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const rid = Number(el.dataset.selectRun);
      const bid = el.dataset.botId!;
      if (!state.botRunsCache[bid]) {
        state.botRunsCache[bid] = await api.getBotRuns(bid, 25);
      }
      const rec = (state.botRunsCache[bid] ?? []).find((r) => r.id === rid) ?? state.latestRuns[bid] ?? null;
      if (rec) openRunContextMenu(rec, bid, ev.clientX, ev.clientY);
    });
  });
}
