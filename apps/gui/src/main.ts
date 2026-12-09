import "./style.css";
import {
  BOT_AVATARS,
  botTypeLabel,
  icon,
  renderBotAvatar,
  resolveAvatarDef,
  type IconName,
} from "./icons";
import {
  ADAPTER_CATALOG,
  api,
  emptySpec,
  specOf,
  toolIdsOf,
  type AppSettings,
  type AgentRuntimeInfo,
  type BotConfig,
  type BotRecord,
  type BotRunRecord,
  type BotSpec,
  type CliTaskStep,
  type DailyDigest,
  type Finding,
  type Predicate,
  type ScheduleRecord,
  type SchedulerState,
  type Severity,
  type SourceRecord,
  type SourceSpec,
  type StatusSummary,
  type ToolInvocation,
  type ToolRecord,
} from "./api";
import {
  BOT_TEMPLATES,
  NO_TEMPLATE,
  TIER_HINT,
  TIER_LABEL,
  applyTemplateToConfig,
  findTemplate,
  tierOfBotType,
  type BotTemplate,
} from "./templates";
import { closeAnySelect, enhanceSelectsIn } from "./select";
import { collectSourceFields, esc, renderSourceFields } from "./bot-fields";

/** "custom" = 由用户直接配置数据源和规则。 */
type BotKind =
  | "vuln_radar"
  | "rss_digest"
  | "http_monitor"
  | "ai_brief"
  | "cli_task"
  | "agent_task"
  | "custom";
type CenterMode =
  | { kind: "bot"; botId: string }
  | { kind: "search" }
  | { kind: "needs_you" }
  | { kind: "automations" }
  | { kind: "inbox" }
  | { kind: "tools" }
  | { kind: "settings" };

/** 编辑面板里「工具」区块的草稿（新建 / 编辑同一个 Tool） */
interface ToolDraft {
  id: string;
  name: string;
  kind: string;
  description: string;
  command: string;
  argsText: string;
  workingDir: string;
  envText: string;
  timeoutSeconds: number;
  allowExec: boolean;
  exclusive: boolean;
  enabled: boolean;
  isNew: boolean;
}

interface ScheduleDraft {
  id: string;
  name: string;
  enabled: boolean;
  hour: number;
  minute: number;
  weekdays: number[];
  botIds: string[];
}

interface EditBotDraft {
  botId: string;
  avatar: string;
  name: string;
  description: string;
  promptOverride: string;
  spec?: BotSpec;
  config?: BotConfig;
}

interface CreateDraft {
  avatar: string;
  name: string;
  description: string;
  /** 下拉选中的模板 ID；空串 = 不套用模板，创建空白 Bot */
  templateId: string;
}

type ContextMenuItem =
  | {
      kind: "action";
      label: string;
      iconName: IconName;
      danger?: boolean;
      disabled?: boolean;
      onSelect: () => void | Promise<void>;
    }
  | { kind: "divider" };

interface ContextMenuState {
  x: number;
  y: number;
  headerTitle: string;
  headerSub: string;
  items: ContextMenuItem[];
}

interface ConfirmDialogState {
  title: string;
  message: string;
  confirmLabel: string;
  onConfirm: () => Promise<void>;
}

interface UiState {
  center: CenterMode;
  inspectorCollapsed: boolean;
  theme: "dark" | "light";
  loading: boolean;
  bots: BotRecord[];
  botsExpanded: boolean;
  expandedHistoryBots: Set<string>;
  schedules: ScheduleRecord[];
  sources: SourceRecord[];
  tools: ToolRecord[];
  toolDraft: ToolDraft | null;
  toolTestResult: ToolInvocation | null;
  /** 本机 agent 运行环境检测结果，用于解释 Agent 数据源到底是什么。 */
  agentRuntime: AgentRuntimeInfo | null;
  /** 已展开的说明面板 id。按需查看，不常驻。 */
  helpOpen: Set<string>;
  settings: AppSettings | null;
  status: StatusSummary | null;
  scheduler: SchedulerState | null;
  reportsDir: string;
  latestRuns: Record<string, BotRunRecord>;
  botRunsCache: Record<string, BotRunRecord[]>;
  selectedSnapshot: BotRunRecord | null;
  previewDigest: DailyDigest | null;
  previewLookbackHours: number | null;
  previewAllHigh: boolean | null;
  workExpanded: boolean;
  expandedFindingId: string | null;
  searchQuery: string;
  runningBots: Set<string>;
  scheduleModal: ScheduleDraft | null;
  createDraft: CreateDraft | null;
  editDraft: EditBotDraft | null;
  showIngestModal: boolean;
  showAddVulnSourceForm: boolean;
  cfgLlmExpanded: boolean | null;
  cfgNotifyExpanded: boolean | null;
  contextMenu: ContextMenuState | null;
  confirmDialog: ConfirmDialogState | null;
  toast: string | null;
}

const savedTheme = localStorage.getItem("vr_theme");
const initialTheme: "dark" | "light" =
  savedTheme === "light" || savedTheme === "dark" ? savedTheme : "dark";

const state: UiState = {
  center: { kind: "bot", botId: "vuln_daily_radar" },
  inspectorCollapsed: true,
  theme: initialTheme,
  loading: true,
  bots: [],
  botsExpanded: true,
  expandedHistoryBots: new Set(),
  schedules: [],
  sources: [],
  tools: [],
  toolDraft: null,
  toolTestResult: null,
  agentRuntime: null,
  helpOpen: new Set(),
  settings: null,
  status: null,
  scheduler: null,
  reportsDir: "",
  latestRuns: {},
  botRunsCache: {},
  selectedSnapshot: null,
  previewDigest: null,
  previewLookbackHours: null,
  previewAllHigh: null,
  workExpanded: false,
  expandedFindingId: null,
  searchQuery: "",
  runningBots: new Set(),
  scheduleModal: null,
  createDraft: null,
  editDraft: null,
  showIngestModal: false,
  showAddVulnSourceForm: false,
  cfgLlmExpanded: null,
  cfgNotifyExpanded: null,
  contextMenu: null,
  confirmDialog: null,
  toast: null,
};

let toastTimer: number | undefined;
function notify(msg: string) {
  state.toast = msg;
  render();
  if (toastTimer) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    state.toast = null;
    document.querySelector(".toast")?.remove();
  }, 3200);
}

