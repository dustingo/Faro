import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface SourceConfig {
  id: string;
  name: string;
  kind: string;
  tier: string;
  enabled: boolean;
  config: Record<string, unknown>;
}

export interface SourceRecord extends SourceConfig {
  cursor: string | null;
  initialized_at: string | null;
  last_fetch_at: string | null;
  last_ok_at: string | null;
  last_error: string | null;
}

export interface Sighting {
  vuln_key: string;
  source_id: string;
  source_name: string;
  source_tier: string;
  source_item_id: string;
  url: string;
  title: string;
  severity: string;
  cvss_score: number | null;
  disclosed_at: string | null;
  discovered_at: string;
}

export interface Vulnerability {
  canonical_key: string;
  cve_id: string | null;
  aliases: string[];
  title: string;
  severity: string;
  cvss_score: number | null;
  is_kev: boolean;
  affected_products: string[];
  disclosed_at: string | null;
  disclosed_date_only: boolean;
  discovered_at: string;
  is_backfill: boolean;
  primary_source_id: string;
  primary_url: string;
  raw_summary: string;
  content_hash: string;
  sightings: Sighting[];
}

export interface SummaryResult {
  vuln_key: string;
  summary_zh: string;
  impact: string;
  action_advice: string;
  origin: string;
  model: string | null;
  prompt_version: string | null;
  receipt_id: number | null;
  fallback_reason: string | null;
}

export interface DigestEntry {
  vuln: Vulnerability;
  summary: SummaryResult;
}

export interface SourceRunStat {
  source_id: string;
  source_name: string;
  kind: string;
  tier: string;
  status: string;
  latency_ms: number;
  found_count: number;
  high_risk_count: number;
  new_count: number;
  window_count: number;
  exclusive_count: number;
  corroborated_count: number;
  error: string | null;
}

export interface DailyDigest {
  digest_date: string;
  window_start: string;
  window_end: string;
  items: DigestEntry[];
  secondary_items: Vulnerability[];
  source_stats: SourceRunStat[];
  markdown: string;
  all_sources_failed: boolean;
  content_hash: string;
}

export interface DeliveryResult {
  channel_id: string;
  status: string;
  detail: string;
}

export interface DeliveryRow {
  digest_date: string;
  channel_id: string;
  status: string;
  sent_at: string;
  error: string | null;
}

export interface StatusSummary {
  db_path: string;
  sources: SourceRecord[];
  vulnerabilities_total: number;
  high_risk_total: number;
  completed_llm_receipts: number;
  last_scheduled_run_date: string | null;
  recent_deliveries: DeliveryRow[];
}

export interface SchedulerState {
  enabled: boolean;
  hour: number;
  minute: number;
  last_run_date: string | null;
  next_run_at: string;
  running_now: boolean;
}

/** Mirrors the Rust `ModelConnection` in `crates/core/src/config.rs`. */
export interface ModelConnection {
  id: string;
  name: string;
  /** "anthropic" 可给 Agent 档用；"openai" 只走 OpenAI 兼容的 chat 接口。 */
  provider: string;
  base_url: string;
  api_key: string;
  model: string;
}

/** Mirrors the Rust `PromptProfile` in `crates/core/src/config.rs`. */
export interface PromptProfile {
  id: string;
  name: string;
  /** "summary" 漏洞摘要 / "brief" 定时简报 / "agent" Agent 交付规范 */
  purpose: string;
  text: string;
}

/** Mirrors `faro_core::agent_cli::AgentModel`. */
export interface AgentModel {
  id: string;
  label: string;
  description: string;
}

/** Mirrors `faro_core::agent_cli::DetectedAgentCli`. */
export interface DetectedAgentCli {
  id: string;
  name: string;
  command: string;
  version: string;
  models: AgentModel[];
  note: string;
  /** 我们能不能把后台任务交给它跑。 */
  runnable: boolean;
}

/** Mirrors `faro_core::config::AgentRuntime`. */
export interface AgentRuntime {
  id: string;
  name: string;
  cli_id: string;
  command: string;
  model: string;
}

export interface AppSettings {
  schedule_enabled: boolean;
  schedule_hour: number;
  schedule_minute: number;
  lookback_hours: number;
  all_high: boolean;
  llm_enabled: boolean;
  llm_base_url: string;
  llm_api_key: string;
  llm_model: string;
  llm_timeout_seconds: number;
  model_connections?: ModelConnection[];
  default_connection_id?: string;
  prompt_profiles?: PromptProfile[];
  agent_runtimes?: AgentRuntime[];
  default_agent_runtime_id?: string;
  notify_enabled: boolean;
  notify_channels: string[];
  webhook_feishu: string;
  webhook_dingtalk: string;
  webhook_wecom: string;
  webhook_generic: string;
  webhook_ops: string;
  egress_proxy_url: string;
  proxy_filters_destinations?: boolean;
  http_timeout_seconds: number;
  allow_private_network: boolean;
  github_token: string;
  nvd_api_key: string;
  max_runs_per_bot: number;
  keep_awake_while_running?: boolean;
  keep_awake_on_ac_watch?: boolean;
  schedule_catch_up_hours?: number;
}

/** Mirrors the Rust `VulnScanParams` in `crates/core/src/models.rs`. */
export interface VulnScanParams {
  source_ids: string[];
  lookback_hours: number;
  all_high: boolean;
  include_backfill: boolean;
  github_token: string;
  nvd_api_key: string;
}

