use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_SOURCES_JSON: &str = include_str!("../../../config/sources.json");
pub const DEFAULT_PROMPT_MD: &str = include_str!("../../../config/prompts/vuln_summary.md");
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

/// 提示词用途。Bot 只知道自己的类型，用途决定它能选哪些提示词。
pub const PURPOSE_SUMMARY: &str = "summary";
pub const PURPOSE_BRIEF: &str = "brief";
pub const PURPOSE_AGENT: &str = "agent";

pub fn purpose_of_bot_type(bot_type: &str) -> &'static str {    match bot_type {
        "vuln_radar" | "radar" | "sentinel" => PURPOSE_SUMMARY,
        "ai_brief" => PURPOSE_BRIEF,
        "agent_task" | "custom" => PURPOSE_AGENT,
        _ => PURPOSE_SUMMARY,
    }
}

/// 一套可复用的提示词。和模型连接同理：它属于工作台，不属于某个 Bot。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct PromptProfile {
    pub id: String,
    pub name: String,
    /// `summary` / `brief` / `agent`，决定它出现在哪一类 Bot 的选择列表里。
    pub purpose: String,
    pub text: String,
}

/// ai_brief 的默认系统提示词。以前它是写死在 `ai_brief.rs` 里的一行字面量，
/// 用户在界面上看不到也改不了。
pub const DEFAULT_BRIEF_PROMPT_MD: &str =
    "你是一个精准的自动化简报助手，请根据任务说明与参考材料输出条理清晰的中文 Markdown 报告。";

/// 首次启动时预置的三套提示词。
///
/// 不预置的话，全局「提示词」列表是空的，Bot 那边只显示「还没有这类提示词」——
/// 等于把"从零写一份提示词"这件事又丢回给用户。预置的内容就是程序内置的默认值，
/// 摆出来让人可以直接改。
pub fn default_prompt_profiles() -> Vec<PromptProfile> {
    vec![
        PromptProfile {
            id: "builtin_summary".to_string(),
            name: "内置 · 漏洞摘要".to_string(),
            purpose: PURPOSE_SUMMARY.to_string(),
            text: DEFAULT_PROMPT_MD.to_string(),
        },
        PromptProfile {
            id: "builtin_brief".to_string(),
            name: "内置 · 定时简报".to_string(),
            purpose: PURPOSE_BRIEF.to_string(),
            text: DEFAULT_BRIEF_PROMPT_MD.to_string(),
        },
        PromptProfile {
            id: "builtin_agent".to_string(),
            name: "内置 · Agent 交付规范".to_string(),
            purpose: PURPOSE_AGENT.to_string(),
            text: DEFAULT_AGENT_PROMPT_MD.to_string(),
        },
    ]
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
    /// `--model` 的取值；留空表示用该 CLI 的默认模型。
    pub model: String,
}

/// 解析后真正拿去执行的那一份。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedAgentRuntime {
    pub cli_id: String,
    pub command: String,
    pub model: String,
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

    /// 系统设置里维护的提示词。Bot 同样只引用 id。
    pub prompt_profiles: Vec<PromptProfile>,
    /// 兼容早期版本保存的共享 Agent 运行时。
    pub agent_runtimes: Vec<AgentRuntime>,
    /// 早期版本的共享默认运行时。
    pub default_agent_runtime_id: String,
    /// 派生值：当前 Bot 生效的运行时。不落盘。
    #[serde(skip)]
    pub agent_runtime: Option<ResolvedAgentRuntime>,
    /// 派生值：当前 Bot 生效的 Agent 交付规范（为空则回落到磁盘/内置默认）。
    #[serde(skip)]
    pub agent_system_prompt: String,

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
            prompt_profiles: Vec::new(),
            agent_runtimes: Vec::new(),
            default_agent_runtime_id: String::new(),
            agent_runtime: None,
            agent_system_prompt: String::new(),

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
