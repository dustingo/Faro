use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_AGENT_PROMPT_MD: &str = include_str!("../../../config/prompts/agent_system.md");

/// Agent 档的系统提示词。它约束的是「怎么交付」，与 Bot 的任务指令（「查什么」）
/// 分工不同，所以不挂在单个 Bot 上，而是随模板走：磁盘上的
/// `prompts/agent_system.md` 优先，缺失时回落到编译进二进制的内置副本。
pub fn load_agent_system_prompt(prompts_dir: Option<&Path>) -> String {
    prompts_dir
        .map(|d| d.join("agent_system.md"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_AGENT_PROMPT_MD.to_string())
}

pub fn local_tz() -> FixedOffset {
    *Local::now().offset()
}

pub fn local_now() -> DateTime<FixedOffset> {
    Local::now().fixed_offset()
}

pub fn format_local_sec(dt: DateTime<FixedOffset>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

pub fn local_today_str(now: DateTime<FixedOffset>) -> String {
    now.format("%Y-%m-%d").to_string()
}

/// Ensure an identifier (e.g. `bot_id`) is a safe single path segment with no traversal
/// characters, separators, or control bytes.
pub fn validate_safe_path_segment(label: &str, raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("{label} 不能为空");
    }
    if trimmed != raw
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control())
    {
        anyhow::bail!("{label} '{raw}' 包含非法路径字符");
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => Ok(()),
        _ => anyhow::bail!("{label} '{raw}' 不是合法的单段路径名"),
    }
}

/// Ensure a digest date string is strictly formatted as `YYYY-MM-DD`.
pub fn validate_date_str(raw: &str) -> Result<()> {
    if raw.len() != 10 {
        anyhow::bail!("invalid date '{raw}', expected YYYY-MM-DD");
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .with_context(|| format!("invalid date '{raw}', expected YYYY-MM-DD"))?;
    Ok(())
}

/// Human-readable offset label for a timezone (e.g. `UTC+8`, `UTC-5`, `UTC+5:30`, `UTC`).
pub fn format_tz_label(offset: FixedOffset) -> String {
    let secs = offset.local_minus_utc();
    if secs == 0 {
        return "UTC".to_string();
    }
    let sign = if secs > 0 { '+' } else { '-' };
    let abs = secs.unsigned_abs();
    let hours = abs / 3600;
    let mins = (abs % 3600) / 60;
    if mins == 0 {
        format!("UTC{sign}{hours}")
    } else {
        format!("UTC{sign}{hours}:{mins:02}")
    }
}

pub fn local_tz_label() -> String {
    format_tz_label(local_tz())
}

pub fn beijing_tz() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset")
}

pub fn beijing_now() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&beijing_tz())
}

pub fn format_beijing_sec(dt: DateTime<FixedOffset>) -> String {
    format_local_sec(dt)
}

pub fn beijing_today_str(now: DateTime<FixedOffset>) -> String {
    local_today_str(now)
}

/// 显式指定 date 时锁定 `[D-1 09:00, D 09:00)`（按 lookback_hours 回溯）；
/// 否则采用 `[now - lookback_hours, now]` 滚动窗口。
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
        let end = tz
            .from_local_datetime(&day.and_time(t))
            .single()
            .context("ambiguous local time")?;
        let start = end - Duration::hours(lookback_hours);
        return Ok((d.to_string(), start, end));
    }
    let end = tz
        .from_local_datetime(&now.naive_local())
        .single()
        .unwrap_or(now);
    let start = end - Duration::hours(lookback_hours);
    Ok((local_today_str(now), start, end))
}

/// 一条可复用的投递目标：属于工作台全局设置，同一渠道可配置多个目标。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DeliveryTarget {
    pub id: String,
    pub name: String,
    /// "feishu" | "dingtalk" | "wecom" | "slack" | "discord" | "telegram" | "bark" | "tuitui" | "generic"
    pub channel: String,
    pub url: String,
    #[serde(default)]
    pub app_id: String,
    #[serde(default)]
    pub app_secret: String,
    #[serde(default)]
    pub target_kind: String,
    #[serde(default)]
    pub target: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 一个可执行的 Agent 运行时：某台机器上的某个 CLI + 它要用的模型。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AgentRuntime {
    pub id: String,
    pub name: String,
    /// 注册表里的 CLI id（`claude` / `codex` / …）。
    pub cli_id: String,
    /// 探测到的绝对路径。留空表示运行时按 PATH 找。
    pub command: String,
    /// Environment variables shared by background Agent runs and follow-up PTYs.
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// `--model` 的取值；留空表示用该 CLI 的默认模型。
    pub model: String,
}