export interface RssDigestParams {
  feed_urls: string[];
  lookback_hours: number;
  keywords: string[];
  max_items: number;
}

export interface HttpMonitorTarget {
  name: string;
  url: string;
  expect_status: number;
  keyword: string;
}

export interface HttpMonitorParams {
  targets: HttpMonitorTarget[];
  timeout_seconds: number;
  notify_on_failure_only: boolean;
}

export interface AiBriefParams {
  instruction: string;
  reference_urls: string[];
  max_context_chars: number;
}

export interface CliTaskStep {
  tool_id: string;
  args: string[];
  timeout_seconds: number | null;
  accept_nonzero: boolean;
}

export interface CliTaskParams {
  steps: CliTaskStep[];
  max_output_chars: number;
  stop_on_failure: boolean;
}

export interface AgentTaskParams {
  instruction: string;
  bridge_command: string;
  bridge_script: string;
  timeout_seconds: number;
  max_turns: number;
  allowed_tool_ids: string[];
}

export interface ToolRecord {
  id: string;
  name: string;
  kind: string;
  description: string;
  enabled: boolean;
  command: string;
  args_template: string[];
  working_dir: string;
  env: Array<[string, string]>;
  timeout_seconds: number;
  allow_exec: boolean;
  exclusive: boolean;
  created_at: string;
  updated_at: string;
}

export interface ToolInvocation {
  tool_id: string;
  tool_name: string;
  kind: string;
  status: string;
  exit_code: number | null;
  duration_ms: number;
  stdout: string;
  stderr: string;
  truncated: boolean;
  error: string | null;
  parsed_json: Record<string, unknown> | null;
}

export interface ChainTrigger {
  enabled: boolean;
  upstream_bot_id: string;
  /** "on_attention" | "on_findings" | "on_failure" | "always" */
  when: string;
}

export interface BotMemoryRecord {
  bot_id: string;
  summary_md: string;
  incidents_json: string;
  last_delta: string;
  last_run_id: number | null;
  updated_at: string;
}

export interface ChainEvent {
  kind: "handoff_start" | "handoff_skipped" | "bot_started" | "bot_finished" | "chain_completed";
  root_run_id: number;
  from_bot_id: string;
  from_bot_name: string;
  to_bot_id: string;
  to_bot_name: string;
  from_run_id: number;
  to_run_id: number | null;
  reason: string;
  status: string | null;
  delta: string | null;
  item_count: number;
  depth: number;
  ts: string;
}

export interface BotConfig {
  params: Record<string, unknown>;
  avatar?: string;
  tool_ids?: string[];
  llm_enabled: boolean;
  llm_base_url: string;
  llm_api_key: string;
  llm_model: string;
  llm_timeout_seconds: number;
  /** 引用系统设置里的一条模型连接；留空跟随系统默认。 */
  model_connection_id?: string;
  /** 兼容之前保存的全局运行时引用。 */
  agent_runtime_id?: string;
  inherit_agent_runtime?: boolean;
  agent_runtime?: Pick<AgentRuntime, "cli_id" | "command" | "model"> | null;
  /** 引用系统设置里的一套提示词；留空跟随该类型默认。 */
  prompt_profile_id?: string;
  /** 旧字段，仅用于读取老数据。 */
  prompt_override: string;
  notify_enabled: boolean;
  notify_channels: string[];
  webhook_feishu: string;
  webhook_dingtalk: string;
  webhook_wecom: string;
  webhook_generic: string;
  memory_enabled?: boolean;
  quiet_when_unchanged?: boolean;
  chain_trigger?: ChainTrigger | null;
}

export interface BotRecord {
  id: string;
  name: string;
  description: string;
  bot_type: string;
  enabled: boolean;
  config: BotConfig;
  spec?: BotSpec | null;
  created_at: string;
  updated_at: string;
  last_run_at: string | null;
  last_status: string | null;
  last_focus_count: number;
  last_secondary_count: number;
  last_error: string | null;
}

export interface BotRunProgressEvent {
  bot_id: string;
  phase: string;
  message: string;
  detail?: string | null;
  ts: string;
}

export interface PtySpawnPayload {
  session_id: string;
  cli_id: string;
  cli_name: string;
  work_dir: string;
  resumed: boolean;
}

export interface PtyOutputEvent {
  session_id: string;
  data: string;
}

export interface PtyExitEvent {
  session_id: string;
}

export interface BotRunOutput {
  kind: string;
  title: string;
  summary: string;
  item_count: number;
  markdown: string;
  payload: Record<string, unknown>;
}

export interface BotRunRecord {
  id: number;
  bot_id: string;
  schedule_id: string | null;
  trigger_type: string;
  started_at: string;
  finished_at: string;
  status: string;
  digest_date: string;
  window_start: string;
  window_end: string;
  focus_count: number;
  secondary_count: number;
  all_sources_failed: boolean;
  output: BotRunOutput;
  digest: DailyDigest | null;
  deliveries: DeliveryResult[];
  error: string | null;
  parent_run_id?: number | null;
  parent_bot_id?: string | null;
  root_run_id?: number | null;
  chain_depth?: number;
}

