import {
  api,
  specOf,
  type AppSettings,
  type BotConfig,
  type BotMemoryRecord,
  type BotRecord,
  type BotRunProgressEvent,
  type BotRunRecord,
  type DailyDigest,
  type DetectedAgentCli,
  type Finding,
  type ScheduleRecord,
  type SchedulerState,
  type SourceRecord,
  type StatusSummary,
  type ToolInvocation,
  type ToolRecord,
} from "./api";
import { esc } from "./bot-fields";
import type { ChainRelayState, ChainUiContext, NodePulseState } from "./chain-ui";
import { getLanguage, setLanguage, type UiLanguage } from "./i18n";
import type { IconName } from "./icons";
import { TIER_HINT, TIER_LABEL, tierOfBotType } from "./templates";
import { syncTerminalTheme } from "./terminal";

export type BotKind =
  | "vuln_radar"
  | "rss_digest"
  | "http_monitor"
  | "ai_brief"
  | "cli_task"
  | "agent_task"
  | "custom";

export type CenterMode =
  | { kind: "bot"; botId: string }
  | { kind: "search" }
  | { kind: "needs_you" }
  | { kind: "automations" }
  | { kind: "settings" };

export interface ScheduleDraft {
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
  name: string;
  mode: "ai" | "script" | "template";
  templateId: string;
  instruction: string;
  command: string;
  args: string;
  runtime: LocalModel | null;
  daily: boolean;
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
  height: number;
  expanded: boolean;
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
  onConfirm: () => Promise<void>;
}

export interface AttentionItem {
  botId: string;
  botName: string;
  title: string;
  tag: string;
  findingId: string | null;
}

export interface UiState {
  center: CenterMode;
  inspectorCollapsed: boolean;
  theme: "dark" | "light";
  language: UiLanguage;
  loading: boolean;
  bots: BotRecord[];
  botsExpanded: boolean;
  expandedHistoryBots: Set<string>;
  schedules: ScheduleRecord[];
  sources: SourceRecord[];
  tools: ToolRecord[];
  agentClis: DetectedAgentCli[] | null;
  agentCliProbeError: boolean;
  helpOpen: Set<string>;
  settings: AppSettings | null;
  status: StatusSummary | null;
  scheduler: SchedulerState | null;
  reportsDir: string;
  latestRuns: Record<string, BotRunRecord>;
  healthFindings: Finding[];
  botRunsCache: Record<string, BotRunRecord[]>;
  selectedSnapshot: BotRunRecord | null;
  previewDigest: DailyDigest | null;
  previewLookbackHours: number | null;
  previewAllHigh: boolean | null;
  workExpanded: boolean;
  expandedFindingId: string | null;
  searchQuery: string;
  runningBots: Set<string>;
  replayingBots: Set<string>;
  stoppingBots: Set<string>;
  runLogs: Record<string, BotRunProgressEvent[]>;
  activeRelays: Record<string, ChainRelayState>;
  nodePulse: Record<string, NodePulseState>;
  botMemoryCache: Record<string, BotMemoryRecord | null>;
  scheduleModal: ScheduleDraft | null;
  createDraft: CreateDraft | null;
  terminalDock: TerminalDockState | null;
  editDraft: EditBotDraft | null;
  showIngestModal: boolean;
  showAddVulnSourceForm: boolean;
  cfgNotifyExpanded: boolean | null;
  contextMenu: ContextMenuState | null;
  confirmDialog: ConfirmDialogState | null;
  toast: string | null;
}

export const DAILY_WEEKDAYS = [1, 2, 3, 4, 5, 6, 7];

const savedTheme = localStorage.getItem("vr_theme");
const initialTheme: "dark" | "light" =
  savedTheme === "light" || savedTheme === "dark" ? savedTheme : "dark";

export const state: UiState = {
  center: { kind: "bot", botId: "vuln_daily_radar" },
  inspectorCollapsed: true,
  theme: initialTheme,
  language: getLanguage(),
  loading: true,
  bots: [],
  botsExpanded: true,
  expandedHistoryBots: new Set(),
  schedules: [],
  sources: [],
  tools: [],
  agentClis: null,
  agentCliProbeError: false,
  helpOpen: new Set(),
  settings: null,
  status: null,
  scheduler: null,
  reportsDir: "",
  latestRuns: {},
  healthFindings: [],
  botRunsCache: {},
  selectedSnapshot: null,
  previewDigest: null,
  previewLookbackHours: null,
  previewAllHigh: null,
  workExpanded: false,
  expandedFindingId: null,
  searchQuery: "",
  runningBots: new Set(),
  replayingBots: new Set(),
  stoppingBots: new Set(),
  runLogs: {},
  activeRelays: {},
  nodePulse: {},
  botMemoryCache: {},
  scheduleModal: null,
  createDraft: null,
  terminalDock: null,
  editDraft: null,
  showIngestModal: false,
  showAddVulnSourceForm: false,
  cfgNotifyExpanded: null,
  contextMenu: null,
  confirmDialog: null,
  toast: null,
};

let renderHook: (() => void) | null = null;
export function registerRender(fn: () => void): void {
  renderHook = fn;
}
export function requestRender(): void {
  renderHook?.();
}

