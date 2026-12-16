import {
  api,
  specOf,
  type AppSettings,
  type BotConfig,
  type BotMemoryRecord,
  type BotRecord,
  type BotRunProgressEvent,
  type BotRunRecord,
  type DetectedAgentCli,
  type Finding,
  type ScheduleRecord,
  type SchedulerState,
  type StatusSummary,
} from "./api";
import { esc } from "./bot-fields";
import type { ChainRelayState, ChainUiContext, NodePulseState } from "./chain-ui";
import { getLanguage, setLanguage, t, type UiLanguage } from "./i18n";
import type { IconName } from "./icons";
import { syncTerminalTheme } from "./terminal";

export type BotKind =
  | "cli_task"
  | "agent_task"
  | "custom";

export type CenterMode =
  | { kind: "bot"; botId: string }
  | { kind: "studio" }
  | { kind: "inbox" }
  | { kind: "learning" }
  | { kind: "automations" }
  | { kind: "settings" };

export interface ScheduleDraft {
  recurrence?: string;
  id: string;
  name: string;
  enabled: boolean;
  hour: number;
  minute: number;
  weekdays: number[];
  botIds: string[];
  forBot?: boolean;
}

export interface EditBotDraft {
  botId: string;
  avatar: string;
  name: string;
  description: string;
  spec?: ReturnType<typeof specOf>;
  config?: BotConfig;
}

export type LocalModel = NonNullable<BotConfig["agent_runtime"]>;

export interface CreateDraft {
  editing?: string;
  execution?: BotConfig["execution"];
  advanced?: boolean;
  originalParams?: Record<string,unknown>;
  name: string;
  mode: "ai" | "script";
  instruction: string;
  command: string;
  args: string;
  runtime: LocalModel | null;
  daily: boolean;
  customSchedule?: boolean;
  time: string;
  pending: boolean;
  error: string;
}

export interface TerminalDockState {
  botId: string;
  botName: string;
  runId: number;
  runTime: string;
  cliId: string;
  model: string;
  sessionId: string | null;
  resumed: boolean | null;
  status: "starting" | "running" | "exited" | "error";
  error: string;
  question: string;
  runtimeId?: string;
  hasOutput: boolean;
  layout: "split" | "focus" | "fold";
}

export type ContextMenuItem =
  | {
      kind: "action";
      label: string;
      iconName: IconName;
      danger?: boolean;
      disabled?: boolean;
      onSelect: () => void | Promise<void>;
    }
  | { kind: "divider" };

export interface ContextMenuState {
  x: number;
  y: number;
  headerTitle: string;
  headerSub: string;
  items: ContextMenuItem[];
}

export interface ConfirmDialogState {
  title: string;
  message: string;
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => Promise<void>;
}

export interface AttentionItem {
  botId: string;
  botName: string;
  title: string;
  tag: string;
  findingId: string | null;
  runId?: number;
}

export interface UiState {
  center: CenterMode;
  inspectorCollapsed: boolean;
  inspectorWidth: number;
  studioFloorIndex: number;
  theme: "dark" | "light";
  language: UiLanguage;
  loading: boolean;
  bots: BotRecord[];
  botsExpanded: boolean;
  schedules: ScheduleRecord[];
  agentClis: DetectedAgentCli[] | null;
  agentCliProbeError: boolean;
  settings: AppSettings | null;
  settingsDraft: (AppSettings & { desktopNotice: string }) | null;
  status: StatusSummary | null;
  scheduler: SchedulerState | null;
  reportsDir: string;
  latestRuns: Record<string, BotRunRecord>;
  entries: import("./api").RunEntry[];
  selectedSnapshot: BotRunRecord | null;
  expandedFindingId: string | null;
  runningBots: Set<string>;
  runningStartedAt: Record<string, number>;
  groupRunStartedAt: Record<string, number>;
  stoppingBots: Set<string>;
  runLogs: Record<string, BotRunProgressEvent[]>;
  activeRelays: Record<string, ChainRelayState>;
  nodePulse: Record<string, NodePulseState>;
  botMemoryCache: Record<string, BotMemoryRecord | null>;
  scheduleModal: ScheduleDraft | null;
  createDraft: CreateDraft | null;
  terminalDock: TerminalDockState | null;
  editDraft: EditBotDraft | null;
  cfgNotifyExpanded: boolean | null;
  contextMenu: ContextMenuState | null;
  confirmDialog: ConfirmDialogState | null;
  toast: string | null;
}

export const DAILY_WEEKDAYS = [1, 2, 3, 4, 5, 6, 7];

const savedTheme = localStorage.getItem("faro_theme");
const initialTheme: "dark" | "light" =
  savedTheme === "light" || savedTheme === "dark" ? savedTheme : matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
