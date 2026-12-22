use serde::{Deserialize, Serialize};
use serde_json::Value;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryResult {
    pub channel_id: String,
    pub status: String, // "sent" | "skipped_duplicate" | "disabled" | "preview" | "failed"
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusSummary {
    pub db_path: String,
    pub bots_total: i64,
    pub runs_total: i64,
    pub last_scheduled_run_date: Option<String>,
    pub recent_deliveries: Vec<DeliveryRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryRow {
    pub digest_date: String,
    pub channel_id: String,
    pub status: String,
    pub sent_at: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerState {
    pub enabled: bool,
    pub hour: u32,
    pub minute: u32,
    pub last_run_date: Option<String>,
    pub next_run_at: String,
    pub running_now: bool,
}

// ============================================================================
// Tool registry (CLI / MCP / Skill) — shared, defined once, referenced by many Bots
// ============================================================================

/// A single step inside a `cli_task` Bot: run one registered Tool with its own args.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CliTaskStep {
    /// Which registered Tool to invoke (`tools.id`).
    pub tool_id: String,
    /// Extra args appended after the Tool's own `args_template`.
    pub args: Vec<String>,
    /// Optional override; empty inherits the Tool's timeout.
    pub timeout_seconds: Option<u64>,
    /// Treat a non-zero exit code as success (e.g. `grep` returning 1 for "no match").
    pub accept_nonzero: bool,
}

/// `cli_task`: deterministic execution of registered CLI Tools. No agent, no LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CliTaskParams {
    pub steps: Vec<CliTaskStep>,
    /// Cap on stdout/stderr retained per step, in characters.
    pub max_output_chars: usize,
    /// When true a failing step aborts the remaining steps.
    pub stop_on_failure: bool,
}

impl Default for CliTaskParams {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            max_output_chars: 20000,
            stop_on_failure: true,
        }
    }
}

/// `agent_task`: the only Bot kind that actually runs an agent runtime.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentTaskParams {
    pub instruction: String,
    pub bridge_command: String,
    pub bridge_script: String,
    pub timeout_seconds: u64,
    pub max_turns: u32,
}

/// A globally registered, reusable capability a Bot can invoke.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolRecord {
    pub id: String,
    pub name: String,
    /// "cli" | "mcp" | "skill"
    pub kind: String,
    pub description: String,
    pub enabled: bool,
    /// cli: executable path. mcp: server command. skill: directory containing SKILL.md.
    pub command: String,
    /// cli: leading args (before per-step args). mcp: server args.
    pub args_template: Vec<String>,
    /// Working directory; empty = the Bot's run directory.
    pub working_dir: String,
    /// Extra env vars passed to the child process.
    pub env: Vec<(String, String)>,
    pub timeout_seconds: u64,
    /// Safety valve: must be explicitly `"true"` to allow the command to be executed.
    pub allow_exec: bool,
    /// When true only a single Bot may bind this Tool, so edits/deletion cannot
    /// affect any other Bot. Non-exclusive Tools stay shared across Bots.
    pub exclusive: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl Default for ToolRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: "cli".to_string(),
            description: String::new(),
            enabled: true,
            command: String::new(),
            args_template: Vec::new(),
            working_dir: String::new(),
            env: Vec::new(),
            timeout_seconds: 120,
            allow_exec: false,
            exclusive: false,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BotConfig {
    pub execution: crate::execution::Execution,
    /// Type-specific configuration owned by each Bot capability (`CliTaskParams`, `AgentTaskParams`).
    pub params: Value,

    /// Optional legacy fields kept for seamless backward deserialization.
    #[serde(skip_serializing)]
    pub source_ids: Vec<String>,
    #[serde(skip_serializing)]
    pub lookback_hours: i64,
    #[serde(skip_serializing)]
    pub all_high: bool,
    #[serde(skip_serializing)]
    pub include_backfill: bool,

    /// Built-in avatar ID chosen by the user (empty uses the default avatar).
    #[serde(default)]
    pub avatar: String,

    /// Tools bound to this Bot (`tools.id` values). Referenced, never duplicated.
    #[serde(default)]
    pub tool_ids: Vec<String>,

    pub llm_enabled: bool,
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    pub llm_timeout_seconds: u64,
    /// 引用系统设置里的一条模型连接。留空表示跟随系统默认连接。
    /// `llm_base_url` / `llm_model` / `llm_api_key` 保留只为兼容旧数据，
    /// 新界面不再写入它们。
    pub model_connection_id: String,
    /// 兼容之前保存的全局运行时引用。
    pub agent_runtime_id: String,
    /// Bot 直接保存的本机 CLI 和模型。缺省时沿用全局运行时。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_runtime: Option<crate::config::ResolvedAgentRuntime>,
    /// Older Agent Bots can still read their pre-existing shared runtime.
    pub inherit_agent_runtime: bool,

    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,
    pub webhook_feishu: String,
    pub webhook_dingtalk: String,
    pub webhook_wecom: String,
    pub webhook_generic: String,

    /// Agent 跨次记忆：注入上次记忆基线并维护滚动摘要。
    #[serde(default = "default_true")]
    pub memory_enabled: bool,
    /// 当 Agent 判断本次无新增变化时，静默跳过外部通知推送。
    #[serde(default = "default_true")]
    pub quiet_when_unchanged: bool,
    /// 可选的上游联动触发规则：上游 Bot 跑完且满足条件时自动触发本 Bot。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain_trigger: Option<ChainTrigger>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ChainTrigger {
    pub enabled: bool,
    pub upstream_bot_id: String,
    /// "on_attention" | "on_success" | "on_findings" | "on_failure" | "always"
    pub when: String,
}

