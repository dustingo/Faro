use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike};
pub use faro_core::models::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use faro_core::agent_cli::{AgentModel, DetectedAgentCli};
pub use faro_core::chain::ChainEvent;
pub use faro_core::config::{
    AgentRuntime, AppSettings, DeliveryTarget, ResolvedAgentRuntime, RuntimePaths,
};
pub use faro_core::execution::Execution;
pub use faro_core::pipeline::RunProgressEvent;

use crate::i18n::{t, t_en, UiLanguage};

pub const DAILY_WEEKDAYS: [u8; 7] = [1, 2, 3, 4, 5, 6, 7];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RunEntry {
    pub id: i64,
    pub bot_id: String,
    pub status: String,
    pub trigger_type: String,
    pub finished_at: String,
    pub read: bool,
    pub starred: bool,
    pub summary: String,
    pub focus_count: i64,
}

impl RunEntry {
    pub fn from_value(v: &Value) -> Option<Self> {
        serde_json::from_value(v.clone()).ok()
    }

    pub fn from_index_record(r: faro_core::db::RunIndexRecord) -> Self {
        Self {
            id: r.id,
            bot_id: r.bot_id,
            status: r.status,
            trigger_type: r.trigger_type,
            finished_at: r.finished_at,
            read: r.read,
            starred: r.starred,
            summary: r.summary,
            focus_count: r.focus_count,
        }
    }
}

