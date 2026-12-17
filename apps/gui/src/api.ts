import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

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
  bots_total: number;
  runs_total: number;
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

/** Mirrors `faro_core::config::DeliveryTarget`. */
export interface DeliveryTarget {
  id: string;
  name: string;
  /** "feishu" | "dingtalk" | "wecom" | "generic" */
  channel: string;
  url: string;
  app_id?: string;
  app_secret?: string;
  target_kind?: string;
  target?: string;
  enabled: boolean;
}

/** Mirrors `faro_core::config::AgentRuntime`. */
export interface AgentRuntime {
  id: string;
  name: string;
  cli_id: string;
  command: string;
  model: string;
  env?: Record<string, string>;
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
  delivery_targets?: DeliveryTarget[];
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
  execution?: {cwd:string;output_dir:string;env:Record<string,string>;timeout:number;retries:number};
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
  deliveries: DeliveryResult[];
  error: string | null;
  parent_run_id?: number | null;
  parent_bot_id?: string | null;
  root_run_id?: number | null;
  chain_depth?: number;
}

export type RunEntry = Pick<BotRunRecord, "id" | "bot_id" | "status" | "finished_at" | "trigger_type" | "focus_count"> &
  { summary: string; read: boolean; starred: boolean; task_version?:string|null };
const previewMarks = new Map<number, Partial<RunEntry>>();

export interface ScheduleRecord {
  recurrence?: string;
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
  settings: AppSettings;
  latest_runs: Record<string, BotRunRecord>;
  status: StatusSummary;
  scheduler: SchedulerState;
  running_bot_ids: string[];
  reports_dir: string;
}

export interface LearningStat {
  bot_id:string; bot_name:string; bot_type:string;
  runs:number; successful_runs:number; active_days:number; average_seconds:number|null;
  version:string; matched:number; matched_ok:number; matched_days:number;
}

export interface SkillDraft {
  name:string; description:string; body:string; bot_id:string; task_version:string; runs:number[];
}

export interface LearnedSkill {
  draft:SkillDraft; number:number; path:string; verified:string[]; recognized:string[];
  targets:{id:string;path:string;status:"absent"|"linked"|"conflict"}[];
}
export interface SaveLearnedCliRequest {
  name: string;
  title: string;
  description: string;
  interpreter: string;
  script: string;
  working_dir: string;
  source_bot_id: string;
  create_bot: boolean;
  register_tool: boolean;
  export_file: boolean;
}
export interface SaveLearnedCliPayload {
  script_path: string | null;
  tool: ToolRecord | null;
  bot: BotRecord | null;
  bots: BotRecord[];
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

export interface SettingsSavedPayload {
  settings: AppSettings;
  scheduler: SchedulerState;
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
  predicates: Predicate[];
  on_source_error: string;
}

export interface RouteSpec {
  min_severity: Severity;
  channels: string[];
  dedupe: string;
  mode?: "alerts" | "always";
  throttle_per_hour: number;
}

export interface BotSpec {
  sources: SourceSpec[];
  judge: JudgeSpec;
  routes: RouteSpec[];
}

export interface AdapterMetricDef {
  key: string;
  label: string;
}

export const ADAPTER_METRICS: Record<string, AdapterMetricDef[]> = {
  "http-probe": [
    { key: "failed", label: "请求失败 (0/1)" },
    { key: "status_code", label: "HTTP 状态码" },
    { key: "latency_ms", label: "响应耗时 (ms)" },
  ],
  cli: [
    { key: "failed", label: "命令失败 (0/1)" },
    { key: "exit_code", label: "退出码" },
    { key: "duration_ms", label: "执行耗时 (ms)" },
  ],
  "bot-findings": [
    { key: "severity_rank", label: "上游严重级别 (0~4)" },
    { key: "confidence", label: "置信度 (0~1)" },
  ],
};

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
  { id: "cli", label: "CLI 脚本 / 工具", hint: "执行本地命令、可执行脚本或已注册 CLI 工具" },
  { id: "agent", label: "Agent", hint: "交由 Agent 运行时调研" },
  { id: "bot-findings", label: "上游 Bot", hint: "读取另一个 Bot 的结论" },
  { id: "test", label: "自检源", hint: "固定样本，用于验证规则" },
];