export interface ScheduleRecord {
  id: string;
  name: string;
  enabled: boolean;
  hour: number;
  minute: number;
  weekdays: number[];
  bot_ids: string[];
  last_run_date: string | null;
  last_run_at: string | null;
  last_status: string | null;
  next_run_at: string;
  created_at: string;
  updated_at: string;
}

export interface WorkspaceBootstrapPayload {
  bots: BotRecord[];
  schedules: ScheduleRecord[];
  sources: SourceRecord[];
  tools: ToolRecord[];
  settings: AppSettings;
  latest_runs: Record<string, BotRunRecord>;
  health_findings: Finding[];
  status: StatusSummary;
  scheduler: SchedulerState;
  running_bot_ids: string[];
  reports_dir: string;
}

export interface BotMutatedPayload {
  bot: BotRecord;
  bots: BotRecord[];
}

export interface BotDeletedPayload {
  bots: BotRecord[];
  schedules: ScheduleRecord[];
}

export interface BotRunsMutatedPayload {
  runs: BotRunRecord[];
  latest_run: BotRunRecord | null;
  bots: BotRecord[];
}

export interface RunBotPayload {
  run: BotRunRecord;
  bots: BotRecord[];
  status: StatusSummary;
  scheduler: SchedulerState;
}

export interface RunSchedulePayload {
  runs: BotRunRecord[];
  bots: BotRecord[];
  schedules: ScheduleRecord[];
  status: StatusSummary;
  scheduler: SchedulerState;
}

export interface IngestPayload {
  high_count: number;
  new_count: number;
  status: StatusSummary;
}

export interface SettingsSavedPayload {
  settings: AppSettings;
  scheduler: SchedulerState;
}

export interface ToolDeletedPayload {
  tools: ToolRecord[];
  bots: BotRecord[];
}

// ============================================================================
// Unified Bot spec — mirrors crates/core/src/models.rs
// ============================================================================

export type Severity = "info" | "low" | "medium" | "high" | "critical";

export interface SourceSpec {
  id: string;
  adapter: string;
  target: string;
  enabled: boolean;
  every_seconds: number;
  window_seconds: number;
  auth_ref: string;
  params: Record<string, unknown>;
}

export interface Predicate {
  metric: string;
  op: string;
  value: number;
  severity: Severity;
  require_windows: number;
  title_template: string;
}

export interface JudgeSpec {
  aggregation: string;
  baseline: string;
  predicates: Predicate[];
  corroboration: string;
  on_source_error: string;
  escalate_below: number;
}

export interface RouteSpec {
  min_severity: Severity;
  channels: string[];
  dedupe: string;
  throttle_per_hour: number;
}

export interface HealthSpec {
  expected_every_seconds: number;
  grace_seconds: number;
}

export interface BotSpec {
  sources: SourceSpec[];
  judge: JudgeSpec;
  routes: RouteSpec[];
  health: HealthSpec;
}

export interface Finding {
  id: string;
  bot_id: string;
  kind: string;
  subject: string;
  severity: Severity;
  title: string;
  summary: string;
  url: string | null;
  attributes: Record<string, unknown>;
  confidence: number;
  provenance: string;
  state: string;
  fingerprint: string;
  first_seen_at: string;
  last_seen_at: string;
}

export const ADAPTER_CATALOG: Array<{ id: string; label: string; hint: string }> = [
  { id: "http-probe", label: "HTTP 探测", hint: "探测端点状态码与延迟" },
  { id: "cli", label: "CLI 工具", hint: "执行已注册的 CLI 工具" },
  { id: "agent", label: "Agent", hint: "交由 Agent 运行时调研" },
  { id: "bot-findings", label: "上游 Bot", hint: "读取另一个 Bot 的结论" },
  { id: "test", label: "自检源", hint: "固定样本，用于验证规则" },
];

export function emptySpec(): BotSpec {
  return {
    sources: [],
    judge: {
      aggregation: "last",
      baseline: "none",
      predicates: [],
      corroboration: "any",
      on_source_error: "unknown",
      escalate_below: 0,
    },
    routes: [{ min_severity: "high", channels: ["file"], dedupe: "fingerprint", throttle_per_hour: 0 }],
    health: { expected_every_seconds: 0, grace_seconds: 900 },
  };
}

/** Normalise whatever the backend returned into a complete spec. */
export function specOf(bot: BotRecord): BotSpec {
  const raw = (bot.spec ?? null) as Partial<BotSpec> | null;
  const base = emptySpec();
  if (!raw) return base;
  return {
    sources: Array.isArray(raw.sources) ? raw.sources : [],
    judge: { ...base.judge, ...(raw.judge ?? {}) },
    routes: Array.isArray(raw.routes) && raw.routes.length ? raw.routes : base.routes,
    health: { ...base.health, ...(raw.health ?? {}) },
  };
}

export function toolIdsOf(cfg: BotConfig): string[] {
  return Array.isArray(cfg.tool_ids) ? cfg.tool_ids : [];
}