impl Default for ChainTrigger {
    fn default() -> Self {
        Self {
            enabled: false,
            upstream_bot_id: String::new(),
            when: "on_attention".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BotMemoryRecord {
    pub bot_id: String,
    pub summary_md: String,
    pub incidents_json: String,
    pub last_delta: String,
    pub last_run_id: Option<i64>,
    pub updated_at: String,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            execution: Default::default(),
            params: Value::Object(Default::default()),
            source_ids: Vec::new(),
            lookback_hours: 24,
            all_high: false,
            include_backfill: false,
            avatar: String::new(),
            tool_ids: Vec::new(),

            llm_enabled: false,
            llm_base_url: "https://api.deepseek.com/v1".to_string(),
            llm_api_key: String::new(),
            llm_model: "deepseek-chat".to_string(),
            llm_timeout_seconds: 45,
            model_connection_id: String::new(),
            agent_runtime_id: String::new(),
            agent_runtime: None,
            inherit_agent_runtime: true,

            notify_enabled: false,
            notify_channels: vec!["file".to_string()],
            webhook_feishu: String::new(),
            webhook_dingtalk: String::new(),
            webhook_wecom: String::new(),
            webhook_generic: String::new(),
            memory_enabled: true,
            quiet_when_unchanged: true,
            chain_trigger: None,
        }
    }
}

impl BotConfig {
    pub fn cli_task_params(&self) -> CliTaskParams {
        serde_json::from_value(self.params.clone()).unwrap_or_default()
    }