let toastTimer: number | undefined;
/** Update toast overlay directly on document.body without wiping `#app` DOM or resetting CSS animations. */
export function notify(msg: string): void {
  state.toast = msg;
  let el = document.getElementById("faro-toast");
  if (!el) {
    el = document.createElement("div");
    el.id = "faro-toast";
    el.className = "toast";
    document.body.appendChild(el);
  }
  el.textContent = msg;
  if (toastTimer) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    state.toast = null;
    document.getElementById("faro-toast")?.remove();
  }, 3200);
}

export function applyTheme(): void {
  document.documentElement.setAttribute("data-theme", state.theme);
  localStorage.setItem("vr_theme", state.theme);
  syncTerminalTheme(state.theme);
  setLanguage(state.language);
}

export function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

export function normalizeBotType(raw: string): BotKind {
  const s = (raw || "").trim().toLowerCase();
  if (s === "radar" || s === "sentinel" || s === "vuln_radar") return "vuln_radar";
  if (s === "rss" || s === "rss_digest") return "rss_digest";
  if (s === "http" || s === "http_monitor") return "http_monitor";
  if (s === "ai_brief" || s === "brief") return "ai_brief";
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
  if (!wds.length || wds.length === 7) return "每天";
  const sorted = [...wds].sort((a, b) => a - b);
  if (sorted.join(",") === "1,2,3,4,5") return "工作日";
  const names = ["", "一", "二", "三", "四", "五", "六", "日"];
  return `周${sorted.map((d) => names[d] ?? "").join("、")}`;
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
    const heartbeat = state.healthFindings.find((finding) => finding.bot_id === bot.id);
    if (heartbeat && bot.enabled) {
      out.push({ botId: bot.id, botName: bot.name, title: heartbeat.summary, tag: "运行逾期", findingId: null });
    }
    const run = state.latestRuns[bot.id];
    if (!run) continue;
    const kind = normalizeBotType(bot.bot_type);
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
    } else if (kind === "vuln_radar" && run.digest) {
      for (const e of run.digest.items) {
        if (e.vuln.is_kev || e.vuln.severity === "CRITICAL") {
          out.push({
            botId: bot.id,
            botName: bot.name,
            title: `${e.vuln.cve_id ?? e.vuln.canonical_key} · ${e.vuln.title}`,
            tag: e.vuln.is_kev ? "KEV" : "CRITICAL",
            findingId: `vuln:${e.vuln.canonical_key}`,
          });
        }
      }
      if (run.digest.all_sources_failed) {
        out.push({ botId: bot.id, botName: bot.name, title: "所有已启用漏洞源抓取失败", tag: "抓取异常", findingId: null });
      }
    } else if (kind === "http_monitor") {
      const checks = (run.output.payload?.checks ?? []) as Array<{ name: string; ok: boolean; detail: string }>;
      checks.forEach((c, idx) => {
        if (!c.ok) {
          out.push({ botId: bot.id, botName: bot.name, title: `${c.name} · ${c.detail}`, tag: "异常", findingId: `http:${idx}` });
        }
      });
    } else if (kind === "cli_task") {
      const steps = (run.output.payload?.steps ?? []) as ToolInvocation[];
      steps.forEach((s, idx) => {
        if (s.status !== "ok") {
          out.push({
            botId: bot.id,
            botName: bot.name,
            title: `${s.tool_name} · ${s.error ?? s.status}`,
            tag: s.status === "timeout" ? "超时" : "失败",
            findingId: `cli:${idx}`,
          });
        }
      });
    } else if (run.status === "failed") {
      out.push({ botId: bot.id, botName: bot.name, title: run.error ?? "运行失败", tag: "失败", findingId: null });
    }
  }
  return out;
}

export function botAttentionCount(botId: string): number {
  return collectAttentionItems().filter((a) => a.botId === botId).length;
}

export function renderTierBadge(botType: string): string {
  const tier = tierOfBotType(botType);
  if (!tier) return "";
  return `<span class="tier-badge ${tier}" title="${esc(TIER_HINT[tier])}">${TIER_LABEL[tier]}</span>`;
}

export function helpToggle(id: string): string {
  const open = state.helpOpen.has(id);
  return `<button type="button" class="help-toggle ${open ? "open" : ""}" data-help-toggle="${esc(id)}"
    aria-expanded="${open}" aria-controls="${esc(id)}" aria-label="查看说明">?</button>`;
}

export function helpPanel(id: string, body: string): string {
  if (!state.helpOpen.has(id)) return "";
  return `<div class="help-panel" id="${esc(id)}">${body}</div>`;
}

export function runStatusLabel(status: string): string {
  return status === "ok" ? "成功" : status === "partial" ? "部分完成" : status === "skipped" ? "已跳过" : "失败";
}

export function botScheduleLabel(botId: string): string {
  const linked = state.schedules.filter((schedule) => schedule.enabled && schedule.bot_ids.includes(botId));
  if (linked.length && state.scheduler?.enabled === false) return "定时已暂停";
  if (linked.length !== 1) return linked.length ? `${linked.length} 条定时` : "手动运行";
  const schedule = linked[0];
  return `${schedule.weekdays.length === 7 ? "每天 " : "定时 "}${pad2(schedule.hour)}:${pad2(schedule.minute)}`;
}

export function chainUiContext(): ChainUiContext {
  return {
    language: state.language,
    bots: state.bots,
    runningBots: state.runningBots,
    replayingBots: state.replayingBots,
    latestRuns: state.latestRuns,
    activeRelays: state.activeRelays,
    nodePulse: state.nodePulse,
    render: requestRender,
    runStatusLabel,
  };
}