impl crate::comparison::NoticeEntry for RunEntry {
    fn id(&self) -> i64 {
        self.id
    }
    fn status(&self) -> &str {
        &self.status
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CenterMode {
    Bot { bot_id: String },
    BotBuilder,
    Inbox,
    Overview,
    Automations,
    Settings,
}

impl CenterMode {
    pub fn kind(&self) -> &'static str {
        match self {
            CenterMode::Bot { .. } => "bot",
            CenterMode::BotBuilder => "bot_builder",
            CenterMode::Inbox => "inbox",
            CenterMode::Overview => "overview",
            CenterMode::Automations => "automations",
            CenterMode::Settings => "settings",
        }
    }
}

pub const BUILDER_RUN_ID: i64 = -2;

#[derive(Debug, Clone)]
pub enum BuilderBundleStatus {
    Idle,
    Checking,
    Ready {
        bundle: faro_core::BotExportBundle,
        preview: faro_core::ImportPreview,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct BotBuilderState {
    pub selected_model: Option<FollowUpModel>,
    pub work_dir: Option<std::path::PathBuf>,
    pub bundle_stamp: Option<(u64, std::time::SystemTime)>,
    pub bundle_status: BuilderBundleStatus,
    pub bundle_dirty_since_import: bool,
    pub importing: bool,
    pub imported_bot_ids: Vec<String>,
    pub imported_schedule_ids: Vec<String>,
    pub bot_remaps: std::collections::HashMap<String, String>,
    pub schedule_remaps: std::collections::HashMap<String, String>,
    pub last_import_warnings: Vec<String>,
    pub details_expanded: bool,
}

impl Default for BotBuilderState {
    fn default() -> Self {
        Self {
            selected_model: None,
            work_dir: None,
            bundle_stamp: None,
            bundle_status: BuilderBundleStatus::Idle,
            bundle_dirty_since_import: false,
            importing: false,
            imported_bot_ids: Vec::new(),
            imported_schedule_ids: Vec::new(),
            bot_remaps: std::collections::HashMap::new(),
            schedule_remaps: std::collections::HashMap::new(),
            last_import_warnings: Vec::new(),
            details_expanded: false,
        }
    }
}

impl BotBuilderState {
    pub fn reset_session(&mut self) {
        self.work_dir = None;
        self.bundle_stamp = None;
        self.bundle_status = BuilderBundleStatus::Idle;
        self.bundle_dirty_since_import = false;
        self.importing = false;
        self.imported_bot_ids.clear();
        self.imported_schedule_ids.clear();
        self.bot_remaps.clear();
        self.schedule_remaps.clear();
        self.last_import_warnings.clear();
        self.details_expanded = false;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct LocalModel {
    pub cli_id: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub model: String,
}

impl LocalModel {
    pub fn from_config(runtime: &ResolvedAgentRuntime) -> Self {
        Self {
            cli_id: runtime.cli_id.clone(),
            command: runtime.command.clone(),
            model: runtime.model.clone(),
        }
    }
    pub fn to_resolved(&self) -> ResolvedAgentRuntime {
        ResolvedAgentRuntime {
            cli_id: self.cli_id.clone(),
            command: self.command.clone(),
            model: self.model.clone(),
            env: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FollowUpModel {
    pub cli_id: String,
    pub model: String,
    pub command: String,
    pub runtime_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateMode {
    Ai,
    Script,
}

#[derive(Debug, Clone)]
pub struct CreateDraft {
    pub editing: Option<String>,
    pub execution: Execution,
    pub advanced: bool,
    pub original_params: Option<Value>,
    pub name: String,
    pub mode: CreateMode,
    pub instruction: String,
    pub command: String,
    pub args: String,
    pub runtime: Option<LocalModel>,
    pub daily: bool,
    pub custom_schedule: bool,
    pub time: String,
    pub pending: bool,
    pub error: String,
}

impl CreateDraft {
    pub fn new_empty() -> Self {
        Self {
            editing: None,
            execution: Execution::default(),
            advanced: false,
            original_params: None,
            name: String::new(),
            mode: CreateMode::Ai,
            instruction: String::new(),
            command: String::new(),
            args: String::new(),
            runtime: None,
            daily: false,
            custom_schedule: false,
            time: "09:00".to_string(),
            pending: false,
            error: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScheduleDraft {
    pub recurrence: Option<String>,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub hour: u32,
    pub minute: u32,
    pub weekdays: Vec<u8>,
    pub bot_ids: Vec<String>,
    pub for_bot: bool,
}

#[derive(Debug, Clone)]
pub struct TerminalDockState {
    pub bot_id: String,
    pub bot_name: String,
    pub run_id: i64,
    pub run_time: String,
    pub cli_id: String,
    pub model: String,
    pub runtime_id: Option<String>,
    pub question: String,
    pub session_id: Option<String>,
    pub direct_session: Option<faro_core::agent_cli::RunCliSession>,
    pub resumed: Option<bool>,
    pub status: TerminalStatus,
    pub error: String,
    pub has_output: bool,
    pub layout: TerminalLayout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalStatus {
    Starting,
    Running,
    Exited,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalLayout {
    Split,
    Focus,
    Fold,
}

impl TerminalLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            TerminalLayout::Split => "split",
            TerminalLayout::Focus => "focus",
            TerminalLayout::Fold => "fold",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainRelayState {
    pub from_bot_id: String,
    pub to_bot_id: String,
    pub phase: String, // relaying | streaming | done | skipped
    pub reason: String,
    pub item_count: usize,
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePulseState {
    pub phase: String, // sending | receiving | done | skipped
    pub ts: i64,
}

#[derive(Debug, Clone)]
pub enum ContextAction {
    RunBot(String),
    StopBot(String),
    OpenInspector(String),
    EditBotTask(String),
    OpenBotSchedule(String),
    ExportBot { bot_id: String, with_chain: bool },
    ToggleBotEnabled { bot_id: String, enabled: bool },
    AskDeleteBot(String),
    ManageSchedules,
    OpenCompare { run_id: i64, baseline: Option<i64> },
    CopyResult { bot_id: String, run_id: i64 },
    ShowExecutionDetails,
    AskDeleteRun { bot_id: String, run_id: i64 },
    ViewRunSnapshot { bot_id: String, run_id: i64 },
    CopyRunMarkdown { bot_id: String, run_id: i64 },
    ToggleRunRead { bot_id: String, run_id: i64 },
    AskClearRuns(String),
    RunSchedule(String),
    EditSchedule(String),
    ToggleSchedule { schedule_id: String, enabled: bool },
    AskDeleteSchedule(String),
    None,
}

#[derive(Debug, Clone)]
pub struct ContextMenuItem {
    pub label: String,
    pub icon: &'static str,
    pub action: ContextAction,
    pub danger: bool,
    pub disabled: bool,
    pub divider: bool,
}

impl ContextMenuItem {
    pub fn action(label: impl Into<String>, icon: &'static str, action: ContextAction) -> Self {
        Self {
            label: label.into(),
            icon,
            action,
            danger: false,
            disabled: false,
            divider: false,
        }
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn divider() -> Self {
        Self {
            label: String::new(),
            icon: "x",
            action: ContextAction::None,
            danger: false,
            disabled: false,
            divider: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub header_title: String,
    pub header_sub: String,
    pub items: Vec<ContextMenuItem>,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteBot(String),
    RunSchedule(String),
    DeleteSchedule(String),
    ClearRuns(String),
    DeleteRun { bot_id: String, run_id: i64 },
    TerminalEnd { run_id: i64, edit: bool },
    TerminalRestart { run_id: i64 },
    TerminalSwitchModel { run_id: i64, model: FollowUpModel, anchor: Option<String> },
    TerminalSendNew { bot_id: String, run_id: i64, model: FollowUpModel, question: String },
}

#[derive(Debug, Clone)]
pub struct ConfirmDialogState {
    pub title: String,
    pub message: String,
    pub confirm_label: String,
    pub danger: bool,
    pub action: ConfirmAction,
}

#[derive(Debug, Clone)]
pub struct AttentionItem {
    pub bot_id: String,
    pub bot_name: String,
    pub title: String,
    pub tag: String,
    pub finding_id: Option<String>,
    pub run_id: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct ImportModalState {
    pub error: String,
    pub overwrite: bool,
    pub pending: bool,
}

#[derive(Debug, Clone)]
pub struct EditBotDraft {
    pub bot_id: String,
    pub avatar: String,
    pub name: String,
    pub description: String,
    pub spec: Option<BotSpec>,
    pub config: Option<BotConfig>,
}

pub fn normalize_bot_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cli_task" => "cli_task",
        "agent_task" => "agent_task",
        _ => "custom",
    }
}

pub fn spec_of(bot: &BotRecord) -> BotSpec {
    let mut spec = bot.effective_spec();
    if spec.routes.is_empty() {
        spec.routes.push(RouteSpec::default());
    } else {
        for route in &mut spec.routes {
            if route.mode != "always" {
                route.mode = "alerts".to_string();
            }
        }
    }
    spec
}

pub fn empty_spec() -> BotSpec {
    BotSpec {
        sources: Vec::new(),
        judge: JudgeSpec::default(),
        routes: vec![RouteSpec::default()],
    }
}

pub fn parse_lines(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(|s| s.trim().trim_end_matches('\r'))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn pad2(n: u32) -> String {
    format!("{n:02}")
}

pub fn format_weekdays(lang: UiLanguage, wds: &[u8]) -> String {
    if wds.is_empty() {
        return t_en(lang, "未选星期", "No days selected");
    }
    let mut sorted = wds.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() == 7 {
        return t_en(lang, "每天", "Every day");
    }
    if sorted == [1, 2, 3, 4, 5] {
        return t_en(lang, "工作日", "Weekdays");
    }
    if lang == UiLanguage::En {
        let names = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        return sorted
            .iter()
            .filter_map(|d| names.get(*d as usize).copied())
            .collect::<Vec<_>>()
            .join(", ");
    }
    let names = ["", "一", "二", "三", "四", "五", "六", "日"];
    let joined = sorted
        .iter()
        .filter_map(|d| names.get(*d as usize).copied())
        .collect::<Vec<_>>()
        .join("、");
    format!("周{joined}")
}

pub fn schedule_label(lang: UiLanguage, schedule: &ScheduleRecord) -> String {
    let r = schedule.recurrence.as_str();
    let time = format!("{:02}:{:02}", schedule.hour, schedule.minute);
    if let Some(rest) = r.strip_prefix("once:") {
        return rest.replace('T', " ");
    }
    if let Some(rest) = r.strip_prefix("monthly:") {
        return if lang == UiLanguage::En {
            format!("Day {rest} · {time}")
        } else {
            format!("每月 {rest} 日 {time}")
        };
    }
    if let Some(rest) = r.strip_prefix("cron:") {
        return rest.to_string();
    }
    if let Some(rest) = r.strip_prefix("interval:") {
        return if lang == UiLanguage::En {
            format!("Every {rest} min")
        } else {
            format!("每 {rest} 分钟")
        };
    }
    if schedule.weekdays.is_empty() {
        return t_en(lang, "未选星期", "No days selected");
    }
    format!("{} {time}", format_weekdays(lang, &schedule.weekdays))
}

pub fn bot_schedule_label(lang: UiLanguage, schedules: &[ScheduleRecord], bot_id: &str) -> String {
    let linked: Vec<&ScheduleRecord> = schedules
        .iter()
        .filter(|s| s.enabled && s.bot_ids.iter().any(|id| id == bot_id))
        .collect();
    if linked.is_empty() && schedules.iter().any(|s| s.bot_ids.iter().any(|id| id == bot_id)) {
        return t_en(lang, "计划已暂停", "Schedule paused");
    }
    if linked.len() != 1 {
        if !linked.is_empty() {
            return if lang == UiLanguage::En {
                format!("{} schedules", linked.len())
            } else {
                format!("{} 条定时", linked.len())
            };
        }
        return t(lang, "手动运行");
    }
    let s = linked[0];
    let next = s.next_run_at.get(5..16).map(|v| v.replace('T', " "));
    match next {
        Some(next) if !next.is_empty() => format!("{} {next}", t(lang, "下次")),
        _ => schedule_label(lang, s),
    }
}

pub fn run_status_label(lang: UiLanguage, status: &str) -> String {
    match status {
        "ok" => t(lang, "成功"),
        "partial" => t(lang, "部分完成"),
        "skipped" => t(lang, "已跳过"),
        _ => t(lang, "失败"),
    }
}

pub fn unified_findings(run: &BotRunRecord) -> Vec<Finding> {
    let Some(list) = run.output.payload.get("findings").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| serde_json::from_value::<Finding>(v.clone()).ok())
        .collect()
}

pub fn collect_attention_items(
    lang: UiLanguage,
    bots: &[BotRecord],
    latest_runs: &HashMap<String, BotRunRecord>,
    entries: &[RunEntry],
) -> Vec<AttentionItem> {
    let mut out = Vec::new();
    for bot in bots {
        let Some(run) = latest_runs.get(&bot.id) else {
            continue;
        };
        if run.output.kind == "observation" {
            for finding in unified_findings(run) {
                if finding.severity != Severity::High && finding.severity != Severity::Critical {
                    continue;
                }
                out.push(AttentionItem {
                    bot_id: bot.id.clone(),
                    bot_name: bot.name.clone(),
                    title: format!("{} · {}", finding.title, finding.subject),
                    tag: finding.severity.as_str().to_string(),
                    finding_id: Some(format!("observation:{}", finding.id)),
                    run_id: None,
                });
            }
            if let Some(err) = run.error.as_ref().filter(|e| !e.trim().is_empty()) {
                out.push(AttentionItem {
                    bot_id: bot.id.clone(),
                    bot_name: bot.name.clone(),
                    title: err.clone(),
                    tag: t(lang, "数据源异常"),
                    finding_id: None,
                    run_id: None,
                });
            }
        } else if run.status == "failed" {
            out.push(AttentionItem {
                bot_id: bot.id.clone(),
                bot_name: bot.name.clone(),
                title: run.error.clone().unwrap_or_else(|| t(lang, "运行失败")),
                tag: t(lang, "失败"),
                finding_id: None,
                run_id: None,
            });
        }
    }
    for item in entries {
        if item.read || !matches!(item.status.as_str(), "failed" | "partial") {
            continue;
        }
        let latest_same = latest_runs.get(&item.bot_id).map(|r| r.id) == Some(item.id);
        if latest_same && out.iter().any(|a| a.bot_id == item.bot_id && a.run_id.is_none()) {
            continue;
        }
        let bot_name = bots
            .iter()
            .find(|b| b.id == item.bot_id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| item.bot_id.clone());
        let stamp = item
            .finished_at
            .get(5..16)
            .unwrap_or("")
            .replace('T', " ");
        out.push(AttentionItem {
            bot_id: item.bot_id.clone(),
            bot_name,
            title: if item.summary.is_empty() {
                run_status_label(lang, &item.status)
            } else {
                item.summary.clone()
            },
            tag: format!("{stamp} · {}", run_status_label(lang, &item.status)),
            finding_id: None,
            run_id: Some(item.id),
        });
    }
    out
}

#[derive(Debug, Clone)]
pub struct SchedulePreviewInfo {
    pub cadence: String,
    pub next_run: Option<String>,
    pub invalid_reason: Option<String>,
}

fn format_dt(d: chrono::DateTime<Local>) -> String {
    format!(
        "{:02}-{:02} {:02}:{:02}",
        d.month(),
        d.day(),
        d.hour(),
        d.minute()
    )
}

pub fn preview_schedule_trigger(
    lang: UiLanguage,
    recurrence: &str,
    hour: u32,
    minute: u32,
    weekdays: &[u8],
    enabled: bool,
    bot_count: usize,
) -> SchedulePreviewInfo {
    let now = Local::now();
    let time = format!("{hour:02}:{minute:02}");
    let r = recurrence.trim();
    if let Some(raw) = r.strip_prefix("interval:") {
        let mins = raw.parse::<i64>().unwrap_or(-1);
        let cadence = if mins >= 1 {
            if lang == UiLanguage::En {
                format!("Every {mins} min")
            } else {
                format!("每 {mins} 分钟")
            }
        } else {
            t_en(lang, "间隔无效", "Invalid interval")
        };
        if mins < 1 {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(lang, "请填写大于 0 的间隔", "Enter an interval greater than 0")),
            };
        }
        if !enabled || bot_count == 0 {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: None,
            };
        }
        let next = now + Duration::minutes(mins);
        return SchedulePreviewInfo {
            cadence,
            next_run: Some(format_dt(next)),
            invalid_reason: None,
        };
    }
    if let Some(raw) = r.strip_prefix("monthly:") {
        let day = raw.parse::<u32>().unwrap_or(0);
        let cadence = if lang == UiLanguage::En {
            format!("Day {day} · {time}")
        } else {
            format!("每月 {day} 日 {time}")
        };
        if !(1..=31).contains(&day) {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(lang, "日期需在 1 至 31 之间", "Day must be between 1 and 31")),
            };
        }
        if !enabled || bot_count == 0 {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: None,
            };
        }
        for m_off in 0..=12i32 {
            let base = now.with_day(1).unwrap_or(now);
            let ym = add_months(base.year(), base.month() as i32 - 1 + m_off);
            if let Some(date) = NaiveDate::from_ymd_opt(ym.0, ym.1 as u32, day) {
                if let Some(naive) = date.and_hms_opt(hour, minute, 0) {
                    if let Some(dt) = Local.from_local_datetime(&naive).earliest() {
                        // Use simpler construction via from_local_datetime through chrono::TimeZone
                        if dt.date_naive().day() == day && dt > now {
                            return SchedulePreviewInfo {
                                cadence,
                                next_run: Some(format_dt(dt)),
                                invalid_reason: None,
                            };
                        }
                    }
                }
            }
        }
        return SchedulePreviewInfo {
            cadence,
            next_run: None,
            invalid_reason: None,
        };
    }
    if let Some(raw) = r.strip_prefix("once:") {
        let cadence = if raw.is_empty() {
            t_en(lang, "仅一次", "Once")
        } else {
            raw.replace('T', " ")
        };
        if raw.is_empty() {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(lang, "请选择运行日期与时间", "Choose a date and time")),
            };
        }
        let parsed = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M")
            .or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S"));
        let Ok(naive) = parsed else {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(lang, "日期时间格式无效", "Invalid date and time")),
            };
        };
        let cand = Local.from_local_datetime(&naive).earliest();
        let Some(cand) = cand else {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(lang, "日期时间格式无效", "Invalid date and time")),
            };
        };
        if !enabled || bot_count == 0 {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: None,
            };
        }
        if cand <= now {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(lang, "所选时间已过", "Selected time is in the past")),
            };
        }
        return SchedulePreviewInfo {
            cadence,
            next_run: Some(format_dt(cand)),
            invalid_reason: None,
        };
    }
    if let Some(raw) = r.strip_prefix("cron:") {
        let expr = raw.trim();
        let cadence = if expr.is_empty() {
            "Cron".to_string()
        } else {
            format!("Cron · {expr}")
        };
        if expr.is_empty() || expr.split_whitespace().count() != 5 {
            return SchedulePreviewInfo {
                cadence,
                next_run: None,
                invalid_reason: Some(t_en(
                    lang,
                    "Cron 表达式需要 5 段（分 时 日 月 星期）",
                    "Cron expression requires 5 fields",
                )),
            };
        }
        return SchedulePreviewInfo {
            cadence,
            next_run: if enabled && bot_count > 0 {
                Some(t_en(lang, "按 Cron 触发", "Triggered by cron"))
            } else {
                None
            },
            invalid_reason: None,
        };
    }
    // Weekly mode
    let cadence = format!("{} {time}", format_weekdays(lang, weekdays));
    if weekdays.is_empty() {
        return SchedulePreviewInfo {
            cadence: t_en(lang, "未选星期", "No days selected"),
            next_run: None,
            invalid_reason: if enabled {
                Some(t_en(
                    lang,
                    "请至少选择一天，或关闭「启用定时」保存为暂停",
                    "Select at least one weekday, or disable to save paused",
                ))
            } else {
                None
            },
        };
    }
    if !enabled || bot_count == 0 {
        return SchedulePreviewInfo {
            cadence,
            next_run: None,
            invalid_reason: None,
        };
    }
    let allowed: HashSet<u8> = weekdays.iter().copied().collect();
    for offset in 0..=7 {
        let date = now.date_naive() + Duration::days(offset);
        let iso_day = date.weekday().number_from_monday() as u8;
        if !allowed.contains(&iso_day) {
            continue;
        }
        if let Some(naive) = date.and_hms_opt(hour, minute, 0) {
            if let Some(dt) = Local.from_local_datetime(&naive).earliest() {
                if dt > now {
                    return SchedulePreviewInfo {
                        cadence,
                        next_run: Some(format_dt(dt)),
                        invalid_reason: None,
                    };
                }
            }
        }
    }
    SchedulePreviewInfo {
        cadence,
        next_run: None,
        invalid_reason: None,
    }
}

fn add_months(year: i32, month0: i32) -> (i32, i32) {
    let y = year + month0.div_euclid(12);
    let m = month0.rem_euclid(12) + 1;
    (y, m)
}

use chrono::TimeZone;

pub fn saved_run_session(run: &BotRunRecord) -> Option<(String, String)> {
    if let Some(obs) = run.output.payload.get("observations").and_then(|v| v.as_array()) {
        for item in obs {
            if let Some(s) = item.get("payload").and_then(|p| p.get("session")) {
                if let (Some(cli), Some(sid)) = (
                    s.get("cli_id").and_then(|v| v.as_str()),
                    s.get("session_id").and_then(|v| v.as_str()),
                ) {
                    if !cli.is_empty() && !sid.is_empty() {
                        let model = s
                            .get("model")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        return Some((cli.to_string(), model));
                    }
                }
            }
        }
    }
    let s = run.output.payload.get("session")?;
    let cli = s.get("cli_id").and_then(|v| v.as_str())?;
    if cli.is_empty() {
        return None;
    }
    let model = s
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Some((cli.to_string(), model))
}

pub fn extract_run_error_text(lang: UiLanguage, run: &BotRunRecord) -> (String, String, Option<i64>, Option<i64>, i64) {
    let obs = run
        .output
        .payload
        .get("observations")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let first_payload = obs
        .first()
        .and_then(|o| o.get("payload"))
        .cloned()
        .unwrap_or(Value::Null);
    let exit_code = first_payload.get("exit_code").and_then(|v| v.as_i64());
    let duration_ms = first_payload.get("duration_ms").and_then(|v| v.as_i64());
    let attempts = first_payload
        .get("attempts")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    let mut parts: Vec<String> = Vec::new();
    if let Some(err) = run.error.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        parts.push(err.to_string());
    }
    for item in &obs {
        let p = item.get("payload").cloned().unwrap_or(Value::Null);
        if let Some(stderr) = p.get("stderr").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(stderr.to_string());
        }
        if let Some(err) = p.get("error").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
            if !parts.iter().any(|existing| existing == err) {
                parts.push(err.to_string());
            }
        }
    }
    if let Some(steps) = run.output.payload.get("steps").and_then(|v| v.as_array()) {
        for step in steps {
            if step.get("status").and_then(|v| v.as_str()) != Some("ok") {
                let tool = step.get("tool_name").and_then(|v| v.as_str()).unwrap_or("");
                let err = step.get("error").and_then(|v| v.as_str()).unwrap_or("");
                let stderr = step.get("stderr").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
                let msg = [tool, err, stderr]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(": ");
                if !msg.is_empty() {
                    parts.push(msg);
                }
            }
        }
    }
    let full = if parts.is_empty() {
        if run.output.summary.trim().is_empty() {
            t(lang, "运行失败")
        } else {
            run.output.summary.clone()
        }
    } else {
        parts.join("\n\n")
    };
    let summary = full
        .lines()
        .map(|l| l.trim_end())
        .filter(|l| !l.trim().is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join("\n");
    let summary = if summary.chars().count() > 320 {
        let cut: String = summary.chars().take(320).collect();
        format!("{cut}…")
    } else {
        summary
    };
    (summary, full, exit_code, duration_ms, attempts)
}

pub fn progress_step_index(logs: &[RunProgressEvent]) -> usize {
    let Some(last) = logs.last() else {
        return 0;
    };
    match last.phase.as_str() {
        "notify" | "complete" => 2,
        "judge" | "output" => 1,
        _ => 0,
    }
}

pub fn progress_phase_label(lang: UiLanguage, step: usize) -> String {
    if step >= 2 {
        t(lang, "生成结果")
    } else if step == 1 {
        t_en(lang, "处理任务", "Process")
    } else {
        t_en(lang, "开始执行", "Start")
    }
}

pub fn format_elapsed_seconds(started_at_ms: i64) -> String {
    if started_at_ms <= 0 {
        return "0s".into();
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(started_at_ms);
    let secs = ((now_ms - started_at_ms) / 1000).max(0);
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn format_time_slice(raw: &str) -> String {
    raw.replace('T', " ")
}
