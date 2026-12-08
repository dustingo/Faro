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
  api,
  extractAiParams,
  extractHttpParams,
  extractRssParams,
  extractVulnParams,
  type AiBriefParams,
  type AppSettings,
  type BotConfig,
  type BotRecord,
  type BotRunRecord,
  type DailyDigest,
  type HttpMonitorParams,
  type HttpMonitorTarget,
  type RssDigestParams,
  type ScheduleRecord,
  type SchedulerState,
  type SourceRecord,
  type StatusSummary,
  type VulnRadarParams,
} from "./api";

type BotKind = "vuln_radar" | "rss_digest" | "http_monitor" | "ai_brief";
type CenterMode =
  | { kind: "bot"; botId: string }
  | { kind: "search" }
  | { kind: "needs_you" }
  | { kind: "automations" }
  | { kind: "settings" };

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
  aiInstruction: string;
}

interface CreateDraft {
  botType: BotKind;
  avatar: string;
  name: string;
  description: string;
  vulnSourceIds: string[];
  vulnHours: number;
  rssUrlsText: string;
  rssHours: number;
  rssKeywords: string;
  httpTargetsText: string;
  httpTimeout: number;
  httpFailOnly: boolean;
  aiInstruction: string;
  aiRefUrlsText: string;
  llmEnabled: boolean;
  llmBaseUrl: string;
  llmModel: string;
  llmApiKey: string;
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
    render();
  }, 3200);
}

function applyTheme() {
  document.documentElement.setAttribute("data-theme", state.theme);
  localStorage.setItem("vr_theme", state.theme);
}

