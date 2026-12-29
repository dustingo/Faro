use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryResult {
    pub channel_id: String,
    pub status: String,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CliTaskParams {
    pub script_command: String,
    pub script_args: Vec<String>,
    pub max_output_chars: usize,
}

impl Default for CliTaskParams {
    fn default() -> Self {
        Self { script_command: String::new(), script_args: Vec::new(), max_output_chars: 20000 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentTaskParams {
    pub instruction: String,
    pub bridge_command: String,
    pub bridge_script: String,
    pub timeout_seconds: u64,
    pub max_turns: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BotConfig {
    pub execution: crate::execution::Execution,
    pub params: Value,
    pub avatar: String,
    pub agent_runtime_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_runtime: Option<crate::config::ResolvedAgentRuntime>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallback_runtimes: Vec<crate::config::ResolvedAgentRuntime>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    pub inherit_agent_runtime: bool,
    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,
    pub memory_enabled: bool,
    pub quiet_when_unchanged: bool,
    pub alert_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chain_trigger: Option<ChainTrigger>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ChainTrigger {
    pub enabled: bool,
    pub upstream_bot_id: String,
    pub when: String,
    #[serde(default)] pub require_approval: bool,
    #[serde(default)] pub metric_expr: String,
}

impl Default for ChainTrigger {
    fn default() -> Self {
        Self {
            enabled: false, upstream_bot_id: String::new(), when: "on_attention".into(),
            require_approval: false, metric_expr: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChainApproval {
    pub id: i64, pub root_run_id: i64, pub parent_run_id: i64,
    pub parent_bot_id: String, pub parent_bot_name: String,
    pub child_bot_id: String, pub child_bot_name: String,
    pub depth: u8, pub reason: String, pub context_json: String,
    pub status: String, pub created_at: String, pub decided_at: Option<String>,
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
            execution: Default::default(), params: Value::Object(Default::default()),
            avatar: String::new(), agent_runtime_id: String::new(), agent_runtime: None,
            fallback_runtimes: Vec::new(), group: String::new(),
            inherit_agent_runtime: true, notify_enabled: false, notify_channels: vec!["file".into()],
            memory_enabled: true, quiet_when_unchanged: true, alert_enabled: false, chain_trigger: None,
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
    pub bot_type: String,
    pub enabled: bool,
    pub config: BotConfig,
    pub spec: Option<BotSpec>,
    pub created_at: String,
    pub updated_at: String,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub last_focus_count: i64,
    pub last_secondary_count: i64,
    pub last_error: Option<String>,
}

impl BotRecord {
    pub fn effective_spec(&self) -> BotSpec {
        self.spec.clone().unwrap_or_else(|| {
            let mut spec = BotSpec::from_legacy(&self.bot_type, &self.config.params);
            if !self.config.notify_channels.is_empty() {
                for route in &mut spec.routes {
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
    pub trigger_type: String,
    pub started_at: String,
    pub finished_at: String,
    pub status: String,
    pub digest_date: String,
    pub window_start: String,
    pub window_end: String,
    pub focus_count: usize,
    pub secondary_count: usize,
    pub all_sources_failed: bool,
    pub output: BotRunOutput,
    pub deliveries: Vec<DeliveryResult>,
    pub error: Option<String>,
    #[serde(default)] pub parent_run_id: Option<i64>,
    #[serde(default)] pub parent_bot_id: Option<String>,
    #[serde(default)] pub root_run_id: Option<i64>,
    #[serde(default)] pub chain_depth: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SchedulePolicy {
    pub active_start: Option<String>,
    pub active_end: Option<String>,
    pub missed_policy: String,
    pub ends_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScheduleRecord {
    #[serde(default)] pub recurrence: String,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub hour: u32,
    pub minute: u32,
    pub weekdays: Vec<u8>,
    pub bot_ids: Vec<String>,
    pub last_run_date: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub next_run_at: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)] pub active_start: Option<String>,
    #[serde(default)] pub active_end: Option<String>,
    #[serde(default)] pub missed_policy: String,
    #[serde(default)] pub ends_at: Option<String>,
    #[serde(default)] pub consecutive_failures: u32,
    #[serde(default)] pub failure_kind: String,
    #[serde(default)] pub backoff_until: Option<String>,
    #[serde(default)] pub auto_paused_reason: Option<String>,
    #[serde(default)] pub failure_streak_since: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity { Info, Low, Medium, High, Critical }

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "info", Self::Low => "low", Self::Medium => "medium",
            Self::High => "high", Self::Critical => "critical",
        }
    }

    pub fn parse(raw: &str) -> Severity {
        match raw.trim().to_ascii_lowercase().as_str() {
            "critical" | "crit" | "严重" => Self::Critical,
            "high" | "高危" => Self::High,
            "medium" | "moderate" | "中危" => Self::Medium,
            "low" | "低危" => Self::Low,
            _ => Self::Info,
        }
    }
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.as_str()) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provenance { Rule, Agent, Human }

impl Provenance {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Rule => "rule", Self::Agent => "agent", Self::Human => "human" }
    }

    pub fn parse(raw: &str) -> Provenance {
        match raw.trim().to_ascii_lowercase().as_str() {
            "agent" => Self::Agent, "human" => Self::Human, _ => Self::Rule,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub id: i64,
    pub bot_id: String,
    pub source_id: String,
    pub adapter: String,
    pub subject: String,
    pub kind: String,
    pub observed_at: String,
    pub fingerprint: String,
    pub payload: Value,
}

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
        Self { subject: subject.into(), kind: kind.into(), payload }
    }
}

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
    pub confidence: f32,
    pub provenance: Provenance,
    pub state: String,
    pub fingerprint: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSpec {
    pub id: String,
    pub adapter: String,
    pub target: String,
    pub enabled: bool,
    pub every_seconds: u64,
    pub window_seconds: u64,
    pub auth_ref: String,
    pub params: Value,
}

impl Default for SourceSpec {
    fn default() -> Self {
        Self {
            id: String::new(), adapter: String::new(), target: String::new(),
            enabled: true, every_seconds: 300, window_seconds: 3600,
            auth_ref: String::new(), params: Value::Object(Default::default()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp { Lt, Lte, Gt, Gte, Eq, Ne, IsNew, Changed, Missing }

impl CompareOp {
    /// Kani-verified (`proof_inv_model_01`): `Eq` and `Ne` are strict logical complements on all `f64`.
    pub fn apply(&self, actual: f64, expected: f64) -> bool {
        let eq = !actual.is_nan() && !expected.is_nan()
            && (actual == expected || (actual - expected).abs() < 1e-9);
        match self {
            Self::Lt => actual < expected, Self::Lte => actual <= expected,
            Self::Gt => actual > expected, Self::Gte => actual >= expected,
            Self::Eq => eq, Self::Ne => !eq,
            Self::IsNew | Self::Changed | Self::Missing => false,
        }
    }

    pub fn is_structural(&self) -> bool {
        matches!(self, Self::IsNew | Self::Changed | Self::Missing)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Predicate {
    pub metric: String,
    pub op: CompareOp,
    pub value: f64,
    pub severity: Severity,
    pub require_windows: u32,
    pub title_template: String,
}

impl Default for Predicate {
    fn default() -> Self {
        Self {
            metric: String::new(), op: CompareOp::Gt, value: 0.0,
            severity: Severity::Medium, require_windows: 2, title_template: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceErrorPolicy { #[default] Unknown, Skip }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JudgeSpec {
    pub predicates: Vec<Predicate>,
    pub on_source_error: SourceErrorPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RouteSpec {
    pub min_severity: Severity,
    pub channels: Vec<String>,
    pub dedupe: String,
    pub mode: String,
    pub throttle_per_hour: u32,
    pub cooldown_minutes: u32,
}

impl RouteSpec {
    pub fn is_always(&self) -> bool { self.mode.trim().eq_ignore_ascii_case("always") }
}

impl Default for RouteSpec {
    fn default() -> Self {
        Self {
            min_severity: Severity::High, channels: vec!["file".into()],
            dedupe: "fingerprint".into(), mode: "alerts".into(),
            throttle_per_hour: 0, cooldown_minutes: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BotSpec {
    pub sources: Vec<SourceSpec>,
    pub judge: JudgeSpec,
    pub routes: Vec<RouteSpec>,
}

impl BotSpec {
    pub fn is_runnable(&self) -> bool { self.sources.iter().any(|s| s.enabled) }

    pub fn adapters(&self) -> Vec<String> {
        let mut out = Vec::new();
        for s in &self.sources {
            if !s.adapter.trim().is_empty() && !out.contains(&s.adapter) { out.push(s.adapter.clone()); }
        }
        out
    }

    pub fn from_legacy(bot_type: &str, params: &Value) -> BotSpec {
        let adapter = match bot_type {
            "cli_task" => "cli",
            "agent_task" => "agent",
            _ => return BotSpec::default(),
        };
        BotSpec {
            sources: vec![SourceSpec {
                id: adapter.into(), adapter: adapter.into(), params: params.clone(), ..SourceSpec::default()
            }],
            judge: JudgeSpec::default(),
            routes: vec![RouteSpec::default()],
        }
    }
}
