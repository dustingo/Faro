import { newNoticeFilter } from "./notice-policy";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openCreateBotModal, showBot, runBot } from "./actions";
import { api, type RunEntry } from "./api";
import { openSaved } from "./results-ui";
import { editCurrent } from "./result-controls";
import { esc } from "./bot-fields";
import { t } from "./i18n";
import { stripMarkdownExcerpt } from "./markdown";
import {
  ACTIVE_MODAL_SELECTOR,
  ACTIVE_NON_SETTINGS_MODAL_SELECTOR,
  markDialogReady,
  prepareSmoothDialog,
} from "./modal-motion";
import { activeBot, notify, requestRender, runStatusLabel, state } from "./state";

let recent: string[] = [];
let traySignature = "";
const newNotices = newNoticeFilter();
const native = "__TAURI_INTERNALS__" in window;

function navigate(key: string) {
  if (document.querySelector(ACTIVE_NON_SETTINGS_MODAL_SELECTOR)) return;
  if (key === "new") return openCreateBotModal();
  if (key === "inbox" || key === "studio" || key === "learning" || key === "automations" || key === "settings") {
    state.center = { kind: key };
    state.inspectorCollapsed = true;
    requestRender();
    return;
  }
  if (key.startsWith("recent-")) {
    const id = recent[Number(key.slice(7))];
    if (id) void showBot(id);
  }
}

export function desktopSync() {
  if (!native || state.loading) return;
  const added = newNotices(state.entries, localStorage.getItem("faro_notices") ?? "off");
  if (added.length) {
    const message =
      added.length > 1
        ? `有 ${added.length} 条新结果，请查看收件箱`
        : `${state.bots.find((b) => b.id === added[0].bot_id)?.name ?? "Bot"} · ${runStatusLabel(added[0].status)}`;
    if (
      navigator.userAgent.includes("Windows") &&
      "Notification" in window &&
      Notification.permission === "granted"
    ) {
      new Notification("Faro", { body: message });
    } else void invoke("desktop_notice", { message }).catch((e) => notify(String(e)));
  }
  recent = [
    ...new Set([...state.runningBots, ...state.entries.map((r) => r.bot_id), ...state.bots.map((b) => b.id)]),
  ].slice(0, 3);
  const data = {
    running: state.runningBots.size,
    unread: state.entries.filter((r) => !r.read).length,
    errors: state.entries.filter((r) => !r.read && ["failed", "partial"].includes(r.status)).length,
    recent: recent.map((id) => {
      const item = state.entries.find((r) => r.bot_id === id);
      const label = state.runningBots.has(id)
        ? "运行中"
        : item
          ? item.finished_at.slice(11, 16) + " " + runStatusLabel(item.status)
          : "尚未运行";
      return `${state.bots.find((b) => b.id === id)?.name ?? id}    ${label}`;
    }),
  };
  const signature = JSON.stringify(data);
  if (signature !== traySignature) {
    traySignature = signature;
    void invoke("update_tray", data).catch(() => {
      traySignature = "";
    });
  }
}