function esc(raw: string | null | undefined): string {
  return (raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

function normalizeBotType(raw: string): BotKind {
  if (raw === "rss_digest" || raw === "rss") return "rss_digest";
  if (raw === "http_monitor") return "http_monitor";
  if (raw === "ai_brief") return "ai_brief";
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

function parseHttpTargetsText(raw: string): HttpMonitorTarget[] {
  return parseLines(raw).map((line) => {
    const parts = line.split("|").map((p) => p.trim());
    if (parts.length >= 2) {
      return {
        name: parts[0],
        url: parts[1],
        expect_status: Number(parts[2] || 200) || 200,
        keyword: parts[3] || "",
      };
    }
    return { name: line, url: line, expect_status: 200, keyword: "" };
  });
}

function formatHttpTargetsText(targets: HttpMonitorTarget[]): string {
  return targets
    .map((t) => {
      const base = t.name && t.name !== t.url ? `${t.name} | ${t.url}` : t.url;
      if (t.keyword) return `${base} | ${t.expect_status || 200} | ${t.keyword}`;
      return base;
    })
    .join("\n");
}

interface AttentionItem {
  botId: string;
  botName: string;
  title: string;
  tag: string;
  findingId: string | null;
}

function collectAttentionItems(): AttentionItem[] {
  const out: AttentionItem[] = [];
  for (const bot of state.bots) {
    const run = state.latestRuns[bot.id];
    if (!run) continue;
    const kind = normalizeBotType(bot.bot_type);
    if (kind === "vuln_radar" && run.digest) {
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

function botAttentionCount(botId: string): number {
  return collectAttentionItems().filter((a) => a.botId === botId).length;
}

function openCreateBotModal() {
  state.createDraft = {
    botType: "rss_digest",
    avatar: BOT_AVATARS[0].id,
    name: "",
    description: "",
    vulnSourceIds: ["cisa_kev", "ghsa", "redhat_cve", "nvd_cve"].filter((id) =>
      state.sources.some((s) => s.id === id)
    ),
    vulnHours: 24,
    rssUrlsText: "",
    rssHours: 24,
    rssKeywords: "",
    httpTargetsText: "",
    httpTimeout: 15,
    httpFailOnly: true,
    aiInstruction: "",
    aiRefUrlsText: "",
    llmEnabled: false,
    llmBaseUrl: state.settings?.llm_base_url ?? "https://api.deepseek.com/v1",
    llmModel: state.settings?.llm_model ?? "deepseek-chat",
    llmApiKey: "",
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
          ${icon("radar", 16)}
          <span>Bot Workbench</span>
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
        <button class="rail-entry ${state.center.kind === "automations" ? "active" : ""}" data-center="automations">
          <span class="rail-entry-left">${icon("clock", 15)}<span>Automations</span></span>
          <span class="rail-entry-meta num">${nextSched ? `${pad2(nextSched.hour)}:${pad2(nextSched.minute)}` : `${enabledScheds.length}`}</span>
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
  const vp = extractVulnParams(bot.config);
  const digest = kind === "vuln_radar" ? (state.previewDigest ?? run?.digest ?? null) : null;

  if (!run && !digest) {
    return `
      <div class="timeline-wrap">
        <div class="trigger-bar">
          <span class="trigger-left">${icon("spark", 14)}<span>${esc(bot.description || botTypeLabel(kind))}</span></span>
          <span class="num">${bot.enabled ? "已启用" : "已暂停"}</span>
        </div>
        <div class="empty-state">
          该 Bot 还没有运行记录。右键或双指点击左侧 Bot 可立即运行或编辑配置。
        </div>
      </div>
    `;
  }

  const triggerText = run
    ? `${run.trigger_type === "schedule" ? "定时触发" : "手动运行"} · ${run.finished_at.slice(5, 19).replace("T", " ")}`
    : "本地窗口预览";
  const statusTag = run
    ? run.status === "ok"
      ? `<span class="sev-ok">正常完成</span>`
      : `<span class="sev-crit">${esc(run.status)}</span>`
    : "";

  let workToggleLabel = "查看执行详情";
  let workStepsHtml = "";
  let findingsHtml = "";
  let proseHtml = "";

  if (kind === "vuln_radar" && digest) {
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

  void vp;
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
                <div class="finding-title">${esc(b.name)}</div>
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
          <p style="margin:0;font-size:var(--fs-sm);color:var(--ink-muted)">统一管理内置定时计划，右键或双指点击计划可编辑或删除。</p>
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
          <div class="pref-hint">默认关闭防 SSRF，仅当 Bot 监控内网自建服务时开启</div>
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

  const kind = normalizeBotType(bot.bot_type);
  const c = bot.config;
  const draft = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft : null;
  const selectedAvatar = draft?.avatar || resolveAvatarDef(c.avatar).id;
  const nameVal = draft?.name ?? bot.name;
  const descVal = draft?.description ?? bot.description;
  const promptVal = draft?.promptOverride ?? c.prompt_override;
  const ap = kind === "ai_brief" ? extractAiParams(c) : null;
  const aiInstVal = draft?.aiInstruction ?? ap?.instruction ?? "";

  const selectedChannels = new Set(c.notify_channels);
  const llmOn = state.cfgLlmExpanded ?? c.llm_enabled;
  const notifyOn = state.cfgNotifyExpanded ?? c.notify_enabled;

  let specificHtml = "";
  if (kind === "vuln_radar") {
    const vp = extractVulnParams(c);
    const sel = new Set(vp.source_ids);
    const noneExplicit = sel.has("__none__");
    specificHtml = `
      <div class="insp-section">
        <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:8px">
          <h4 class="insp-section-title" style="margin:0">漏洞情报源</h4>
          <div style="display:flex;gap:4px">
            <button id="btn-open-ingest" class="btn btn-ghost" style="height:24px;padding:0 6px">导入 AVD</button>
            <button id="btn-toggle-add-vuln-source" class="btn btn-ghost" style="height:24px;padding:0 6px">${state.showAddVulnSourceForm ? "收起" : "+ 新增"}</button>
          </div>
        </div>
        ${
          state.showAddVulnSourceForm
            ? `<div style="padding:10px;background:var(--well-bg);border:1px solid var(--hairline);border-radius:8px;margin-bottom:10px">
                <div class="field"><label>ID</label><input id="new-src-id" type="text" placeholder="my_feed" /></div>
                <div class="field"><label>名称</label><input id="new-src-name" type="text" placeholder="安全公告" /></div>
                <div class="field"><label>类型</label><select id="new-src-kind"><option value="rss">RSS</option><option value="external">External JSON</option><option value="ghsa">GHSA</option><option value="redhat">Red Hat</option><option value="nvd">NVD</option></select></div>
                <div class="field"><label>配置 JSON</label><textarea id="new-src-cfg" rows="2">{"url":""}</textarea></div>
                <button id="btn-submit-add-source" class="btn btn-primary">保存漏洞源</button>
              </div>`
            : ""
        }
        <div class="check-list" style="margin-bottom:10px">
          ${state.sources
            .map((src) => {
              const active = noneExplicit
                ? false
                : vp.source_ids.length === 0
                  ? src.enabled
                  : sel.has(src.id) && src.enabled;
              return `
            <div class="check-option">
              <div style="min-width:0;flex:1">
                <div style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(src.name)}</div>
                <div class="code-id" style="font-size:11px;color:var(--ink-muted)">${esc(src.kind)}</div>
              </div>
              <label class="switch" title="${active ? "关闭此情报源" : "开启此情报源"}">
                <input type="checkbox" class="vp-src-switch" data-id="${esc(src.id)}" ${active ? "checked" : ""} />
                <span class="slider"></span>
              </label>
            </div>`;
            })
            .join("")}
        </div>
        <div class="field"><label>默认回溯（小时）</label><input id="vp-hours" type="number" min="1" max="720" value="${vp.lookback_hours}" /></div>
        <div class="field"><label>GitHub Token（可选）</label><input id="vp-gh-token" type="password" value="${esc(vp.github_token)}" /></div>
        <div class="field"><label>NVD API Key（可选）</label><input id="vp-nvd-key" type="password" value="${esc(vp.nvd_api_key)}" /></div>
        <div class="pref-row"><span class="pref-label">包含全部未印证高危</span><label class="switch"><input id="vp-all-high" type="checkbox" ${vp.all_high ? "checked" : ""} /><span class="slider"></span></label></div>
        <div class="pref-row"><span class="pref-label">包含首次全量回填</span><label class="switch"><input id="vp-backfill" type="checkbox" ${vp.include_backfill ? "checked" : ""} /><span class="slider"></span></label></div>
      </div>
    `;
  } else if (kind === "rss_digest") {
    const rp = extractRssParams(c);
    specificHtml = `
      <div class="insp-section">
        <h4 class="insp-section-title">RSS 订阅源</h4>
        <div class="field"><label>Feed URL（每行一个）</label><textarea id="rp-urls" rows="4">${esc(rp.feed_urls.join("\n"))}</textarea></div>
        <div class="field"><label>回溯窗口（小时）</label><input id="rp-hours" type="number" min="1" max="720" value="${rp.lookback_hours}" /></div>
        <div class="field"><label>关键字（逗号分隔）</label><input id="rp-keywords" type="text" value="${esc(rp.keywords.join(", "))}" /></div>
        <div class="field"><label>最大条数</label><input id="rp-max" type="number" min="1" max="200" value="${rp.max_items}" /></div>
      </div>
    `;
  } else if (kind === "http_monitor") {
    const hp = extractHttpParams(c);
    specificHtml = `
      <div class="insp-section">
        <h4 class="insp-section-title">监控目标</h4>
        <div class="field"><label>名称 | URL（每行一条）</label><textarea id="hp-targets" rows="4">${esc(formatHttpTargetsText(hp.targets))}</textarea></div>
        <div class="field"><label>超时（秒）</label><input id="hp-timeout" type="number" min="3" max="120" value="${hp.timeout_seconds}" /></div>
        <div class="pref-row"><span class="pref-label">仅异常时推送 Webhook</span><label class="switch"><input id="hp-fail-only" type="checkbox" ${hp.notify_on_failure_only ? "checked" : ""} /><span class="slider"></span></label></div>
      </div>
    `;
  } else {
    const ap2 = extractAiParams(c);
    specificHtml = `
      <div class="insp-section">
        <h4 class="insp-section-title">参考资料抓取</h4>
        <div class="field"><label>参考 URL（每行一个）</label><textarea id="ap-refs" rows="3">${esc(ap2.reference_urls.join("\n"))}</textarea></div>
        <div class="field"><label>单页截断字符数</label><input id="ap-max-chars" type="number" min="500" max="30000" value="${ap2.max_context_chars}" /></div>
      </div>
    `;
  }

  return `
    <aside class="inspector">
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
          ${
            kind === "ai_brief"
              ? `<div class="field"><label>AI 任务指令 (instruction)</label><textarea id="edit-bot-instruction" rows="3">${esc(aiInstVal)}</textarea></div>`
              : ""
          }
        </div>

        ${specificHtml}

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
          <h4 class="insp-section-title">通知投递渠道</h4>
          <div class="check-inline-row" style="margin-bottom:8px">
            ${["file", "feishu", "dingtalk", "wecom", "generic"]
              .map(
                (ch) => `<label class="check-inline"><input type="checkbox" class="bot-cfg-channel" value="${ch}" ${selectedChannels.has(ch) ? "checked" : ""} /><span>${ch}</span></label>`
              )
              .join("")}
          </div>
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

        <button id="btn-save-bot" class="btn btn-primary" style="width:100%">保存配置</button>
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
  const templates: Array<{ key: BotKind; iconName: "shield" | "rss" | "activity" | "spark"; title: string; desc: string }> = [
    { key: "rss_digest", iconName: "rss", title: "RSS 资讯订阅", desc: "定时汇总博客、社区与新闻" },
    { key: "http_monitor", iconName: "activity", title: "接口站点巡检", desc: "拨测状态码、延迟与关键字" },
    { key: "ai_brief", iconName: "spark", title: "AI 定时简报", desc: "抓网页上下文并由大模型总结" },
    { key: "vuln_radar", iconName: "shield", title: "高危漏洞雷达", desc: "多源聚合 24H 高危与 KEV" },
  ];
  const selSrcs = new Set(d.vulnSourceIds);

  const typeFields =
    d.botType === "vuln_radar"
      ? `<div class="field">
          <label>漏洞情报源</label>
          <div class="check-list">
            ${state.sources
              .map(
                (src) => `
              <div class="check-option">
                <div style="min-width:0;flex:1">
                  <div style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(src.name)}</div>
                  <div class="code-id" style="font-size:11px;color:var(--ink-muted)">${esc(src.kind)}</div>
                </div>
                <label class="switch">
                  <input type="checkbox" class="new-vuln-src" value="${esc(src.id)}" ${selSrcs.has(src.id) ? "checked" : ""} />
                  <span class="slider"></span>
                </label>
              </div>`
              )
              .join("")}
          </div>
        </div>
        <div class="pref-row">
          <span class="pref-label">回溯窗口</span>
          <div class="segmented">
            ${[24, 48, 168].map((h) => `<button type="button" class="segmented-item ${d.vulnHours === h ? "active" : ""}" data-draft-vh="${h}">${h === 168 ? "7D" : `${h}H`}</button>`).join("")}
          </div>
        </div>`
      : d.botType === "rss_digest"
        ? `<div class="field"><label>订阅源 URL（每行一个）</label><textarea id="new-rss-urls" rows="3" placeholder="https://hnrss.org/frontpage">${esc(d.rssUrlsText)}</textarea></div>
           <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px">
             <div class="field"><label>回溯（小时）</label><input id="new-rss-hours" type="number" min="1" max="720" value="${d.rssHours}" /></div>
             <div class="field"><label>关键字（可选）</label><input id="new-rss-kw" type="text" value="${esc(d.rssKeywords)}" /></div>
           </div>`
        : d.botType === "http_monitor"
          ? `<div class="field"><label>目标（每行: 名称 | URL）</label><textarea id="new-http-targets" rows="3" placeholder="官网 | https://example.com">${esc(d.httpTargetsText)}</textarea></div>
             <div class="pref-row"><span class="pref-label">仅异常时推送 Webhook</span><label class="switch"><input id="new-http-fail-only" type="checkbox" ${d.httpFailOnly ? "checked" : ""} /><span class="slider"></span></label></div>`
          : `<div class="field"><label>任务指令</label><textarea id="new-ai-inst" rows="3" placeholder="每天总结关注项目的更新与要点">${esc(d.aiInstruction)}</textarea></div>
             <div class="field"><label>参考 URL（可选，每行一个）</label><textarea id="new-ai-refs" rows="2">${esc(d.aiRefUrlsText)}</textarea></div>`;

  return `
    <div class="sheet-backdrop">
      <div class="sheet">
        <div class="sheet-header">
          <h2 class="sheet-title">New Bot</h2>
          <button id="btn-cancel-create-bot" class="icon-btn">${icon("x", 16)}</button>
        </div>
        <div class="sheet-body">
          <div class="template-grid">
            ${templates
              .map(
                (t) => `
              <button type="button" class="template-tile ${d.botType === t.key ? "selected" : ""}" data-draft-type="${t.key}">
                ${icon(t.iconName, 20)}
                <div>
                  <div style="font-weight:600">${t.title}</div>
                  <div style="font-size:var(--fs-sm);color:var(--ink-muted)">${t.desc}</div>
                </div>
              </button>`
              )
              .join("")}
          </div>
          <div class="field">
            <label>选择头像</label>
            ${renderAvatarPicker(d.avatar, "data-draft-avatar")}
          </div>
          <div class="field"><label>名称</label><input id="new-bot-name" type="text" value="${esc(d.name)}" placeholder="例如：每日资讯早报" /></div>
          <div class="field"><label>职责说明</label><input id="new-bot-desc" type="text" value="${esc(d.description)}" placeholder="这个 Bot 负责做什么" /></div>
          ${typeFields}
          <div class="pref-row">
            <span class="pref-label">启用 LLM 模型</span>
            <label class="switch"><input id="new-bot-llm" type="checkbox" ${d.llmEnabled ? "checked" : ""} /><span class="slider"></span></label>
          </div>
          ${
            d.llmEnabled
              ? `<div style="display:grid;grid-template-columns:1fr 1fr;gap:10px;margin-top:6px">
                   <div class="field"><label>Base URL</label><input id="new-bot-llm-url" type="text" value="${esc(d.llmBaseUrl)}" /></div>
                   <div class="field"><label>Model</label><input id="new-bot-llm-model" type="text" value="${esc(d.llmModel)}" /></div>
                 </div>
                 <div class="field"><label>API Key</label><input id="new-bot-llm-key" type="password" value="${esc(d.llmApiKey)}" placeholder="sk-..." /></div>`
              : ""
          }
        </div>
        <div class="sheet-footer">
          <button id="btn-cancel-create-bot-2" class="btn btn-ghost">取消</button>
          <button id="btn-confirm-create-bot" class="btn btn-primary">Create Bot</button>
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
  bindEvents();
}

// ============================================================================
// Actions & Bindings
// ============================================================================
async function runBot(botId: string) {
  if (state.runningBots.has(botId)) return;
  const target = state.bots.find((b) => b.id === botId);
  if (!target || !target.enabled) {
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
      ? [res.run, ...cached.filter((r) => r.id !== res.run.id)]
      : await api.getBotRuns(botId, 25);
    state.selectedSnapshot = null;
    state.previewDigest = null;
    state.previewLookbackHours = null;
    state.previewAllHigh = null;
    state.expandedFindingId = null;
    notify(`运行完成：${res.run.output.summary}`);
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
  const ap = normalizeBotType(bot.bot_type) === "ai_brief" ? extractAiParams(bot.config) : null;
  return {
    botId: bot.id,
    avatar: resolveAvatarDef(bot.config.avatar).id,
    name: bot.name,
    description: bot.description,
    promptOverride: bot.config.prompt_override,
    aiInstruction: ap?.instruction ?? "",
  };
}

function syncEditDraftFromDom(bot: BotRecord) {
  const d = state.editDraft && state.editDraft.botId === bot.id ? state.editDraft : initEditDraft(bot);
  const nameEl = document.getElementById("edit-bot-name") as HTMLInputElement | null;
  const descEl = document.getElementById("edit-bot-desc") as HTMLInputElement | null;
  const promptEl = document.getElementById("edit-bot-prompt") as HTMLTextAreaElement | null;
  const instEl = document.getElementById("edit-bot-instruction") as HTMLTextAreaElement | null;
  if (nameEl) d.name = nameEl.value;
  if (descEl) d.description = descEl.value;
  if (promptEl) d.promptOverride = promptEl.value;
  if (instEl) d.aiInstruction = instEl.value;
  state.editDraft = d;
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

function openScheduleContextMenu(s: ScheduleRecord, x: number, y: number) {
  const items: ContextMenuItem[] = [
    {
      kind: "action",
      label: "立即执行",
      iconName: "play",
      onSelect: async () => {
        notify("正在按计划执行目标 Bots...");
        try {
          const res = await api.executeScheduleNow(s.id);
          state.bots = res.bots;
          state.schedules = res.schedules;
          state.status = res.status;
          state.scheduler = res.scheduler;
          for (const r of res.runs) {
            state.latestRuns[r.bot_id] = r;
          }
          notify(`调度执行完成，共运行 ${res.runs.length} 个 Bot`);
          render();
        } catch (err) {
          notify(`执行失败: ${err}`);
        }
      },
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
    const vp = extractVulnParams(bot.config);
    state.previewDigest = await api.previewBotWindow({
      botId: bot.id,
      date: null,
      hours: state.previewLookbackHours ?? vp.lookback_hours,
      allHigh: state.previewAllHigh ?? vp.all_high,
    });
    state.expandedFindingId = null;
    render();
  } catch (err) {
    notify(`预览失败: ${err}`);
  }
}

function collectConnectorsConfig(bot: BotRecord): BotConfig {
  const existing = bot.config;
  const kind = normalizeBotType(bot.bot_type);
  const notify_channels = Array.from(document.querySelectorAll<HTMLInputElement>(".bot-cfg-channel"))
    .filter((c) => c.checked)
    .map((c) => c.value);
  const llmEl = document.getElementById("bot-cfg-llm-enabled") as HTMLInputElement | null;
  const notifyEl = document.getElementById("bot-cfg-notify-enabled") as HTMLInputElement | null;

  let nextParams: Record<string, unknown> = existing.params ?? {};
  if (kind === "vuln_radar") {
    const checkedIds = Array.from(document.querySelectorAll<HTMLInputElement>(".vp-src-switch"))
      .filter((c) => c.checked)
      .map((c) => c.dataset.id!)
      .filter(Boolean);
    const source_ids = checkedIds.length > 0 ? checkedIds : ["__none__"];
    const vp: VulnRadarParams = {
      source_ids,
      lookback_hours: Math.max(1, Number((document.getElementById("vp-hours") as HTMLInputElement)?.value || 24)),
      all_high: (document.getElementById("vp-all-high") as HTMLInputElement)?.checked ?? false,
      include_backfill: (document.getElementById("vp-backfill") as HTMLInputElement)?.checked ?? false,
      github_token: (document.getElementById("vp-gh-token") as HTMLInputElement)?.value.trim() ?? "",
      nvd_api_key: (document.getElementById("vp-nvd-key") as HTMLInputElement)?.value.trim() ?? "",
    };
    nextParams = vp as unknown as Record<string, unknown>;
  } else if (kind === "rss_digest") {
    const rp: RssDigestParams = {
      feed_urls: parseLines((document.getElementById("rp-urls") as HTMLTextAreaElement)?.value || ""),
      lookback_hours: Math.max(1, Number((document.getElementById("rp-hours") as HTMLInputElement)?.value || 24)),
      keywords: ((document.getElementById("rp-keywords") as HTMLInputElement)?.value || "")
        .split(/[,，]/)
        .map((s) => s.trim())
        .filter(Boolean),
      max_items: Math.max(1, Number((document.getElementById("rp-max") as HTMLInputElement)?.value || 25)),
    };
    nextParams = rp as unknown as Record<string, unknown>;
  } else if (kind === "http_monitor") {
    const hp: HttpMonitorParams = {
      targets: parseHttpTargetsText((document.getElementById("hp-targets") as HTMLTextAreaElement)?.value || ""),
      timeout_seconds: Math.max(3, Number((document.getElementById("hp-timeout") as HTMLInputElement)?.value || 15)),
      notify_on_failure_only: (document.getElementById("hp-fail-only") as HTMLInputElement)?.checked ?? true,
    };
    nextParams = hp as unknown as Record<string, unknown>;
  } else {
    const prev = extractAiParams(existing);
    const instEl = document.getElementById("edit-bot-instruction") as HTMLTextAreaElement | null;
    const ap: AiBriefParams = {
      instruction: instEl ? instEl.value.trim() : prev.instruction,
      reference_urls: parseLines((document.getElementById("ap-refs") as HTMLTextAreaElement)?.value || ""),
      max_context_chars: Math.max(500, Number((document.getElementById("ap-max-chars") as HTMLInputElement)?.value || 4000)),
    };
    nextParams = ap as unknown as Record<string, unknown>;
  }

  const promptEl = document.getElementById("edit-bot-prompt") as HTMLTextAreaElement | null;
  const chosenAvatar =
    state.editDraft && state.editDraft.botId === bot.id
      ? state.editDraft.avatar
      : resolveAvatarDef(existing.avatar).id;

  return {
    ...existing,
    avatar: chosenAvatar,
    params: nextParams,
    prompt_override: promptEl ? promptEl.value.trim() : existing.prompt_override,
    llm_enabled: llmEl?.checked ?? existing.llm_enabled,
    llm_base_url: (document.getElementById("bot-cfg-llm-url") as HTMLInputElement)?.value.trim() ?? existing.llm_base_url,
    llm_api_key: (document.getElementById("bot-cfg-llm-key") as HTMLInputElement)?.value.trim() ?? existing.llm_api_key,
    llm_model: (document.getElementById("bot-cfg-llm-model") as HTMLInputElement)?.value.trim() ?? existing.llm_model,
    notify_enabled: notifyEl?.checked ?? existing.notify_enabled,
    notify_channels: notify_channels.length > 0 ? notify_channels : ["file"],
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
  if (d.botType === "vuln_radar") {
    d.vulnSourceIds = Array.from(document.querySelectorAll<HTMLInputElement>(".new-vuln-src"))
      .filter((c) => c.checked)
      .map((c) => c.value);
  } else if (d.botType === "rss_digest") {
    const u = document.getElementById("new-rss-urls") as HTMLTextAreaElement | null;
    const h = document.getElementById("new-rss-hours") as HTMLInputElement | null;
    const k = document.getElementById("new-rss-kw") as HTMLInputElement | null;
    if (u) d.rssUrlsText = u.value;
    if (h) d.rssHours = Math.max(1, Number(h.value || 24));
    if (k) d.rssKeywords = k.value;
  } else if (d.botType === "http_monitor") {
    const t = document.getElementById("new-http-targets") as HTMLTextAreaElement | null;
    const f = document.getElementById("new-http-fail-only") as HTMLInputElement | null;
    if (t) d.httpTargetsText = t.value;
    if (f) d.httpFailOnly = f.checked;
  } else {
    const i = document.getElementById("new-ai-inst") as HTMLTextAreaElement | null;
    const r = document.getElementById("new-ai-refs") as HTMLTextAreaElement | null;
    if (i) d.aiInstruction = i.value;
    if (r) d.aiRefUrlsText = r.value;
  }
  d.llmEnabled = (document.getElementById("new-bot-llm") as HTMLInputElement)?.checked ?? d.llmEnabled;
  const lu = document.getElementById("new-bot-llm-url") as HTMLInputElement | null;
  const lm = document.getElementById("new-bot-llm-model") as HTMLInputElement | null;
  const lk = document.getElementById("new-bot-llm-key") as HTMLInputElement | null;
  if (lu) d.llmBaseUrl = lu.value;
  if (lm) d.llmModel = lm.value;
  if (lk) d.llmApiKey = lk.value;
}

function bindEvents() {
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
      const kind = btn.dataset.center as "search" | "needs_you" | "automations" | "settings";
      state.center = { kind };
      state.inspectorCollapsed = true;
      state.editDraft = null;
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
  document.querySelectorAll<HTMLButtonElement>("[data-draft-type]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!state.createDraft) return;
      syncCreateDraftFromDom();
      const nextKind = btn.dataset.draftType as BotKind;
      state.createDraft.botType = nextKind;
      if (nextKind === "ai_brief") state.createDraft.llmEnabled = true;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-draft-avatar]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!state.createDraft) return;
      syncCreateDraftFromDom();
      state.createDraft.avatar = btn.dataset.draftAvatar!;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-draft-vh]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!state.createDraft) return;
      syncCreateDraftFromDom();
      state.createDraft.vulnHours = Number(btn.dataset.draftVh || 24);
      render();
    });
  });
  document.getElementById("new-bot-llm")?.addEventListener("change", () => {
    if (!state.createDraft) return;
    syncCreateDraftFromDom();
    render();
  });
  document.getElementById("btn-confirm-create-bot")?.addEventListener("click", async () => {
    if (!state.createDraft) return;
    syncCreateDraftFromDom();
    const d = state.createDraft;
    const finalName = d.name.trim() || botTypeLabel(d.botType);
    let params: Record<string, unknown> = {};
    if (d.botType === "vuln_radar") {
      const srcIds = d.vulnSourceIds.length > 0 ? d.vulnSourceIds : ["__none__"];
      for (const sid of d.vulnSourceIds) {
        const sObj = state.sources.find((s) => s.id === sid);
        if (sObj && !sObj.enabled) {
          state.sources = await api.toggleSource(sid, true);
        }
      }
      params = { source_ids: srcIds, lookback_hours: d.vulnHours, all_high: false, include_backfill: false, github_token: "", nvd_api_key: "" };
    } else if (d.botType === "rss_digest") {
      params = { feed_urls: parseLines(d.rssUrlsText), lookback_hours: d.rssHours, keywords: d.rssKeywords.split(/[,，]/).map((s) => s.trim()).filter(Boolean), max_items: 25 };
    } else if (d.botType === "http_monitor") {
      params = { targets: parseHttpTargetsText(d.httpTargetsText), timeout_seconds: d.httpTimeout, notify_on_failure_only: d.httpFailOnly };
    } else {
      params = { instruction: d.aiInstruction.trim(), reference_urls: parseLines(d.aiRefUrlsText), max_context_chars: 4000 };
    }
    const cfg: BotConfig = {
      params,
      avatar: d.avatar,
      llm_enabled: d.llmEnabled,
      llm_base_url: d.llmBaseUrl.trim() || "https://api.deepseek.com/v1",
      llm_api_key: d.llmApiKey.trim(),
      llm_model: d.llmModel.trim() || "deepseek-chat",
      llm_timeout_seconds: 45,
      prompt_override: "",
      notify_enabled: false,
      notify_channels: ["file"],
      webhook_feishu: "",
      webhook_dingtalk: "",
      webhook_wecom: "",
      webhook_generic: "",
    };
    try {
      const res = await api.createBot({ id: "", name: finalName, description: d.description.trim(), botType: d.botType, enabled: true, config: cfg });
      state.bots = res.bots;
      state.createDraft = null;
      state.center = { kind: "bot", botId: res.bot.id };
      state.inspectorCollapsed = true;
      notify(`已创建 Bot「${res.bot.name}」`);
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

  // Active Bot & Edit Drawer Events
  const bot = activeBot();
  if (bot && state.center.kind === "bot") {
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
    document.querySelectorAll<HTMLButtonElement>("[data-edit-avatar]").forEach((btn) => {
      btn.addEventListener("click", () => {
        syncEditDraftFromDom(bot);
        if (state.editDraft) {
          state.editDraft.avatar = btn.dataset.editAvatar!;
        }
        render();
      });
    });
    document.getElementById("btn-open-ingest")?.addEventListener("click", () => {
      syncEditDraftFromDom(bot);
      state.showIngestModal = true;
      render();
    });
    document.getElementById("btn-toggle-add-vuln-source")?.addEventListener("click", () => {
      syncEditDraftFromDom(bot);
      state.showAddVulnSourceForm = !state.showAddVulnSourceForm;
      render();
    });
    document.querySelectorAll<HTMLInputElement>(".vp-src-switch").forEach((chk) => {
      chk.addEventListener("change", async () => {
        const srcId = chk.dataset.id!;
        try {
          syncEditDraftFromDom(bot);
          if (chk.checked) {
            const targetSrc = state.sources.find((s) => s.id === srcId);
            if (targetSrc && !targetSrc.enabled) {
              state.sources = await api.toggleSource(srcId, true);
            }
          }
          const nextCfg = collectConnectorsConfig(bot);
          const res = await api.updateBot({
            id: bot.id,
            name: bot.name,
            description: bot.description,
            botType: normalizeBotType(bot.bot_type),
            enabled: bot.enabled,
            config: nextCfg,
          });
          state.bots = res.bots;
          notify(`${chk.checked ? "已启用" : "已关闭"}情报源 ${srcId}`);
          render();
        } catch (err) {
          notify(`切换失败: ${err}`);
        }
      });
    });
    document.getElementById("btn-submit-add-source")?.addEventListener("click", async () => {
      const id = (document.getElementById("new-src-id") as HTMLInputElement)?.value.trim();
      const name = (document.getElementById("new-src-name") as HTMLInputElement)?.value.trim();
      const kind = (document.getElementById("new-src-kind") as HTMLSelectElement)?.value;
      const configJson = (document.getElementById("new-src-cfg") as HTMLTextAreaElement)?.value.trim() || "{}";
      if (!id || !name) {
        notify("请填写 ID 和名称");
        return;
      }
      try {
        state.sources = await api.addCustomSource({ id, name, kind, tier: "T1_5", configJson });
        state.showAddVulnSourceForm = false;
        notify(`已添加漏洞源 ${name}`);
        render();
      } catch (err) {
        notify(`添加失败: ${err}`);
      }
    });
    document.getElementById("bot-cfg-llm-enabled")?.addEventListener("change", (ev) => {
      syncEditDraftFromDom(bot);
      state.cfgLlmExpanded = (ev.target as HTMLInputElement).checked;
      render();
    });
    document.getElementById("bot-cfg-notify-enabled")?.addEventListener("change", (ev) => {
      syncEditDraftFromDom(bot);
      state.cfgNotifyExpanded = (ev.target as HTMLInputElement).checked;
      render();
    });
    document.getElementById("btn-save-bot")?.addEventListener("click", async () => {
      syncEditDraftFromDom(bot);
      const name = (document.getElementById("edit-bot-name") as HTMLInputElement)?.value.trim();
      const desc = (document.getElementById("edit-bot-desc") as HTMLInputElement)?.value.trim() ?? "";
      if (!name) {
        notify("Bot 名称不能为空");
        return;
      }
      const nextCfg = collectConnectorsConfig(bot);
      try {
        const res = await api.updateBot({
          id: bot.id,
          name,
          description: desc,
          botType: normalizeBotType(bot.bot_type),
          enabled: bot.enabled,
          config: nextCfg,
        });
        state.bots = res.bots;
        state.editDraft = null;
        state.cfgLlmExpanded = null;
        state.cfgNotifyExpanded = null;
        notify("已保存 Bot 配置");
        render();
      } catch (err) {
        notify(`保存失败: ${err}`);
      }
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
  document.querySelectorAll<HTMLButtonElement>("[data-run-sched]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const sid = btn.dataset.runSched!;
      notify("正在按计划执行目标 Bots...");
      try {
        const res = await api.executeScheduleNow(sid);
        state.bots = res.bots;
        state.schedules = res.schedules;
        state.status = res.status;
        state.scheduler = res.scheduler;
        for (const r of res.runs) {
          state.latestRuns[r.bot_id] = r;
        }
        notify(`调度执行完成，共运行 ${res.runs.length} 个 Bot`);
        render();
      } catch (err) {
        notify(`执行失败: ${err}`);
      }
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
  state.settings = boot.settings;
  state.latestRuns = boot.latest_runs;
  state.status = boot.status;
  state.scheduler = boot.scheduler;
  state.reportsDir = boot.reports_dir;
  state.runningBots = new Set(boot.running_bot_ids);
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