export function emptySpec(): BotSpec {
  return {
    sources: [],
    judge: {
      predicates: [],
      on_source_error: "unknown",
    },
    routes: [{ min_severity: "high", channels: ["file"], dedupe: "fingerprint", mode: "alerts", throttle_per_hour: 0 }],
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
    routes: Array.isArray(raw.routes) && raw.routes.length
      ? raw.routes.map((r) => ({
          ...base.routes[0],
          ...r,
          mode: r.mode === "always" ? ("always" as const) : ("alerts" as const),
        }))
      : base.routes,
  };
}

export function toolIdsOf(cfg: BotConfig): string[] {
  return Array.isArray(cfg.tool_ids) ? cfg.tool_ids : [];
}

const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function buildPreviewFallback(): WorkspaceBootstrapPayload {
  return {
    bots: [], schedules: [],
    settings: { schedule_enabled: true, schedule_hour: 9, schedule_minute: 0, lookback_hours: 24, all_high: false, llm_enabled: false, llm_base_url: "https://api.deepseek.com/v1", llm_api_key: "", llm_model: "deepseek-chat", llm_timeout_seconds: 45, delivery_targets: [], notify_enabled: false, notify_channels: ["file"], webhook_feishu: "", webhook_dingtalk: "", webhook_wecom: "", webhook_generic: "", webhook_ops: "", egress_proxy_url: "", http_timeout_seconds: 20, allow_private_network: false, github_token: "", nvd_api_key: "", max_runs_per_bot: 30 },
    latest_runs: {},
    status: { db_path: "preview.db", bots_total: 0, runs_total: 0, last_scheduled_run_date: null, recent_deliveries: [] },
    scheduler: { enabled: false, hour: 9, minute: 0, last_run_date: null, next_run_at: "", running_now: false },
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
  if (!enabled || botCount === 0 || weekdays.length === 0) return "";
  const now = new Date();
  const allowed = new Set(weekdays);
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
      delete previewRunsByBot[botId];
      delete store.latest_runs[botId];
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
      let existing: BotRunRecord;
      {
        const bot = store.bots.find((entry) => entry.id === params.botId);
        if (!bot) throw new Error("找不到 Bot");
        const time = new Date().toISOString();
        const text = "运行结果预览。实际输出由桌面应用在本机执行后生成。";
        const cli = bot.bot_type === "cli_task";
        existing = {
          id: Date.now(), bot_id: bot.id, schedule_id: null, trigger_type: "manual",
          started_at: time, finished_at: time, status: "ok", digest_date: time.slice(0, 10),
          window_start: time, window_end: time, focus_count: 0, secondary_count: 0,
          all_sources_failed: false, error: null, deliveries: [],
          output: {
            kind: "observation", title: bot.name, summary: "运行预览", item_count: 0,
            markdown: text, payload: {observations: [{
              subject: bot.name, source_id: "preview", kind: cli ? "cli" : "agent_text",
              payload: cli ? {stdout: text, exit_code: 0, duration_ms: 0} : {text},
            }]},
          },
        };
        previewRunsByBot[bot.id] = [existing,...(previewRunsByBot[bot.id]??[])];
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
  runIndex: async (query = ""): Promise<RunEntry[]> => {
    if (isTauriRuntime()) return invoke("run_index", { query });
    return Object.values(previewRunsByBot).flat().filter(run => JSON.stringify(run).toLowerCase().includes(query.toLowerCase()))
      .sort((a,b) => b.id - a.id).map(run => ({
        ...run, summary: run.error || run.output.summary, read: false, starred: false, ...previewMarks.get(run.id),
      }));
  },
  learningStats: async (): Promise<LearningStat[]> => {
    if (isTauriRuntime()) return invoke<LearningStat[]>("learning_stats");
    const store = getPreviewStore();
    return store.bots.map((bot) => {
      const runs = (previewRunsByBot[bot.id] ?? []).filter(r=>Date.now()-Date.parse(r.finished_at)<30*86400000);
      return {
        bot_id:bot.id,bot_name:bot.name,bot_type:bot.bot_type,
        runs:runs.length,successful_runs:runs.filter(r=>r.status==="ok").length,
        active_days:new Set(runs.map(r=>r.finished_at.slice(0,10))).size,average_seconds:null,
        version:"preview",matched:0,matched_ok:0,matched_days:0,
      };
    });
  },
  learningEvidence: async(botId:string,version:string,ids:number[]):Promise<string>=>{
    if(!isTauriRuntime()) throw Error("请在桌面端提炼 Skill");
    return invoke("learning_evidence",{botId,version,ids});
  },
  saveLearnedCli: async (req: SaveLearnedCliRequest): Promise<SaveLearnedCliPayload> => {
    if (!isTauriRuntime()) throw Error("请在桌面端保存 CLI 脚本");
    return invoke<SaveLearnedCliPayload>("save_learned_cli", { req });
  },
  skills: async(action:Record<string,unknown>={op:"list"}):Promise<[LearnedSkill[],string[]]>=>{
    if(!isTauriRuntime() && action.op==="list")return [[],[]];
    return invoke("skill_action",{action});
  },
  revision: (name:string,number:number):Promise<SkillDraft>=>invoke("skill_action",{action:{op:"history",name,number}}),
  readRun: async (botId: string, runId: number): Promise<BotRunRecord> => {
    if (isTauriRuntime()) return invoke("read_run", { botId, runId });
    const run = previewRunsByBot[botId]?.find(r => r.id === runId);
    if (!run) throw Error("该记录已被删除或清理");
    return structuredClone(run);
  },
  markRun: async (botId: string, runId: number, patch: {read?: boolean; starred?: boolean}): Promise<void> => {
    if (isTauriRuntime()) return invoke("mark_run", { botId, runId, ...patch });
    previewMarks.set(runId, {...previewMarks.get(runId), ...patch});
  },
  consult: async (cliId: string, model: string, comparison?: string): Promise<string> => {
    if (!isTauriRuntime()) throw Error("请在桌面应用中使用本机 CLI");
    return invoke("consult_model", {cliId, model, comparison});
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
    runtimeId?: string;
    question?: string;
    sessionId: string;
    botId: string;
    runId: number;
    cliId: string;
    model: string;
    cols: number;
    rows: number;
  }, receive: (bytes: ArrayBuffer) => void): Promise<PtySpawnPayload> => {
    if (!isTauriRuntime()) {
      return {
        session_id: "preview-pty",
        cli_id: params.cliId,
        cli_name: params.cliId,
        work_dir: "data/runs/explore",
        resumed: false,
      };
    }
    return invoke<PtySpawnPayload>("pty_spawn", { ...params, output: new Channel<ArrayBuffer>(receive) });
  },
  ptyParsed: (sessionId: string): Promise<void> => {
    if (!isTauriRuntime()) return Promise.resolve();
    return invoke<void>("pty_parsed", { sessionId });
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
  upsertSchedule: async (params: {
    recurrence?: string;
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
        recurrence: params.recurrence,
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
      recurrence: params.recurrence ?? "",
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
  openScriptsFolder: async (): Promise<string> => {
    if (!isTauriRuntime()) return "data/scripts";
    return invoke<string>("open_scripts_folder");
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
  onSchedulerEvent: async (cb: (payload: {
    event: string;
    error: string | null;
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
  onWindowVisibility: async (cb: (visible: boolean) => void): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<boolean>("window-visibility", (ev) => cb(Boolean(ev.payload)));
  },
};