export function commandPanel() {
  if (state.loading || document.querySelector(ACTIVE_MODAL_SELECTOR)) return;
  const dlg = document.createElement("dialog");
  dlg.className = "commands";
  const close = prepareSmoothDialog(dlg);
  const ph = esc(t("搜索 Bot、命令、报告和日志…", "Search Bots, commands, reports, and logs…"));
  dlg.innerHTML = `<input type="text" aria-label="${ph}" placeholder="${ph}" /><section></section>`;
  const box = dlg.querySelector("input")!;
  const list = dlg.querySelector("section")!;
  const bot = activeBot();
  const choices: [string, () => void, string?][] = [
    [t("收件箱", "Inbox"), () => navigate("inbox"), "⌘I"],
    [t("新建 Bot"), () => navigate("new"), "⌘N"],
    [t("值班室"), () => navigate("studio")],
    [t("学习中心", "Learning Center"), () => navigate("learning")],
    [t("定时计划"), () => navigate("automations")],
    [t("全局设置"), () => navigate("settings"), "⌘,"],
    ...state.bots.map((b) => [b.name, () => void showBot(b.id)] as [string, () => void]),
  ];
  if (bot)
    choices.push(
      [t("编辑当前 Bot", "Edit current Bot"), () => editCurrent(bot)],
      [t("运行时间"), () => document.getElementById("btn-schedule-bot")?.click()],
      [state.language === "en-US" ? `Run "${bot.name}" now` : `立即运行「${bot.name}」`, () => void runBot(bot.id)],
    );
  let idx = 0;
  let hits: RunEntry[] = [];
  let timer = 0;
  let limit = 20;
  const draw = () => {
    const shown = choices.filter(([name]) => name.toLowerCase().includes(box.value.trim().toLowerCase()));
    for (const run of hits.slice(0, limit)) {
      const name = state.bots.find((b) => b.id === run.bot_id)?.name ?? run.bot_id;
      shown.push([
        `${name} · ${stripMarkdownExcerpt(run.summary) || runStatusLabel(run.status)}`,
        () => void openSaved(run.bot_id, run.id),
        run.finished_at.slice(5, 16).replace("T", " "),
      ]);
    }
    if (hits.length > limit)
      shown.push([
        t("显示更多记录", "Show more results"),
        () => {
          limit += 20;
          draw();
        },
      ]);
    list.innerHTML =
      shown
        .map(
          ([name, , shortcut], i) =>
            `<button class="rail-entry ${idx === i ? "active" : ""}"><span class="command-label">${esc(name)}</span><span>${esc(shortcut ?? "")}</span></button>`,
        )
        .join("") || esc(t("没有匹配的命令", "No matching commands"));
    list.querySelectorAll("button").forEach(
      (b, i) =>
        (b.onclick = () => {
          if (i !== shown.length - 1 || hits.length <= limit) close();
          shown[i][1]();
        }),
    );
    list.querySelector(".active")?.scrollIntoView({ block: "nearest" });
  };
  box.oninput = () => {
    idx = 0;
    hits = [];
    limit = 20;
    draw();
    window.clearTimeout(timer);
    const query = box.value.trim();
    if (query)
      timer = window.setTimeout(async () => {
        try {
          const found = await api.runIndex(query);
          if (!dlg.open || box.value.trim() !== query) return;
          hits = found;
          draw();
        } catch (err) {
          notify(String(err));
        }
      }, 150);
  };
  box.onkeydown = (ev) => {
    if (ev.isComposing) return;
    if (ev.key === "Enter") list.querySelector<HTMLButtonElement>(".active")?.click();
    if (["ArrowDown", "ArrowUp"].includes(ev.key)) {
      ev.preventDefault();
      const count = list.childElementCount;
      if (count) {
        idx = (idx + (ev.key === "ArrowUp" ? -1 : 1) + count) % count;
        draw();
      }
    }
  };
  document.body.append(dlg);
  dlg.onclose = () => {
    window.clearTimeout(timer);
    dlg.remove();
  };
  draw();
  dlg.showModal();
  markDialogReady(dlg);
  box.focus();
}

export function setupDesktop() {
  if (native) void listen<string>("tray-navigate", (e) => navigate(e.payload));
  document.addEventListener("keydown", (ev) => {
    if (
      !(ev.metaKey || ev.ctrlKey) ||
      ev.isComposing ||
      ev.altKey ||
      ev.shiftKey ||
      document.querySelector(ACTIVE_MODAL_SELECTOR) ||
      (ev.target as Element).closest(".pty-xterm-host")
    )
      return;
    const key = ev.key.toLowerCase();
    const actions: Record<string, string> = {
      k: "commands",
      n: "new",
      i: "inbox",
      f: "commands",
      ",": "settings",
    };
    if (!(key in actions)) return;
    ev.preventDefault();
    if (key === "k") commandPanel();
    else navigate(actions[key]);
  });
}

export function noticeSetting(override?: string) {
  const current = override ?? (localStorage.getItem("faro_notices") ?? "off");
  return `<div class="field"><label for="desktop-notice">${t("系统通知 · 此设备", "System notifications · this device")}</label>
    <select id="desktop-notice">${[
      ["off", t("关闭", "Off")],
      ["errors", t("仅失败或部分完成", "Failures and partial runs only")],
      ["all", t("所有新结果", "All new results")],
    ]
      .map(([key, label]) => `<option value="${key}" ${current === key ? "selected" : ""}>${esc(label)}</option>`)
      .join("")}</select>
    <div class="pref-hint">${t("只显示 Bot 名称和状态。收件箱中的旧记录不会触发提醒。", "Shows only Bot name and status. Older inbox entries will not alert.")}</div></div>`;
}