    pub fn agent_task_params(&self) -> AgentTaskParams {
        serde_json::from_value(self.params.clone()).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRunOutput {
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub item_count: usize,
    pub markdown: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Legacy marker kept only so old rows can be migrated. **Nothing
    /// dispatches on this any more** — see `spec`.
    pub bot_type: String,
    pub enabled: bool,
    pub config: BotConfig,
    /// The unified Bot definition. `None` means the row predates the
    /// unification and must be migrated via `BotSpec::from_legacy`.
    pub spec: Option<BotSpec>,
    pub created_at: String,
    pub updated_at: String,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>, // "ok" | "partial" | "failed"
    pub last_focus_count: i64,
    pub last_secondary_count: i64,
    pub last_error: Option<String>,
}

impl BotRecord {
    /// The spec to execute. Falls back to a derived spec for un-migrated rows,
    /// so a half-migrated database still runs.
    pub fn effective_spec(&self) -> BotSpec {
        self.spec.clone().unwrap_or_else(|| {
            let mut spec = BotSpec::from_legacy(&self.bot_type, &self.config.params);
            for route in &mut spec.routes {
                if !self.config.notify_channels.is_empty() {
                    route.channels = self.config.notify_channels.clone();
                }
            }
            spec
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRunRecord {
    pub id: i64,
    pub bot_id: String,
    pub schedule_id: Option<String>,
    pub trigger_type: String, // "manual" | "schedule" | "tray" | "cli"
    pub started_at: String,
    pub finished_at: String,
    pub status: String, // "ok" | "partial" | "failed"
    pub digest_date: String,
    pub window_start: String,
    pub window_end: String,
    pub focus_count: usize,
    pub secondary_count: usize,
    pub all_sources_failed: bool,
    pub output: BotRunOutput,
    pub deliveries: Vec<DeliveryResult>,
    pub error: Option<String>,
    #[serde(default)]
    pub parent_run_id: Option<i64>,
    #[serde(default)]
    pub parent_bot_id: Option<String>,
    #[serde(default)]
    pub root_run_id: Option<i64>,
    #[serde(default)]
    pub chain_depth: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleRecord {
    #[serde(default)]
    pub recurrence: String,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub hour: u32,
    pub minute: u32,
    pub weekdays: Vec<u8>, // 1=Mon .. 7=Sun
    pub bot_ids: Vec<String>,
    pub last_run_date: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub next_run_at: String,
    pub created_at: String,
    pub updated_at: String,
}

// ============================================================================
// Unified Bot model
//
// A Bot is NOT a type. It is one shape for every vertical:
//
//     sources[]  →  judge  →  routes[]
//          ↑ observe        ↑ judge     ↑ notify
//     health: 自己不跑也是故障
//
// The only thing that varies per vertical is an **Adapter** (how to fetch),
// never the Bot itself. There is no `Match bot.bot_type`.
// ============================================================================

/// Four-level scale shared by every vertical. Ordered so thresholds compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
            Severity::Critical => "critical",
        }
    }

    pub fn parse(raw: &str) -> Severity {
        match raw.trim().to_ascii_lowercase().as_str() {
            "critical" | "crit" | "严重" => Severity::Critical,
            "high" | "高危" => Severity::High,
            "medium" | "moderate" | "中危" => Severity::Medium,
            "low" | "低危" => Severity::Low,
            _ => Severity::Info,
        }
    }
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where a verdict came from. This is what makes the system auditable:
/// a `Rule` verdict is reproducible, an `Agent` verdict is not, and the UI
/// must never present them as equivalent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provenance {
    Rule,
    Agent,
    Human,
}

impl Provenance {
    pub fn as_str(&self) -> &'static str {
        match self {
            Provenance::Rule => "rule",
            Provenance::Agent => "agent",
            Provenance::Human => "human",
        }
    }

    pub fn parse(raw: &str) -> Provenance {
        match raw.trim().to_ascii_lowercase().as_str() {
            "agent" => Provenance::Agent,
            "human" => Provenance::Human,
            _ => Provenance::Rule,
        }
    }
}

/// One raw data point, stored **before** any judgment happens.
///
/// Persisting raw observations is what makes replay possible: judgment is a
/// pure function over this table, so the same data can be re-judged with new
/// rules without re-fetching anything.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub id: i64,
    pub bot_id: String,
    /// Which `SourceSpec.id` produced it.
    pub source_id: String,
    pub adapter: String,
    /// Stable identity within the source (CVE id, domain, URL...).
    pub subject: String,
    pub kind: String,
    pub observed_at: String,
    /// Content hash — drives "what changed" and notification de-duplication.
    pub fingerprint: String,
    pub payload: Value,
}

/// A raw observation before it is written (no row id yet).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawObservation {
    pub subject: String,
    pub kind: String,
    pub payload: Value,
}

impl RawObservation {
    pub(crate) fn fingerprint(&self) -> String {
        let mut payload = self.payload.clone();
        if self.kind == "http_probe" {
            if let Some(fields) = payload.as_object_mut() {
                fields.remove("checked_at");
                fields.remove("latency_ms");
            }
        }
        crate::bots::sha256_hex(&format!("{}\u{1}{}", self.subject, payload))
    }

    pub fn new(subject: impl Into<String>, kind: impl Into<String>, payload: Value) -> Self {
        Self {
            subject: subject.into(),
            kind: kind.into(),
            payload,
        }
    }
}

/// A judged result: the unit the user actually sees.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub bot_id: String,
    pub kind: String,
    pub subject: String,
    pub severity: Severity,
    pub title: String,
    pub summary: String,
    pub url: Option<String>,
    pub attributes: Value,
    /// 0..1. Anything below the escalation threshold is a candidate for the agent.
    pub confidence: f32,
    pub provenance: Provenance,
    /// "new" | "seen" | "acknowledged" | "dismissed"
    pub state: String,
    pub fingerprint: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
}

// ---------------------------------------------------------------- source spec

/// One data source attached to a Bot. `adapter` names the fetcher; `params`
/// stays adapter-specific on purpose — variation is isolated to the Adapter.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSpec {
    pub id: String,
    pub adapter: String,
    pub target: String,
    pub enabled: bool,
    pub every_seconds: u64,
    pub window_seconds: u64,
    /// Reference into the credential store — never inline secrets.
    pub auth_ref: String,
    pub params: Value,
}

impl Default for SourceSpec {
    fn default() -> Self {
        Self {
            id: String::new(),
            adapter: String::new(),
            target: String::new(),
            enabled: true,
            every_seconds: 300,
            window_seconds: 3600,
            auth_ref: String::new(),
            params: Value::Object(Default::default()),
        }
    }
}

// ----------------------------------------------------------------- judge spec

/// Comparison operators a predicate may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    Lt,
    Lte,
    Gt,
    Gte,
    Eq,
    Ne,
    /// Subject seen for the first time.
    IsNew,
    /// Fingerprint differs from the previous observation of the same subject.
    Changed,
    /// Subject has not been observed within `window_seconds`.
    Missing,
}