const savedInspectorWidth = Number.parseInt(localStorage.getItem("faro_inspector_width") ?? "", 10);
const initialInspectorWidth = Number.isFinite(savedInspectorWidth)
  ? Math.min(640, Math.max(280, savedInspectorWidth))
  : 344;

export const state: UiState = {
  center: { kind: "studio" },
  inspectorCollapsed: true,
  inspectorWidth: initialInspectorWidth,
  studioFloorIndex: 0,
  theme: initialTheme,
  language: getLanguage(),
  loading: true,
  bots: [],
  botsExpanded: true,
  schedules: [],
  agentClis: null,
  agentCliProbeError: false,
  settings: null,
  settingsDraft: null,
  status: null,
  scheduler: null,
  reportsDir: "",
  latestRuns: {},
  entries: [],
  selectedSnapshot: null,
  expandedFindingId: null,
  runningBots: new Set(),
  runningStartedAt: {},
  groupRunStartedAt: {},
  stoppingBots: new Set(),
  runLogs: {},
  activeRelays: {},
  nodePulse: {},
  botMemoryCache: {},
  scheduleModal: null,
  createDraft: null,
  terminalDock: null,
  editDraft: null,
  cfgNotifyExpanded: null,
  contextMenu: null,
  confirmDialog: null,
  toast: null,
};

/** Mark a bot as currently running, preserving its earliest start timestamp. */
export function markBotRunning(botId: string, startedAt = Date.now()): void {
  state.runningBots.add(botId);
  if (state.runningStartedAt[botId] === undefined) {
    state.runningStartedAt[botId] = startedAt;
  }
}

/** Clear running state and start timestamp when a bot finishes or is stopped. */
export function markBotStopped(botId: string): void {
  state.runningBots.delete(botId);
  state.stoppingBots.delete(botId);
  delete state.runningStartedAt[botId];
}

/** Reconcile `runningBots` from backend snapshot while keeping existing start timestamps. */
export function syncRunningBots(runningIds: readonly string[], now = Date.now()): void {
  const next = new Set(runningIds);
  for (const existingId of Object.keys(state.runningStartedAt)) {
    if (!next.has(existingId)) {
      delete state.runningStartedAt[existingId];
    }
  }
  runningIds.forEach((id, idx) => {
    if (state.runningStartedAt[id] === undefined) {
      state.runningStartedAt[id] = now + idx;
    }
  });
  state.runningBots = next;
}

let lastNonSettingsCenter: Exclude<CenterMode, { kind: "settings" }> = { kind: "studio" };
export function rememberNonSettingsCenter(center: CenterMode): void {
  if (center.kind !== "settings") lastNonSettingsCenter = center;
}
export function closeSettings(): void {
  state.center = lastNonSettingsCenter;
}

let renderHook: (() => void) | null = null;
export function registerRender(fn: () => void): void {
  renderHook = fn;
}
export function requestRender(): void {
  renderHook?.();
}

let toastTimer: number | undefined;
let toastLeaveTimer: number | undefined;
/** Update toast overlay directly on document.body without wiping `#app` DOM or resetting CSS animations. */
export function notify(msg: string): void {
  state.toast = msg;
  if (toastLeaveTimer) {
    window.clearTimeout(toastLeaveTimer);
    toastLeaveTimer = undefined;
  }
  let el = document.getElementById("faro-toast");
  if (!el) {
    el = document.createElement("div");
    el.id = "faro-toast";
    el.className = "toast";
    el.setAttribute("role", "status");
    document.body.appendChild(el);
  }
  el.classList.remove("is-leaving");
  el.textContent = msg;
  if (toastTimer) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    state.toast = null;
    const node = document.getElementById("faro-toast");
    if (!node) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      node.remove();
      return;
    }
    node.classList.add("is-leaving");
    toastLeaveTimer = window.setTimeout(() => {
      document.getElementById("faro-toast")?.remove();
      toastLeaveTimer = undefined;
    }, 160);
  }, 3200);
}

export function applyTheme(): void {
  if (document.documentElement.dataset.theme === state.theme && document.documentElement.lang === state.language) return;
  document.documentElement.setAttribute("data-theme", state.theme);
  localStorage.setItem("faro_theme", state.theme);
  syncTerminalTheme(state.theme);
  setLanguage(state.language);
}

export function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

export function normalizeBotType(raw: string): BotKind {
  const s = (raw || "").trim().toLowerCase();
  if (s === "cli_task") return "cli_task";
  if (s === "agent_task") return "agent_task";
  return "custom";
}

export function activeBot(): BotRecord | null {
  if (state.center.kind !== "bot") return null;
  const botId = state.center.botId;
  return state.bots.find((b) => b.id === botId) ?? state.bots[0] ?? null;
}

