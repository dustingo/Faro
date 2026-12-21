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

/// 一条模型连接 = 一个可被 Bot 直接选用的凭据组合。
///
/// 它存在的理由：Base URL / Model / API Key 是**账号级**的东西，不属于任何一个
/// Bot。放在全局设置里维护一份，Bot 只存 `model_connection_id`，换 key 只改一处，
/// 也不会有把同一个 key 抄进十个 Bot 的情况。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct ModelConnection {
    pub id: String,
    pub name: String,
    /// `anthropic` 可以给 Agent 档用；`openai` 只走 OpenAI 兼容的 chat 接口。
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

impl ModelConnection {
    pub fn is_anthropic(&self) -> bool {
        self.provider.trim().eq_ignore_ascii_case("anthropic")
    }

    /// 摘要链路只要求「OpenAI 兼容」，两种 provider 都能走。
    pub fn is_chat_capable(&self) -> bool {
        !self.base_url.trim().is_empty() || self.is_anthropic()
    }
}

/// 一条可复用的投递目标：属于工作台全局设置，同一渠道可配置多个目标。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DeliveryTarget {
    pub id: String,
    pub name: String,
    /// "feishu" | "dingtalk" | "wecom" | "generic"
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
///
/// 和「模型连接」是两回事：模型连接是给摘要链路用的 HTTP 凭据，运行时是把整个
/// 任务交给一个本机 CLI 去做。混在一个下拉里，用户根本不知道自己在选什么。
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
    pub lookback_hours: i64,
    pub all_high: bool,

    pub llm_enabled: bool,
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    pub llm_timeout_seconds: u64,

    /// 系统设置里维护的模型连接表。Bot 引用其中的 `id`，不复制凭据。
    pub model_connections: Vec<ModelConnection>,
    /// Bot 没指定连接时用哪一条。
    pub default_connection_id: String,
    /// 派生值：当前生效连接的 provider。由 `effective_settings_for_bot` 填，
    /// 不落盘 —— 它永远可以从 `model_connections` + `default_connection_id` 重算。
    #[serde(skip)]
    pub model_provider: String,

    /// 全局共享的多目标投递渠道配置。Bot 通过目标 id 引用。
    #[serde(default)]
    pub delivery_targets: Vec<DeliveryTarget>,
    /// 兼容早期版本保存的共享 Agent 运行时。
    pub agent_runtimes: Vec<AgentRuntime>,
    /// 早期版本的共享默认运行时。
    pub default_agent_runtime_id: String,
    /// 派生值：当前 Bot 生效的运行时。不落盘。
    #[serde(skip)]
    pub agent_runtime: Option<ResolvedAgentRuntime>,

    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,
    pub webhook_feishu: String,
    pub webhook_dingtalk: String,
    pub webhook_wecom: String,
    pub webhook_generic: String,
    pub webhook_ops: String,

    pub egress_proxy_url: String,
    pub proxy_filters_destinations: bool,
    pub http_timeout_seconds: u64,
    pub allow_private_network: bool,
    pub github_token: String,
    pub nvd_api_key: String,
    /// Maximum run history records kept per Bot (`0` = unlimited).
    pub max_runs_per_bot: usize,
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

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schedule_enabled: true,
            schedule_hour: 9,
            schedule_minute: 0,
            lookback_hours: 24,
            all_high: false,

            llm_enabled: false,
            llm_base_url: "https://api.deepseek.com/v1".to_string(),
            llm_api_key: String::new(),
            llm_model: "deepseek-chat".to_string(),
            llm_timeout_seconds: 45,
            model_connections: Vec::new(),
            default_connection_id: String::new(),
            model_provider: String::new(),
            delivery_targets: Vec::new(),
            agent_runtimes: Vec::new(),
            default_agent_runtime_id: String::new(),
            agent_runtime: None,

            notify_enabled: false,
            notify_channels: vec!["file".to_string()],
            webhook_feishu: String::new(),
            webhook_dingtalk: String::new(),
            webhook_wecom: String::new(),
            webhook_generic: String::new(),
            webhook_ops: String::new(),

            egress_proxy_url: String::new(),
            proxy_filters_destinations: false,
            http_timeout_seconds: 20,
            allow_private_network: false,
            github_token: String::new(),
            nvd_api_key: String::new(),
            max_runs_per_bot: 30,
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
        if let Ok(v) = std::env::var("LLM_ENABLED") {
            self.llm_enabled = v.trim() == "true";
        }
        if let Ok(v) = std::env::var("LLM_BASE_URL") {
            if !v.trim().is_empty() {
                self.llm_base_url = v.trim().trim_end_matches('/').to_string();
            }
        }
        if let Ok(v) = std::env::var("LLM_API_KEY") {
            if !v.trim().is_empty() {
                self.llm_api_key = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("LLM_MODEL") {
            if !v.trim().is_empty() {
                self.llm_model = v.trim().to_string();
            }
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
        if let Ok(v) = std::env::var("WEBHOOK_FEISHU_URL") {
            if !v.trim().is_empty() {
                self.webhook_feishu = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("WEBHOOK_DINGTALK_URL") {
            if !v.trim().is_empty() {
                self.webhook_dingtalk = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("WEBHOOK_WECOM_URL") {
            if !v.trim().is_empty() {
                self.webhook_wecom = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("WEBHOOK_GENERIC_URL") {
            if !v.trim().is_empty() {
                self.webhook_generic = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("WEBHOOK_OPS_URL") {
            if !v.trim().is_empty() {
                self.webhook_ops = v.trim().to_string();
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
        if let Ok(v) = std::env::var("GITHUB_TOKEN") {
            if !v.trim().is_empty() {
                self.github_token = v.trim().to_string();
            }
        }
        if let Ok(v) = std::env::var("NVD_API_KEY") {
            if !v.trim().is_empty() {
                self.nvd_api_key = v.trim().to_string();
            }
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
}
