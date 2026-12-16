import { api, type BotRecord, type BotRunRecord, type RunEntry } from "./api";
import { showBot, openRunContextMenu, refreshEntries, refreshWorkspace } from "./actions";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { stripMarkdownExcerpt } from "./markdown";
import { markDialogReady, prepareSmoothDialog } from "./modal-motion";
import {
  activeBot,
  currentRunFor,
  collectAttentionItems,
  notify,
  requestRender,
  runStatusLabel,
  state,
} from "./state";

const filterKeys: Array<[string, string]> = [
  ["全部", "All"],
  ["未读", "Unread"],
  ["异常", "Issues"],
  ["收藏", "Starred"],
];
let filter = 0;
const pageSizes = { inbox: 25, history: 15 };
const pages = { inbox: 0, history: 0 };
type Section = keyof typeof pages;
const isError = (r: RunEntry) => ["partial", "failed"].includes(r.status);

function markButtons(row: RunEntry): string {
  const title = row.starred ? t("取消收藏", "Unstar") : t("收藏", "Star");
  return `<button class="icon-btn star" title="${esc(title)}" aria-label="${esc(title)}" aria-pressed="${row.starred}" data-mark="starred" data-id="${row.id}">${row.starred ? "★" : "☆"}</button>`;
}

export function resultButtons(run: BotRunRecord): string {
  const entry = state.entries.find((r) => r.id === run.id && r.bot_id === run.bot_id);
  if (!entry) return "";
  return markButtons(entry);
}

function rows(items: RunEntry[], section: Section, selected?: number): string {
  if (!items.length) return `<div class="empty-state">${t("没有符合条件的运行记录", "No matching run records")}</div>`;
  const size = pageSizes[section];
  const total = Math.ceil(items.length / size);
  const page = (pages[section] = Math.max(0, Math.min(pages[section], total - 1)));
  const names = new Map(state.bots.map((b) => [b.id, b.name]));
  let date = "";
  const html = items
    .slice(page * size, (page + 1) * size)
    .map((row) => {
      const day = row.finished_at.slice(0, 10);
      const heading = date !== day && section !== "history" ? `<h3 class="day">${esc(day)}</h3>` : "";
      date = day;
      const title =
        section === "history"
          ? row.finished_at.slice(0, 19).replace("T", " ")
          : (names.get(row.bot_id) ?? row.bot_id);
      const excerpt = stripMarkdownExcerpt(row.summary) || t("无摘要", "No summary");
      const triggerMap: Record<string, string> = {
        schedule: t("定时"),
        manual: t("手动"),
        chain: t("协同"),
      };
      return `${heading}<div class="mail-row ${row.id === selected ? "chosen" : ""}">
      <button class="mail-open ${row.read ? "" : "unread"}" data-bot-id="${esc(row.bot_id)}" data-select-run="${row.id}" title="${esc(title)}">
        <span><strong title="${esc(title)}">${esc(title)}</strong><small>${esc(excerpt)}</small></span>
        <span class="num">${section === "history" ? esc(triggerMap[row.trigger_type] ?? row.trigger_type) : esc(row.finished_at.slice(11, 16))}
          <small class="${isError(row) ? "sev-crit" : ""}">${esc(runStatusLabel(row.status))}</small></span>
      </button>${section === "history" ? (row.starred ? "★" : "") : markButtons(row)}</div>`;
    })
    .join("");
  return (
    html +
    (total <= 1
      ? ""
      : `<div class="pager">
    <button class="btn" data-section="${section}" data-page="${page - 1}" ${page === 0 ? "disabled" : ""}>${t("上一页", "Previous")}</button>
    <span>${page + 1} / ${total}</span>
    <button class="btn" data-section="${section}" data-page="${page + 1}" ${page + 1 >= total ? "disabled" : ""}>${t("下一页", "Next")}</button></div>`)
  );
}

export function renderInbox(): string {
  const alerts = new Set(
    collectAttentionItems().map((item) => item.runId ?? state.latestRuns[item.botId]?.id),
  );
  const filtered = state.entries.filter(
    (r) => [true, !r.read, isError(r) || alerts.has(r.id) || r.focus_count > 0, r.starred][filter],
  );
  const countLabel =
    state.language === "en-US" ? `${filtered.length} run${filtered.length === 1 ? "" : "s"}` : `${filtered.length} 条记录`;
  return `<div class="timeline-wrap"><div class="result-tools"><div class="segmented">
    ${filterKeys.map(([zh, en], i) => `<button class="segmented-item ${filter === i ? "active" : ""}" data-inbox="${i}" aria-pressed="${filter === i}">${esc(t(zh, en))}</button>`).join("")}
    </div><span class="rail-entry-meta">${esc(countLabel)}</span><button class="btn btn-ghost" id="refresh-inbox">${t("刷新", "Refresh")}</button></div>
    ${rows(filtered, "inbox")}</div>`;
}

