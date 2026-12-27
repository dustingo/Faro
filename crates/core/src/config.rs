use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_AGENT_PROMPT_MD: &str = include_str!("../../../config/prompts/agent_system.md");

pub fn load_agent_system_prompt(prompts_dir: Option<&Path>) -> String {
    prompts_dir
        .and_then(|d| std::fs::read_to_string(d.join("agent_system.md")).ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_AGENT_PROMPT_MD.to_string())
}

pub fn local_tz() -> FixedOffset { *Local::now().offset() }
pub fn local_now() -> DateTime<FixedOffset> { Local::now().fixed_offset() }
pub fn format_local_sec(dt: DateTime<FixedOffset>) -> String { dt.format("%Y-%m-%dT%H:%M:%S%:z").to_string() }
pub fn local_today_str(now: DateTime<FixedOffset>) -> String { now.format("%Y-%m-%d").to_string() }
pub fn local_tz_label() -> String { format_tz_label(local_tz()) }
pub fn beijing_tz() -> FixedOffset { FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset") }
pub fn beijing_now() -> DateTime<FixedOffset> { Utc::now().with_timezone(&beijing_tz()) }
pub fn format_beijing_sec(dt: DateTime<FixedOffset>) -> String { format_local_sec(dt) }
pub fn beijing_today_str(now: DateTime<FixedOffset>) -> String { local_today_str(now) }

pub fn validate_safe_path_segment(label: &str, raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { bail!("{label} 不能为空"); }
    if trimmed != raw || trimmed == "." || trimmed.contains("..") || trimmed.contains(['/', '\\']) || trimmed.chars().any(char::is_control) {
        bail!("{label} '{raw}' 包含非法路径字符");
    }
    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => bail!("{label} '{raw}' 不是合法的单段路径名"),
    }
}

pub fn validate_date_str(raw: &str) -> Result<()> {
    if raw.len() != 10 { bail!("invalid date '{raw}', expected YYYY-MM-DD"); }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .with_context(|| format!("invalid date '{raw}', expected YYYY-MM-DD"))?;
    Ok(())
}

pub fn format_tz_label(offset: FixedOffset) -> String {
    let secs = offset.local_minus_utc();
    if secs == 0 { return "UTC".into(); }
    let (sign, abs) = (if secs > 0 { '+' } else { '-' }, secs.unsigned_abs());
    let (h, m) = (abs / 3600, (abs % 3600) / 60);
    if m == 0 { format!("UTC{sign}{h}") } else { format!("UTC{sign}{h}:{m:02}") }
}

pub fn resolve_window(
    date_str: Option<&str>,
    now: DateTime<FixedOffset>,
    lookback_hours: i64,
    schedule_hour: u32,
    schedule_minute: u32,
) -> Result<(String, DateTime<FixedOffset>, DateTime<FixedOffset>)> {
    let tz = *now.offset();
    if let Some(d) = date_str {
        let day = NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .with_context(|| format!("invalid date '{d}', expected YYYY-MM-DD"))?;
        let t = NaiveTime::from_hms_opt(schedule_hour, schedule_minute, 0)
            .with_context(|| format!("invalid schedule time {schedule_hour}:{schedule_minute}"))?;
        let end = tz.from_local_datetime(&day.and_time(t)).single().context("ambiguous local time")?;
        return Ok((d.to_string(), end - Duration::hours(lookback_hours), end));
    }
    let end = tz.from_local_datetime(&now.naive_local()).single().unwrap_or(now);
    Ok((local_today_str(now), end - Duration::hours(lookback_hours), end))
}

fn default_true() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DeliveryTarget {
    pub id: String,
    pub name: String,
    pub channel: String,
    pub url: String,
    pub app_id: String,
    pub app_secret: String,
    pub target_kind: String,
    pub target: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AgentRuntime {
    pub id: String,
    pub name: String,
    pub cli_id: String,
    pub command: String,
    pub env: BTreeMap<String, String>,
    pub model: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedAgentRuntime {
    pub cli_id: String,
    pub command: String,
    pub model: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schedule_enabled: bool,
    pub schedule_hour: u32,
    pub schedule_minute: u32,
    pub delivery_targets: Vec<DeliveryTarget>,
    pub agent_runtimes: Vec<AgentRuntime>,
    pub default_agent_runtime_id: String,
    #[serde(skip)]
    pub agent_runtime: Option<ResolvedAgentRuntime>,
    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,
    pub egress_proxy_url: String,
    pub proxy_filters_destinations: bool,
    pub http_timeout_seconds: u64,
    pub allow_private_network: bool,
    pub max_runs_per_bot: usize,
    pub retention_days: u32,
    pub max_db_size_mb: u32,
    pub keep_awake_while_running: bool,
    pub keep_awake_on_ac_watch: bool,
    pub schedule_catch_up_hours: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schedule_enabled: true, schedule_hour: 9, schedule_minute: 0,
            delivery_targets: Vec::new(), agent_runtimes: Vec::new(),
            default_agent_runtime_id: String::new(), agent_runtime: None,
            notify_enabled: false, notify_channels: vec!["file".into()],
            egress_proxy_url: String::new(), proxy_filters_destinations: false,
            http_timeout_seconds: 20, allow_private_network: false,
            max_runs_per_bot: 30, retention_days: 30, max_db_size_mb: 256,
            keep_awake_while_running: true, keep_awake_on_ac_watch: false,
            schedule_catch_up_hours: 6,
        }
    }
}

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.trim().is_empty())
}