/// 解析后真正拿去执行的那一份。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedAgentRuntime {
    pub cli_id: String,
    pub command: String,
    pub model: String,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schedule_enabled: bool,
    pub schedule_hour: u32,
    pub schedule_minute: u32,

    /// 全局共享的多目标投递渠道配置。Bot 通过目标 id 引用。
    #[serde(default)]
    pub delivery_targets: Vec<DeliveryTarget>,
    /// 共享 Agent 运行时配置。
    pub agent_runtimes: Vec<AgentRuntime>,
    /// 共享默认运行时。
    pub default_agent_runtime_id: String,
    /// 派生值：当前 Bot 生效的运行时。不落盘。
    #[serde(skip)]
    pub agent_runtime: Option<ResolvedAgentRuntime>,

    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,

    pub egress_proxy_url: String,
    pub proxy_filters_destinations: bool,
    pub http_timeout_seconds: u64,
    pub allow_private_network: bool,
    /// Maximum run history records kept per Bot (`0` = unlimited).
    pub max_runs_per_bot: usize,
    /// Age retention window in days for runs, observations, findings, deliveries, and
    /// companion run/report files (default `30`; `0` disables age pruning for runs/findings/deliveries/files
    /// while observations still cap at 30 days).
    #[serde(default = "default_retention_days")]
    pub retention_days: u32,
    /// Soft total SQLite database size limit in MB (default `256`; `0` = unlimited).
    #[serde(default = "default_max_db_size_mb")]
    pub max_db_size_mb: u32,
    /// Prevent idle system sleep while any Bot is actively running (allows screen lock & display off).
    #[serde(default = "default_true")]
    pub keep_awake_while_running: bool,
    /// Prevent idle system sleep while plugged into AC power with active schedules.
    #[serde(default)]
    pub keep_awake_on_ac_watch: bool,
    /// Catch-up window (hours) for missed schedules after system wake (`0` disables catch-up).
    #[serde(default = "default_catch_up_hours")]
    pub schedule_catch_up_hours: u32,
}

fn default_true() -> bool {
    true
}

fn default_catch_up_hours() -> u32 {
    6
}

fn default_retention_days() -> u32 {
    30
}

fn default_max_db_size_mb() -> u32 {
    256
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schedule_enabled: true,
            schedule_hour: 9,
            schedule_minute: 0,
            delivery_targets: Vec::new(),
            agent_runtimes: Vec::new(),
            default_agent_runtime_id: String::new(),
            agent_runtime: None,
            notify_enabled: false,
            notify_channels: vec!["file".to_string()],
            egress_proxy_url: String::new(),
            proxy_filters_destinations: false,
            http_timeout_seconds: 20,
            allow_private_network: false,
            max_runs_per_bot: 30,
            retention_days: default_retention_days(),
            max_db_size_mb: default_max_db_size_mb(),
            keep_awake_while_running: true,
            keep_awake_on_ac_watch: false,
            schedule_catch_up_hours: 6,
        }
    }
}

impl AppSettings {
    /// 允许环境变量覆盖持久化设置（方便 Linux CI / 容器场景；安全阀仅 `'true'` 生效）。
    pub fn apply_env_overrides(&mut self) {
        if let Ok(v) = std::env::var("FARO_SCHEDULE_ENABLED") {
            self.schedule_enabled = v.trim() == "true";
        }
        if let Ok(v) = std::env::var("NOTIFY_ENABLED") {
            self.notify_enabled = v.trim() == "true";
        }
        if let Ok(v) = std::env::var("NOTIFY_CHANNELS") {
            let list: Vec<String> = v
                .split(',')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
            if !list.is_empty() {
                self.notify_channels = list;
            }
        }
        if let Ok(v) = std::env::var("EGRESS_PROXY_URL") {
            if !v.trim().is_empty() {
                self.egress_proxy_url = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("FARO_PROXY_FILTERS_DESTINATIONS") {
            self.proxy_filters_destinations = v.trim() == "true";
        }
        if let Ok(v) = std::env::var("ALLOW_PRIVATE_NETWORK_FETCH") {
            self.allow_private_network = v.trim() == "true";
        }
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
        let data_dir = if let Some(d) = custom_data_dir {
            d
        } else if let Ok(env_dir) = std::env::var("FARO_DATA_DIR") {
            if !env_dir.trim().is_empty() {
                PathBuf::from(env_dir)
            } else {
                default_user_data_dir()
            }
        } else if let Some(root) = &custom_root {
            root.join("data")
        } else {
            default_user_data_dir()
        };

        let db_path = std::env::var("FARO_DB")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("faro.db"));

        let reports_dir = std::env::var("FARO_REPORTS_DIR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("reports"));

        let probe_roots: Vec<PathBuf> = [
            custom_root,
            std::env::current_dir().ok(),
            Some(data_dir.clone()),
        ]
        .into_iter()
        .flatten()
        .collect();

        let prompts_dir = probe_roots
            .iter()
            .map(|r| r.join("config").join("prompts"))
            .find(|p| p.is_dir());

        Self {
            data_dir,
            db_path,
            reports_dir,
            prompts_dir,
        }
    }

    /// Explicit data dir, used by tests and by callers that already resolved one.
    pub fn from_data_dir(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref().to_path_buf();
        Self {
            db_path: dir.join("faro.db"),
            reports_dir: dir.join("reports"),
            prompts_dir: None,
            data_dir: dir,
        }
    }
}

pub fn default_user_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Faro");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("Faro");
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("faro");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local").join("share").join("faro");
    }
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