function applyTheme() {
  document.documentElement.setAttribute("data-theme", state.theme);
  localStorage.setItem("vr_theme", state.theme);
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

function normalizeBotType(raw: string): BotKind {
  if (raw === "rss_digest" || raw === "rss") return "rss_digest";
  if (raw === "http_monitor") return "http_monitor";
  if (raw === "ai_brief") return "ai_brief";
  if (raw === "cli_task") return "cli_task";
  if (raw === "agent_task") return "agent_task";
  if (raw === "custom") return "custom";
  return "vuln_radar";
}

function activeBot(): BotRecord | null {
  if (state.center.kind !== "bot") return null;
  const bid = state.center.botId;
  return state.bots.find((b) => b.id === bid) ?? state.bots[0] ?? null;
}

function currentRunFor(bot: BotRecord): BotRunRecord | null {
  if (state.selectedSnapshot && state.selectedSnapshot.bot_id === bot.id) {
    return state.selectedSnapshot;
  }
  return state.latestRuns[bot.id] ?? null;
}

function formatWeekdays(wds: number[]): string {
  if (wds.length === 0 || wds.length === 7) return "每天";
  const sorted = [...wds].sort((a, b) => a - b);
  if (sorted.join(",") === "1,2,3,4,5") return "工作日";
  const names = ["", "一", "二", "三", "四", "五", "六", "日"];
  return sorted.map((d) => `周${names[d] ?? d}`).join("、");
}

function parseLines(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

// ============================================================================
// Tool registry helpers
// ============================================================================
function toolById(id: string): ToolRecord | undefined {
  return state.tools.find((t) => t.id === id);
}

function parseEnvText(raw: string): Array<[string, string]> {
  return parseLines(raw)
    .map((line) => {
      const idx = line.indexOf("=");
      return idx > 0 ? [line.slice(0, idx).trim(), line.slice(idx + 1)] : null;
    })
    .filter((v): v is [string, string] => v !== null && v[0].length > 0);
}

function formatEnvText(env: Array<[string, string]>): string {
  return env.map(([k, v]) => `${k}=${v}`).join("\n");
}

function newToolDraft(): ToolDraft {
  return {
    id: "",
    name: "",
    kind: "cli",
    description: "",
    command: "",
    argsText: "",
    workingDir: "",
    envText: "",
    timeoutSeconds: 120,
    allowExec: false,
    exclusive: false,
    enabled: true,
    isNew: true,
  };
}

function draftFromTool(t: ToolRecord): ToolDraft {
  return {
    id: t.id,
    name: t.name,
    kind: t.kind,
    description: t.description,
    command: t.command,
    argsText: t.args_template.join(" "),
    workingDir: t.working_dir,
    envText: formatEnvText(t.env),
    timeoutSeconds: t.timeout_seconds,
    allowExec: t.allow_exec,
    exclusive: t.exclusive,
    enabled: t.enabled,
    isNew: false,
  };
}

function syncToolDraftFromDom() {
  const d = state.toolDraft;
  if (!d) return;
  const g = (id: string) => (document.getElementById(id) as HTMLInputElement | null)?.value ?? null;
  const c = (id: string) => (document.getElementById(id) as HTMLInputElement | null)?.checked ?? null;
  const v = g("tool-draft-id");
  if (v !== null) d.id = v.trim();
  const n = g("tool-draft-name");
  if (n !== null) d.name = n;
  const k = g("tool-draft-kind");
  if (k !== null) d.kind = k;
  const desc = g("tool-draft-desc");
  if (desc !== null) d.description = desc;
  const cmd = g("tool-draft-command");
  if (cmd !== null) d.command = cmd;
  const args = g("tool-draft-args");
  if (args !== null) d.argsText = args;
  const wd = g("tool-draft-workdir");
  if (wd !== null) d.workingDir = wd;
  const env = g("tool-draft-env");
  if (env !== null) d.envText = env;
  const to = g("tool-draft-timeout");
  if (to !== null) d.timeoutSeconds = Math.max(1, Number(to || 120));
  const ae = c("tool-draft-allow-exec");
  if (ae !== null) d.allowExec = ae;
  const ex = c("tool-draft-exclusive");
  if (ex !== null) d.exclusive = ex;
  const en = c("tool-draft-enabled");
  if (en !== null) d.enabled = en;
}

function toolDraftToRecord(d: ToolDraft): ToolRecord {
  const now = new Date().toISOString();
  const existing = toolById(d.id);
  return {
    id: d.id,
    name: d.name.trim(),
    kind: d.kind,
    description: d.description.trim(),
    enabled: d.enabled,
    command: d.command.trim(),
    args_template: d.argsText.split(/\s+/).filter((s) => s.length > 0),
    working_dir: d.workingDir.trim(),
    env: parseEnvText(d.envText),
    timeout_seconds: Math.max(1, d.timeoutSeconds),
    allow_exec: d.allowExec,
    exclusive: d.exclusive,
    created_at: existing?.created_at ?? now,
    updated_at: now,
  };
}

interface AttentionItem {
  botId: string;
  botName: string;
  title: string;
  tag: string;
  findingId: string | null;
}

function unifiedFindings(run: BotRunRecord): Finding[] {
  return (run.output.payload?.findings ?? []) as Finding[];
}

function collectAttentionItems(): AttentionItem[] {
  const out: AttentionItem[] = [];
  for (const bot of state.bots) {
    const run = state.latestRuns[bot.id];
    if (!run) continue;
    const kind = normalizeBotType(bot.bot_type);
    if (run.output.kind === "observation") {
      for (const finding of unifiedFindings(run)) {
        if (finding.severity !== "high" && finding.severity !== "critical") continue;
        out.push({
          botId: bot.id, botName: bot.name,
          title: `${finding.title} · ${finding.subject}`,
          tag: finding.severity, findingId: `observation:${finding.id}`,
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
        out.push({
          botId: bot.id,
          botName: bot.name,
          title: "所有已启用漏洞源抓取失败",
          tag: "抓取异常",
          findingId: null,
        });
      }
    } else if (kind === "http_monitor") {
      const checks = (run.output.payload?.checks ?? []) as Array<{ name: string; ok: boolean; detail: string }>;
      checks.forEach((c, idx) => {
        if (!c.ok) {
          out.push({
            botId: bot.id,
            botName: bot.name,
            title: `${c.name} · ${c.detail}`,
            tag: "异常",
            findingId: `http:${idx}`,
          });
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
      out.push({
        botId: bot.id,
        botName: bot.name,
        title: run.error ?? "运行失败",
        tag: "失败",
        findingId: null,
      });
    }
  }
  return out;
}

/** Bot 列表 / 搜索结果里的档位徽标：一眼区分推理与非推理。 */
function renderTierBadge(botType: string): string {
  const tier = tierOfBotType(botType);
  if (!tier) return "";
  return `<span class="tier-badge ${tier}" title="${esc(TIER_HINT[tier])}">${TIER_LABEL[tier]}</span>`;
}

/**
 * 说明入口：一个小小的 ? ，点开才显示解释。
 *
 * 编辑面板是拿来操作的，不该常驻大段解释——需要的人在需要时点一下就够了。
 */
function helpToggle(id: string): string {
  const open = state.helpOpen.has(id);
  return `<button type="button" class="help-toggle ${open ? "open" : ""}" data-help-toggle="${esc(id)}"
    aria-expanded="${open}" aria-controls="${esc(id)}" aria-label="查看说明">?</button>`;
}

function helpPanel(id: string, body: string): string {
  if (!state.helpOpen.has(id)) return "";
  return `<div class="help-panel" id="${esc(id)}">${body}</div>`;
}

function botAttentionCount(botId: string): number {
  return collectAttentionItems().filter((a) => a.botId === botId).length;
}

function openCreateBotModal() {
  state.createDraft = {
    avatar: BOT_AVATARS[0].id,
    name: "",
    description: "",
    // 默认不套用模板：空白 Bot 让用户先想清楚职责，而不是被推着四选一
    templateId: NO_TEMPLATE,
  };
  render();
}

// ============================================================================
// PANE 1: Left Sidebar Rail
// ============================================================================
function renderLeftRail(): string {
  const attentionTotal = collectAttentionItems().length;
  const enabledScheds = state.schedules.filter((s) => s.enabled);
  const nextSched = enabledScheds
    .slice()
    .sort((a, b) => a.next_run_at.localeCompare(b.next_run_at))[0];
  const activeBotId = state.center.kind === "bot" ? activeBot()?.id : null;

  const botTreeHtml = !state.botsExpanded
    ? ""
    : state.bots.length === 0
      ? `<div class="empty-state" style="padding:18px 8px">点击右上角 + 创建 Bot</div>`
      : state.bots
          .map((b) => {
            const isSelected = activeBotId === b.id;
            const histOpen = state.expandedHistoryBots.has(b.id);
            const isRunning = state.runningBots.has(b.id);
            const attn = botAttentionCount(b.id);
            const latest = state.latestRuns[b.id];
            const subText = isRunning
              ? "正在执行..."
              : attn > 0
                ? `${attn} 项待关注`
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
                      <span>历史记录 (${runs.length})</span>
                    </button>
                    ${
                      histOpen
                        ? runs
                            .slice(0, 12)
                            .map((r) => {
                              const snapActive = isSelected && state.selectedSnapshot?.id === r.id;
                              return `
                                <button class="tree-row ${snapActive ? "active" : ""}" data-select-run="${r.id}" data-bot-id="${esc(b.id)}">
                                  <span class="tree-row-left">
                                    <span class="status-dot-sm ${esc(r.status)}"></span>
                                    <span>${esc(r.trigger_type === "schedule" ? "定时" : "手动")} · ${esc(r.finished_at.slice(5, 16).replace("T", " "))}</span>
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

            return `
              <div class="bot-node">
                <button class="bot-item ${isSelected ? "active" : ""} ${b.enabled ? "" : "paused"}" data-select-bot="${esc(b.id)}">
                  ${renderBotAvatar(b.config.avatar)}
                  <span class="bot-info">
                    <div class="bot-name-line">
                      <span class="bot-name">${esc(b.name)}</span>
                      ${renderTierBadge(b.bot_type)}
                      <span class="status-dot-sm ${isRunning ? "running" : b.enabled ? (b.last_status ?? "") : ""}"></span>
                    </div>
                    <div class="${subCls} num">${esc(b.enabled ? subText : "已暂停")}</div>
                  </span>
                </button>
                ${historyHtml}
              </div>
            `;
          })
          .join("");

  return `
    <aside class="rail">
      <div class="rail-top">
        <div class="brand">
          ${icon("faro", 16)}
          <span>Faro</span>
        </div>
        <button id="btn-theme" class="icon-btn" title="切换深色或浅色主题">
          ${icon(state.theme === "dark" ? "sun" : "moon", 15)}
        </button>
      </div>

      <div class="rail-global">
        <button class="rail-entry ${state.center.kind === "search" ? "active" : ""}" data-center="search">
          <span class="rail-entry-left">${icon("search", 15)}<span>Search</span></span>
        </button>
        <button class="rail-entry ${state.center.kind === "needs_you" ? "active" : ""}" data-center="needs_you">
          <span class="rail-entry-left">${icon("bell", 15)}<span>Needs you</span></span>
          ${attentionTotal > 0 ? `<span class="rail-entry-meta sky num">${attentionTotal}</span>` : ""}
        </button>
        <button class="rail-entry ${state.center.kind === "inbox" ? "active" : ""}" data-center="inbox">
          <span class="rail-entry-left">${icon("fileText", 15)}<span>收件箱</span></span>
        </button>
        <button class="rail-entry ${state.center.kind === "automations" ? "active" : ""}" data-center="automations">
          <span class="rail-entry-left">${icon("clock", 15)}<span>Automations</span></span>
          <span class="rail-entry-meta num">${nextSched ? `${pad2(nextSched.hour)}:${pad2(nextSched.minute)}` : `${enabledScheds.length}`}</span>
        </button>
        <button class="rail-entry ${state.center.kind === "tools" ? "active" : ""}" data-center="tools">
          <span class="rail-entry-left">${icon("plug", 15)}<span>工具 · MCP · Skill</span></span>
          <span class="rail-entry-meta num">${state.tools.length}</span>
        </button>
      </div>

      <div class="bots-head">
        <button id="btn-toggle-bots-list" class="bots-head-title">
          ${icon(state.botsExpanded ? "chevronDown" : "chevronRight", 13)}
          <span>Bots</span>
        </button>
        <button id="btn-open-create-bot" class="icon-btn" title="新建 Bot">
          ${icon("plus", 15)}
        </button>
      </div>

      <div class="rail-bots">${botTreeHtml}</div>

      <div class="rail-footer">
        <button class="rail-entry ${state.center.kind === "settings" ? "active" : ""}" data-center="settings">
          <span class="rail-entry-left">${icon("sliders", 15)}<span>全局设置</span></span>
        </button>
        <button id="btn-open-reports" class="rail-entry">
          <span class="rail-entry-left">${icon("folder", 15)}<span>报告目录</span></span>
          <span class="rail-entry-meta">${icon("external", 13)}</span>
        </button>
      </div>
    </aside>
  `;
}

// ============================================================================
// PANE 2: Center Canvas (Bot Timeline + Global Views + Composer)
// ============================================================================
function renderBotTimeline(bot: BotRecord): string {
  const kind = normalizeBotType(bot.bot_type);
  const run = currentRunFor(bot);
  const digest = state.previewDigest ?? run?.digest ?? null;

  if (!run && kind === "custom" && !specOf(bot).sources.some((source) => source.enabled)) {
    return `
      <div class="timeline-wrap">
        <div class="trigger-bar">
          <span class="trigger-left">${icon("spark", 14)}<span>${esc(bot.description || "尚未配置职责")}</span></span>
          <span class="num">待配置</span>
        </div>
        <div class="empty-state">
          这个 Bot 还没有启用的数据源。<br />
          在配置面板添加数据源并保存，然后启用 Bot。
          <div style="margin-top:14px">
            <button id="btn-open-inspector-empty" class="btn btn-primary">${icon("sliders", 14)}<span>打开配置面板</span></button>
          </div>
        </div>
      </div>
    `;
  }

  if (!run && !digest) {
    return `
      <div class="timeline-wrap">
        <div class="trigger-bar">
          <span class="trigger-left">${icon("spark", 14)}<span>${esc(bot.description || botTypeLabel(kind))}</span></span>
          <span class="num">${bot.enabled ? "已启用" : "已暂停"}</span>
        </div>
        <div class="empty-state">
          该 Bot 还没有运行记录。
          <div style="margin-top:14px">
            <button id="btn-open-inspector-empty" class="btn btn-primary">打开配置面板</button>
          </div>
        </div>
      </div>
    `;
  }

  const triggerText = run
    ? `${run.trigger_type === "schedule" ? "定时触发" : "手动运行"} · ${run.finished_at.slice(5, 19).replace("T", " ")}`
    : "本地窗口预览";
  const attention = run?.output.kind === "observation" ? run.focus_count : 0;
  const statusTag = run
    ? run.status === "ok"
      ? `<span class="${attention ? "sev-warn" : "sev-ok"}">执行完成${attention ? ` · ${attention} 项待关注` : ""}</span>`
      : `<span class="sev-crit">${esc(run.status)}</span>`
    : "";

  let workToggleLabel = "查看执行详情";
  let workStepsHtml = "";
  let findingsHtml = "";
  let proseHtml = "";

  if (run?.output.kind === "observation" && !digest) {
    const observations = (run.output.payload?.observations ?? []) as Array<{
      subject: string; source_id: string; kind: string; payload: Record<string, unknown>;
    }>;
    const lines = observations.map(({ subject, source_id, kind: sampleKind, payload }) => {
      const name = String(payload.name ?? payload.tool_name ?? subject);
      const detail = sampleKind === "http_probe"
        ? [payload.status_code, payload.latency_ms == null ? null : `${payload.latency_ms} ms`, payload.error].filter((value) => value != null).join(" · ")
        : [payload.status, payload.exit_code, payload.error].filter((value) => value != null).join(" · ");
      const body = [payload.text, payload.stdout, payload.stderr]
        .filter((value) => typeof value === "string" && value.trim())
        .join("\n");
      return `<details class="finding-item">
        <summary class="finding-row">
          <span class="finding-main"><strong>${esc(name)}</strong><br />${esc(detail || source_id)}</span>
        </summary>
        <pre class="finding-detail" style="white-space:pre-wrap">${esc(body || JSON.stringify(payload, null, 2))}</pre>
      </details>`;
    });
    workToggleLabel = `查看 ${observations.length} 条观察详情`;
    workStepsHtml = lines.join("");
    for (const { kind: sampleKind, payload } of observations) {
      if (sampleKind === "agent_text" && typeof payload.text === "string" && payload.text.trim()) {
        proseHtml += `<pre class="timeline-prose" style="white-space:pre-wrap">${esc(payload.text)}</pre>`;
      }
    }
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>${run.error
      ? `<p class="timeline-prose sev-crit">${esc(run.error)}</p>` : ""}${proseHtml}`;
    findingsHtml = unifiedFindings(run).map((finding) => {
      const id = `observation:${finding.id}`;
      const expanded = state.expandedFindingId === id;
      return `<div class="finding-item ${expanded ? "selected" : ""}">
        <div class="finding-row" data-toggle-finding="${esc(id)}">
          <div class="finding-main">
            <span class="mono-pill">${esc(finding.severity)}</span>
            <div class="finding-title">${esc(finding.title)}</div>
            <div class="finding-sub">${esc(finding.subject)}</div>
          </div>
          <span>${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
        </div>
        ${expanded ? `<div class="finding-detail">${esc(finding.summary)}</div>` : ""}
      </div>`;
    }).join("");
  } else if (kind === "vuln_radar" && digest) {
    const stats = digest.source_stats;
    const totalMs = stats.reduce((acc, s) => acc + s.latency_ms, 0);
    workToggleLabel = `Worked across ${stats.length} 个情报源 · 累计耗时 ${(totalMs / 1000).toFixed(1)}s`;
    workStepsHtml = stats
      .map(
        (s) => `
      <div class="work-step-row">
        <span>${esc(s.source_name)}</span>
        <span class="num">${
          s.status === "ok"
            ? `<span class="sev-ok">抓取 ${s.found_count} · 高危 ${s.high_risk_count} · 命中 ${s.window_count}</span> (${s.latency_ms}ms)`
            : s.status === "failed"
              ? `<span class="sev-crit">失败: ${esc(s.error ?? "network")}</span>`
              : "跳过"
        }</span>
      </div>`
      )
      .join("");

    proseHtml = digest.all_sources_failed
      ? `<p class="timeline-prose sev-crit">告警：本次所有已启用信源均抓取失败，无法确认窗口内新增高危漏洞。</p>`
      : `<p class="timeline-prose">时间窗口 <span class="mono-pill">${esc(digest.window_start.slice(5, 16).replace("T", " "))} ~ ${esc(digest.window_end.slice(5, 16).replace("T", " "))}</span> 共识别重点高危 <strong class="num">${digest.items.length}</strong> 条，次要高危 <strong class="num">${digest.secondary_items.length}</strong> 条。</p>`;

    findingsHtml =
      digest.items.length === 0
        ? `<div class="empty-state" style="padding:24px 0">当前窗口内暂无重点高危漏洞。</div>`
        : digest.items
            .map((e) => {
              const v = e.vuln;
              const s = e.summary;
              const fid = `vuln:${v.canonical_key}`;
              const expanded = state.expandedFindingId === fid;
              const id = v.cve_id ?? v.canonical_key;
              const sightingsHtml = v.sightings
                .map(
                  (sg) => `<a class="ext-link code-id" href="${esc(sg.url)}" target="_blank" rel="noreferrer">${esc(sg.source_name)} (${esc(sg.source_item_id)})${icon("external", 11)}</a>`
                )
                .join("");
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${esc(fid)}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="mono-pill">${esc(id)}</span>
                        <span class="${v.severity === "CRITICAL" || v.is_kev ? "sev-crit" : "sev-warn"}" style="font-size:var(--fs-sm);font-weight:600">
                          ${v.severity === "CRITICAL" ? "严重" : "高危"}${v.is_kev ? " · KEV" : ""}
                        </span>
                        ${v.cvss_score !== null ? `<span class="mono-pill">CVSS ${v.cvss_score.toFixed(1)}</span>` : ""}
                      </div>
                      <div class="finding-title">${esc(v.title)}</div>
                      <div class="finding-sub">${esc(s.summary_zh)}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          <div class="finding-detail-row"><span class="finding-detail-key">影响范围</span><span>${esc(s.impact)}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">处置建议</span><span>${esc(s.action_advice)}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">披露时间</span><span class="num">${esc((v.disclosed_at ?? v.discovered_at).slice(0, 16).replace("T", " "))}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">来源印证</span><span class="finding-detail-links">${sightingsHtml || `<a class="ext-link" href="${esc(v.primary_url)}" target="_blank" rel="noreferrer">查看原文${icon("external", 11)}</a>`}</span></div>
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "rss_digest" && run) {
    const feedStats = (run.output.payload?.feed_stats ?? []) as Array<{ url: string; status: string; count: number; error?: string }>;
    const articles = (run.output.payload?.articles ?? []) as Array<{ title: string; link: string; published_at: string; summary: string }>;
    workToggleLabel = `抓取 ${feedStats.length} 个 RSS 订阅源`;
    workStepsHtml = feedStats
      .map(
        (f) => `
      <div class="work-step-row">
        <span class="code-id">${esc(f.url)}</span>
        <span>${f.status === "ok" ? `<span class="sev-ok">命中 ${f.count} 条</span>` : `<span class="sev-crit">失败</span>`}</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml =
      articles.length === 0
        ? `<div class="empty-state" style="padding:24px 0">窗口内暂无命中文章。</div>`
        : articles
            .map((a, idx) => {
              const fid = `rss:${idx}`;
              const expanded = state.expandedFindingId === fid;
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${fid}">
                    <div class="finding-main">
                      <div class="finding-title">${esc(a.title)}</div>
                      <div class="finding-sub num">${esc(a.published_at || "未标注时间")}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          <div class="finding-detail-row"><span class="finding-detail-key">摘要</span><span>${esc(a.summary || "暂无正文摘要")}</span></div>
                          ${a.link ? `<div class="finding-detail-row"><span class="finding-detail-key">链接</span><a class="ext-link" href="${esc(a.link)}" target="_blank" rel="noreferrer">阅读原文${icon("external", 11)}</a></div>` : ""}
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "http_monitor" && run) {
    const checks = (run.output.payload?.checks ?? []) as Array<{ name: string; url: string; ok: boolean; status_code: number | null; latency_ms: number; detail: string }>;
    workToggleLabel = `并发拨测 ${checks.length} 个监控目标`;
    workStepsHtml = checks
      .map(
        (c) => `
      <div class="work-step-row">
        <span>${esc(c.name)}</span>
        <span class="num">${c.ok ? `<span class="sev-ok">200</span> · ${c.latency_ms}ms` : `<span class="sev-crit">${esc(c.detail)}</span>`}</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml =
      checks.length === 0
        ? `<div class="empty-state" style="padding:24px 0">点击右上角「编辑 → 连接器」添加要巡检的目标 URL。</div>`
        : checks
            .map((c, idx) => {
              const fid = `http:${idx}`;
              const expanded = state.expandedFindingId === fid;
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${fid}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="${c.ok ? "sev-ok" : "sev-crit"}" style="font-size:var(--fs-sm);font-weight:600">${c.ok ? "正常" : "异常"}</span>
                        <span class="mono-pill">${c.latency_ms}ms</span>
                        <span class="code-id" style="color:var(--ink-muted)">${esc(c.url)}</span>
                      </div>
                      <div class="finding-title">${esc(c.name)}</div>
                      <div class="finding-sub">${esc(c.detail)}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          <div class="finding-detail-row"><span class="finding-detail-key">状态码</span><span class="num">${c.status_code ?? "-"}</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">延迟</span><span class="num">${c.latency_ms} ms</span></div>
                          <div class="finding-detail-row"><span class="finding-detail-key">详情</span><span>${esc(c.detail)}</span></div>
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "cli_task" && run) {
    const steps = (run.output.payload?.steps ?? []) as ToolInvocation[];
    workToggleLabel = `执行 ${steps.length} 个工具步骤 · 成功 ${steps.filter((s) => s.status === "ok").length}`;
    workStepsHtml = steps
      .map(
        (s) => `
      <div class="work-step-row">
        <span>${esc(s.tool_name)} <span class="mono-pill">${esc(s.kind)}</span></span>
        <span class="num">${
          s.status === "ok"
            ? `<span class="sev-ok">成功</span> · ${s.duration_ms}ms`
            : `<span class="sev-crit">${esc(s.error ?? s.status)}</span>`
        }</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml =
      steps.length === 0
        ? `<div class="empty-state" style="padding:24px 0">还没有配置执行步骤，请在编辑面板的「执行步骤」中添加。</div>`
        : steps
            .map((s, idx) => {
              const fid = `cli:${idx}`;
              const expanded = state.expandedFindingId === fid;
              const body = s.stdout.trim() || s.stderr.trim() || "（无输出）";
              return `
                <div class="finding-item ${expanded ? "selected" : ""}">
                  <div class="finding-row" data-toggle-finding="${fid}">
                    <div class="finding-main">
                      <div class="finding-head">
                        <span class="${s.status === "ok" ? "sev-ok" : "sev-crit"}" style="font-size:var(--fs-sm);font-weight:600">${s.status === "ok" ? "成功" : esc(s.status)}</span>
                        <span class="mono-pill">${s.exit_code ?? "-"}</span>
                        <span class="mono-pill">${s.duration_ms}ms</span>
                      </div>
                      <div class="finding-title">${esc(s.tool_name)}</div>
                      <div class="finding-sub">${esc(body.slice(0, 160))}${body.length > 160 ? "…" : ""}</div>
                    </div>
                    <span style="color:var(--ink-muted)">${icon(expanded ? "chevronDown" : "chevronRight", 15)}</span>
                  </div>
                  ${
                    expanded
                      ? `<div class="finding-detail">
                          ${s.error ? `<div class="finding-detail-row"><span class="finding-detail-key">错误</span><span class="sev-crit">${esc(s.error)}</span></div>` : ""}
                          <div class="finding-detail-row"><span class="finding-detail-key">stdout</span><pre style="margin:0;white-space:pre-wrap;font-size:12px;max-height:320px;overflow:auto;flex:1">${esc(s.stdout.trim() || "（空）")}</pre></div>
                          ${s.stderr.trim() ? `<div class="finding-detail-row"><span class="finding-detail-key">stderr</span><pre style="margin:0;white-space:pre-wrap;font-size:12px;max-height:200px;overflow:auto;flex:1">${esc(s.stderr.trim())}</pre></div>` : ""}
                          ${s.truncated ? `<div class="finding-detail-row"><span class="finding-detail-key">提示</span><span class="sev-warn">输出已截断</span></div>` : ""}
                        </div>`
                      : ""
                  }
                </div>
              `;
            })
            .join("");
  } else if (kind === "agent_task" && run) {
    const toolsUsed = (run.output.payload?.tools ?? []) as Array<{ name: string; kind: string }>;
    workToggleLabel = `Agent 可用工具 ${toolsUsed.length} 个`;
    workStepsHtml = toolsUsed
      .map(
        (t) => `
      <div class="work-step-row">
        <span>${esc(t.name)}</span>
        <span class="mono-pill">${esc(t.kind)}</span>
      </div>`
      )
      .join("");
    proseHtml = `<p class="timeline-prose">${esc(run.output.summary)}</p>`;
    findingsHtml = `<pre style="white-space:pre-wrap;font-family:var(--font-sans);font-size:var(--fs-base);line-height:1.7;margin:0;color:var(--ink)">${esc(run.output.markdown)}</pre>`;
  } else if (run) {
    const refs = (run.output.payload?.references ?? []) as Array<{ url: string; ok: boolean; error?: string }>;
    workToggleLabel = `读取 ${refs.length} 份参考资料`;
    workStepsHtml = refs
      .map(
        (r) => `
      <div class="work-step-row">
        <span class="code-id">${esc(r.url)}</span>
        <span>${r.ok ? `<span class="sev-ok">已抓取</span>` : `<span class="sev-crit">失败</span>`}</span>
      </div>`
      )
      .join("");
    proseHtml = `<pre style="white-space:pre-wrap;font-family:var(--font-sans);font-size:var(--fs-base);line-height:1.7;margin:0;color:var(--ink)">${esc(run.output.markdown)}</pre>`;
  }

  return `
    <div class="timeline-wrap">
      <div class="trigger-bar">
        <span class="trigger-left">${icon("clock", 14)}<span class="num">${esc(triggerText)}</span></span>
        <span>${statusTag}</span>
      </div>

      <button id="btn-toggle-work" class="work-toggle">
        ${icon(state.workExpanded ? "chevronDown" : "chevronRight", 14)}
        <span class="num">${esc(workToggleLabel)}</span>
      </button>
      ${state.workExpanded ? `<div class="work-steps">${workStepsHtml || `<div class="work-step-row"><span>无更多步骤明细</span></div>`}</div>` : ""}

      ${proseHtml}

      ${findingsHtml ? `<div class="finding-stream">${findingsHtml}</div>` : ""}
    </div>
  `;

}

function renderCenterSearch(): string {
  const q = state.searchQuery.trim().toLowerCase();
  const matchedBots = state.bots.filter(
    (b) => !q || b.name.toLowerCase().includes(q) || b.description.toLowerCase().includes(q)
  );
  const matchedVulns: Array<{ botId: string; botName: string; id: string; title: string; sev: string; key: string }> = [];
  for (const b of state.bots) {
    const run = state.latestRuns[b.id];
    if (run?.digest) {
      for (const e of run.digest.items) {
        const id = e.vuln.cve_id ?? e.vuln.canonical_key;
        if (!q || id.toLowerCase().includes(q) || e.vuln.title.toLowerCase().includes(q)) {
          matchedVulns.push({ botId: b.id, botName: b.name, id, title: e.vuln.title, sev: e.vuln.severity, key: e.vuln.canonical_key });
        }
      }
    }
  }

  return `
    <div class="timeline-wrap">
      <div class="field" style="margin-bottom:18px">
        <input id="input-global-search" type="text" value="${esc(state.searchQuery)}" placeholder="搜索 Bot 名称、CVE 编号或标题..." autofocus />
      </div>
      <div class="insp-section">
        <h3 class="insp-section-title">匹配的 Bots (${matchedBots.length})</h3>
        <div class="finding-stream">
          ${matchedBots
            .map(
              (b) => `
            <div class="finding-row" data-select-bot="${esc(b.id)}">
              <div class="finding-main">
                <div class="finding-title">${esc(b.name)} ${renderTierBadge(b.bot_type)}</div>
                <div class="finding-sub">${esc(b.description || botTypeLabel(b.bot_type))}</div>
              </div>
              <span class="mono-pill">${esc(botTypeLabel(b.bot_type))}</span>
            </div>`
            )
            .join("")}
        </div>
      </div>
      ${
        matchedVulns.length > 0
          ? `<div class="insp-section">
              <h3 class="insp-section-title">最新运行结果 (${matchedVulns.length})</h3>
              <div class="finding-stream">
                ${matchedVulns
                  .slice(0, 20)
                  .map(
                    (v) => `
                  <div class="finding-row" data-jump-finding-bot="${esc(v.botId)}" data-jump-finding-key="${esc(v.key)}">
                    <div class="finding-main">
                      <div class="finding-head"><span class="mono-pill">${esc(v.id)}</span><span style="color:var(--ink-muted);font-size:var(--fs-sm)">${esc(v.botName)}</span></div>
                      <div class="finding-title">${esc(v.title)}</div>
                    </div>
                  </div>`
                  )
                  .join("")}
              </div>
            </div>`
          : ""
      }
    </div>
  `;
}

function renderCenterNeedsYou(): string {
  const items = collectAttentionItems();
  return `
    <div class="timeline-wrap">
      <h2 style="margin:0 0 6px;font-size:18px;font-weight:600">Needs you</h2>
      <p style="margin:0 0 18px;font-size:var(--fs-sm);color:var(--ink-muted)">汇集全部 Bot 需要人工关注或立即处理的严重漏洞、异常站点与抓取故障。</p>
      ${
        items.length === 0
          ? `<div class="empty-state">当前所有 Bot 运行平稳，暂无待处理告警。</div>`
          : `<div class="finding-stream">
              ${items
                .map(
                  (it) => `
                <div class="finding-row" data-jump-attn-bot="${esc(it.botId)}" data-jump-attn-fid="${esc(it.findingId ?? "")}">
                  <div class="finding-main">
                    <div class="finding-head">
                      <span class="sev-crit" style="font-size:var(--fs-sm);font-weight:600">${esc(it.tag)}</span>
                      <span class="mono-pill">${esc(it.botName)}</span>
                    </div>
                    <div class="finding-title">${esc(it.title)}</div>
                  </div>
                  <span style="color:var(--ink-muted)">${icon("chevronRight", 15)}</span>
                </div>`
                )
                .join("")}
            </div>`
      }
    </div>
  `;
}

function renderCenterAutomations(): string {
  const listHtml =
    state.schedules.length === 0
      ? `<div class="empty-state">暂无定时计划，点击右上角「新建计划」创建。</div>`
      : `<div class="sched-list">
          ${state.schedules
            .map((s) => {
              const targets = s.bot_ids
                .map((bid) => state.bots.find((b) => b.id === bid)?.name ?? bid)
                .join("、");
              const nextText =
                s.enabled && s.next_run_at
                  ? `下次 <span class="num">${esc(s.next_run_at.slice(5, 16).replace("T", " "))}</span>`
                  : `<span>已暂停</span>`;
              return `
                <div class="sched-item ${s.enabled ? "" : "paused"}" data-select-sched="${esc(s.id)}">
                  <div style="min-width:0">
                    <div class="num" style="font-size:20px;font-weight:600;letter-spacing:-0.02em">${pad2(s.hour)}:${pad2(s.minute)}</div>
                    <div style="font-weight:500;margin-top:2px">${esc(s.name)}</div>
                    <div style="font-size:var(--fs-sm);color:var(--ink-muted);margin-top:2px">
                      ${esc(formatWeekdays(s.weekdays))} · ${nextText}
                    </div>
                    <div style="font-size:var(--fs-sm);color:var(--ink-secondary);margin-top:4px">${esc(targets || "未选择 Bot")}</div>
                  </div>
                  <div style="display:flex;align-items:center;gap:8px;flex-shrink:0">
                    <button class="icon-btn" data-edit-sched="${esc(s.id)}" title="编辑计划">${icon("sliders", 14)}</button>
                    <button class="icon-btn" data-run-sched="${esc(s.id)}" title="立即执行">${icon("play", 14)}</button>
                    <label class="switch sched-switch-wrap">
                      <input type="checkbox" class="toggle-sched" data-id="${esc(s.id)}" ${s.enabled ? "checked" : ""} />
                      <span class="slider"></span>
                    </label>
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>`;

  return `
    <div class="timeline-wrap">
      <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:12px;margin-bottom:18px">
        <div>
          <h2 style="margin:0 0 4px;font-size:18px;font-weight:600">Automations</h2>
          <p style="margin:0;font-size:var(--fs-sm);color:var(--ink-muted)">查看、编辑和执行定时计划。</p>
        </div>
        <button id="btn-new-sched" class="btn btn-primary">${icon("plus", 14)}<span>新建计划</span></button>
      </div>
      ${listHtml}
    </div>
  `;
}

function renderScheduleModal(): string {
  const d = state.scheduleModal;
  if (!d) return "";
  const wds = new Set(d.weekdays);
  const targetBots = new Set(d.botIds);
  const dayNames = ["", "一", "二", "三", "四", "五", "六", "日"];
  return `
    <div class="sheet-backdrop">
      <div class="sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">${d.id ? "编辑定时计划" : "新建定时计划"}</h2>
          <button id="btn-cancel-sched-modal" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <input id="sched-edit-id" type="hidden" value="${esc(d.id)}" />
          <div class="field"><label>名称</label><input id="sched-edit-name" type="text" value="${esc(d.name)}" /></div>
          <div class="field"><label>时间（北京时间 UTC+8）</label><input id="sched-edit-time" type="time" value="${pad2(d.hour)}:${pad2(d.minute)}" /></div>
          <div class="field">
            <label>重复星期</label>
            <div class="weekday-strip">
              ${[1, 2, 3, 4, 5, 6, 7].map((day) => `<button type="button" class="wd-cell ${wds.has(day) ? "active" : ""}" data-wd="${day}">${dayNames[day]}</button>`).join("")}
            </div>
          </div>
          <div class="field">
            <label>目标 Bots（支持多选）</label>
            <div class="check-list">
              ${state.bots
                .map(
                  (b) => `
                <div class="check-option">
                  <div style="min-width:0;flex:1">
                    <div style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(b.name)}</div>
                    <div style="font-size:12px;color:var(--ink-muted)">${esc(botTypeLabel(b.bot_type))}</div>
                  </div>
                  <label class="switch">
                    <input type="checkbox" class="sched-bot-chk" value="${esc(b.id)}" ${targetBots.has(b.id) ? "checked" : ""} />
                    <span class="slider"></span>
                  </label>
                </div>`
                )
                .join("")}
            </div>
          </div>
          <div class="pref-row">
            <span class="pref-label">启用定时计划</span>
            <label class="switch">
              <input id="sched-edit-enabled" type="checkbox" ${d.enabled ? "checked" : ""} />
              <span class="slider"></span>
            </label>
          </div>
        </div>
        <div class="sheet-footer">
          <button id="btn-cancel-sched-modal-2" class="btn btn-ghost">取消</button>
          <button id="btn-save-sched" class="btn btn-primary">保存计划</button>
        </div>
      </div>
    </div>
  `;
}

function renderCenterInbox(): string {
  const findings: Finding[] = [];
  for (const [botId, run] of Object.entries(state.latestRuns)) {
    const raw = (run.output?.payload as Record<string, unknown> | undefined)?.findings;
    if (!Array.isArray(raw)) continue;
    for (const f of raw as Finding[]) {
      findings.push({ ...f, bot_id: f.bot_id || botId });
    }
  }
  findings.sort((a, b) => {
    const rank = (s: string) => ({ critical: 5, high: 4, medium: 3, low: 2, info: 1 })[s] ?? 0;
    return rank(b.severity) - rank(a.severity);
  });

  const attention = findings.filter((f) => f.severity === "critical" || f.severity === "high");
  const rest = findings.filter((f) => f.severity !== "critical" && f.severity !== "high");
  const agentDecided = findings.filter((f) => f.provenance === "agent").length;

  const row = (f: Finding) => `
    <div class="finding-item">
      <div class="finding-row">
        <div class="finding-main">
          <div class="finding-head">
            <span class="sev-${f.severity === "critical" ? "crit" : f.severity === "high" ? "warn" : "ok"}" style="font-size:var(--fs-sm);font-weight:600">${esc(f.severity.toUpperCase())}</span>
            <span class="mono-pill">${(f.confidence * 100).toFixed(0)}%</span>
            <span class="tier-badge ${f.provenance === "agent" ? "reasoning" : "deterministic"}">${f.provenance === "agent" ? "模型裁决" : "规则判定"}</span>
            <span class="code-id" style="color:var(--ink-muted);font-size:11px">${esc(f.bot_id)}</span>
          </div>
          <div class="finding-title">${esc(f.title)}</div>
          <div class="finding-sub">${esc(f.summary || f.subject)}</div>
        </div>
      </div>
    </div>`;

  return `
    <div class="timeline-wrap">
      <h2 style="margin:0 0 6px;font-size:18px;font-weight:600">收件箱</h2>
      <p style="margin:0 0 18px;font-size:var(--fs-sm);color:var(--ink-muted)">
        共 ${findings.length} 条结论，其中 ${agentDecided} 条由模型裁决。置信度是判断可信程度的依据：规则判定为 100%，模型裁决看它自己报的数。
      </p>
      ${
        attention.length
          ? `<div class="insp-section"><h3 class="insp-section-title">需要关注 (${attention.length})</h3>
             <div class="finding-stream">${attention.map(row).join("")}</div></div>`
          : `<div class="empty-state">暂无需要关注的结论。</div>`
      }
      ${
        rest.length
          ? `<div class="insp-section"><h3 class="insp-section-title">其余 (${rest.length})</h3>
             <div class="finding-stream">${rest.map(row).join("")}</div></div>`
          : ""
      }
    </div>
  `;
}

function renderCenterTools(): string {
  const d = state.toolDraft;
  const res = state.toolTestResult;

  const listHtml =
    state.tools.length === 0
      ? `<div class="empty-state" style="padding:28px 20px">
          还没有注册任何能力。<br />
          点击上方任一卡片，添加你已有的 CLI 命令、MCP Server 或 Skill 目录。
        </div>`
      : `<div class="check-list">
          ${state.tools
            .map((t) => {
              const usedBy = state.bots.filter((b) => toolIdsOf(b.config).includes(t.id));
              return `
              <div class="check-option" style="align-items:flex-start">
                <div style="min-width:0;flex:1">
                  <div style="display:flex;align-items:center;gap:6px">
                    <span style="font-weight:600">${esc(t.name)}</span>
                    <span class="mono-pill">${esc(t.kind)}</span>
                    ${t.exclusive ? `<span class="tier-badge reasoning" title="只允许一个 Bot 绑定">独占</span>` : `<span class="tier-badge none" title="多个 Bot 可共享">共享</span>`}
                    ${t.allow_exec ? "" : `<span class="sev-warn" style="font-size:11px">未授权执行</span>`}
                    ${t.enabled ? "" : `<span class="sev-crit" style="font-size:11px">已停用</span>`}
                  </div>
                  <div class="code-id" style="font-size:11px;color:var(--ink-muted);margin-top:2px">${esc(t.command)}${t.args_template.length ? " " + esc(t.args_template.join(" ")) : ""}</div>
                  ${t.description ? `<div style="font-size:var(--fs-sm);color:var(--ink-muted);margin-top:2px">${esc(t.description)}</div>` : ""}
                  <div style="font-size:11px;color:var(--ink-muted);margin-top:4px">被 ${usedBy.length} 个 Bot 引用${usedBy.length ? `：${esc(usedBy.map((b) => b.name).join("、"))}` : ""}</div>
                </div>
                <div style="display:flex;gap:4px;flex-shrink:0">
                  <button class="btn btn-ghost" data-edit-tool="${esc(t.id)}" style="height:24px;padding:0 8px">编辑</button>
                  <button class="btn btn-ghost" data-delete-tool="${esc(t.id)}" style="height:24px;padding:0 8px">删除</button>
                </div>
              </div>`;
            })
            .join("")}
        </div>`;

  const editorHtml = d
    ? `
      <div class="insp-section" style="margin-top:18px;padding-top:16px;border-top:1px solid var(--hairline)">
        <h3 class="insp-section-title">${d.isNew ? "注册新工具" : `编辑工具 · ${esc(d.id)}`}</h3>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">
          <div class="field"><label>ID（唯一，Bot 引用时使用）</label><input id="tool-draft-id" type="text" value="${esc(d.id)}" placeholder="gh_cli" ${d.isNew ? "" : "disabled"} /></div>
          <div class="field"><label>名称</label><input id="tool-draft-name" type="text" value="${esc(d.name)}" placeholder="GitHub CLI" /></div>
        </div>
        <div class="field">
          <label>类型</label>
          <select id="tool-draft-kind">
            <option value="cli" ${d.kind === "cli" ? "selected" : ""}>CLI — 可执行命令</option>
            <option value="mcp" ${d.kind === "mcp" ? "selected" : ""}>MCP — MCP Server</option>
            <option value="skill" ${d.kind === "skill" ? "selected" : ""}>Skill — 含 SKILL.md 的目录</option>
          </select>
        </div>
        <div class="field">
          <label>${d.kind === "skill" ? "Skill 目录路径" : d.kind === "mcp" ? "Server 启动命令" : "可执行文件路径"}</label>
          <input id="tool-draft-command" type="text" value="${esc(d.command)}" placeholder="${d.kind === "skill" ? "/Users/me/.claude/skills/pdf" : d.kind === "mcp" ? "npx" : "/usr/local/bin/gh"}" />
        </div>
        <div class="field"><label>固定前置参数（空格分隔）</label><input id="tool-draft-args" type="text" value="${esc(d.argsText)}" placeholder="${d.kind === "mcp" ? "-y @modelcontextprotocol/server-github" : "--json"}" /></div>
        <div class="field"><label>说明（会作为描述提供给 Agent）</label><input id="tool-draft-desc" type="text" value="${esc(d.description)}" placeholder="这个工具能做什么" /></div>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">
          <div class="field"><label>工作目录（留空用运行目录）</label><input id="tool-draft-workdir" type="text" value="${esc(d.workingDir)}" /></div>
          <div class="field"><label>超时（秒）</label><input id="tool-draft-timeout" type="number" min="1" max="1800" value="${d.timeoutSeconds}" /></div>
        </div>
        <div class="field"><label>环境变量（每行 KEY=VALUE）</label><textarea id="tool-draft-env" rows="2" placeholder="GH_TOKEN=ghp_xxx">${esc(d.envText)}</textarea></div>
        <div class="pref-row">
          <div>
            <div class="pref-label">允许执行 ${helpToggle("tool-allow-help")}</div>
          </div>
          <label class="switch"><input id="tool-draft-allow-exec" type="checkbox" ${d.allowExec ? "checked" : ""} /><span class="slider"></span></label>
        </div>
        ${helpPanel("tool-allow-help", "默认关闭。关闭时任何引用该工具的 Bot 都会被拦截，需要你显式授权。")}
        <div class="pref-row">
          <div>
            <div class="pref-label">独占此工具 ${helpToggle("tool-exclusive-help")}</div>
          </div>
          <label class="switch"><input id="tool-draft-exclusive" type="checkbox" ${d.exclusive ? "checked" : ""} /><span class="slider"></span></label>
        </div>
        ${helpPanel("tool-exclusive-help", "开启后只允许一个 Bot 绑定它，修改或删除都不会影响别的 Bot。关闭则多个 Bot 共享同一份定义。")}
        <div class="pref-row">
          <span class="pref-label">启用该工具</span>
          <label class="switch"><input id="tool-draft-enabled" type="checkbox" ${d.enabled ? "checked" : ""} /><span class="slider"></span></label>
        </div>
        <div style="display:flex;gap:8px;margin-top:10px">
          <button id="btn-save-tool" class="btn btn-primary">保存工具</button>
          <button id="btn-test-tool" class="btn">试运行</button>
          <button id="btn-cancel-tool" class="btn btn-ghost">取消</button>
        </div>
        ${
          res
            ? `<div style="margin-top:12px;padding:10px;background:var(--well-bg);border:1px solid var(--hairline);border-radius:8px">
                <div style="font-size:var(--fs-sm);margin-bottom:6px">
                  状态 <span class="${res.status === "ok" ? "sev-ok" : "sev-crit"}">${esc(res.status)}</span>
                  · 退出码 ${res.exit_code ?? "-"} · ${res.duration_ms}ms
                </div>
                ${res.error ? `<div class="sev-crit" style="font-size:var(--fs-sm)">${esc(res.error)}</div>` : ""}
                ${res.stdout.trim() ? `<pre style="margin:6px 0 0;white-space:pre-wrap;font-size:12px;max-height:240px;overflow:auto">${esc(res.stdout.trim())}</pre>` : ""}
                ${res.stderr.trim() ? `<pre style="margin:6px 0 0;white-space:pre-wrap;font-size:12px;max-height:160px;overflow:auto;color:var(--ink-muted)">${esc(res.stderr.trim())}</pre>` : ""}
              </div>`
            : ""
        }
      </div>`
    : "";

  const countOf = (k: string) => state.tools.filter((t) => t.kind === k).length;

  return `
    <div class="timeline-wrap" style="max-width:780px">
      <div style="margin-bottom:14px">
        <h2 style="margin:0 0 6px;font-size:18px;font-weight:600">工具 · MCP · Skill</h2>
        <p style="margin:0;font-size:var(--fs-sm);color:var(--ink-muted)">把你已有的能力注册到这里一次，多个 Bot 引用同一个定义。子进程只继承白名单环境变量，密钥需在「环境变量」里显式声明。</p>
      </div>

      <div class="kind-cards">
        <button type="button" class="kind-card" data-new-tool-kind="cli">
          <div class="kind-card-head">${icon("plug", 18)}<span>CLI 命令</span><span class="num">${countOf("cli")}</span></div>
          <div class="kind-card-desc">现成的可执行文件，如 <code>gh</code>、<code>kubectl</code>、自研脚本</div>
          <div class="kind-card-cta">${icon("plus", 12)}<span>再注册一个</span></div>
        </button>
        <button type="button" class="kind-card" data-new-tool-kind="mcp">
          <div class="kind-card-head">${icon("globe", 18)}<span>MCP Server</span><span class="num">${countOf("mcp")}</span></div>
          <div class="kind-card-desc">通过 <code>npx</code> / <code>uvx</code> 等启动的 MCP 服务</div>
          <div class="kind-card-cta">${icon("plus", 12)}<span>再注册一个</span></div>
        </button>
        <button type="button" class="kind-card" data-new-tool-kind="skill">
          <div class="kind-card-head">${icon("fileText", 18)}<span>Skill 目录</span><span class="num">${countOf("skill")}</span></div>
          <div class="kind-card-desc">含 <code>SKILL.md</code> 的目录，描述会自动提供给 Agent</div>
          <div class="kind-card-cta">${icon("plus", 12)}<span>再注册一个</span></div>
        </button>
      </div>

      ${
        d
          ? `<div class="tool-form-hint">正在${d.isNew ? "注册新" : "编辑"} ${d.kind.toUpperCase()} 工具 —— 保存后可继续注册下一个，数量不限。</div>`
          : `<div class="tool-form-hint">三类能力都可以注册任意多个，每类一个入口按钮，点击即可新增。</div>`
      }
      ${listHtml}
      ${editorHtml}
    </div>
  `;
}

function renderCenterGlobalSettings(): string {
  const s = state.settings;
  if (!s) return `<div class="empty-state">加载中...</div>`;
  return `
    <div class="timeline-wrap" style="max-width:640px">
      <h2 style="margin:0 0 6px;font-size:18px;font-weight:600">全局设置</h2>
      <p style="margin:0 0 20px;font-size:var(--fs-sm);color:var(--ink-muted)">工作台共享出口代理与 SSRF 安全边界，具体业务参数配置在各 Bot 的 Connectors 与 Files 中。</p>
      <div class="field"><label>HTTPS 出口代理（例如 http://127.0.0.1:7890）</label><input id="glob-proxy" type="text" value="${esc(s.egress_proxy_url)}" /></div>
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:12px">
        <div class="field"><label>默认 HTTP 超时（秒）</label><input id="glob-timeout" type="number" min="3" max="120" value="${s.http_timeout_seconds}" /></div>
        <div class="field"><label>每个 Bot 自动保留历史条数（0 不限制）</label><input id="glob-max-runs" type="number" min="0" max="500" value="${s.max_runs_per_bot ?? 30}" /></div>
      </div>
      <div class="pref-row">
        <div>
          <div class="pref-label">允许访问内网或环回地址</div>
          <div class="pref-hint">默认关闭防 SSRF ${helpToggle("ssrf-help")}</div>
          ${helpPanel("ssrf-help", "默认关闭私网访问以防 SSRF。仅当 Bot 需要监控内网自建服务时开启。")}
        </div>
        <label class="switch">
          <input id="glob-private" type="checkbox" ${s.allow_private_network ? "checked" : ""} />
          <span class="slider"></span>
        </label>
      </div>
      <div style="margin-top:14px">
        <button id="btn-save-global-settings" class="btn btn-primary">保存全局设置</button>
      </div>
      <div style="margin-top:28px;padding-top:18px;border-top:1px solid var(--hairline)">
        <div class="pref-row">
          <div>
            <div class="pref-label">SQLite 本地存储</div>
            <div class="pref-hint code-id">${esc(state.status?.db_path ?? "")}</div>
          </div>
          <button id="btn-open-reports-2" class="btn">${icon("folder", 14)}<span>报告目录</span></button>
        </div>
      </div>
    </div>
  `;
}

function renderCenterPane(): string {
  const bot = activeBot();
  const titleLabel =
    state.center.kind === "bot" && bot
      ? bot.name
      : state.center.kind === "search"
        ? "Search"
        : state.center.kind === "needs_you"
          ? "Needs you"
          : state.center.kind === "automations"
            ? "Automations"
            : state.center.kind === "inbox"
              ? "收件箱"
              : state.center.kind === "tools"
                ? "工具注册表"
                : "全局设置";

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
                <span>快照 ${esc(state.selectedSnapshot.finished_at.slice(11, 16))}</span>
                ${icon("x", 12)}
              </button>`
            : ""
        }
      </div>
      ${bot && state.center.kind === "bot" ? `<div class="bot-actions">
        ${bot.enabled
          ? `<button id="btn-run-active-bot" class="btn" ${state.runningBots.has(bot.id) || !specOf(bot).sources.some((source) => source.enabled) ? "disabled" : ""}>${state.runningBots.has(bot.id) ? "运行中" : "立即运行"}</button>`
          : `<button id="btn-enable-active-bot" class="btn">启用 Bot</button>`}
        <button id="btn-edit-active-bot" class="btn">${icon("sliders", 14)}<span>编辑配置</span></button>
      </div>` : ""}
    </div>
  `;

  if (state.loading) {
    return `<section class="canvas">${tabBar}<div class="canvas-scroll"><div class="empty-state">正在初始化工作台...</div></div></section>`;
  }

  let bodyHtml = "";
  if (state.center.kind === "bot") {
    if (bot) {
      bodyHtml = renderBotTimeline(bot);
    } else {
      bodyHtml = `<div class="empty-state">点击左上角 + 新建第一个 Bot。</div>`;
    }
  } else if (state.center.kind === "search") {
    bodyHtml = renderCenterSearch();
  } else if (state.center.kind === "needs_you") {
    bodyHtml = renderCenterNeedsYou();
  } else if (state.center.kind === "automations") {
    bodyHtml = renderCenterAutomations();
  } else if (state.center.kind === "inbox") {
    bodyHtml = renderCenterInbox();
  } else if (state.center.kind === "tools") {
    bodyHtml = renderCenterTools();
  } else {
    bodyHtml = renderCenterGlobalSettings();
  }

  return `
    <section class="canvas">
      ${tabBar}
      <div class="canvas-scroll">${bodyHtml}</div>
    </section>
  `;
}

// ============================================================================
// PANE 3: Right Unified Edit Drawer (Only visible when editing a Bot)
// ============================================================================
function renderAvatarPicker(selectedId: string, attrName: string): string {
  return `
    <div class="avatar-picker">
      ${BOT_AVATARS.map(
        (av) => `
        <button type="button" class="avatar-choice" ${attrName}="${av.id}" aria-label="${esc(av.label)}" title="${esc(av.label)}" aria-pressed="${selectedId === av.id}">
          ${renderBotAvatar(av.id, 36)}
        </button>`
      ).join("")}
    </div>
  `;
}

function renderRightInspector(): string {
  const bot = activeBot();
  if (state.center.kind !== "bot" || !bot || state.inspectorCollapsed) {
    return "";
  }

  const draft = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft : null;
  const c = draft?.config ?? bot.config;
  const spec = draft?.spec ?? specOf(bot);
  const legacy = spec.sources.some((source) => source.adapter === "legacy");
  const selectedAvatar = draft?.avatar || resolveAvatarDef(c.avatar).id;
  const nameVal = draft?.name ?? bot.name;
  const descVal = draft?.description ?? bot.description;
  const promptVal = draft?.promptOverride ?? c.prompt_override;

  const selectedChannels = new Set(c.notify_channels);
  const llmOn = state.cfgLlmExpanded ?? c.llm_enabled;
  const notifyOn = state.cfgNotifyExpanded ?? c.notify_enabled;

  const sourcesHtml = `
    <div class="insp-section">
      <div class="source-card-head" style="justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">数据源 (${spec.sources.length})</h4>
        ${legacy && bot.bot_type === "vuln_radar"
          ? `<button id="btn-open-ingest" class="btn btn-ghost">导入 AVD</button>
             <button id="btn-toggle-add-vuln-source" class="btn btn-ghost">${state.showAddVulnSourceForm ? "取消新增" : "新增 RSS 源"}</button>`
          : ""}
        ${legacy ? "" : `<button id="btn-add-source" class="btn btn-ghost">${icon("plus", 12)}<span>添加数据源</span></button>`}
      </div>
      ${legacy && bot.bot_type === "vuln_radar" && state.showAddVulnSourceForm ? `
        <div class="source-card">
          <div class="field"><label for="new-src-id">来源 ID</label><input id="new-src-id" type="text"></div>
          <div class="field"><label for="new-src-name">来源名称</label><input id="new-src-name" type="text"></div>
          <div class="field"><label for="new-src-url">RSS 订阅地址</label><input id="new-src-url" type="url"></div>
          <button id="btn-submit-add-source" class="btn">保存 RSS 来源</button>
        </div>` : ""}
      ${spec.sources.length === 0 ? `<div class="pref-hint">添加数据源后可配置并执行 Bot。</div>` : ""}
      ${spec.sources.map((source, index) => {
        const builtIn = source.adapter === "legacy";
        const kind = builtIn ? normalizeBotType(bot.bot_type) : source.adapter;
        const params = builtIn && !draft?.spec ? bot.config.params : source.params;
        const fields = renderSourceFields(kind, index, params, state.sources, state.tools);
        const title = ADAPTER_CATALOG.find((adapter) => adapter.id === source.adapter)?.label;
        const upstreamBots = state.bots.filter((b) => b.id !== bot.id);
        const targetField =
          source.adapter === "http-probe"
            ? `<div class="field">
                 <label for="source-target-${index}">目标 URL</label>
                 <input id="source-target-${index}" class="source-target" type="text" value="${esc(source.target)}" placeholder="https://example.com/health" />
               </div>`
            : source.adapter === "bot-findings"
              ? `<div class="field">
                   <label for="source-target-${index}">上游 Bot</label>
                   <select id="source-target-${index}" class="source-target">
                     <option value="">选择要读取的 Bot</option>
                     ${upstreamBots
                       .map((b) => `<option value="${esc(b.id)}" ${b.id === source.target ? "selected" : ""}>${esc(b.name)}</option>`)
                       .join("")}
                     ${source.target && !upstreamBots.some((b) => b.id === source.target)
                       ? `<option value="${esc(source.target)}" selected>${esc(source.target)}（已删除）</option>`
                       : ""}
                   </select>
                 </div>`
              : "";
        const agentNote =
          source.adapter === "agent"
            ? `<div class="source-note ${state.agentRuntime && !state.agentRuntime.available ? "warn" : ""}">
                 ${
                   state.agentRuntime
                     ? `${esc(state.agentRuntime.summary)}${
                         state.agentRuntime.cli && !state.agentRuntime.sdk
                           ? `（${esc(state.agentRuntime.cli)}）`
                           : ""
                       }`
                     : "检测本机 Agent 运行环境…"
                 }
               </div>`
            : "";
        const cliNote =
          source.adapter === "cli" && state.tools.filter((t) => t.kind === "cli").length === 0
            ? `<div class="source-note warn">还没有注册 CLI 工具，先到「工具 · MCP · Skill」页注册，这里才有可选项。</div>`
            : "";
        return `<div class="source-card" data-source-card="${index}">
          <div class="source-card-head">
            ${builtIn ? "" : `<select class="source-adapter" aria-label="数据源类型">
              ${title ? "" : `<option value="${esc(source.adapter)}" selected>${esc(source.adapter)}</option>`}
              ${ADAPTER_CATALOG.filter((adapter) => adapter.id !== "test").map((adapter) =>
                `<option value="${adapter.id}" ${adapter.id === source.adapter ? "selected" : ""}>${adapter.label}</option>`
              ).join("")}
            </select>`}
            <label class="check-inline"><input type="checkbox" class="source-enabled" ${source.enabled ? "checked" : ""}>启用</label>
            ${builtIn ? "" : `<button class="icon-btn" data-del-source="${index}" title="删除数据源">${icon("trash", 13)}</button>`}
          </div>
          ${agentNote}
          ${cliNote}
          ${targetField}
          ${builtIn ? "" : `<div class="field">
            <label for="source-every-${index}">检查间隔（秒）</label>
            <input id="source-every-${index}" class="source-every" type="number" min="60" value="${source.every_seconds}">
          </div>`}
          ${source.adapter === "bot-findings" ? `<div class="field">
            <label for="source-window-${index}">只读取最近多少秒内的结论</label>
            <input id="source-window-${index}" class="source-window" type="number" min="60" value="${source.window_seconds}">
          </div>` : ""}
          ${fields ?? `<div class="field">
            <label for="source-params-${index}">参数 JSON</label>
            <textarea id="source-params-${index}" class="source-params" rows="4">${esc(JSON.stringify(params ?? {}, null, 2))}</textarea>
          </div>`}
        </div>`;
      }).join("")}
    </div>
  `;

  // ---- tools -------------------------------------------------------------
  const boundIds = new Set(toolIdsOf(c));
  const toolsHtml = `
    <div class="insp-section">
      <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">可用工具</h4>
        <button id="btn-goto-tools" class="btn btn-ghost" style="height:24px;padding:0 8px">管理</button>
      </div>
      ${
        state.tools.length === 0
          ? `<div class="pref-hint">还没有注册工具。先去「工具 · MCP · Skill」页注册，再回来绑定。</div>`
          : `<div class="check-list">
              ${state.tools
                .map((t) => {
                  const checked = boundIds.has(t.id);
                  const otherOwner = t.exclusive
                    ? state.bots.find((b) => b.id !== bot.id && toolIdsOf(b.config).includes(t.id))
                    : undefined;
                  const locked = Boolean(otherOwner) && !checked;
                  return `
                  <div class="check-option ${locked ? "locked" : ""}">
                    <div style="min-width:0;flex:1">
                      <div style="display:flex;align-items:center;gap:6px">
                        <span style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(t.name)}</span>
                        <span class="mono-pill">${esc(t.kind)}</span>
                        ${t.exclusive ? `<span class="tier-badge reasoning">独占</span>` : ""}
                        ${t.allow_exec ? "" : `<span class="sev-warn" style="font-size:11px">未授权</span>`}
                      </div>
                      <div class="code-id" style="font-size:11px;color:var(--ink-muted)">${esc(t.id)}${
                        otherOwner ? ` · 已被「${esc(otherOwner.name)}」独占` : ""
                      }</div>
                    </div>
                    <label class="switch" title="${locked ? "被其他 Bot 独占" : checked ? "移除" : "绑定"}">
                      <input type="checkbox" class="bot-tool-switch" data-id="${esc(t.id)}" ${checked ? "checked" : ""} ${locked ? "disabled" : ""} />
                      <span class="slider"></span>
                    </label>
                  </div>`;
                })
                .join("")}
            </div>`
      }
    </div>
  `;

  // ---- judge -------------------------------------------------------------
  // 运算符与级别用可读文案，减少对说明的依赖。
  const OP_LABELS: Record<string, string> = {
    gt: ">", gte: "≥", lt: "<", lte: "≤", eq: "=", ne: "≠",
    is_new: "新出现", changed: "有变化", missing: "缺失",
  };
  const SEV_LABELS: Record<string, string> = {
    info: "提示", low: "低", medium: "中", high: "高", critical: "严重",
  };
  const AGG_LABELS: Record<string, string> = {
    last: "最近一次", avg: "平均", max: "最大", p95: "P95", sum: "求和",
  };
  const predsHtml = spec.judge.predicates
    .map(
      (p, i) => `
      <div class="pred-row">
        <input class="pred-metric" data-pred-idx="${i}" type="text" value="${esc(p.metric)}" placeholder="指标" aria-label="指标" />
        <select class="pred-op" data-pred-idx="${i}" aria-label="运算">
          ${["gt", "gte", "lt", "lte", "eq", "ne", "is_new", "changed"]
            .map((op) => `<option value="${op}" ${op === p.op ? "selected" : ""}>${OP_LABELS[op] ?? op}</option>`)
            .join("")}
        </select>
        <input class="pred-value" data-pred-idx="${i}" type="number" step="any" value="${p.value}" aria-label="阈值" />
        <select class="pred-sev" data-pred-idx="${i}" aria-label="级别">
          ${["info", "low", "medium", "high", "critical"]
            .map((v) => `<option value="${v}" ${v === p.severity ? "selected" : ""}>${SEV_LABELS[v] ?? v}</option>`)
            .join("")}
        </select>
        <input class="pred-windows" data-pred-idx="${i}" type="number" min="1" max="10" value="${p.require_windows}" title="连续满足几个检查窗口才报" aria-label="连续窗口数" />
        <button class="icon-btn" data-del-pred="${i}" title="删除">${icon("x", 12)}</button>
      </div>`
    )
    .join("");

  const judgeHtml = `
    <div class="insp-section">
      <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px">
        <h4 class="insp-section-title" style="margin:0">判定规则 ${helpToggle("judge-help")}</h4>
        <button id="btn-add-pred" class="btn btn-ghost" style="height:24px;padding:0 8px">${icon("plus", 12)}<span>规则</span></button>
      </div>
      ${helpPanel("judge-help", "观测到的每个数值都会过一遍这些规则。没有规则时用内置默认：出现 <code>failed</code> 大于 0 就判为「高」。<br />「连续」表示要连续几个检查窗口都满足才上报，用来压掉抖动。")}
      <div class="pred-head">
        <span>指标</span><span>运算</span><span>阈值</span><span>级别</span><span>连续</span><span></span>
      </div>
      ${predsHtml || `<div class="pref-hint">尚未配置规则，使用内置默认：失败即判为「高」。</div>`}
      <div style="display:grid;grid-template-columns:1fr 1fr;gap:8px;margin-top:10px">
        <div class="field" style="margin:0"><label style="font-size:11px">聚合方式</label>
          <select id="judge-agg">
            ${["last", "avg", "max", "p95", "sum"]
              .map((v) => `<option value="${v}" ${v === spec.judge.aggregation ? "selected" : ""}>${AGG_LABELS[v] ?? v}</option>`)
              .join("")}
          </select></div>
        <div class="field" style="margin:0"><label style="font-size:11px">基线对比</label>
          <select id="judge-baseline">
            <option value="none" ${spec.judge.baseline === "none" ? "selected" : ""}>绝对阈值</option>
            <option value="previous_run" ${spec.judge.baseline === "previous_run" ? "selected" : ""}>对比上次运行</option>
            <option value="same_time_last_week" ${spec.judge.baseline === "same_time_last_week" ? "selected" : ""}>对比上周同期</option>
          </select></div>
      </div>
      <div class="field" style="margin-top:8px"><label style="font-size:11px">低置信升级阈值</label>
        ${helpToggle("escalate-help")}
        <input id="judge-escalate" type="number" min="0" max="1" step="0.05" value="${spec.judge.escalate_below}" /></div>
      ${helpPanel("escalate-help", "规则判不出、置信度低于此值的条目交给模型裁决，裁决结果会缓存复用。填 0 表示不升级。")}
    </div>
  `;

  // ---- routes ------------------------------------------------------------
  const route = spec.routes[0] ?? emptySpec().routes[0];
  const routesHtml = `
    <div class="insp-section">
      <h4 class="insp-section-title">投递规则 ${helpToggle("route-help")}</h4>
      <div class="field" style="margin:0 0 8px"><label style="font-size:11px">最低级别</label>
        <select id="route-minsv">
          ${["info", "low", "medium", "high", "critical"]
            .map((v) => `<option value="${v}" ${v === route.min_severity ? "selected" : ""}>${SEV_LABELS[v] ?? v}</option>`)
            .join("")}
        </select></div>
      <div class="check-inline-row" style="margin-bottom:8px">
        ${["file", "feishu", "dingtalk", "wecom", "generic"]
          .map(
            (ch) =>
              `<label class="check-inline"><input type="checkbox" class="route-channel" value="${ch}" ${route.channels.includes(ch) ? "checked" : ""} /><span>${ch}</span></label>`
          )
          .join("")}
      </div>
      ${helpPanel("route-help", "只有达到「最低级别」的结论才会投递。同一问题按指纹去重：内容没变不重发，变了就发。")}
    </div>
  `;

  return `
    <aside class="inspector" data-inspector-bot="${esc(bot.id)}">
      <div class="insp-head" style="padding:10px 14px;border-bottom:1px solid var(--hairline);margin-bottom:0">
        <div style="font-weight:600;font-size:var(--fs-sm);white-space:nowrap;overflow:hidden;text-overflow:ellipsis">编辑 · ${esc(bot.name)}</div>
        <button id="btn-close-inspector" class="icon-btn" title="收起编辑面板">${icon("x", 15)}</button>
      </div>
      <div class="insp-body">
        <div class="insp-section">
          <h4 class="insp-section-title">头像与身份</h4>
          ${renderAvatarPicker(selectedAvatar, "data-edit-avatar")}
          <div class="field"><label>名称</label><input id="edit-bot-name" type="text" value="${esc(nameVal)}" /></div>
          <div class="field"><label>职责说明</label><input id="edit-bot-desc" type="text" value="${esc(descVal)}" /></div>
        </div>

        ${sourcesHtml}
        ${toolsHtml}
        ${legacy ? "" : judgeHtml}
        ${legacy ? "" : routesHtml}

        <div class="insp-section">
          <h4 class="insp-section-title">健康</h4>
          <div class="field" style="margin:0"><label style="font-size:11px">期望运行周期(秒，0=不检查)</label>
            <input id="health-every" type="number" min="0" value="${spec.health.expected_every_seconds}" /></div>
        </div>

        <div class="insp-section">
          <h4 class="insp-section-title">模型与提示词</h4>
          <div class="pref-row">
            <span class="pref-label">LLM 模型接入</span>
            <label class="switch"><input id="bot-cfg-llm-enabled" type="checkbox" ${llmOn ? "checked" : ""} /><span class="slider"></span></label>
          </div>
          ${
            llmOn
              ? `<div class="field"><label>Base URL</label><input id="bot-cfg-llm-url" type="text" value="${esc(c.llm_base_url)}" /></div>
                 <div class="field"><label>Model</label><input id="bot-cfg-llm-model" type="text" value="${esc(c.llm_model)}" /></div>
                 <div class="field"><label>API Key</label><input id="bot-cfg-llm-key" type="password" value="${esc(c.llm_api_key)}" placeholder="sk-..." /></div>`
              : ""
          }
          <div class="field" style="margin-top:8px"><label>System Prompt 覆盖（可选）</label><textarea id="edit-bot-prompt" rows="3" placeholder="留空沿用默认提示词...">${esc(promptVal)}</textarea></div>
        </div>

        <div class="insp-section">
          <h4 class="insp-section-title">${legacy ? "通知投递渠道" : "Webhook 设置"}</h4>
          ${legacy ? `<div class="check-inline-row" style="margin-bottom:8px">
            ${["file", "feishu", "dingtalk", "wecom", "generic"]
              .map(
                (ch) => `<label class="check-inline"><input type="checkbox" class="bot-cfg-channel" value="${ch}" ${selectedChannels.has(ch) ? "checked" : ""} /><span>${ch}</span></label>`
              )
              .join("")}
          </div>` : ""}
          <div class="pref-row">
            <span class="pref-label">开启 Webhook 发送</span>
            <label class="switch"><input id="bot-cfg-notify-enabled" type="checkbox" ${notifyOn ? "checked" : ""} /><span class="slider"></span></label>
          </div>
          ${
            notifyOn
              ? `<div class="field"><label>飞书</label><input id="bot-cfg-wh-feishu" type="text" value="${esc(c.webhook_feishu)}" /></div>
                 <div class="field"><label>钉钉</label><input id="bot-cfg-wh-dingtalk" type="text" value="${esc(c.webhook_dingtalk)}" /></div>
                 <div class="field"><label>企业微信</label><input id="bot-cfg-wh-wecom" type="text" value="${esc(c.webhook_wecom)}" /></div>
                 <div class="field"><label>通用</label><input id="bot-cfg-wh-generic" type="text" value="${esc(c.webhook_generic)}" /></div>`
              : ""
          }
        </div>

      </div>
      <div class="insp-footer">
        <div id="bot-edit-error" class="sev-crit" role="status"></div>
        <button id="btn-save-bot" class="btn btn-primary">保存配置</button>
      </div>
    </aside>
  `;
}


// ============================================================================
// Modals (New Bot + AVD Ingest)
// ============================================================================
function renderCreateBotModal(): string {
  const d = state.createDraft;
  if (!d) return "";
  const tpl = findTemplate(d.templateId);

  // 按档位分组，避免「必须四选一」的错觉，也让人一眼看出哪些能力会调大模型
  const byTier = (tier: "deterministic" | "reasoning") =>
    BOT_TEMPLATES.filter((t) => t.tier === tier)
      .map(
        (t) =>
          `<option value="${t.id}" ${t.id === d.templateId ? "selected" : ""}>${t.title} — ${t.desc}</option>`
      )
      .join("");

  return `
    <div class="sheet-backdrop">
      <div class="sheet" style="max-width:520px">
        <div class="sheet-header">
          <h2 class="sheet-title">New Bot</h2>
          <button id="btn-cancel-create-bot" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <div class="field">
            <label>选择头像</label>
            ${renderAvatarPicker(d.avatar, "data-draft-avatar")}
          </div>
          <div class="field"><label>名称</label><input id="new-bot-name" type="text" value="${esc(d.name)}" placeholder="例如：每日资讯早报" autofocus /></div>
          <div class="field"><label>职责说明</label><input id="new-bot-desc" type="text" value="${esc(d.description)}" placeholder="这个 Bot 负责做什么" /></div>

          <div class="field" style="margin-top:14px">
            <label>能力模板（可选）</label>
            <select id="new-bot-template">
              <option value="${NO_TEMPLATE}" ${!d.templateId ? "selected" : ""}>暂不选择 — 先创建空白 Bot，稍后再定</option>
              <optgroup label="非推理 · 确定性执行，不调大模型">
                ${byTier("deterministic")}
              </optgroup>
              <optgroup label="推理 · 由 Agent 自主判断，按 token 计费">
                ${byTier("reasoning")}
              </optgroup>
            </select>
            <div class="pref-hint" style="margin-top:8px">
              ${
                tpl
                  ? `<span class="tier-badge ${tpl.tier}">${TIER_LABEL[tpl.tier]}</span> ${TIER_HINT[tpl.tier]}<br />具体数据源、工具与通知渠道创建后在编辑面板里配置。`
                  : `不选也可以创建：得到一个空白 Bot，之后在编辑面板里随时挑能力。<br />两种档位的区别：${TIER_HINT.deterministic}<br />${TIER_HINT.reasoning}`
              }
            </div>
          </div>
        </div>
        <div class="sheet-footer">
          <button id="btn-cancel-create-bot-2" class="btn btn-ghost">取消</button>
          <button id="btn-confirm-create-bot" class="btn btn-primary">创建并配置</button>
        </div>
      </div>
    </div>
  `;
}

function renderIngestModal(): string {
  if (!state.showIngestModal) return "";
  return `
    <div class="sheet-backdrop">
      <div class="sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">导入外部 / 阿里云 AVD JSON</h2>
          <button id="btn-close-ingest" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <div class="field"><label>目标信源 ID</label><input id="ingest-source-id" type="text" value="avd_external" /></div>
          <div class="field">
            <label>粘贴 JSON 数组或对象</label>
            <textarea id="ingest-json-text" rows="7" placeholder='[{"id":"AVD-2026-0001","cve":"CVE-2026-1234","title":"示例高危漏洞","severity":"HIGH","cvss_score":8.8,"disclosed_at":"2026-12-08T08:00:00+08:00","url":"https://avd.aliyun.com/detail?id=AVD-2026-0001","summary":"远程代码执行漏洞"}]'></textarea>
          </div>
        </div>
        <div class="sheet-footer">
          <button id="btn-close-ingest-2" class="btn btn-ghost">取消</button>
          <button id="btn-confirm-ingest" class="btn btn-primary">导入入库</button>
        </div>
      </div>
    </div>
  `;
}

function renderContextMenu(): string {
  const m = state.contextMenu;
  if (!m) return "";
  return `
    <div id="ctx-menu" class="ctx-menu" style="left:${m.x}px;top:${m.y}px" role="menu">
      <div class="ctx-menu-head">
        <div class="ctx-menu-title">${esc(m.headerTitle)}</div>
        ${m.headerSub ? `<div class="ctx-menu-sub num">${esc(m.headerSub)}</div>` : ""}
      </div>
      ${m.items
        .map((it, idx) =>
          it.kind === "divider"
            ? `<div class="ctx-menu-divider"></div>`
            : `<button type="button" class="ctx-menu-item ${it.danger ? "danger" : ""} ${it.disabled ? "disabled" : ""}" ${it.disabled ? "disabled" : ""} data-ctx-idx="${idx}" role="menuitem">
                ${icon(it.iconName, 14)}
                <span>${esc(it.label)}</span>
              </button>`
        )
        .join("")}
    </div>
  `;
}

function renderConfirmDialog(): string {
  const d = state.confirmDialog;
  if (!d) return "";
  return `
    <div class="sheet-backdrop" id="confirm-backdrop">
      <div class="sheet confirm-sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">${esc(d.title)}</h2>
          <button id="btn-confirm-cancel-x" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <p style="margin:0;font-size:var(--fs-sm);color:var(--ink-secondary);line-height:1.6">${esc(d.message)}</p>
        </div>
        <div class="sheet-footer">
          <button id="btn-confirm-cancel" class="btn btn-ghost">取消</button>
          <button id="btn-confirm-ok" class="btn btn-danger">${esc(d.confirmLabel)}</button>
        </div>
      </div>
    </div>
  `;
}

function openContextMenu(menu: ContextMenuState) {
  state.contextMenu = menu;
  render();
}

function clampContextMenu() {
  const el = document.getElementById("ctx-menu");
  if (!el || !state.contextMenu) return;
  const rect = el.getBoundingClientRect();
  const maxX = Math.max(8, window.innerWidth - rect.width - 8);
  const maxY = Math.max(8, window.innerHeight - rect.height - 8);
  const clampedX = Math.min(Math.max(8, state.contextMenu.x), maxX);
  const clampedY = Math.min(Math.max(8, state.contextMenu.y), maxY);
  el.style.left = `${clampedX}px`;
  el.style.top = `${clampedY}px`;
}

let globalMenuListenersInstalled = false;
function ensureGlobalMenuListeners() {
  if (globalMenuListenersInstalled) return;
  globalMenuListenersInstalled = true;
  window.addEventListener("mousedown", (ev) => {
    if (!state.contextMenu) return;
    const target = ev.target as HTMLElement | null;
    if (target && target.closest("#ctx-menu")) return;
    state.contextMenu = null;
    render();
  });
  window.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") {
      if (state.contextMenu) {
        state.contextMenu = null;
        render();
      } else if (state.confirmDialog) {
        state.confirmDialog = null;
        render();
      } else if (state.scheduleModal) {
        state.scheduleModal = null;
        render();
      } else if (state.createDraft) {
        state.createDraft = null;
        render();
      } else if (state.showIngestModal) {
        state.showIngestModal = false;
        render();
      } else if (!state.inspectorCollapsed) {
        state.inspectorCollapsed = true;
        render();
      }
    }
  });
  window.addEventListener("resize", () => {
    if (state.contextMenu) {
      state.contextMenu = null;
      render();
    }
  });
}

function render() {
  ensureGlobalMenuListeners();
  applyTheme();
  const root = document.getElementById("app");
  if (!root) return;
  // 整树重写会丢掉挂在旧节点上的弹层，先收掉，避免残留浮在屏幕上。
  const priorInspector = root.querySelector<HTMLElement>(".inspector");
  const inspectorScroll = priorInspector?.querySelector(".insp-body")?.scrollTop ?? 0;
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
    ${state.toast ? `<div class="toast">${esc(state.toast)}</div>` : ""}
  `;
  clampContextMenu();
  // 所有 select 换成自绘外观；原生元素保留为数据源，现有读写逻辑不变。
  enhanceSelectsIn(root);
  const inspector = root.querySelector<HTMLElement>(".inspector");
  if (inspector && inspector.dataset.inspectorBot === priorInspector?.dataset.inspectorBot) {
    inspector.querySelector(".insp-body")?.scrollTo(0, inspectorScroll);
  }
  bindEvents();
}

// ============================================================================
// Actions & Bindings
// ============================================================================
async function runBot(botId: string) {
  if (state.runningBots.has(botId)) return;
  const target = state.bots.find((b) => b.id === botId);
  if (!target) return;
  if (!specOf(target).sources.some((source) => source.enabled)) {
    notify("该 Bot 尚未配置启用的数据源");
    return;
  }
  if (!target.enabled) {
    notify("该 Bot 已暂停，请先在右键菜单中启用后再运行");
    return;
  }
  state.runningBots.add(botId);
  render();
  try {
    const res = await api.runBotNow({ botId });
    state.bots = res.bots;
    state.status = res.status;
    state.scheduler = res.scheduler;
    state.latestRuns[botId] = res.run;
    const cached = state.botRunsCache[botId];
    state.botRunsCache[botId] = cached
      ? [res.run, ...cached.filter((r) => r.id !== res.run.id)].slice(0, 25)
      : await api.getBotRuns(botId, 25);
    if (activeBot()?.id === botId) {
      state.selectedSnapshot = null;
      state.previewDigest = null;
      state.previewLookbackHours = null;
      state.previewAllHigh = null;
      state.expandedFindingId = null;
    }
    const statusLabel = res.run.status === "failed" ? "运行失败" : res.run.status === "partial" ? "部分完成" : "运行完成";
    notify(`${statusLabel}：${res.run.error ?? res.run.output.summary}`);
  } catch (err) {
    notify(`运行失败: ${err}`);
  } finally {
    state.runningBots.delete(botId);
    render();
  }
}

async function deleteBotRunAction(botId: string, runId: number) {
  try {
    const res = await api.deleteBotRun(botId, runId);
    state.botRunsCache[botId] = res.runs;
    state.bots = res.bots;
    if (res.latest_run) {
      state.latestRuns[botId] = res.latest_run;
    } else {
      delete state.latestRuns[botId];
    }
    if (state.selectedSnapshot?.id === runId) {
      state.selectedSnapshot = null;
      state.expandedFindingId = null;
    }
    notify("已删除该执行记录");
    render();
  } catch (err) {
    notify(`删除失败: ${err}`);
  }
}

async function clearBotRunsAction(botId: string) {
  try {
    const res = await api.clearBotRuns(botId);
    state.botRunsCache[botId] = [];
    delete state.latestRuns[botId];
    state.bots = res.bots;
    if (state.selectedSnapshot?.bot_id === botId) {
      state.selectedSnapshot = null;
      state.expandedFindingId = null;
    }
    state.previewDigest = null;
    notify("已清空全部执行历史");
    render();
  } catch (err) {
    notify(`清空失败: ${err}`);
  }
}

async function toggleBotEnabledAction(bot: BotRecord, nextEnabled: boolean) {
  if (nextEnabled && !specOf(bot).sources.some((source) => source.enabled)) {
    notify("请先添加并保存至少一个启用的数据源");
    return;
  }
  try {
    const res = await api.updateBot({
      id: bot.id,
      name: bot.name,
      description: bot.description,
      botType: normalizeBotType(bot.bot_type),
      enabled: nextEnabled,
      config: bot.config,
    });
    state.bots = res.bots;
    notify(nextEnabled ? `已启用「${bot.name}」` : `已暂停「${bot.name}」`);
    render();
  } catch (err) {
    notify(`更新失败: ${err}`);
  }
}

function askDeleteBotAction(bot: BotRecord) {
  state.confirmDialog = {
    title: "删除 Bot",
    message: `确定删除「${bot.name}」？此操作将清除该 Bot 的配置与运行历史，并从关联的 Automations 中移除。`,
    confirmLabel: "删除 Bot",
    onConfirm: async () => {
      const res = await api.deleteBot(bot.id);
      state.bots = res.bots;
      state.schedules = res.schedules;
      delete state.latestRuns[bot.id];
      delete state.botRunsCache[bot.id];
      if (state.selectedSnapshot?.bot_id === bot.id) {
        state.selectedSnapshot = null;
        state.expandedFindingId = null;
      }
      if (state.center.kind === "bot" && state.center.botId === bot.id) {
        const first = res.bots[0]?.id;
        state.center = first ? { kind: "bot", botId: first } : { kind: "automations" };
        state.inspectorCollapsed = true;
      }
      notify(`已删除「${bot.name}」`);
    },
  };
  render();
}

function initEditDraft(bot: BotRecord): EditBotDraft {
  return {
    botId: bot.id,
    avatar: resolveAvatarDef(bot.config.avatar).id,
    name: bot.name,
    description: bot.description,
    promptOverride: bot.config.prompt_override,
  };
}

function syncEditDraftFromDom(bot: BotRecord) {
  const d = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft : initEditDraft(bot);
  const nameEl = document.getElementById("edit-bot-name") as HTMLInputElement | null;
  const descEl = document.getElementById("edit-bot-desc") as HTMLInputElement | null;
  const promptEl = document.getElementById("edit-bot-prompt") as HTMLTextAreaElement | null;
  if (nameEl) d.name = nameEl.value;
  if (descEl) d.description = descEl.value;
  if (promptEl) d.promptOverride = promptEl.value;
  state.editDraft = d;
}

async function applyTemplateToBot(bot: BotRecord, tpl: BotTemplate) {
  try {
    const nextCfg = applyTemplateToConfig(bot.config, tpl);
    const res = await api.updateBot({
      id: bot.id,
      name: bot.name,
      description: bot.description,
      botType: tpl.botType,
      // 空白 Bot 选完能力类型后自动启用
      enabled: bot.enabled || normalizeBotType(bot.bot_type) === "custom",
      config: nextCfg,
    });
    state.bots = res.bots;
    state.editDraft = initEditDraft(res.bot);
    state.cfgLlmExpanded = null;
    state.cfgNotifyExpanded = null;
    state.previewDigest = null;
    notify(`已套用「${tpl.title}」模板`);
    render();
  } catch (err) {
    notify(`套用模板失败: ${err}`);
  }
}

function openBotContextMenu(bot: BotRecord, x: number, y: number) {
  const canRun = bot.enabled && !state.runningBots.has(bot.id);
  openContextMenu({
    x,
    y,
    headerTitle: bot.name,
    headerSub: `${botTypeLabel(bot.bot_type)} · ${bot.enabled ? "已启用" : "已暂停"}`,
    items: [
      {
        kind: "action",
        label: "立即运行",
        iconName: "play",
        disabled: !canRun,
        onSelect: () => runBot(bot.id),
      },
      {
        kind: "action",
        label: "编辑 Bot",
        iconName: "sliders",
        onSelect: () => {
          state.center = { kind: "bot", botId: bot.id };
          state.editDraft = initEditDraft(bot);
          state.cfgLlmExpanded = null;
          state.cfgNotifyExpanded = null;
          state.inspectorCollapsed = false;
          render();
        },
      },
      {
        kind: "action",
        label: bot.enabled ? "暂停此 Bot" : "启用此 Bot",
        iconName: "clock",
        onSelect: () => toggleBotEnabledAction(bot, !bot.enabled),
      },
      { kind: "divider" },
      {
        kind: "action",
        label: "删除 Bot",
        iconName: "trash",
        danger: true,
        onSelect: () => askDeleteBotAction(bot),
      },
    ],
  });
}

function openScheduleModalFor(s: ScheduleRecord) {
  state.scheduleModal = {
    id: s.id,
    name: s.name,
    enabled: s.enabled,
    hour: s.hour,
    minute: s.minute,
    weekdays: s.weekdays.length > 0 ? [...s.weekdays] : [1, 2, 3, 4, 5, 6, 7],
    botIds: [...s.bot_ids],
  };
  render();
}

async function runSchedule(scheduleId: string) {
  notify("正在按计划执行目标 Bots...");
  try {
    const res = await api.executeScheduleNow(scheduleId);
    state.bots = res.bots;
    state.schedules = res.schedules;
    state.status = res.status;
    state.scheduler = res.scheduler;
    for (const run of res.runs) {
      state.latestRuns[run.bot_id] = run;
      const cached = state.botRunsCache[run.bot_id];
      if (cached) {
        state.botRunsCache[run.bot_id] = [run, ...cached.filter((item) => item.id !== run.id)].slice(0, 25);
      }
    }
    const status = res.schedules.find((schedule) => schedule.id === scheduleId)?.last_status;
    const label = status === "failed" ? "调度失败" : status === "partial" ? "调度部分完成" : "调度完成";
    notify(`${label}，共运行 ${res.runs.length} 个 Bot`);
  } catch (err) {
    notify(`执行失败: ${err}`);
  }
}

function openScheduleContextMenu(s: ScheduleRecord, x: number, y: number) {
  const items: ContextMenuItem[] = [
    {
      kind: "action",
      label: "立即执行",
      iconName: "play",
      onSelect: () => runSchedule(s.id),
    },
    {
      kind: "action",
      label: "编辑计划",
      iconName: "sliders",
      onSelect: () => {
        state.center = { kind: "automations" };
        openScheduleModalFor(s);
      },
    },
    {
      kind: "action",
      label: s.enabled ? "暂停此计划" : "启用此计划",
      iconName: "clock",
      onSelect: async () => {
        try {
          state.schedules = await api.toggleSchedule(s.id, !s.enabled);
          notify(!s.enabled ? "定时计划已启用" : "定时计划已暂停");
          render();
        } catch (err) {
          notify(`切换失败: ${err}`);
        }
      },
    },
    { kind: "divider" },
    {
      kind: "action",
      label: "删除计划",
      iconName: "trash",
      danger: true,
      onSelect: () => {
        state.confirmDialog = {
          title: "删除定时计划",
          message: `确定删除定时计划「${s.name}」？`,
          confirmLabel: "删除计划",
          onConfirm: async () => {
            state.schedules = await api.deleteSchedule(s.id);
            if (state.scheduleModal?.id === s.id) {
              state.scheduleModal = null;
            }
            notify(`已删除定时计划「${s.name}」`);
          },
        };
        render();
      },
    },
  ];
  openContextMenu({
    x,
    y,
    headerTitle: s.name,
    headerSub: `${pad2(s.hour)}:${pad2(s.minute)} · ${formatWeekdays(s.weekdays)} · ${s.enabled ? "已启用" : "已暂停"}`,
    items,
  });
}

function openRunContextMenu(run: BotRunRecord, botId: string, x: number, y: number) {
  openContextMenu({
    x,
    y,
    headerTitle: `${run.trigger_type === "schedule" ? "定时执行" : "手动执行"} · ${run.finished_at.slice(5, 16).replace("T", " ")}`,
    headerSub: `状态 ${run.status} · 重点 ${run.focus_count} 项`,
    items: [
      {
        kind: "action",
        label: "查看此快照",
        iconName: "history",
        onSelect: () => {
          state.center = { kind: "bot", botId };
          state.selectedSnapshot = run;
          state.previewDigest = null;
          state.expandedFindingId = null;
          render();
        },
      },
      {
        kind: "action",
        label: "复制 Markdown 报告",
        iconName: "copy",
        onSelect: async () => {
          if (!run.output.markdown) {
            notify("该记录没有 Markdown 报告");
            return;
          }
          await navigator.clipboard.writeText(run.output.markdown);
          notify("已复制 Markdown 报告");
        },
      },
      { kind: "divider" },
      {
        kind: "action",
        label: "删除此记录",
        iconName: "trash",
        danger: true,
        onSelect: () => deleteBotRunAction(botId, run.id),
      },
      {
        kind: "action",
        label: "清空全部执行历史",
        iconName: "trash",
        danger: true,
        onSelect: () => {
          state.confirmDialog = {
            title: "清空执行历史",
            message: "确定清空该 Bot 的全部执行历史记录？",
            confirmLabel: "清空全部",
            onConfirm: () => clearBotRunsAction(botId),
          };
          render();
        },
      },
    ],
  });
}

async function reloadPreview(bot: BotRecord) {
  try {
    const win = specOf(bot).sources[0]?.window_seconds ?? 86400;
    state.previewDigest = await api.previewBotWindow({
      botId: bot.id,
      date: null,
      hours: state.previewLookbackHours ?? Math.max(1, Math.round(win / 3600)),
      allHigh: state.previewAllHigh ?? false,
    });
    state.expandedFindingId = null;
    render();
  } catch (err) {
    notify(`预览失败: ${err}`);
  }
}

function collectSpec(bot: BotRecord): BotSpec {
  const base = state.editDraft?.botId === bot.id && state.editDraft.spec
    ? state.editDraft.spec
    : specOf(bot);

  const sources = [...document.querySelectorAll<HTMLElement>("[data-source-card]")].map((card) => {
    const index = Number(card.dataset.sourceCard);
    const previous = base.sources[index];
    const adapter = card.querySelector<HTMLSelectElement>(".source-adapter")?.value ?? previous.adapter;
    const every = card.querySelector<HTMLInputElement>(".source-every");
    const window = card.querySelector<HTMLInputElement>(".source-window");
    const params = collectSourceFields(card, adapter === "legacy" && !state.editDraft?.spec
      ? bot.config.params
      : previous.params, adapter === "legacy" ? normalizeBotType(bot.bot_type) : adapter);
    return {
      ...previous,
      adapter,
      target: (card.querySelector<HTMLInputElement | HTMLSelectElement>(".source-target")?.value ?? "").trim() || previous.target,
      enabled: card.querySelector<HTMLInputElement>(".source-enabled")?.checked ?? previous.enabled,
      every_seconds: every ? Math.max(60, Math.trunc(Number(every.value || previous.every_seconds))) : previous.every_seconds,
      window_seconds: window ? Math.max(60, Math.trunc(Number(window.value || previous.window_seconds))) : previous.window_seconds,      params,
    };
  });

  // --- predicates
  const predicates: Predicate[] = [];
  const pIdx = new Set<number>();
  document.querySelectorAll<HTMLElement>(".pred-metric").forEach((el) => {
    pIdx.add(Number((el as HTMLElement).dataset.predIdx));
  });
  for (const i of Array.from(pIdx).sort((a, b) => a - b)) {
    const metric = (document.querySelector<HTMLInputElement>(`.pred-metric[data-pred-idx="${i}"]`)?.value ?? "").trim();
    if (!metric) continue;
    predicates.push({
      metric,
      op: document.querySelector<HTMLSelectElement>(`.pred-op[data-pred-idx="${i}"]`)?.value ?? "gt",
      value: Number(document.querySelector<HTMLInputElement>(`.pred-value[data-pred-idx="${i}"]`)?.value || 0),
      severity: (document.querySelector<HTMLSelectElement>(`.pred-sev[data-pred-idx="${i}"]`)?.value ?? "medium") as Severity,
      require_windows: Math.max(1, Number(document.querySelector<HTMLInputElement>(`.pred-windows[data-pred-idx="${i}"]`)?.value || 1)),
      title_template: base.judge.predicates[i]?.title_template ?? "",
    });
  }

  const channels = Array.from(document.querySelectorAll<HTMLInputElement>(".route-channel"))
    .filter((c) => c.checked)
    .map((c) => c.value);

  if (sources.some((source) => source.adapter === "legacy")) {
    return { ...base, sources, health: {
      ...base.health,
      expected_every_seconds: Math.max(0, Number(document.querySelector<HTMLInputElement>("#health-every")?.value || 0)),
    } };
  }
  const defaultRoute = emptySpec().routes[0];
  return {
    sources,
    judge: {
      aggregation: document.querySelector<HTMLSelectElement>("#judge-agg")?.value ?? "last",
      baseline: document.querySelector<HTMLSelectElement>("#judge-baseline")?.value ?? "none",
      predicates,
      corroboration: base.judge.corroboration,
      on_source_error: base.judge.on_source_error,
      escalate_below: Math.min(1, Math.max(0, Number(document.querySelector<HTMLInputElement>("#judge-escalate")?.value || 0))),
    },
    routes: [
      {
        ...defaultRoute,
        ...base.routes[0],
        min_severity: (document.querySelector<HTMLSelectElement>("#route-minsv")?.value ?? "high") as Severity,
        channels,
      },
      ...base.routes.slice(1),
    ],
    health: {
      expected_every_seconds: Math.max(0, Number(document.querySelector<HTMLInputElement>("#health-every")?.value || 0)),
      grace_seconds: base.health.grace_seconds || 900,
    },
  };
}

function collectConnectorsConfig(bot: BotRecord): BotConfig {
  const existing = state.editDraft?.botId === bot.id ? state.editDraft.config ?? bot.config : bot.config;
  const channelInputs = Array.from(document.querySelectorAll<HTMLInputElement>(".bot-cfg-channel"));
  const notifyChannels = channelInputs.length
    ? channelInputs.filter((input) => input.checked).map((input) => input.value)
    : existing.notify_channels;
  const llmEl = document.getElementById("bot-cfg-llm-enabled") as HTMLInputElement | null;
  const notifyEl = document.getElementById("bot-cfg-notify-enabled") as HTMLInputElement | null;
  const promptEl = document.getElementById("edit-bot-prompt") as HTMLTextAreaElement | null;
  const chosenAvatar =
    state.editDraft && state.editDraft.botId === bot.id
      ? state.editDraft.avatar
      : resolveAvatarDef(existing.avatar).id;

  return {
    ...existing,
    avatar: chosenAvatar,
    tool_ids: Array.from(document.querySelectorAll<HTMLInputElement>(".bot-tool-switch:checked"))
      .map((element) => element.dataset.id!),
    prompt_override: promptEl ? promptEl.value.trim() : existing.prompt_override,
    llm_enabled: llmEl?.checked ?? existing.llm_enabled,
    llm_base_url: (document.getElementById("bot-cfg-llm-url") as HTMLInputElement)?.value.trim() ?? existing.llm_base_url,
    llm_api_key: (document.getElementById("bot-cfg-llm-key") as HTMLInputElement)?.value.trim() ?? existing.llm_api_key,
    llm_model: (document.getElementById("bot-cfg-llm-model") as HTMLInputElement)?.value.trim() ?? existing.llm_model,
    notify_enabled: notifyEl?.checked ?? existing.notify_enabled,
    notify_channels: notifyChannels.length ? notifyChannels : ["file"],
    webhook_feishu: (document.getElementById("bot-cfg-wh-feishu") as HTMLInputElement)?.value.trim() ?? existing.webhook_feishu,
    webhook_dingtalk: (document.getElementById("bot-cfg-wh-dingtalk") as HTMLInputElement)?.value.trim() ?? existing.webhook_dingtalk,
    webhook_wecom: (document.getElementById("bot-cfg-wh-wecom") as HTMLInputElement)?.value.trim() ?? existing.webhook_wecom,
    webhook_generic: (document.getElementById("bot-cfg-wh-generic") as HTMLInputElement)?.value.trim() ?? existing.webhook_generic,
  };
}

function syncCreateDraftFromDom() {
  const d = state.createDraft;
  if (!d) return;
  d.name = (document.getElementById("new-bot-name") as HTMLInputElement)?.value ?? d.name;
  d.description = (document.getElementById("new-bot-desc") as HTMLInputElement)?.value ?? d.description;
}

function bindEvents() {
  // 说明面板：全局绑定，展开状态存在 state 里，重渲染后保持。
  document.querySelectorAll<HTMLElement>("[data-help-toggle]").forEach((el) => {
    el.addEventListener("click", (ev) => {
      ev.preventDefault();
      const id = el.dataset.helpToggle!;
      if (state.helpOpen.has(id)) state.helpOpen.delete(id);
      else state.helpOpen.add(id);
      render();
    });
  });

  document.getElementById("btn-theme")?.addEventListener("click", () => {
    state.theme = state.theme === "dark" ? "light" : "dark";
    render();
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
    render();
  });

  document.getElementById("btn-close-inspector")?.addEventListener("click", () => {
    state.inspectorCollapsed = true;
    state.editDraft = null;
    render();
  });

  document.querySelectorAll<HTMLButtonElement>("[data-center]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const kind = btn.dataset.center as "search" | "needs_you" | "automations" | "inbox" | "tools" | "settings";
      state.center = { kind };
      state.inspectorCollapsed = true;
      state.editDraft = null;
      state.toolDraft = null;
      state.toolTestResult = null;
      render();
    });
  });

  // Context Menu & Confirm Dialog bindings
  document.querySelectorAll<HTMLButtonElement>("[data-ctx-idx]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const idx = Number(btn.dataset.ctxIdx);
      const item = state.contextMenu?.items[idx];
      if (!item || item.kind !== "action" || item.disabled) return;
      state.contextMenu = null;
      render();
      await item.onSelect();
    });
  });
  const closeConfirm = () => {
    state.confirmDialog = null;
    render();
  };
  document.getElementById("btn-confirm-cancel")?.addEventListener("click", closeConfirm);
  document.getElementById("btn-confirm-cancel-x")?.addEventListener("click", closeConfirm);
  document.getElementById("btn-confirm-ok")?.addEventListener("click", async () => {
    const dlg = state.confirmDialog;
    state.confirmDialog = null;
    render();
    if (dlg) {
      try {
        await dlg.onConfirm();
        render();
      } catch (err) {
        notify(`操作失败: ${err}`);
      }
    }
  });
  document.querySelectorAll<HTMLElement>(".rail-bots, .canvas-scroll, .insp-body").forEach((el) => {
    el.addEventListener("scroll", () => {
      if (state.contextMenu) {
        state.contextMenu = null;
        render();
      }
    }, { passive: true });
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
      state.cfgLlmExpanded = null;
      state.cfgNotifyExpanded = null;
      if (!state.botRunsCache[id]) {
        state.botRunsCache[id] = await api.getBotRuns(id, 25);
      }
      render();
    });
    el.addEventListener("contextmenu", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const b = state.bots.find((x) => x.id === el.dataset.selectBot!);
      if (b) openBotContextMenu(b, ev.clientX, ev.clientY);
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
      render();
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
      render();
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

  document.getElementById("btn-clear-snapshot")?.addEventListener("click", () => {
    state.selectedSnapshot = null;
    state.expandedFindingId = null;
    render();
  });

  // Create Bot Modal
  document.getElementById("btn-open-create-bot")?.addEventListener("click", openCreateBotModal);
  document.getElementById("btn-cancel-create-bot")?.addEventListener("click", () => {
    state.createDraft = null;
    render();
  });
  document.getElementById("btn-cancel-create-bot-2")?.addEventListener("click", () => {
    state.createDraft = null;
    render();
  });
  document.querySelectorAll<HTMLButtonElement>("[data-draft-avatar]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!state.createDraft) return;
      syncCreateDraftFromDom();
      state.createDraft.avatar = btn.dataset.draftAvatar!;
      render();
    });
  });
  document.getElementById("new-bot-template")?.addEventListener("change", (ev) => {
    if (!state.createDraft) return;
    syncCreateDraftFromDom();
    state.createDraft.templateId = (ev.target as HTMLSelectElement).value;
    render();
  });
  document.getElementById("btn-confirm-create-bot")?.addEventListener("click", async () => {
    if (!state.createDraft) return;
    syncCreateDraftFromDom();
    const d = state.createDraft;
    const tpl = findTemplate(d.templateId);
    const finalName = d.name.trim() || tpl?.title || "未命名 Bot";
    const botType: BotKind = tpl ? tpl.botType : "custom";

    let cfg: BotConfig = {
      params: {},
      avatar: d.avatar,
      llm_enabled: false,
      llm_base_url: state.settings?.llm_base_url ?? "https://api.deepseek.com/v1",
      llm_api_key: "",
      llm_model: state.settings?.llm_model ?? "deepseek-chat",
      llm_timeout_seconds: 45,
      prompt_override: "",
      notify_enabled: false,
      notify_channels: ["file"],
      webhook_feishu: "",
      webhook_dingtalk: "",
      webhook_wecom: "",
      webhook_generic: "",
    };
    if (tpl) cfg = applyTemplateToConfig(cfg, tpl);

    try {
      const res = await api.createBot({
        id: "",
        name: finalName,
        description: d.description.trim(),
        botType,
        // 空白 Bot 先以「已暂停」落库，避免在尚未配置数据源时被定时计划误触发
        enabled: tpl !== null,
        config: cfg,
        spec: tpl ? tpl.spec : emptySpec(),
      });
      state.bots = res.bots;
      state.createDraft = null;
      state.center = { kind: "bot", botId: res.bot.id };
      state.selectedSnapshot = null;
      state.previewDigest = null;
      state.editDraft = initEditDraft(res.bot);
      state.cfgLlmExpanded = null;
      state.cfgNotifyExpanded = null;
      state.inspectorCollapsed = false;
      notify(`已创建「${res.bot.name}」`);
    } catch (err) {
      notify(`创建失败: ${err}`);
    }
  });

  // Search & Needs-you Jumps
  document.getElementById("input-global-search")?.addEventListener("input", (ev) => {
    state.searchQuery = (ev.target as HTMLInputElement).value;
    render();
    const inp = document.getElementById("input-global-search") as HTMLInputElement | null;
    if (inp) {
      inp.focus();
      inp.setSelectionRange(inp.value.length, inp.value.length);
    }
  });
  document.querySelectorAll<HTMLElement>("[data-jump-finding-bot]").forEach((el) => {
    el.addEventListener("click", () => {
      const bid = el.dataset.jumpFindingBot!;
      const key = el.dataset.jumpFindingKey!;
      state.center = { kind: "bot", botId: bid };
      state.expandedFindingId = `vuln:${key}`;
      state.inspectorCollapsed = true;
      render();
    });
  });
  document.querySelectorAll<HTMLElement>("[data-jump-attn-bot]").forEach((el) => {
    el.addEventListener("click", () => {
      const bid = el.dataset.jumpAttnBot!;
      const fid = el.dataset.jumpAttnFid || null;
      state.center = { kind: "bot", botId: bid };
      state.expandedFindingId = fid;
      state.inspectorCollapsed = true;
      render();
    });
  });

  // Tool Registry
  document.querySelectorAll<HTMLButtonElement>("[data-new-tool-kind]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const draft = newToolDraft();
      draft.kind = btn.dataset.newToolKind!;
      state.toolDraft = draft;
      state.toolTestResult = null;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-edit-tool]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const t = toolById(btn.dataset.editTool!);
      if (!t) return;
      state.toolDraft = draftFromTool(t);
      state.toolTestResult = null;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-delete-tool]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const t = toolById(btn.dataset.deleteTool!);
      if (!t) return;
      const usedBy = state.bots.filter((b) => toolIdsOf(b.config).includes(t.id)).length;
      state.confirmDialog = {
        title: "删除工具",
        message: `确定删除工具「${t.name}」？${usedBy > 0 ? `它当前被 ${usedBy} 个 Bot 引用，删除后会自动解除绑定。` : ""}`,
        confirmLabel: "删除工具",
        onConfirm: async () => {
          const res = await api.deleteTool(t.id);
          state.tools = res.tools;
          state.bots = res.bots;
          if (state.toolDraft?.id === t.id) {
            state.toolDraft = null;
            state.toolTestResult = null;
          }
          notify(`已删除工具「${t.name}」`);
        },
      };
      render();
    });
  });
  document.getElementById("tool-draft-kind")?.addEventListener("change", () => {
    syncToolDraftFromDom();
    render();
  });
  document.getElementById("btn-cancel-tool")?.addEventListener("click", () => {
    state.toolDraft = null;
    state.toolTestResult = null;
    render();
  });
  document.getElementById("btn-save-tool")?.addEventListener("click", async () => {
    syncToolDraftFromDom();
    const d = state.toolDraft;
    if (!d) return;
    if (!d.id) {
      notify("请填写工具 ID");
      return;
    }
    if (!d.name.trim()) {
      notify("请填写工具名称");
      return;
    }
    if (!d.command.trim()) {
      notify("请填写命令或目录路径");
      return;
    }
    try {
      state.tools = await api.upsertTool(toolDraftToRecord(d));
      if (d.isNew) {
        // 新增后不收起表单，而是重置成"下一个"，让连续注册多个成为默认路径。
        const next = newToolDraft();
        next.kind = d.kind;
        state.toolDraft = next;
        notify(`已注册「${d.name}」。表单已重置，可继续注册下一个 ${d.kind.toUpperCase()}，或点取消结束。`);
      } else {
        // 编辑已有工具后收起，避免误改。
        state.toolDraft = null;
        notify(`已保存「${d.name}」`);
      }
      state.toolTestResult = null;
      render();
    } catch (err) {
      notify(`保存工具失败: ${err}`);
    }
  });
  document.getElementById("btn-test-tool")?.addEventListener("click", async () => {
    syncToolDraftFromDom();
    const d = state.toolDraft;
    if (!d) return;
    if (!d.id) {
      notify("请先填写工具 ID 并保存，再试运行");
      return;
    }
    if (d.isNew) {
      notify("请先保存工具，再试运行");
      return;
    }
    try {
      state.toolTestResult = await api.testTool(d.id);
      render();
    } catch (err) {
      notify(`试运行失败: ${err}`);
    }
  });

  // Active Bot & Edit Drawer Events
  const bot = activeBot();
  if (bot && state.center.kind === "bot") {
    const openEditor = () => {
      if (!state.inspectorCollapsed) return;
      state.editDraft = initEditDraft(bot);
      state.cfgLlmExpanded = null;
      state.cfgNotifyExpanded = null;
      state.inspectorCollapsed = false;
      render();
    };
    document.getElementById("btn-open-inspector-empty")?.addEventListener("click", openEditor);
    document.getElementById("btn-edit-active-bot")?.addEventListener("click", openEditor);
    document.getElementById("btn-run-active-bot")?.addEventListener("click", () => runBot(bot.id));
    document.getElementById("btn-enable-active-bot")?.addEventListener("click", () => toggleBotEnabledAction(bot, true));

    document.getElementById("btn-toggle-work")?.addEventListener("click", () => {
      state.workExpanded = !state.workExpanded;
      render();
    });

    // Inline Finding Expand/Collapse inside Center Canvas
    document.querySelectorAll<HTMLElement>("[data-toggle-finding]").forEach((el) => {
      el.addEventListener("click", () => {
        const fid = el.dataset.toggleFinding!;
        state.expandedFindingId = state.expandedFindingId === fid ? null : fid;
        render();
      });
    });

    // Unified Edit Drawer Events
    document.getElementById("btn-goto-tools")?.addEventListener("click", () => {
      syncEditDraftFromDom(bot);
      state.center = { kind: "tools" };
      state.inspectorCollapsed = true;
      state.editDraft = null;
      render();
    });
    const showEditError = (message: string) => {
      const error = document.getElementById("bot-edit-error");
      if (error) error.textContent = message;
    };
    // 任何一次成功保存/交互都把上一次的错误清掉，避免一条旧消息永远留在页脚。
    const clearEditError = () => {
      const error = document.getElementById("bot-edit-error");
      if (error && error.textContent) error.textContent = "";
    };
    const editDraftSpec = (update: (spec: BotSpec) => void, expand?: () => void) => {
      syncEditDraftFromDom(bot);
      try {
        const spec = collectSpec(bot);
        update(spec);
        state.editDraft!.spec = spec;
        state.editDraft!.config = collectConnectorsConfig(bot);
        expand?.();
        clearEditError();
        render();
      } catch (err) {
        showEditError(String(err));
      }
    };
    document.getElementById("btn-open-ingest")?.addEventListener("click", () => {
      editDraftSpec(() => {}, () => { state.showIngestModal = true; });
    });
    document.getElementById("btn-toggle-add-vuln-source")?.addEventListener("click", () => {
      editDraftSpec(() => {}, () => { state.showAddVulnSourceForm = !state.showAddVulnSourceForm; });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-enable-radar-source]").forEach((button) => {
      button.addEventListener("click", async () => {
        const id = button.dataset.enableRadarSource!;
        try {
          syncEditDraftFromDom(bot);
          const spec = collectSpec(bot);
          const source = spec.sources.find((item) => item.adapter === "legacy")!;
          const existing = Array.isArray(source.params.source_ids) ? source.params.source_ids : [];
          source.params.source_ids = [...new Set([...existing.filter((item) => item !== "__none__"), id])];
          state.editDraft!.spec = spec;
          state.editDraft!.config = collectConnectorsConfig(bot);
          state.sources = await api.toggleSource(id, true);
          render();
        } catch (err) {
          showEditError(`启用失败：${err}`);
        }
      });
    });
    document.getElementById("btn-submit-add-source")?.addEventListener("click", async () => {
      const id = document.querySelector<HTMLInputElement>("#new-src-id")?.value.trim();
      const name = document.querySelector<HTMLInputElement>("#new-src-name")?.value.trim();
      const url = document.querySelector<HTMLInputElement>("#new-src-url");
      if (!id || !name || !url?.value || !url.checkValidity() || !/^https?:\/\//i.test(url.value)) {
        showEditError("请填写来源 ID、名称和有效的 HTTP(S) 订阅地址");
        return;
      }
      if (state.sources.some((source) => source.id === id)) {
        showEditError("已有来源使用此 ID");
        return;
      }
      try {
        syncEditDraftFromDom(bot);
        const spec = collectSpec(bot);
        const params = spec.sources.find((source) => source.adapter === "legacy")!.params;
        const selected = Array.isArray(params.source_ids) ? params.source_ids : [];
        params.source_ids = [...selected.filter((sourceId) => sourceId !== "__none__"), id];
        state.editDraft!.spec = spec;
        state.editDraft!.config = collectConnectorsConfig(bot);
        state.sources = await api.addCustomSource({
          id, name, kind: "rss", tier: "T1_5", configJson: JSON.stringify({ url: url.value.trim() }),
        });
        state.showAddVulnSourceForm = false;
        render();
      } catch (err) {
        showEditError(`添加失败：${err}`);
      }
    });
    document.querySelectorAll(".source-adapter").forEach((select) => {
      select.addEventListener("change", () => editDraftSpec(() => {}));
    });
    document.querySelectorAll<HTMLButtonElement>("[data-add-step]").forEach((button) => {
      button.addEventListener("click", () => editDraftSpec((spec) => {
        const params = spec.sources[Number(button.dataset.addStep)].params;
        const steps = params.steps as CliTaskStep[];
        steps.push({ tool_id: "", args: [], timeout_seconds: null, accept_nonzero: false });
      }));
    });
    document.querySelectorAll<HTMLButtonElement>("[data-delete-step]").forEach((button) => {
      button.addEventListener("click", () => editDraftSpec((spec) => {
        const [source, step] = button.dataset.deleteStep!.split(":").map(Number);
        (spec.sources[source].params.steps as CliTaskStep[]).splice(step, 1);
      }));
    });
    document.querySelectorAll<HTMLButtonElement>("[data-edit-avatar]").forEach((button) => {
      button.addEventListener("click", () => {
        editDraftSpec(() => {}, () => { state.editDraft!.avatar = button.dataset.editAvatar!; });
      });
    });
    document.getElementById("bot-cfg-llm-enabled")?.addEventListener("change", (ev) => {
      editDraftSpec(() => {}, () => { state.cfgLlmExpanded = (ev.target as HTMLInputElement).checked; });
    });
    document.getElementById("bot-cfg-notify-enabled")?.addEventListener("change", (ev) => {
      editDraftSpec(() => {}, () => { state.cfgNotifyExpanded = (ev.target as HTMLInputElement).checked; });
    });
    document.getElementById("btn-save-bot")?.addEventListener("click", async () => {
      syncEditDraftFromDom(bot);
      const name = (document.getElementById("edit-bot-name") as HTMLInputElement)?.value.trim();
      const desc = (document.getElementById("edit-bot-desc") as HTMLInputElement)?.value.trim() ?? "";
      if (!name) {
        showEditError("Bot 名称不能为空");
        return;
      }
      clearEditError();
      try {
        const nextCfg = collectConnectorsConfig(bot);
        const nextSpec = collectSpec(bot);
        const legacySource = nextSpec.sources.find((source) => source.adapter === "legacy");
        if (legacySource) nextCfg.params = legacySource.params;
        const res = await api.updateBot({
          id: bot.id,
          name,
          description: desc,
          botType: normalizeBotType(bot.bot_type),
          enabled: bot.enabled,
          config: nextCfg,
          spec: nextSpec,
        });
        state.bots = res.bots;
        state.editDraft = null;
        state.cfgLlmExpanded = null;
        state.cfgNotifyExpanded = null;
        notify("已保存 Bot 配置");
        render();
      } catch (err) {
        showEditError(`保存失败：${err}`);
      }
    });

    document.getElementById("btn-add-source")?.addEventListener("click", () => {      editDraftSpec((spec) => spec.sources.push({
        id: `src_${crypto.randomUUID()}`,
        adapter: "http-probe",
        target: "",
        enabled: true,
        every_seconds: 300,
        window_seconds: 3600,
        auth_ref: "",
        params: {},
      }));
    });
    document.querySelectorAll<HTMLButtonElement>("[data-del-source]").forEach((btn) => {
      btn.addEventListener("click", () => {
        editDraftSpec((spec) => spec.sources.splice(Number(btn.dataset.delSource), 1));
      });
    });
    document.getElementById("btn-add-pred")?.addEventListener("click", () => {
      editDraftSpec((spec) => spec.judge.predicates.push({
        metric: "failed",
        op: "gt",
        value: 0,
        severity: "high",
        require_windows: 1,
        title_template: "",
      }));
    });
    document.querySelectorAll<HTMLButtonElement>("[data-del-pred]").forEach((btn) => {
      btn.addEventListener("click", () => {
        editDraftSpec((spec) => spec.judge.predicates.splice(Number(btn.dataset.delPred), 1));
      });
    });
  }

  // Automations (Schedules)
  document.getElementById("btn-new-sched")?.addEventListener("click", () => {
    state.scheduleModal = {
      id: "",
      name: "每日巡检任务",
      enabled: true,
      hour: 9,
      minute: 0,
      weekdays: [1, 2, 3, 4, 5, 6, 7],
      botIds: state.bots.filter((b) => b.enabled).map((b) => b.id),
    };
    render();
  });
  const closeSchedModal = () => {
    state.scheduleModal = null;
    render();
  };
  document.getElementById("btn-cancel-sched-modal")?.addEventListener("click", closeSchedModal);
  document.getElementById("btn-cancel-sched-modal-2")?.addEventListener("click", closeSchedModal);

  document.querySelectorAll<HTMLElement>("[data-select-sched]").forEach((row) => {
    row.addEventListener("contextmenu", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      const s = state.schedules.find((x) => x.id === row.dataset.selectSched!);
      if (s) openScheduleContextMenu(s, ev.clientX, ev.clientY);
    });
  });
  document.querySelectorAll<HTMLElement>(".sched-switch-wrap").forEach((lbl) => {
    lbl.addEventListener("click", (ev) => ev.stopPropagation());
  });
  document.querySelectorAll<HTMLInputElement>(".toggle-sched").forEach((chk) => {
    chk.addEventListener("change", async () => {
      try {
        state.schedules = await api.toggleSchedule(chk.dataset.id!, chk.checked);
        notify(chk.checked ? "定时计划已启用" : "定时计划已暂停");
        render();
      } catch (err) {
        notify(`切换失败: ${err}`);
      }
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-edit-sched]").forEach((button) => {
    button.addEventListener("click", () => {
      const schedule = state.schedules.find((item) => item.id === button.dataset.editSched);
      if (schedule) openScheduleModalFor(schedule);
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-run-sched]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      await runSchedule(btn.dataset.runSched!);
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-wd]").forEach((btn) => {
    btn.addEventListener("click", () => btn.classList.toggle("active"));
  });
  document.getElementById("btn-save-sched")?.addEventListener("click", async () => {
    const id = (document.getElementById("sched-edit-id") as HTMLInputElement)?.value.trim() || "";
    const name = (document.getElementById("sched-edit-name") as HTMLInputElement)?.value.trim();
    const time = (document.getElementById("sched-edit-time") as HTMLInputElement)?.value || "09:00";
    const rawEnabled = (document.getElementById("sched-edit-enabled") as HTMLInputElement)?.checked ?? true;
    const weekdays = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-wd].active")).map((b) => Number(b.dataset.wd));
    const botIds = Array.from(document.querySelectorAll<HTMLInputElement>(".sched-bot-chk")).filter((c) => c.checked).map((c) => c.value);
    if (!name) {
      notify("请填写计划名称");
      return;
    }
    const [hStr, mStr] = time.split(":");
    const parsedHour = Number.parseInt(hStr ?? "", 10);
    const parsedMinute = Number.parseInt(mStr ?? "", 10);
    const hour = Number.isFinite(parsedHour) && parsedHour >= 0 && parsedHour <= 23 ? parsedHour : 9;
    const minute = Number.isFinite(parsedMinute) && parsedMinute >= 0 && parsedMinute <= 59 ? parsedMinute : 0;
    const finalEnabled = botIds.length > 0 ? rawEnabled : false;
    try {
      state.schedules = await api.upsertSchedule({
        id,
        name,
        enabled: finalEnabled,
        hour,
        minute,
        weekdays: weekdays.length > 0 ? weekdays : [1, 2, 3, 4, 5, 6, 7],
        botIds,
      });
      state.scheduleModal = null;
      notify(botIds.length === 0 ? `未选择目标 Bot，计划「${name}」已保存并自动暂停` : `定时计划「${name}」已保存`);
      render();
    } catch (err) {
      notify(`保存失败: ${err}`);
    }
  });

  // Ingest Modal
  document.getElementById("btn-close-ingest")?.addEventListener("click", () => {
    state.showIngestModal = false;
    render();
  });
  document.getElementById("btn-close-ingest-2")?.addEventListener("click", () => {
    state.showIngestModal = false;
    render();
  });
  document.getElementById("btn-confirm-ingest")?.addEventListener("click", async () => {
    const srcId = (document.getElementById("ingest-source-id") as HTMLInputElement)?.value.trim() || "avd_external";
    const rawJson = (document.getElementById("ingest-json-text") as HTMLTextAreaElement)?.value.trim() || "";
    if (!rawJson) {
      notify("请先粘贴 JSON");
      return;
    }
    try {
      const res = await api.ingestExternalJson(srcId, rawJson);
      state.status = res.status;
      state.sources = res.status.sources;
      state.showIngestModal = false;
      notify(`导入成功：处理 ${res.high_count} 条高危，新增 ${res.new_count} 条`);
      if (bot && normalizeBotType(bot.bot_type) === "vuln_radar") await reloadPreview(bot);
    } catch (err) {
      notify(`导入失败: ${err}`);
    }
  });

  // Global Settings
  document.getElementById("btn-save-global-settings")?.addEventListener("click", async () => {
    if (!state.settings) return;
    const rawMaxRuns = Number.parseInt((document.getElementById("glob-max-runs") as HTMLInputElement)?.value ?? "30", 10);
    const next: AppSettings = {
      ...state.settings,
      egress_proxy_url: (document.getElementById("glob-proxy") as HTMLInputElement)?.value.trim() ?? "",
      http_timeout_seconds: Math.max(3, Number((document.getElementById("glob-timeout") as HTMLInputElement)?.value || 20)),
      max_runs_per_bot: Number.isFinite(rawMaxRuns) && rawMaxRuns >= 0 ? rawMaxRuns : 30,
      allow_private_network: (document.getElementById("glob-private") as HTMLInputElement)?.checked ?? false,
    };
    try {
      const saved = await api.saveSettings(next);
      state.settings = saved.settings;
      state.scheduler = saved.scheduler;
      state.botRunsCache = {};
      await refreshWorkspace();
      const b = activeBot();
      if (b) state.botRunsCache[b.id] = await api.getBotRuns(b.id, 25);
      notify("全局设置已保存");
      render();
    } catch (err) {
      notify(`保存失败: ${err}`);
    }
  });
}

window.addEventListener("error", (ev) => {
  notify(`界面错误: ${ev.message || "未知错误"}`);
});
window.addEventListener("unhandledrejection", (ev) => {
  notify(`异步错误: ${ev.reason ?? "未知错误"}`);
});

async function refreshWorkspace() {
  const boot = await api.bootstrap();
  state.bots = boot.bots;
  state.schedules = boot.schedules;
  state.sources = boot.sources;
  state.tools = boot.tools ?? [];
  state.settings = boot.settings;
  state.latestRuns = boot.latest_runs;
  state.status = boot.status;
  state.scheduler = boot.scheduler;
  state.reportsDir = boot.reports_dir;
  state.runningBots = new Set(boot.running_bot_ids);
  // 检测只影响说明文案；失败不应阻断启动。
  if (!state.agentRuntime) {
    try {
      state.agentRuntime = await api.detectAgentRuntime();
    } catch {
      state.agentRuntime = null;
    }
  }
  if (state.center.kind === "bot" && !state.bots.some((b) => b.id === (state.center as { botId: string }).botId)) {
    if (state.bots[0]) {
      state.center = { kind: "bot", botId: state.bots[0].id };
    }
  }
}

async function init() {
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
      if (b) runBot(b.id);
    });
    await api.onSchedulerEvent(async () => {
      state.botRunsCache = {};
      await refreshWorkspace();
      const b = activeBot();
      if (b) {
        state.botRunsCache[b.id] = await api.getBotRuns(b.id, 15);
      }
      notify("定时计划已自动执行并更新最新结果");
      render();
    });

    if (
      state.bots.length > 0 &&
      state.bots.every((b) => !b.last_run_at) &&
      state.sources.every((s) => !s.last_fetch_at)
    ) {
      const primary = state.bots[0];
      if (primary) runBot(primary.id);
    }
  } catch (err) {
    state.loading = false;
    notify(`初始化失败: ${err}`);
  }
}

init();