const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function buildPreviewFallback(): WorkspaceBootstrapPayload {
  const sources: SourceRecord[] = [
    { id: "cisa_kev", name: "CISA KEV（已知在野利用漏洞目录）", kind: "cisa_kev", tier: "T1", enabled: true, config: {}, cursor: null, initialized_at: null, last_fetch_at: "2026-12-08T09:00:12+08:00", last_ok_at: "2026-12-08T09:00:12+08:00", last_error: null },
    { id: "ghsa", name: "GitHub Security Advisories", kind: "ghsa", tier: "T1", enabled: true, config: {}, cursor: null, initialized_at: null, last_fetch_at: "2026-12-08T09:00:14+08:00", last_ok_at: "2026-12-08T09:00:14+08:00", last_error: null },
    { id: "redhat_cve", name: "Red Hat Security Data", kind: "redhat", tier: "T1", enabled: true, config: {}, cursor: null, initialized_at: null, last_fetch_at: "2026-12-08T09:00:13+08:00", last_ok_at: "2026-12-08T09:00:13+08:00", last_error: null },
    { id: "nvd_cve", name: "NIST NVD CVE 2.0", kind: "nvd", tier: "T1", enabled: true, config: {}, cursor: null, initialized_at: null, last_fetch_at: "2026-12-08T09:00:15+08:00", last_ok_at: null, last_error: "TLS timeout" },
    { id: "avd_external", name: "阿里云 AVD 高危漏洞（外部授权导入）", kind: "external", tier: "T1_5", enabled: false, config: { curated_focus: true }, cursor: null, initialized_at: null, last_fetch_at: null, last_ok_at: null, last_error: null },
  ];
  const sampleDigest: DailyDigest = {
    digest_date: "2026-12-08",
    window_start: "2026-12-07T09:00:00+08:00",
    window_end: "2026-12-08T09:00:00+08:00",
    items: [
      {
        vuln: {
          canonical_key: "cve:CVE-2026-139934",
          cve_id: "CVE-2026-139934",
          aliases: [],
          title: "Microsoft Azure API Management 认证绕过漏洞",
          severity: "CRITICAL",
          cvss_score: 9.8,
          is_kev: true,
          affected_products: ["Azure API Management"],
          disclosed_at: "2026-12-08T03:20:00+08:00",
          disclosed_date_only: false,
          discovered_at: "2026-12-08T09:00:10+08:00",
          is_backfill: false,
          primary_source_id: "cisa_kev",
          primary_url: "https://cisa.gov/known-exploited-vulnerabilities-catalog",
          raw_summary: "Azure API Management 存在未授权访问漏洞。",
          content_hash: "p1",
          sightings: [
            { vuln_key: "cve:CVE-2026-139934", source_id: "cisa_kev", source_name: "CISA KEV", source_tier: "T1", source_item_id: "CVE-2026-139934", url: "https://cisa.gov/known-exploited-vulnerabilities-catalog", title: "Azure APIM Auth Bypass", severity: "CRITICAL", cvss_score: 9.8, disclosed_at: "2026-12-08T03:20:00+08:00", discovered_at: "2026-12-08T09:00:10+08:00" },
          ],
        },
        summary: {
          vuln_key: "cve:CVE-2026-139934",
          summary_zh: "CVE-2026-139934 评级为严重 (CRITICAL)，CVSS 9.8，已确认在野利用。",
          impact: "影响 Microsoft Azure API Management。",
          action_advice: "立即排查暴露实例并应用官方补丁。",
          origin: "rule",
          model: null,
          prompt_version: null,
          receipt_id: null,
          fallback_reason: null,
        },
      },
    ],
    secondary_items: [],
    source_stats: [
      { source_id: "cisa_kev", source_name: "CISA KEV（已知在野利用漏洞目录）", kind: "cisa_kev", tier: "T1", status: "ok", latency_ms: 1420, found_count: 200, high_risk_count: 200, new_count: 1, window_count: 1, exclusive_count: 1, corroborated_count: 0, error: null },
      { source_id: "ghsa", source_name: "GitHub Security Advisories", kind: "ghsa", tier: "T1", status: "ok", latency_ms: 2100, found_count: 60, high_risk_count: 60, new_count: 0, window_count: 0, exclusive_count: 0, corroborated_count: 0, error: null },
    ],
    markdown: "# 高危漏洞雷达\n\n- CVE-2026-139934 (CVSS 9.8)",
    all_sources_failed: false,
    content_hash: "p1",
  };
  const baseCfg: BotConfig = {
    params: { source_ids: ["cisa_kev", "ghsa", "redhat_cve", "nvd_cve"], lookback_hours: 24, all_high: false, include_backfill: false, github_token: "", nvd_api_key: "" },
    avatar: "owl",
    llm_enabled: false,
    llm_base_url: "https://api.deepseek.com/v1",
    llm_api_key: "",
    llm_model: "deepseek-chat",
    llm_timeout_seconds: 45,
    model_connection_id: "",
    prompt_override: "",
    notify_enabled: false,
    notify_channels: ["file"],
    webhook_feishu: "",
    webhook_dingtalk: "",
    webhook_wecom: "",
    webhook_generic: "",
  };
  const bots: BotRecord[] = [
    { id: "vuln_daily_radar", name: "高危漏洞雷达", description: "内置安全能力 Bot：聚合过去 24H 多源高危漏洞与外部 AVD 导入", bot_type: "faro", spec: {
      ...emptySpec(), sources: [{ id: "legacy", adapter: "legacy", target: "vuln_radar", enabled: true,
        every_seconds: 3600, window_seconds: 86400, auth_ref: "", params: baseCfg.params }],
    }, enabled: true, config: baseCfg, created_at: "2026-12-08T09:00:00+08:00", updated_at: "2026-12-08T09:00:00+08:00", last_run_at: "2026-12-08T09:00:16+08:00", last_status: "ok", last_focus_count: 1, last_secondary_count: 0, last_error: null },
  ];
  const schedules: ScheduleRecord[] = [
    { id: "morning_0900", name: "每日 09:00 定时巡检", enabled: true, hour: 9, minute: 0, weekdays: [1, 2, 3, 4, 5, 6, 7], bot_ids: ["vuln_daily_radar"], last_run_date: "2026-12-08", last_run_at: "2026-12-08T09:00:02+08:00", last_status: "ok", next_run_at: "2026-12-09T09:00:00+08:00", created_at: "2026-12-08T09:00:00+08:00", updated_at: "2026-12-08T09:00:00+08:00" },
  ];
  const run1: BotRunRecord = {
    id: 2,
    bot_id: "vuln_daily_radar",
    schedule_id: "morning_0900",
    trigger_type: "schedule",
    started_at: "2026-12-08T09:00:00+08:00",
    finished_at: "2026-12-08T09:00:16+08:00",
    status: "ok",
    digest_date: "2026-12-08",
    window_start: sampleDigest.window_start,
    window_end: sampleDigest.window_end,
    focus_count: 1,
    secondary_count: 0,
    all_sources_failed: false,
    output: { kind: "faro", title: "高危漏洞雷达", summary: "重点高危 1 条 · 次要 0 条", item_count: 1, markdown: sampleDigest.markdown, payload: sampleDigest as unknown as Record<string, unknown> },
    digest: sampleDigest,
    deliveries: [{ channel_id: "file", status: "sent", detail: "data/reports/vuln_daily_radar/2026-12-08.md" }],
    error: null,
  };
  const runPrev: BotRunRecord = {
    ...structuredClone(run1),
    id: 1,
    trigger_type: "manual",
    schedule_id: null,
    started_at: "2026-12-07T18:10:00+08:00",
    finished_at: "2026-12-07T18:10:12+08:00",
    digest_date: "2026-12-07",
  };
  previewRunsByBot = {
    vuln_daily_radar: [run1, runPrev],
  };
  const latest_runs: Record<string, BotRunRecord> = {
    vuln_daily_radar: run1,
  };
  return {
    bots,
    schedules,
    sources,
    tools: [],
    settings: { schedule_enabled: true, schedule_hour: 9, schedule_minute: 0, lookback_hours: 24, all_high: false, llm_enabled: false, llm_base_url: "https://api.deepseek.com/v1", llm_api_key: "", llm_model: "deepseek-chat", llm_timeout_seconds: 45, notify_enabled: false, notify_channels: ["file"], webhook_feishu: "", webhook_dingtalk: "", webhook_wecom: "", webhook_generic: "", webhook_ops: "", egress_proxy_url: "", http_timeout_seconds: 20, allow_private_network: false, github_token: "", nvd_api_key: "", max_runs_per_bot: 30 },
    latest_runs,
    health_findings: [],
    status: { db_path: "preview.db", sources, vulnerabilities_total: 240, high_risk_total: 240, completed_llm_receipts: 0, last_scheduled_run_date: "2026-12-08", recent_deliveries: [] },
    scheduler: { enabled: true, hour: 9, minute: 0, last_run_date: "2026-12-08", next_run_at: computePreviewNextRun(9, 0, [1, 2, 3, 4, 5, 6, 7], true, 1), running_now: false },
    running_bot_ids: [],
    reports_dir: "data/reports",
  };
}