impl AppSettings {
    /// 允许环境变量覆盖持久化设置（安全阀仅 `'true'` 生效）。
    pub fn apply_env_overrides(&mut self) {
        for (key, dst) in [
            ("FARO_SCHEDULE_ENABLED", &mut self.schedule_enabled),
            ("NOTIFY_ENABLED", &mut self.notify_enabled),
            ("FARO_PROXY_FILTERS_DESTINATIONS", &mut self.proxy_filters_destinations),
            ("ALLOW_PRIVATE_NETWORK_FETCH", &mut self.allow_private_network),
        ] {
            if let Ok(v) = std::env::var(key) { *dst = v.trim() == "true"; }
        }
        if let Ok(v) = std::env::var("NOTIFY_CHANNELS") {
            let list: Vec<String> = v.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
            if !list.is_empty() { self.notify_channels = list; }
        }
        if let Some(v) = env_non_empty("EGRESS_PROXY_URL") { self.egress_proxy_url = v.trim().into(); }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimePaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub reports_dir: PathBuf,
    pub prompts_dir: Option<PathBuf>,
}

impl RuntimePaths {
    pub fn discover(custom_data_dir: Option<PathBuf>, custom_root: Option<PathBuf>) -> Self {
        let data_dir = custom_data_dir
            .or_else(|| env_non_empty("FARO_DATA_DIR").map(PathBuf::from))
            .or_else(|| custom_root.as_ref().map(|r| r.join("data")))
            .unwrap_or_else(default_user_data_dir);
        let db_path = env_non_empty("FARO_DB").map(PathBuf::from).unwrap_or_else(|| data_dir.join("faro.db"));
        let reports_dir = env_non_empty("FARO_REPORTS_DIR").map(PathBuf::from).unwrap_or_else(|| data_dir.join("reports"));
        let prompts_dir = [custom_root, std::env::current_dir().ok(), Some(data_dir.clone())]
            .into_iter().flatten().map(|r| r.join("config").join("prompts")).find(|p| p.is_dir());
        Self { data_dir, db_path, reports_dir, prompts_dir }
    }

    pub fn from_data_dir(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref().to_path_buf();
        Self { db_path: dir.join("faro.db"), reports_dir: dir.join("reports"), prompts_dir: None, data_dir: dir }
    }
}

pub fn default_user_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Library/Application Support/Faro");
    }
    #[cfg(target_os = "windows")]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Faro");
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") { return PathBuf::from(xdg).join("faro"); }
    if let Some(home) = std::env::var_os("HOME") { return PathBuf::from(home).join(".local/share/faro"); }
    PathBuf::from("data")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_system_prompt_prefers_non_empty_disk_override() {
        let dir = std::env::temp_dir().join(format!(
            "faro_agent_prompt_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert_eq!(load_agent_system_prompt(Some(&dir)), DEFAULT_AGENT_PROMPT_MD);
        std::fs::write(dir.join("agent_system.md"), "  custom prompt  ").unwrap();
        assert_eq!(
            load_agent_system_prompt(Some(&dir)),
            "  custom prompt  "
        );
        std::fs::write(dir.join("agent_system.md"), "   \n").unwrap();
        assert_eq!(load_agent_system_prompt(Some(&dir)), DEFAULT_AGENT_PROMPT_MD);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timezone_helpers_preserve_arbitrary_offsets() {
        let ny = FixedOffset::west_opt(5 * 3600).unwrap();
        let india = FixedOffset::east_opt(5 * 3600 + 30 * 60).unwrap();
        let utc = FixedOffset::east_opt(0).unwrap();
        assert_eq!(format_tz_label(beijing_tz()), "UTC+8");
        assert_eq!(format_tz_label(ny), "UTC-5");
        assert_eq!(format_tz_label(india), "UTC+5:30");
        assert_eq!(format_tz_label(utc), "UTC");

        let dt = ny.with_ymd_and_hms(2026, 12, 21, 9, 30, 0).unwrap();
        assert_eq!(format_local_sec(dt), "2026-12-21T09:30:00-05:00");
        let (date, start, end) = resolve_window(Some("2026-12-21"), dt, 24, 9, 0).unwrap();
        assert_eq!(date, "2026-12-21");
        assert_eq!(format_local_sec(end), "2026-12-21T09:00:00-05:00");
        assert_eq!(format_local_sec(start), "2026-12-20T09:00:00-05:00");
    }

    #[test]
    fn path_segment_and_date_validation_reject_traversal() {
        assert!(validate_safe_path_segment("Bot ID", "disk-check_1").is_ok());
        assert!(validate_safe_path_segment("Bot ID", "").is_err());
        assert!(validate_safe_path_segment("Bot ID", "..").is_err());
        assert!(validate_safe_path_segment("Bot ID", "..a").is_err());
        assert!(validate_safe_path_segment("Bot ID", "a..b").is_err());
        assert!(validate_safe_path_segment("Bot ID", "../evil").is_err());
        assert!(validate_safe_path_segment("Bot ID", "/tmp/evil").is_err());
        assert!(validate_safe_path_segment("Bot ID", "a\\b").is_err());
        assert!(validate_safe_path_segment("Bot ID", " ok ").is_err());

        assert!(validate_date_str("2026-12-23").is_ok());
        assert!(validate_date_str("2026-2-3").is_err());
        assert!(validate_date_str("../../etc").is_err());
        assert!(validate_date_str("2026-13-01").is_err());
    }
}