export function currentRunFor(bot: BotRecord): BotRunRecord | null {
  if (state.selectedSnapshot && state.selectedSnapshot.bot_id === bot.id) {
    return state.selectedSnapshot;
  }
  return state.latestRuns[bot.id] ?? null;
}

export function formatWeekdays(wds: number[]): string {
  if (!wds.length) return t("未选星期", "No days");
  if (wds.length === 7) return t("每天", "Every day");
  const sorted = [...wds].sort((a, b) => a - b);
  if (sorted.join(",") === "1,2,3,4,5") return t("工作日", "Weekdays");
  if (state.language === "en-US") {
    const enNames = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    return sorted.map((d) => enNames[d] ?? "").filter(Boolean).join(", ");
  }
  const names = ["", "一", "二", "三", "四", "五", "六", "日"];
  return `周${sorted.map((d) => names[d] ?? "").join("、")}`;
}

export interface SchedulePreviewInfo {
  cadence: string;
  nextRun: string | null;
  invalidReason?: string;
}

export function previewScheduleTrigger(params: {
  recurrence: string;
  hour: number;
  minute: number;
  weekdays: number[];
  enabled: boolean;
  botCount: number;
  now?: Date;
}): SchedulePreviewInfo {
  const now = params.now ?? new Date();
  const time = `${pad2(params.hour)}:${pad2(params.minute)}`;
  const r = params.recurrence ?? "";
  const formatDt = (d: Date) =>
    `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;

  if (r.startsWith("interval:")) {
    const mins = Number(r.slice(9));
    const cadence = Number.isFinite(mins) && mins >= 1
      ? (state.language === "en-US" ? `Every ${mins} min` : `每 ${mins} 分钟`)
      : t("间隔无效", "Invalid interval");
    if (!Number.isFinite(mins) || mins < 1) {
      return { cadence, nextRun: null, invalidReason: t("请填写大于 0 的间隔", "Enter an interval greater than 0") };
    }
    if (!params.enabled || params.botCount === 0) return { cadence, nextRun: null };
    const next = new Date(now.getTime() + Math.trunc(mins) * 60_000);
    return { cadence, nextRun: formatDt(next) };
  }
  if (r.startsWith("monthly:")) {
    const day = Number(r.slice(8));
    const cadence = state.language === "en-US" ? `Day ${day} · ${time}` : `每月 ${day} 日 ${time}`;
    if (!Number.isFinite(day) || day < 1 || day > 31) {
      return { cadence, nextRun: null, invalidReason: t("日期需在 1 至 31 之间", "Day must be between 1 and 31") };
    }
    if (!params.enabled || params.botCount === 0) return { cadence, nextRun: null };
    for (let mOff = 0; mOff <= 12; mOff++) {
      const cand = new Date(now.getFullYear(), now.getMonth() + mOff, day, params.hour, params.minute, 0, 0);
      if (cand.getDate() === day && cand.getTime() > now.getTime()) {
        return { cadence, nextRun: formatDt(cand) };
      }
    }
    return { cadence, nextRun: null };
  }
  if (r.startsWith("once:")) {
    const raw = r.slice(5);
    const cadence = raw ? raw.replace("T", " ") : t("仅一次", "Once");
    if (!raw) {
      return { cadence, nextRun: null, invalidReason: t("请选择运行日期与时间", "Choose a date and time") };
    }
    const cand = new Date(raw);
    if (Number.isNaN(cand.getTime())) {
      return { cadence, nextRun: null, invalidReason: t("日期时间格式无效", "Invalid date and time") };
    }
    if (!params.enabled || params.botCount === 0) return { cadence, nextRun: null };
    if (cand.getTime() <= now.getTime()) {
      return { cadence, nextRun: null, invalidReason: t("所选时间已过", "Selected time is in the past") };
    }
    return { cadence, nextRun: formatDt(cand) };
  }
  if (r.startsWith("cron:")) {
    const expr = r.slice(5).trim();
    const cadence = expr ? `Cron · ${expr}` : "Cron";
    if (!expr || expr.split(/\s+/).length !== 5) {
      return { cadence, nextRun: null, invalidReason: t("Cron 表达式需要 5 段（分 时 日 月 星期）", "Cron expression requires 5 fields") };
    }
    return { cadence, nextRun: params.enabled && params.botCount > 0 ? t("按 Cron 触发", "Triggered by cron") : null };
  }

  // Weekly mode
  const cadence = `${formatWeekdays(params.weekdays)} ${time}`;
  if (params.weekdays.length === 0) {
    return {
      cadence: t("未选星期", "No days selected"),
      nextRun: null,
      invalidReason: params.enabled
        ? t("请至少选择一天，或关闭「启用定时」保存为暂停", "Select at least one weekday, or disable to save paused")
        : undefined,
    };
  }
  if (!params.enabled || params.botCount === 0) return { cadence, nextRun: null };
  const allowed = new Set(params.weekdays);
  for (let offset = 0; offset <= 7; offset++) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset, params.hour, params.minute, 0, 0);
    const jsDay = d.getDay();
    const isoDay = jsDay === 0 ? 7 : jsDay;
    if (!allowed.has(isoDay)) continue;
    if (d.getTime() > now.getTime()) {
      return { cadence, nextRun: formatDt(d) };
    }
  }
  return { cadence, nextRun: null };
}

export function parseLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
}

export function unifiedFindings(run: BotRunRecord): Finding[] {
  return (run.output.payload?.findings ?? []) as Finding[];
}

export function collectAttentionItems(): AttentionItem[] {
  const out: AttentionItem[] = [];
  for (const bot of state.bots) {
    const run = state.latestRuns[bot.id];
    if (!run) continue;
    if (run.output.kind === "observation") {
      for (const finding of unifiedFindings(run)) {
        if (finding.severity !== "high" && finding.severity !== "critical") continue;
        out.push({
          botId: bot.id,
          botName: bot.name,
          title: `${finding.title} · ${finding.subject}`,
          tag: finding.severity,
          findingId: `observation:${finding.id}`,
        });
      }
      if (run.error) {
        out.push({ botId: bot.id, botName: bot.name, title: run.error, tag: "数据源异常", findingId: null });
      }
    } else if (run.status === "failed") {
      out.push({ botId: bot.id, botName: bot.name, title: run.error ?? "运行失败", tag: "失败", findingId: null });
    }
  }
  for (const item of state.entries) {
    if (item.read || !["failed","partial"].includes(item.status)) continue;
    if (state.latestRuns[item.bot_id]?.id === item.id && out.some(a => a.botId === item.bot_id && !a.runId)) continue;
    out.push({ botId: item.bot_id, botName: state.bots.find(b => b.id === item.bot_id)?.name ?? item.bot_id,
      title: item.summary || runStatusLabel(item.status), tag: item.finished_at.slice(5,16).replace("T"," ") + " · " + runStatusLabel(item.status),
      findingId: null, runId: item.id });
  }
  return out;
}

export function helpTip(bodyHtml: string): string {
  return `<span class="help-toggle" tabindex="0" role="note" aria-label="${esc(t("查看说明"))}">?<template class="help-tpl">${bodyHtml}</template></span>`;
}

export function runStatusLabel(status: string): string {
  return status === "ok"
    ? t("成功")
    : status === "partial"
      ? t("部分完成")
      : status === "skipped"
        ? t("已跳过")
        : t("失败");
}

export function botScheduleLabel(botId: string): string {
  const linked = state.schedules.filter((schedule) => schedule.enabled && schedule.bot_ids.includes(botId));
  if (!linked.length && state.schedules.some((s) => s.bot_ids.includes(botId))) return t("计划已暂停", "Schedule paused");
  if (linked.length !== 1) {
    return linked.length
      ? (state.language === "en-US" ? `${linked.length} schedules` : `${linked.length} 条定时`)
      : t("手动运行");
  }
  const schedule = linked[0];
  const next = schedule.next_run_at?.slice(5, 16).replace("T", " ");
  return next ? `${t("下次")} ${next}` : scheduleLabel(schedule);
}

export function scheduleLabel(schedule: ScheduleRecord): string {
  const r = schedule.recurrence ?? "";
  const time = `${pad2(schedule.hour)}:${pad2(schedule.minute)}`;
  if (r.startsWith("once:")) return r.slice(5).replace("T", " ");
  if (r.startsWith("monthly:")) {
    return state.language === "en-US" ? `Day ${r.slice(8)} · ${time}` : `每月 ${r.slice(8)} 日 ${time}`;
  }
  if (r.startsWith("cron:")) return r.slice(5);
  if (r.startsWith("interval:")) {
    return state.language === "en-US" ? `Every ${r.slice(9)} min` : `每 ${r.slice(9)} 分钟`;
  }
  if (!schedule.weekdays.length) return t("未选星期", "No days selected");
  return `${formatWeekdays(schedule.weekdays)} ${time}`;
}

export function chainUiContext(): ChainUiContext {
  return {
    language: state.language,
    bots: state.bots,
    runningBots: state.runningBots,
    latestRuns: state.latestRuns,
    activeRelays: state.activeRelays,
    nodePulse: state.nodePulse,
    render: requestRender,
    runStatusLabel,
  };
}