let previewRunsByBot: Record<string, BotRunRecord[]> = {};

function computePreviewNextRun(
  hour: number,
  minute: number,
  weekdays: number[],
  enabled: boolean,
  botCount: number,
): string {
  if (!enabled || botCount === 0) return "";
  const now = new Date();
  const allowed = weekdays.length === 0 ? new Set([1, 2, 3, 4, 5, 6, 7]) : new Set(weekdays);
  for (let offset = 0; offset <= 7; offset++) {
    const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() + offset, hour, minute, 0, 0);
    const jsDay = d.getDay();
    const isoDay = jsDay === 0 ? 7 : jsDay;
    if (!allowed.has(isoDay)) continue;
    if (d.getTime() > now.getTime()) {
      const y = d.getFullYear();
      const m = String(d.getMonth() + 1).padStart(2, "0");
      const day = String(d.getDate()).padStart(2, "0");
      const hh = String(hour).padStart(2, "0");
      const mm = String(minute).padStart(2, "0");
      return `${y}-${m}-${day}T${hh}:${mm}:00+08:00`;
    }
  }
  return "";
}

function syncPreviewBotSummary(store: WorkspaceBootstrapPayload, botId: string) {
  const runs = previewRunsByBot[botId] ?? [];
  const latest = runs[0] ?? null;
  if (latest) {
    store.latest_runs[botId] = latest;
  } else {
    delete store.latest_runs[botId];
  }
  const b = store.bots.find((x) => x.id === botId);
  if (b) {
    b.last_run_at = latest?.finished_at ?? null;
    b.last_status = latest?.status ?? null;
    b.last_focus_count = latest?.focus_count ?? 0;
    b.last_secondary_count = latest?.secondary_count ?? 0;
    b.last_error = latest?.error ?? null;
  }
}

let previewStore: WorkspaceBootstrapPayload | null = null;
const getPreviewStore = () => {
  if (!previewStore) previewStore = buildPreviewFallback();
  return previewStore;
};