impl CompareOp {
    pub fn apply(&self, actual: f64, expected: f64) -> bool {
        match self {
            CompareOp::Lt => actual < expected,
            CompareOp::Lte => actual <= expected,
            CompareOp::Gt => actual > expected,
            CompareOp::Gte => actual >= expected,
            CompareOp::Eq => (actual - expected).abs() < f64::EPSILON,
            CompareOp::Ne => (actual - expected).abs() >= f64::EPSILON,
            CompareOp::IsNew | CompareOp::Changed | CompareOp::Missing => false,
        }
    }

    /// Operators that do not need a numeric operand.
    pub fn is_structural(&self) -> bool {
        matches!(
            self,
            CompareOp::IsNew | CompareOp::Changed | CompareOp::Missing
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Predicate {
    pub metric: String,
    pub op: CompareOp,
    pub value: f64,
    pub severity: Severity,
    /// Consecutive windows that must satisfy this before it reports.
    /// Default 2 kills single-sample jitter, which is the fastest way to
    /// lose a user's trust in an alerting system.
    pub require_windows: u32,
    pub title_template: String,
}

impl Default for Predicate {
    fn default() -> Self {
        Self {
            metric: String::new(),
            op: CompareOp::Gt,
            value: 0.0,
            severity: Severity::Medium,
            require_windows: 2,
            title_template: String::new(),
        }
    }
}

/// What to do when a source fails. `Unknown` is the only safe default:
/// "the source is down" must never be reported as "nothing is wrong".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceErrorPolicy {
    #[default]
    Unknown,
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JudgeSpec {
    pub predicates: Vec<Predicate>,
    pub on_source_error: SourceErrorPolicy,
}

impl Default for JudgeSpec {
    fn default() -> Self {
        Self {
            predicates: Vec::new(),
            on_source_error: SourceErrorPolicy::Unknown,
        }
    }
}

// ---------------------------------------------------------------- route spec

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteSpec {
    pub min_severity: Severity,
    pub channels: Vec<String>,
    /// fingerprint | day | none
    pub dedupe: String,
    /// "alerts" (default: only deliver qualifying findings) | "always" (deliver every run result, including normal runs & Agent reports)
    #[serde(default = "default_route_mode")]
    pub mode: String,
    pub throttle_per_hour: u32,
    /// Minimum minutes between repeat alerts for the same `(finding.id, channel)` in `"alerts"` mode.
    /// `0` disables time-based cooldown and falls back to `dedupe` (`fingerprint` / `day` / `none`).
    #[serde(default)]
    pub cooldown_minutes: u32,
}

fn default_route_mode() -> String {
    "alerts".to_string()
}

impl RouteSpec {
    pub fn is_always(&self) -> bool {
        self.mode.trim().eq_ignore_ascii_case("always")
    }
}

impl Default for RouteSpec {
    fn default() -> Self {
        Self {
            min_severity: Severity::High,
            channels: vec!["file".to_string()],
            dedupe: "fingerprint".to_string(),
            mode: default_route_mode(),
            throttle_per_hour: 0,
            cooldown_minutes: 0,
        }
    }
}

/// The whole Bot, in one shape, for every vertical.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BotSpec {
    pub sources: Vec<SourceSpec>,
    pub judge: JudgeSpec,
    pub routes: Vec<RouteSpec>,
}

impl BotSpec {
    pub fn is_runnable(&self) -> bool {
        !self.sources.is_empty() && self.sources.iter().any(|s| s.enabled)
    }

    /// Adapters this Bot depends on, for the dependency view.
    pub fn adapters(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for s in &self.sources {
            if !s.adapter.trim().is_empty() && !out.contains(&s.adapter) {
                out.push(s.adapter.clone());
            }
        }
        out
    }
}

impl BotSpec {
    /// Build a `BotSpec` from `bot_type` + `params` for Bots saved without an explicit spec.
    pub fn from_legacy(bot_type: &str, params: &Value) -> BotSpec {
        let p = params.clone();
        match bot_type {
            "cli_task" => BotSpec {
                sources: vec![SourceSpec {
                    id: "cli".to_string(),
                    adapter: "cli".to_string(),
                    params: p,
                    ..SourceSpec::default()
                }],
                judge: JudgeSpec::default(),
                routes: vec![RouteSpec::default()],
            },
            "agent_task" => BotSpec {
                sources: vec![SourceSpec {
                    id: "agent".to_string(),
                    adapter: "agent".to_string(),
                    params: p,
                    ..SourceSpec::default()
                }],
                judge: JudgeSpec::default(),
                routes: vec![RouteSpec::default()],
            },
            _ => BotSpec::default(),
        }
    }
}
