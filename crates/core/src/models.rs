use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceConfig {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default = "default_tier")]
    pub tier: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub config: Value,
}

fn default_tier() -> String {
    "T1".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub tier: String,
    pub enabled: bool,
    pub config: Value,
    pub cursor: Option<String>,
    pub initialized_at: Option<String>,
    pub last_fetch_at: Option<String>,
    pub last_ok_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawVulnItem {
    pub source_id: String,
    pub source_item_id: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub cve_ids: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default = "default_unknown")]
    pub severity: String,
    pub cvss_score: Option<f64>,
    #[serde(default)]
    pub is_kev: bool,
    #[serde(default)]
    pub affected_products: Vec<String>,
    pub disclosed_at: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub raw: Value,
}

fn default_unknown() -> String {
    "UNKNOWN".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sighting {
    pub vuln_key: String,
    pub source_id: String,
    pub source_name: String,
    pub source_tier: String,
    pub source_item_id: String,
    pub url: String,
    pub title: String,
    pub severity: String,
    pub cvss_score: Option<f64>,
    pub disclosed_at: Option<String>,
    pub discovered_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vulnerability {
    pub canonical_key: String,
    pub cve_id: Option<String>,
    pub aliases: Vec<String>,
    pub title: String,
    pub severity: String,
    pub cvss_score: Option<f64>,
    pub is_kev: bool,
    pub affected_products: Vec<String>,
    pub disclosed_at: Option<String>,
    pub disclosed_date_only: bool,
    pub discovered_at: String,
    pub is_backfill: bool,
    pub primary_source_id: String,
    pub primary_url: String,
    pub raw_summary: String,
    pub content_hash: String,
    pub sightings: Vec<Sighting>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryResult {
    pub vuln_key: String,
    pub summary_zh: String,
    pub impact: String,
    pub action_advice: String,
    pub origin: String, // "rule" | "llm" | "llm_reused" | "fallback_rule"
    pub model: Option<String>,
    pub prompt_version: Option<String>,
    pub receipt_id: Option<i64>,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestEntry {
    pub vuln: Vulnerability,
    pub summary: SummaryResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceRunStat {
    pub source_id: String,
    pub source_name: String,
    pub kind: String,
    pub tier: String,
    pub status: String, // "ok" | "failed" | "skipped"
    pub latency_ms: i64,
    pub found_count: usize,
    pub high_risk_count: usize,
    pub new_count: usize,
    pub window_count: usize,
    pub exclusive_count: usize,
    pub corroborated_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyDigest {
    pub digest_date: String,
    pub window_start: String,
    pub window_end: String,
    pub items: Vec<DigestEntry>,
    pub secondary_items: Vec<Vulnerability>,
    pub source_stats: Vec<SourceRunStat>,
    pub markdown: String,
    pub all_sources_failed: bool,
    pub content_hash: String,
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
    pub sources: Vec<SourceRecord>,
    pub vulnerabilities_total: i64,
    pub high_risk_total: i64,
    pub completed_llm_receipts: i64,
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
pub struct VulnRadarParams {
    pub source_ids: Vec<String>,
    pub lookback_hours: i64,
    pub all_high: bool,
    pub include_backfill: bool,
    pub github_token: String,
    pub nvd_api_key: String,
}

impl Default for VulnRadarParams {
    fn default() -> Self {
        Self {
            source_ids: vec![
                "cisa_kev".into(),
                "ghsa".into(),
                "redhat_cve".into(),
                "nvd_cve".into(),
            ],
            lookback_hours: 24,
            all_high: false,
            include_backfill: false,
            github_token: String::new(),
            nvd_api_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RssDigestParams {
    pub feed_urls: Vec<String>,
    pub lookback_hours: i64,
    pub keywords: Vec<String>,
    pub max_items: usize,
}

impl Default for RssDigestParams {
    fn default() -> Self {
        Self {
            feed_urls: Vec::new(),
            lookback_hours: 24,
            keywords: Vec::new(),
            max_items: 25,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpMonitorTarget {
    pub name: String,
    pub url: String,
    pub expect_status: u16,
    pub keyword: String,
}

impl Default for HttpMonitorTarget {
    fn default() -> Self {
        Self {
            name: String::new(),
            url: String::new(),
            expect_status: 200,
            keyword: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpMonitorParams {
    pub targets: Vec<HttpMonitorTarget>,
    pub timeout_seconds: u64,
    pub notify_on_failure_only: bool,
}

impl Default for HttpMonitorParams {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            timeout_seconds: 15,
            notify_on_failure_only: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiBriefParams {
    pub instruction: String,
    pub reference_urls: Vec<String>,
    pub max_context_chars: usize,
}

impl Default for AiBriefParams {
    fn default() -> Self {
        Self {
            instruction: String::new(),
            reference_urls: Vec::new(),
            max_context_chars: 4000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BotConfig {
    /// Type-specific configuration owned by each Bot capability (`VulnRadarParams`, `RssDigestParams`, `HttpMonitorParams`, `AiBriefParams`).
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

    pub llm_enabled: bool,
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    pub llm_timeout_seconds: u64,
    pub prompt_override: String,

    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,
    pub webhook_feishu: String,
    pub webhook_dingtalk: String,
    pub webhook_wecom: String,
    pub webhook_generic: String,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            params: Value::Object(Default::default()),
            source_ids: Vec::new(),
            lookback_hours: 24,
            all_high: false,
            include_backfill: false,
            avatar: String::new(),

            llm_enabled: false,
            llm_base_url: "https://api.deepseek.com/v1".to_string(),
            llm_api_key: String::new(),
            llm_model: "deepseek-chat".to_string(),
            llm_timeout_seconds: 45,
            prompt_override: String::new(),

            notify_enabled: false,
            notify_channels: vec!["file".to_string()],
            webhook_feishu: String::new(),
            webhook_dingtalk: String::new(),
            webhook_wecom: String::new(),
            webhook_generic: String::new(),
        }
    }
}

impl BotConfig {
    pub fn vuln_params(&self) -> VulnRadarParams {
        if self.params.is_object() && !self.params.as_object().is_none_or(|m| m.is_empty()) {
            if let Ok(p) = serde_json::from_value::<VulnRadarParams>(self.params.clone()) {
                return p;
            }
        }
        if !self.source_ids.is_empty() || self.lookback_hours != 24 || self.all_high || self.include_backfill {
            return VulnRadarParams {
                source_ids: self.source_ids.clone(),
                lookback_hours: self.lookback_hours.max(1),
                all_high: self.all_high,
                include_backfill: self.include_backfill,
                github_token: String::new(),
                nvd_api_key: String::new(),
            };
        }
        VulnRadarParams::default()
    }

    pub fn rss_params(&self) -> RssDigestParams {
        serde_json::from_value(self.params.clone()).unwrap_or_default()
    }

    pub fn http_monitor_params(&self) -> HttpMonitorParams {
        serde_json::from_value(self.params.clone()).unwrap_or_default()
    }

    pub fn ai_brief_params(&self) -> AiBriefParams {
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
    pub bot_type: String, // "vuln_radar" | "rss_digest" | "http_monitor" | "ai_brief"
    pub enabled: bool,
    pub config: BotConfig,
    pub created_at: String,
    pub updated_at: String,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>, // "ok" | "partial" | "failed"
    pub last_focus_count: i64,
    pub last_secondary_count: i64,
    pub last_error: Option<String>,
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
    pub digest: Option<DailyDigest>,
    pub deliveries: Vec<DeliveryResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleRecord {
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