export const api = {
  bootstrap: async (): Promise<WorkspaceBootstrapPayload> => {
    if (!isTauriRuntime()) return structuredClone(getPreviewStore());
    return invoke<WorkspaceBootstrapPayload>("bootstrap_workspace");
  },
  createBot: async (params: {
    id: string;
    name: string;
    description: string;
    botType: string;
    enabled: boolean;
    config: BotConfig;
    spec?: BotSpec | null;
  }): Promise<BotMutatedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      const id = params.id || `bot_${Date.now().toString(36)}`;
      const bot: BotRecord = {
        id,
        name: params.name,
        description: params.description,
        bot_type: params.botType,
        enabled: params.enabled,
        config: params.config,
        spec: params.spec ?? null,
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
        last_run_at: null,
        last_status: null,
        last_focus_count: 0,
        last_secondary_count: 0,
        last_error: null,
      };
      store.bots.push(bot);
      return { bot: structuredClone(bot), bots: structuredClone(store.bots) };
    }
    return invoke<BotMutatedPayload>("create_bot", {
      id: params.id,
      name: params.name,
      description: params.description,
      botType: params.botType,
      enabled: params.enabled,
      config: params.config,
      spec: params.spec ?? null,
    });
  },
  updateBot: async (params: {
    id: string;
    name: string;
    description: string;
    botType: string;
    enabled: boolean;
    config: BotConfig;
    spec?: BotSpec | null;
  }): Promise<BotMutatedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      const idx = store.bots.findIndex((b) => b.id === params.id);
      if (idx >= 0) {
        store.bots[idx] = { ...store.bots[idx], name: params.name, description: params.description, bot_type: params.botType, enabled: params.enabled, config: params.config, spec: params.spec ?? store.bots[idx].spec ?? null };
      }
      return { bot: structuredClone(store.bots[idx]), bots: structuredClone(store.bots) };
    }
    return invoke<BotMutatedPayload>("update_bot", {
      id: params.id,
      name: params.name,
      description: params.description,
      botType: params.botType,
      enabled: params.enabled,
      config: params.config,
      spec: params.spec ?? null,
    });
  },
  deleteBot: async (botId: string): Promise<BotDeletedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      store.bots = store.bots.filter((b) => b.id !== botId);
      store.schedules.forEach((s) => { s.bot_ids = s.bot_ids.filter((id) => id !== botId); });
      return { bots: structuredClone(store.bots), schedules: structuredClone(store.schedules) };
    }
    return invoke<BotDeletedPayload>("delete_bot", { botId });
  },
  runBotNow: async (params: {
    botId: string;
    hours?: number | null;
    allHigh?: boolean | null;
    dryRun?: boolean;
  }): Promise<RunBotPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      let existing = store.latest_runs[params.botId];
      if (!existing) {
        const bot = store.bots.find((entry) => entry.id === params.botId);
        if (!bot) throw new Error("找不到 Bot");
        const time = new Date().toISOString();
        const text = "运行结果预览。实际输出由桌面应用在本机执行后生成。";
        const cli = bot.bot_type === "cli_task";
        existing = {
          id: Date.now(), bot_id: bot.id, schedule_id: null, trigger_type: "manual",
          started_at: time, finished_at: time, status: "ok", digest_date: time.slice(0, 10),
          window_start: time, window_end: time, focus_count: 0, secondary_count: 0,
          all_sources_failed: false, digest: null, error: null, deliveries: [],
          output: {
            kind: "observation", title: bot.name, summary: "运行预览", item_count: 0,
            markdown: text, payload: {observations: [{
              subject: bot.name, source_id: "preview", kind: cli ? "cli" : "agent_text",
              payload: cli ? {stdout: text, exit_code: 0, duration_ms: 0} : {text},
            }]},
          },
        };
        previewRunsByBot[bot.id] = [existing];
        syncPreviewBotSummary(store, bot.id);
      }
      return {
        run: structuredClone(existing),
        bots: structuredClone(store.bots),
        status: structuredClone(store.status),
        scheduler: structuredClone(store.scheduler),
      };
    }
    return invoke<RunBotPayload>("run_bot_now", {
      botId: params.botId,
      hours: params.hours ?? null,
      allHigh: params.allHigh ?? null,
      dryRun: params.dryRun ?? false,
    });
  },
  stopBotRun: async (botId: string): Promise<boolean> => {
    if (!isTauriRuntime()) return false;
    return invoke<boolean>("stop_bot_run", { botId });
  },
  getBotRuns: async (botId: string, limit = 20): Promise<BotRunRecord[]> => {
    if (!isTauriRuntime()) {
      getPreviewStore();
      return structuredClone((previewRunsByBot[botId] ?? []).slice(0, limit));
    }
    return invoke<BotRunRecord[]>("get_bot_runs", { botId, limit });
  },
  getBotMemory: async (botId: string): Promise<BotMemoryRecord | null> => {
    if (!isTauriRuntime()) return null;
    return invoke<BotMemoryRecord | null>("get_bot_memory", { botId });
  },
  clearBotMemory: async (botId: string): Promise<boolean> => {
    if (!isTauriRuntime()) return false;
    return invoke<boolean>("clear_bot_memory", { botId });
  },
  ptySpawn: async (params: {
    sessionId: string;
    botId: string;
    runId: number;
    cliId: string;
    model: string;
    cols: number;
    rows: number;
  }): Promise<PtySpawnPayload> => {
    if (!isTauriRuntime()) {
      return {
        session_id: "preview-pty",
        cli_id: params.cliId,
        cli_name: params.cliId,
        work_dir: "data/runs/explore",
        resumed: false,
      };
    }
    return invoke<PtySpawnPayload>("pty_spawn", params);
  },
  ptyWrite: async (sessionId: string, data: string): Promise<void> => {
    if (!isTauriRuntime()) return;
    return invoke("pty_write", { sessionId, data });
  },
  ptyResize: async (sessionId: string, cols: number, rows: number): Promise<void> => {
    if (!isTauriRuntime()) return;
    return invoke("pty_resize", { sessionId, cols, rows });
  },
  ptyClose: async (sessionId: string): Promise<void> => {
    if (!isTauriRuntime()) return;
    return invoke("pty_close", { sessionId });
  },
  deleteBotRun: async (botId: string, runId: number): Promise<BotRunsMutatedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      previewRunsByBot[botId] = (previewRunsByBot[botId] ?? []).filter((r) => r.id !== runId);
      syncPreviewBotSummary(store, botId);
      const runs = structuredClone(previewRunsByBot[botId]);
      return { runs, latest_run: runs[0] ?? null, bots: structuredClone(store.bots) };
    }
    return invoke<BotRunsMutatedPayload>("delete_bot_run", { botId, runId });
  },
  clearBotRuns: async (botId: string): Promise<BotRunsMutatedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      previewRunsByBot[botId] = [];
      syncPreviewBotSummary(store, botId);
      return { runs: [], latest_run: null, bots: structuredClone(store.bots) };
    }
    return invoke<BotRunsMutatedPayload>("clear_bot_runs", { botId });
  },
  previewBotWindow: async (params: {
    botId: string;
    date: string | null;
    hours: number | null;
    allHigh: boolean | null;
  }): Promise<DailyDigest> => {
    if (!isTauriRuntime()) {
      const r = getPreviewStore().latest_runs[params.botId] ?? Object.values(getPreviewStore().latest_runs)[0];
      return structuredClone(r.digest!);
    }
    return invoke<DailyDigest>("preview_bot_window", {
      botId: params.botId,
      date: params.date,
      hours: params.hours,
      allHigh: params.allHigh,
    });
  },
  upsertSchedule: async (params: {
    id: string;
    name: string;
    enabled: boolean;
    hour: number;
    minute: number;
    weekdays: number[];
    botIds: string[];
  }): Promise<ScheduleRecord[]> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      const id = params.id || `sched_${Date.now().toString(36)}`;
      const idx = store.schedules.findIndex((s) => s.id === id);
      const next: ScheduleRecord = {
        id,
        name: params.name,
        enabled: params.enabled,
        hour: params.hour,
        minute: params.minute,
        weekdays: params.weekdays,
        bot_ids: params.botIds,
        last_run_date: null,
        last_run_at: idx >= 0 ? store.schedules[idx].last_run_at : null,
        last_status: idx >= 0 ? store.schedules[idx].last_status : null,
        next_run_at: computePreviewNextRun(params.hour, params.minute, params.weekdays, params.enabled, params.botIds.length),
        created_at: idx >= 0 ? store.schedules[idx].created_at : new Date().toISOString(),
        updated_at: new Date().toISOString(),
      };
      if (idx >= 0) store.schedules[idx] = next;
      else store.schedules.push(next);
      return structuredClone(store.schedules);
    }
    return invoke<ScheduleRecord[]>("upsert_schedule", {
      id: params.id,
      name: params.name,
      enabled: params.enabled,
      hour: params.hour,
      minute: params.minute,
      weekdays: params.weekdays,
      botIds: params.botIds,
    });
  },
  toggleSchedule: async (scheduleId: string, enabled: boolean): Promise<ScheduleRecord[]> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      const s = store.schedules.find((x) => x.id === scheduleId);
      if (s) {
        s.enabled = enabled;
        s.next_run_at = computePreviewNextRun(s.hour, s.minute, s.weekdays, enabled, s.bot_ids.length);
      }
      return structuredClone(store.schedules);
    }
    return invoke<ScheduleRecord[]>("toggle_schedule", { scheduleId, enabled });
  },
  deleteSchedule: async (scheduleId: string): Promise<ScheduleRecord[]> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      store.schedules = store.schedules.filter((s) => s.id !== scheduleId);
      return structuredClone(store.schedules);
    }
    return invoke<ScheduleRecord[]>("delete_schedule", { scheduleId });
  },
  executeScheduleNow: async (scheduleId: string): Promise<RunSchedulePayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      return {
        runs: Object.values(store.latest_runs),
        bots: structuredClone(store.bots),
        schedules: structuredClone(store.schedules),
        status: structuredClone(store.status),
        scheduler: structuredClone(store.scheduler),
      };
    }
    return invoke<RunSchedulePayload>("execute_schedule_now", { scheduleId });
  },
  toggleSource: async (sourceId: string, enabled: boolean): Promise<SourceRecord[]> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      const s = store.sources.find((x) => x.id === sourceId);
      if (s) s.enabled = enabled;
      return structuredClone(store.sources);
    }
    return invoke<SourceRecord[]>("toggle_source", { sourceId, enabled });
  },
  addCustomSource: async (params: {
    id: string;
    name: string;
    kind: string;
    tier: string;
    configJson: string;
  }): Promise<SourceRecord[]> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      store.sources.push({ id: params.id, name: params.name, kind: params.kind, tier: params.tier, enabled: true, config: JSON.parse(params.configJson || "{}"), cursor: null, initialized_at: null, last_fetch_at: null, last_ok_at: null, last_error: null });
      return structuredClone(store.sources);
    }
    return invoke<SourceRecord[]>("add_custom_source", params);
  },
  ingestExternalJson: async (sourceId: string, rawJson: string): Promise<IngestPayload> => {
    if (!isTauriRuntime()) {
      return { high_count: 1, new_count: 1, status: structuredClone(getPreviewStore().status) };
    }
    return invoke<IngestPayload>("ingest_external_json", { sourceId, rawJson });
  },
  saveSettings: async (settings: AppSettings): Promise<SettingsSavedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      store.settings = settings;
      if (settings.max_runs_per_bot > 0) {
        for (const bid of Object.keys(previewRunsByBot)) {
          previewRunsByBot[bid] = (previewRunsByBot[bid] ?? []).slice(0, settings.max_runs_per_bot);
          syncPreviewBotSummary(store, bid);
        }
      }
      return { settings: structuredClone(settings), scheduler: structuredClone(store.scheduler) };
    }
    return invoke<SettingsSavedPayload>("save_settings", { settings });
  },
  openReportsFolder: async (): Promise<string> => {
    if (!isTauriRuntime()) return "data/reports";
    return invoke<string>("open_reports_folder");
  },
  listTools: async (): Promise<ToolRecord[]> => {
    if (!isTauriRuntime()) return structuredClone(getPreviewStore().tools);
    return invoke<ToolRecord[]>("list_tools");
  },
  /** 本机装了哪些 Agent CLI，以及各自能报出来的模型。 */
  detectAgentClis: async (): Promise<DetectedAgentCli[]> => {
    if (!isTauriRuntime()) {
      return [
        {
          id: "claude",
          name: "Claude Code",
          command: "/usr/local/bin/claude",
          version: "2.1.337 (Claude Code)",
          models: [
            { id: "default", label: "Default (recommended)", description: "" },
            { id: "opus", label: "Opus", description: "Best for everyday, complex tasks" },
            { id: "sonnet", label: "Sonnet", description: "" },
            { id: "haiku", label: "Haiku", description: "" },
          ],
          note: "支持直接读取模型列表",
          runnable: true,
        },
        {
          id: "codex",
          name: "Codex",
          command: "/usr/local/bin/codex",
          version: "",
          models: [
            { id: "gpt-preview", label: "GPT 预览模型", description: "" },
          ],
          note: "",
          runnable: true,
        },
      ];
    }
    return invoke<DetectedAgentCli[]>("detect_agent_clis");
  },
  upsertTool: async (tool: ToolRecord): Promise<ToolRecord[]> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      const idx = store.tools.findIndex((t) => t.id === tool.id);
      if (idx >= 0) store.tools[idx] = { ...store.tools[idx], ...tool };
      else store.tools.push(tool);
      return structuredClone(store.tools);
    }
    return invoke<ToolRecord[]>("upsert_tool", { tool });
  },
  deleteTool: async (toolId: string): Promise<ToolDeletedPayload> => {
    if (!isTauriRuntime()) {
      const store = getPreviewStore();
      store.tools = store.tools.filter((t) => t.id !== toolId);
      store.bots.forEach((b) => {
        b.config.tool_ids = (b.config.tool_ids ?? []).filter((id) => id !== toolId);
      });
      return { tools: structuredClone(store.tools), bots: structuredClone(store.bots) };
    }
    return invoke<ToolDeletedPayload>("delete_tool", { toolId });
  },
  testTool: async (toolId: string, args: string[] = []): Promise<ToolInvocation> => {
    if (!isTauriRuntime()) {
      return {
        tool_id: toolId,
        tool_name: toolId,
        kind: "cli",
        status: "ok",
        exit_code: 0,
        duration_ms: 12,
        stdout: "(预览模式不会真实执行命令)",
        stderr: "",
        truncated: false,
        error: null,
        parsed_json: null,
      };
    }
    return invoke<ToolInvocation>("test_tool", { toolId, args });
  },
  onSchedulerEvent: async (cb: (payload: {
    event: string;
    error: string | null;
    health_findings: Finding[] | null;
    status: string | null;
  }) => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<Parameters<typeof cb>[0]>("scheduler-event", (ev) => cb(ev.payload));
  },
  onTrayRunNow: async (cb: () => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen("tray-run-now", () => cb());
  },
  onBotRunProgress: async (cb: (ev: BotRunProgressEvent) => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<BotRunProgressEvent>("bot-run-progress", (ev) => cb(ev.payload));
  },
  onBotChainEvent: async (cb: (ev: ChainEvent) => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<ChainEvent>("bot-chain-event", (ev) => cb(ev.payload));
  },
  onPtyOutput: async (cb: (ev: PtyOutputEvent) => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<PtyOutputEvent>("pty-output", (ev) => cb(ev.payload));
  },
  onPtyExit: async (cb: (ev: PtyExitEvent) => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<PtyExitEvent>("pty-exit", (ev) => cb(ev.payload));
  },
};
