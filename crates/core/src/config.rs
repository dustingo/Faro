use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_SOURCES_JSON: &str = include_str!("../../../config/sources.json");
pub const DEFAULT_PROMPT_MD: &str = include_str!("../../../config/prompts/vuln_summary.md");

pub fn beijing_tz() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("valid +08:00 offset")
}

pub fn beijing_now() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&beijing_tz())
}

pub fn format_beijing_sec(dt: DateTime<FixedOffset>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S+08:00").to_string()
}

pub fn beijing_today_str(now: DateTime<FixedOffset>) -> String {
    now.format("%Y-%m-%d").to_string()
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
    if let Some(d) = date_str {
        let day = NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .with_context(|| format!("invalid date '{d}', expected YYYY-MM-DD"))?;
        let t = NaiveTime::from_hms_opt(schedule_hour, schedule_minute, 0)
            .with_context(|| format!("invalid schedule time {schedule_hour}:{schedule_minute}"))?;
        let end = beijing_tz()
            .from_local_datetime(&day.and_time(t))
            .single()
            .context("ambiguous Beijing local time")?;
        let start = end - Duration::hours(lookback_hours);
        return Ok((d.to_string(), start, end));
    }
    let end = beijing_tz()
        .from_local_datetime(&now.naive_local())
        .single()
        .unwrap_or(now);
    let start = end - Duration::hours(lookback_hours);
    Ok((beijing_today_str(now), start, end))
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

    pub notify_enabled: bool,
    pub notify_channels: Vec<String>,
    pub webhook_feishu: String,
    pub webhook_dingtalk: String,
    pub webhook_wecom: String,
    pub webhook_generic: String,
    pub webhook_ops: String,

    pub egress_proxy_url: String,
    pub http_timeout_seconds: u64,
    pub allow_private_network: bool,
    pub github_token: String,
    pub nvd_api_key: String,
    /// Maximum run history records kept per Bot (`0` = unlimited).
    pub max_runs_per_bot: usize,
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

            notify_enabled: false,
            notify_channels: vec!["file".to_string()],
            webhook_feishu: String::new(),
            webhook_dingtalk: String::new(),
            webhook_wecom: String::new(),
            webhook_generic: String::new(),
            webhook_ops: String::new(),

            egress_proxy_url: String::new(),
            http_timeout_seconds: 20,
            allow_private_network: false,
            github_token: String::new(),
            nvd_api_key: String::new(),
            max_runs_per_bot: 30,
        }
    }
}

impl AppSettings {
    /// 允许环境变量覆盖持久化设置（方便 Linux CI / 容器场景；安全阀仅 `'true'` 生效）。
    pub fn apply_env_overrides(&mut self) {
        if let Some(v) = env_var_any(&["FARO_SCHEDULE_ENABLED", "VULN_RADAR_SCHEDULE_ENABLED"]) {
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
    pub sources_path: Option<PathBuf>,
    pub prompts_dir: Option<PathBuf>,
}

impl RuntimePaths {
    pub fn discover(custom_data_dir: Option<PathBuf>, custom_root: Option<PathBuf>) -> Self {
        let data_dir = if let Some(d) = custom_data_dir {
            d
        } else if let Some(env_dir) = env_var_any(&["FARO_DATA_DIR", "VULN_RADAR_DATA_DIR"]) {
            PathBuf::from(env_dir)
        } else if let Some(root) = &custom_root {
            root.join("data")
        } else {
            default_user_data_dir()
        };

        // Inside the user's data dir the file is `faro.db`; migrate it from the
        // pre-rename `vuln_radar.db` on first launch so nothing is lost.
        let db_path = env_var_any(&["FARO_DB", "VULN_RADAR_DB"])
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let target = data_dir.join("faro.db");
                let legacy = data_dir.join("vuln_radar.db");
                if !target.exists() && legacy.exists() {
                    let _ = std::fs::copy(&legacy, &target);
                }
                target
            });

        let reports_dir = env_var_any(&["FARO_REPORTS_DIR", "VULN_RADAR_REPORTS_DIR"])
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

        let sources_path = env_var_any(&["FARO_SOURCES", "VULN_RADAR_SOURCES"])
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| {
                probe_roots
                    .iter()
                    .map(|r| r.join("config").join("sources.json"))
                    .find(|p| p.is_file())
            });

        let prompts_dir = probe_roots
            .iter()
            .map(|r| r.join("config").join("prompts"))
            .find(|p| p.is_dir());

        Self {
            data_dir,
            db_path,
            reports_dir,
            sources_path,
            prompts_dir,
        }
    }

    /// Explicit data dir, used by tests and by callers that already resolved one.
    /// Kept consistent with `discover()`: the database is `faro.db`, not the
    /// pre-rename `vuln_radar.db`.
    pub fn from_data_dir(data_dir: impl AsRef<Path>) -> Self {
        let dir = data_dir.as_ref().to_path_buf();
        Self {
            db_path: dir.join("faro.db"),
            reports_dir: dir.join("reports"),
            sources_path: None,
            prompts_dir: None,
            data_dir: dir,
        }
    }
}

/// First non-empty value among `names`, checked in order.
/// Used to read `FARO_*` while still honouring pre-rename `VULN_RADAR_*`.
fn env_var_any(names: &[&str]) -> Option<String> {
    for n in names {
        if let Ok(v) = std::env::var(n) {
            if !v.trim().is_empty() {
                return Some(v);
            }
        }
    }
    None
}

pub fn default_user_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let base = PathBuf::from(home).join("Library").join("Application Support");
            return migrate_data_dir(base.join("VulnRadar"), base.join("Faro"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(local);
            return migrate_data_dir(base.join("VulnRadar"), base.join("Faro"));
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let base = PathBuf::from(xdg);
        return migrate_data_dir(base.join("vuln-radar"), base.join("faro"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let base = PathBuf::from(home).join(".local").join("share");
        return migrate_data_dir(base.join("vuln-radar"), base.join("faro"));
    }
    PathBuf::from("data")
}

/// Prefer the new directory, seeding it from the old one on first launch.
/// Copy rather than move: if the user rolls back a version, their old data is
/// still intact.
fn migrate_data_dir(legacy: PathBuf, current: PathBuf) -> PathBuf {
    if current.exists() || !legacy.exists() {
        return current;
    }
    if std::fs::create_dir_all(&current).is_err() {
        return legacy; // fall back rather than lose access to the data
    }
    if let Ok(entries) = std::fs::read_dir(&legacy) {
        for e in entries.flatten() {
            let src = e.path();
            let dst = current.join(e.file_name());
            if src.is_file() {
                let _ = std::fs::copy(&src, &dst);
            } else if src.is_dir() {
                let _ = copy_dir(&src, &dst);
            }
        }
    }
    current
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let p = e.path();
        let t = dst.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t)?;
        } else {
            std::fs::copy(&p, &t)?;
        }
    }
    Ok(())
}