function openHistory() {
  const bot = activeBot();
  if (!bot) return;
  const current = currentRunFor(bot);
  const records = state.entries.filter((e) => e.bot_id === bot.id);
  pages.history = Math.max(0, Math.floor(records.findIndex((e) => e.id === current?.id) / pageSizes.history));
  const dlg = document.createElement("dialog");
  dlg.className = "history-picker";
  const close = prepareSmoothDialog(dlg);
  dlg.ariaLabel = t("运行历史");
  dlg.innerHTML = `<div class="sheet-header"><strong>${t("运行历史")} · ${records.length}</strong>
    <button class="btn btn-ghost" id="latest-run">${t("返回最新", "Latest")}</button><button class="icon-btn" aria-label="${esc(t("关闭"))}">×</button></div><section></section>`;
  const draw = () => {
    const list = dlg.querySelector("section")!;
    list.innerHTML = rows(
      state.entries.filter((e) => e.bot_id === bot.id),
      "history",
      current?.id,
    );
    list.scrollTop = 0;
  };
  dlg.querySelector("#latest-run")!.addEventListener("click", () => {
    close();
    void showBot(bot.id);
  });
  dlg.querySelector(".icon-btn")!.addEventListener("click", close);
  dlg.addEventListener("click", (ev) => {
    const el = (ev.target as Element).closest<HTMLElement>("button");
    if (el?.dataset.selectRun) close();
    if (el?.dataset.page !== undefined) {
      ev.stopPropagation();
      pages.history = Number(el.dataset.page);
      draw();
    }
  });
  dlg.onclose = () => dlg.remove();
  document.body.append(dlg);
  draw();
  dlg.showModal();
  markDialogReady(dlg);
}

let lastOpen = 0;
export async function openSaved(botId: string, id: number): Promise<void> {
  const version = ++lastOpen;
  const origin = state.center;
  try {
    const run = await api.readRun(botId, id);
    if (version !== lastOpen || origin !== state.center) return;
    await api.markRun(botId, id, { read: true });
    await refreshEntries();
    if (version !== lastOpen || origin !== state.center) return;
    state.center = { kind: "bot", botId };
    state.selectedSnapshot = run;
    state.expandedFindingId = null;
    state.inspectorCollapsed = true;
    requestRender();
  } catch (e) {
    notify(String(e));
  }
}

export function setupResults(): void {
  document.addEventListener("click", async (ev) => {
    const button = (ev.target as Element).closest<HTMLElement>(
      "[data-select-run],[data-page],[data-mark],[data-inbox],#btn-history,#refresh-inbox",
    );
    if (!button) return;
    const d = button.dataset;
    try {
      if (d.selectRun) return void openSaved(d.botId!, Number(d.selectRun));
      if (button.id === "btn-history") return openHistory();
      if (d.page !== undefined) {
        const section = d.section as Section;
        pages[section] = Number(d.page);
      } else if (d.inbox !== undefined) {
        filter = Number(d.inbox);
        pages.inbox = 0;
      } else {
        if (d.mark) {
          const row = state.entries.find((r) => r.id === Number(d.id));
          if (!row) throw Error("这条记录已不存在");
          await api.markRun(row.bot_id, row.id, { starred: !row.starred });
        }
        if (button.id === "refresh-inbox") await refreshWorkspace();
        else await refreshEntries();
      }
      requestRender();
      if (d.inbox !== undefined || d.section === "inbox") document.getElementById("content")!.scrollTop = 0;
    } catch (e) {
      notify(String(e));
    }
  });
  document.addEventListener("contextmenu", async (ev) => {
    const el = (ev.target as Element).closest<HTMLElement>("[data-select-run]");
    if (!el) return;
    if (el.closest("dialog")) {
      ev.preventDefault();
      return;
    }
    ev.preventDefault();
    const bid = el.dataset.botId!;
    try {
      const run = await api.readRun(bid, Number(el.dataset.selectRun));
      if (el.isConnected) openRunContextMenu(run, bid, ev.clientX, ev.clientY);
    } catch (e) {
      notify(String(e));
    }
  });
}
