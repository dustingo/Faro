use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, Local, NaiveDateTime, TimeZone, Timelike};
pub use faro_core::agent_cli::{AgentModel, DetectedAgentCli};
pub use faro_core::chain::ChainEvent;
pub use faro_core::config::{
    AgentRuntime, AppSettings, DeliveryTarget, ResolvedAgentRuntime, RuntimePaths,
};
pub use faro_core::execution::Execution;
pub use faro_core::models::*;
pub use faro_core::pipeline::RunProgressEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n::{t, t_en, UiLanguage};

pub const DAILY_WEEKDAYS: [u8; 7] = [1, 2, 3, 4, 5, 6, 7];
pub const BUILDER_RUN_ID: i64 = -2;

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
    #[serde(skip)]
    pub summary_plain: String,
    pub focus_count: i64,
}

impl RunEntry {
    pub fn from_value(v: &Value) -> Option<Self> {
        let mut e: Self = serde_json::from_value(v.clone()).ok()?;
        e.summary_plain = crate::markdown::strip_markdown_excerpt(Some(&e.summary));
        Some(e)
    }

    pub fn from_index_record(r: faro_core::db::RunIndexRecord) -> Self {
        let summary_plain = crate::markdown::strip_markdown_excerpt(Some(&r.summary));
        Self {
            id: r.id,
            bot_id: r.bot_id,
            status: r.status,
            trigger_type: r.trigger_type,
            finished_at: r.finished_at,
            read: r.read,
            starred: r.starred,
            summary: r.summary,
            summary_plain,
            focus_count: r.focus_count,
        }
    }
}

impl crate::comparison::NoticeEntry for RunEntry {
    fn id(&self) -> i64 { self.id }
    fn status(&self) -> &str { &self.status }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CenterMode { Bot { bot_id: String }, BotBuilder, Inbox, Overview, Automations, Settings }

impl CenterMode {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Bot { .. } => "bot", Self::BotBuilder => "bot_builder", Self::Inbox => "inbox",
            Self::Overview => "overview", Self::Automations => "automations", Self::Settings => "settings",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub enum BuilderBundleStatus {
    #[default]
    Idle,
    Checking,
    Ready { bundle: faro_core::BotExportBundle, preview: faro_core::ImportPreview },
    Error(String),
}

#[derive(Debug, Clone, Default)]
pub struct BotBuilderState {
    pub selected_model: Option<FollowUpModel>,
    pub work_dir: Option<std::path::PathBuf>,
    pub bundle_stamp: Option<(u64, std::time::SystemTime)>,
    pub committed_stamp: Option<(u64, std::time::SystemTime)>,
    pub bundle_status: BuilderBundleStatus,
    pub bundle_dirty_since_import: bool,
    pub importing: bool,
    pub imported_bot_ids: Vec<String>,
    pub imported_schedule_ids: Vec<String>,
    pub bot_remaps: HashMap<String, String>,
    pub schedule_remaps: HashMap<String, String>,
    pub last_import_warnings: Vec<String>,
    pub details_expanded: bool,
}

impl BotBuilderState {
    pub fn reset_session(&mut self) {
        let selected_model = self.selected_model.take();
        *self = Self { selected_model, ..Self::default() };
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
    pub fn from_config(rt: &ResolvedAgentRuntime) -> Self {
        Self { cli_id: rt.cli_id.clone(), command: rt.command.clone(), model: rt.model.clone() }
    }
    pub fn to_resolved(&self) -> ResolvedAgentRuntime {
        ResolvedAgentRuntime { cli_id: self.cli_id.clone(), command: self.command.clone(), model: self.model.clone(), env: Default::default() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FollowUpModel { pub cli_id: String, pub model: String, pub command: String, pub runtime_id: Option<String> }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateMode { Ai, Script }

#[derive(Debug, Clone)]
pub struct CreateDraft {
    pub editing: Option<String>, pub execution: Execution, pub advanced: bool,
    pub original_params: Option<Value>, pub name: String, pub mode: CreateMode,
    pub instruction: String, pub command: String, pub args: String,
    pub runtime: Option<LocalModel>, pub daily: bool, pub custom_schedule: bool,
    pub time: String, pub pending: bool, pub error: String,
}

impl CreateDraft {
    pub fn new_empty() -> Self {
        Self {
            editing: None, execution: Execution::default(), advanced: false, original_params: None,
            name: String::new(), mode: CreateMode::Ai, instruction: String::new(),
            command: String::new(), args: String::new(), runtime: None, daily: false,
            custom_schedule: false, time: "09:00".into(), pending: false, error: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScheduleDraft {
    pub recurrence: Option<String>, pub id: String, pub name: String, pub enabled: bool,
    pub hour: u32, pub minute: u32, pub weekdays: Vec<u8>, pub bot_ids: Vec<String>, pub for_bot: bool,
    pub active_window_enabled: bool, pub active_start: String, pub active_end: String,
    pub missed_policy: String, pub ends_at: String,
}

#[derive(Debug, Clone)]
pub struct TerminalDockState {
    pub bot_id: String, pub bot_name: String, pub run_id: i64, pub run_time: String,
    pub cli_id: String, pub model: String, pub runtime_id: Option<String>, pub question: String,
    pub session_id: Option<String>, pub direct_session: Option<faro_core::agent_cli::RunCliSession>,
    pub resumed: Option<bool>, pub status: TerminalStatus, pub error: String,
    pub has_output: bool, pub layout: TerminalLayout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalStatus { Starting, Running, Exited, Error }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalLayout { Split, Focus, Fold }

impl TerminalLayout {
    pub fn as_str(self) -> &'static str {
        match self { Self::Split => "split", Self::Focus => "focus", Self::Fold => "fold" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainRelayState { pub from_bot_id: String, pub to_bot_id: String, pub phase: String, pub reason: String, pub item_count: usize, pub ts: i64 }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePulseState {
    pub phase: String,
    pub ts: i64,
    #[serde(default)]
    pub settled: bool,
}

#[derive(Debug, Clone)]
pub enum ContextAction {
    RunBot(String), StopBot(String), OpenInspector(String), EditBotTask(String),
    OpenBotSchedule(String), ExportBot { bot_id: String, with_chain: bool },
    ToggleBotEnabled { bot_id: String, enabled: bool }, AskDeleteBot(String),
    ManageSchedules, OpenCompare { run_id: i64, baseline: Option<i64> },
    CopyResult { bot_id: String, run_id: i64 }, ShowExecutionDetails,
    AskDeleteRun { bot_id: String, run_id: i64 }, ViewRunSnapshot { bot_id: String, run_id: i64 },
    CopyRunMarkdown { bot_id: String, run_id: i64 }, ToggleRunRead { bot_id: String, run_id: i64 },
    AskClearRuns(String), RunSchedule(String), EditSchedule(String),
    ToggleSchedule { schedule_id: String, enabled: bool }, AskDeleteSchedule(String),
    OpenBotBuilder, OpenCreateBot, OpenImportBots, ImportStarterTemplate(String), None,
}

#[derive(Debug, Clone)]
pub struct ContextMenuItem {
    pub label: String, pub icon: &'static str, pub action: ContextAction,
    pub danger: bool, pub disabled: bool, pub divider: bool,
}

impl ContextMenuItem {
    pub fn action(label: impl Into<String>, icon: &'static str, action: ContextAction) -> Self {
        Self { label: label.into(), icon, action, danger: false, disabled: false, divider: false }
    }
    pub fn danger(mut self) -> Self { self.danger = true; self }
    pub fn disabled(mut self, disabled: bool) -> Self { self.disabled = disabled; self }
    pub fn divider() -> Self {
        Self { label: String::new(), icon: "x", action: ContextAction::None, danger: false, disabled: false, divider: true }
    }
}

#[derive(Debug, Clone)]
pub struct ContextMenuState { pub x: f32, pub y: f32, pub header_title: String, pub header_sub: String, pub items: Vec<ContextMenuItem> }

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteBot(String), RunSchedule(String), DeleteSchedule(String), ClearRuns(String),
    DeleteRun { bot_id: String, run_id: i64 }, TerminalEnd { run_id: i64, edit: bool },
    TerminalRestart { run_id: i64 },
    TerminalSwitchModel { run_id: i64, model: FollowUpModel, anchor: Option<String> },
    TerminalSendNew { bot_id: String, run_id: i64, model: FollowUpModel, question: String },
}

#[derive(Debug, Clone)]
pub struct ConfirmDialogState { pub title: String, pub message: String, pub confirm_label: String, pub danger: bool, pub action: ConfirmAction }

#[derive(Debug, Clone)]
pub struct AttentionItem { pub bot_id: String, pub bot_name: String, pub title: String, pub tag: String, pub finding_id: Option<String>, pub run_id: Option<i64> }

#[derive(Debug, Clone, Default)]
pub struct ImportModalState { pub error: String, pub overwrite: bool, pub pending: bool }

#[derive(Debug, Clone)]
pub struct EditBotDraft { pub bot_id: String, pub avatar: String, pub name: String, pub description: String, pub spec: Option<BotSpec>, pub config: Option<BotConfig> }

#[derive(Debug, Clone)]
pub struct SchedulePreviewInfo { pub cadence: String, pub next_run: Option<String>, pub invalid_reason: Option<String> }

pub fn normalize_bot_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cli_task" => "cli_task", "agent_task" => "agent_task", _ => "custom",
    }
}

pub fn spec_of(bot: &BotRecord) -> BotSpec {
    let mut spec = bot.effective_spec();
    if spec.routes.is_empty() { spec.routes.push(RouteSpec::default()); }
    else { for r in &mut spec.routes { if r.mode != "always" { r.mode = "alerts".into(); } } }
    spec
}

pub fn empty_spec() -> BotSpec {
    BotSpec { sources: Vec::new(), judge: JudgeSpec::default(), routes: vec![RouteSpec::default()] }
}

pub fn parse_lines(raw: &str) -> Vec<String> {
    raw.split('\n').map(|s| s.trim().trim_end_matches('\r')).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

pub fn pad2(n: u32) -> String { format!("{n:02}") }

pub fn format_weekdays(lang: UiLanguage, wds: &[u8]) -> String {
    if wds.is_empty() { return t_en(lang, "未选星期", "No days selected"); }
    let mut sorted = wds.to_vec();
    sorted.sort_unstable(); sorted.dedup();
    if sorted.len() == 7 { return t_en(lang, "每天", "Every day"); }
    if sorted == [1, 2, 3, 4, 5] { return t_en(lang, "工作日", "Weekdays"); }
    if lang == UiLanguage::En {
        const EN: [&str; 8] = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        return sorted.iter().filter_map(|d| EN.get(*d as usize).copied()).collect::<Vec<_>>().join(", ");
    }
    const ZH: [&str; 8] = ["", "一", "二", "三", "四", "五", "六", "日"];
    format!("周{}", sorted.iter().filter_map(|d| ZH.get(*d as usize).copied()).collect::<Vec<_>>().join("、"))
}

pub fn schedule_label(lang: UiLanguage, s: &ScheduleRecord) -> String {
    let r = s.recurrence.as_str();
    let time = format!("{:02}:{:02}", s.hour, s.minute);
    let base = if let Some(rest) = r.strip_prefix("once:") { rest.replace('T', " ") }
    else if let Some(rest) = r.strip_prefix("monthly:") {
        if lang == UiLanguage::En { format!("Day {rest} · {time}") } else { format!("每月 {rest} 日 {time}") }
    }
    else if let Some(rest) = r.strip_prefix("cron:") { rest.to_string() }
    else if let Some(rest) = r.strip_prefix("interval:") {
        if lang == UiLanguage::En { format!("Every {rest} min") } else { format!("每 {rest} 分钟") }
    }
    else if s.weekdays.is_empty() { t_en(lang, "未选星期", "No days selected") }
    else { format!("{} {time}", format_weekdays(lang, &s.weekdays)) };
    match (s.active_start.as_deref().map(str::trim).filter(|v| !v.is_empty()), s.active_end.as_deref().map(str::trim).filter(|v| !v.is_empty())) {
        (Some(st), Some(en)) => format!("{base} · {st}–{en}"),
        _ => base,
    }
}

pub fn bot_schedule_label(lang: UiLanguage, schedules: &[ScheduleRecord], bot_id: &str) -> String {
    let linked: Vec<_> = schedules.iter().filter(|s| s.enabled && s.bot_ids.iter().any(|id| id == bot_id)).collect();
    if linked.is_empty() && schedules.iter().any(|s| s.bot_ids.iter().any(|id| id == bot_id)) {
        return t_en(lang, "计划已暂停", "Schedule paused");
    }
    if linked.len() > 1 {
        return if lang == UiLanguage::En { format!("{} schedules", linked.len()) } else { format!("{} 条定时", linked.len()) };
    }
    let Some(s) = linked.first() else { return t(lang, "手动运行"); };
    match s.next_run_at.get(5..16).map(|v| v.replace('T', " ")).filter(|v| !v.is_empty()) {
        Some(next) => format!("{} {next}", t(lang, "下次")),
        None => schedule_label(lang, s),
    }
}

pub fn run_status_label(lang: UiLanguage, status: &str) -> String {
    match status { "ok" => t(lang, "成功"), "partial" => t(lang, "部分完成"), "skipped" => t(lang, "已跳过"), _ => t(lang, "失败") }
}

pub fn unified_findings(run: &BotRunRecord) -> Vec<Finding> {
    run.output.payload.get("findings").and_then(Value::as_array)
        .map(|list| list.iter().filter_map(|v| serde_json::from_value(v.clone()).ok()).collect())
        .unwrap_or_default()
}

pub fn collect_attention_items(
    lang: UiLanguage, bots: &[BotRecord], latest_runs: &HashMap<String, BotRunRecord>, entries: &[RunEntry],
) -> Vec<AttentionItem> {
    let mut out = Vec::new();
    for bot in bots {
        let Some(run) = latest_runs.get(&bot.id) else { continue };
        if run.output.kind == "observation" {
            for f in unified_findings(run) {
                if !matches!(f.severity, Severity::High | Severity::Critical) { continue; }
                out.push(AttentionItem {
                    bot_id: bot.id.clone(), bot_name: bot.name.clone(),
                    title: format!("{} · {}", f.title, f.subject), tag: f.severity.as_str().into(),
                    finding_id: Some(format!("observation:{}", f.id)), run_id: None,
                });
            }
            if let Some(err) = run.error.as_ref().filter(|e| !e.trim().is_empty()) {
                out.push(AttentionItem { bot_id: bot.id.clone(), bot_name: bot.name.clone(), title: err.clone(), tag: t(lang, "数据源异常"), finding_id: None, run_id: None });
            }
        } else if run.status == "failed" {
            out.push(AttentionItem { bot_id: bot.id.clone(), bot_name: bot.name.clone(), title: run.error.clone().unwrap_or_else(|| t(lang, "运行失败")), tag: t(lang, "失败"), finding_id: None, run_id: None });
        }
    }
    for item in entries.iter().filter(|e| !e.read && matches!(e.status.as_str(), "failed" | "partial")) {
        if latest_runs.get(&item.bot_id).map(|r| r.id) == Some(item.id)
            && out.iter().any(|a| a.bot_id == item.bot_id && a.run_id.is_none()) { continue; }
        let bot_name = bots.iter().find(|b| b.id == item.bot_id).map(|b| b.name.clone()).unwrap_or_else(|| item.bot_id.clone());
        let stamp = item.finished_at.get(5..16).unwrap_or("").replace('T', " ");
        out.push(AttentionItem {
            bot_id: item.bot_id.clone(), bot_name,
            title: if item.summary.is_empty() { run_status_label(lang, &item.status) } else { item.summary.clone() },
            tag: format!("{stamp} · {}", run_status_label(lang, &item.status)),
            finding_id: None, run_id: Some(item.id),
        });
    }
    out
}

fn format_dt<Tz: TimeZone>(d: chrono::DateTime<Tz>) -> String {
    format!("{:02}-{:02} {:02}:{:02}", d.month(), d.day(), d.hour(), d.minute())
}

pub fn preview_schedule_trigger(
    lang: UiLanguage, recurrence: &str, hour: u32, minute: u32, weekdays: &[u8], enabled: bool, bot_count: usize,
) -> SchedulePreviewInfo {
    preview_schedule_trigger_with_policy(lang, recurrence, hour, minute, weekdays, enabled, bot_count, &SchedulePolicy::default())
}

#[allow(clippy::too_many_arguments)]
pub fn preview_schedule_trigger_with_policy(
    lang: UiLanguage, recurrence: &str, hour: u32, minute: u32, weekdays: &[u8],
    enabled: bool, bot_count: usize, policy: &SchedulePolicy,
) -> SchedulePreviewInfo {
    let now = Local::now();
    let time = format!("{hour:02}:{minute:02}");
    let r = recurrence.trim();
    let active = enabled && bot_count > 0;
    let info = |cadence: String, next_run: Option<String>, invalid_reason: Option<String>| SchedulePreviewInfo { cadence, next_run, invalid_reason };

    let ws = policy.active_start.as_deref().map(str::trim).filter(|v| !v.is_empty());
    let we = policy.active_end.as_deref().map(str::trim).filter(|v| !v.is_empty());
    let win_suffix = match (ws, we) { (Some(s), Some(e)) => format!(" · {s}–{e}"), _ => String::new() };
    let policy_err = if enabled {
        faro_core::recurrence::validate_policy("", hour, minute, &now.fixed_offset().to_rfc3339(), policy).err().map(|e| e.to_string())
    } else { None };

    if !r.is_empty() {
        let cadence = if let Some(raw) = r.strip_prefix("interval:") {
            let mins = raw.parse::<i64>().unwrap_or(-1);
            if mins < 1 { return info(t_en(lang, "间隔无效", "Invalid interval"), None, Some(t_en(lang, "请填写大于 0 的间隔", "Enter an interval greater than 0"))); }
            let base = if lang == UiLanguage::En { format!("Every {mins} min") } else { format!("每 {mins} 分钟") };
            let est = faro_core::recurrence::estimate_runs_per_day(mins as u32, ws, we)
                .map(|n| if lang == UiLanguage::En { format!(" (~{n}/day)") } else { format!("（约 {n} 次/天）") }).unwrap_or_default();
            format!("{base}{win_suffix}{est}")
        } else if let Some(raw) = r.strip_prefix("monthly:") {
            let day = raw.parse::<u32>().unwrap_or(0);
            let c = if lang == UiLanguage::En { format!("Day {day} · {time}") } else { format!("每月 {day} 日 {time}") };
            if !(1..=31).contains(&day) { return info(c, None, Some(t_en(lang, "日期需在 1 至 31 之间", "Day must be between 1 and 31"))); }
            c
        } else if let Some(raw) = r.strip_prefix("once:") {
            let c = if raw.is_empty() { t_en(lang, "仅一次", "Once") } else { raw.replace('T', " ") };
            if raw.is_empty() { return info(c, None, Some(t_en(lang, "请选择运行日期与时间", "Choose a date and time"))); }
            let parsed = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M").or_else(|_| NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S"));
            let Some(cand) = parsed.ok().and_then(|n| Local.from_local_datetime(&n).earliest()) else {
                return info(c, None, Some(t_en(lang, "日期时间格式无效", "Invalid date and time")));
            };
            if active && cand <= now { return info(c, None, Some(t_en(lang, "所选时间已过", "Selected time is in the past"))); }
            c
        } else if let Some(raw) = r.strip_prefix("cron:") {
            let expr = raw.trim();
            let c = if expr.is_empty() { "Cron".into() } else { format!("Cron · {expr}{win_suffix}") };
            if expr.split_whitespace().count() != 5 {
                return info(c, None, Some(t_en(lang, "Cron 表达式需要 5 段（分 时 日 月 星期）", "Cron expression requires 5 fields")));
            }
            c
        } else { r.to_string() };

        if !r.starts_with("once:") {
            if let Some(err) = policy_err { return info(cadence, None, Some(err)); }
        }
        if !active { return info(cadence, None, None); }
        let rec = ScheduleRecord {
            id: String::new(), name: String::new(), enabled, hour, minute, weekdays: weekdays.to_vec(),
            bot_ids: Vec::new(), recurrence: r.to_string(), last_run_date: None, last_run_at: None,
            last_status: None, next_run_at: String::new(), created_at: String::new(),
            updated_at: now.fixed_offset().to_rfc3339(),
            active_start: ws.map(str::to_string), active_end: we.map(str::to_string),
            missed_policy: policy.missed_policy.clone(),
            ends_at: (!r.starts_with("once:")).then(|| policy.ends_at.clone()).flatten(),
            ..Default::default()
        };
        let next_run = faro_core::recurrence::next(now.fixed_offset(), &rec).map(format_dt)
            .or_else(|| r.starts_with("cron:").then(|| t_en(lang, "按 Cron 触发", "Triggered by cron")));
        return info(cadence, next_run, None);
    }

    if weekdays.is_empty() {
        return info(t_en(lang, "未选星期", "No days selected"), None,
            enabled.then(|| t_en(lang, "请至少选择一天，或关闭「启用定时」保存为暂停", "Select at least one weekday, or disable to save paused")));
    }
    let cadence = format!("{} {time}", format_weekdays(lang, weekdays));
    if let Some(err) = policy_err { return info(cadence, None, Some(err)); }
    if !active { return info(cadence, None, None); }
    let allowed: HashSet<u8> = weekdays.iter().copied().collect();
    let end_dt = policy.ends_at.as_deref().and_then(|e| faro_core::recurrence::parse_ends_at(e, *now.fixed_offset().offset()));
    let next_run = (0..=7).find_map(|off| {
        let d = now.date_naive() + Duration::days(off);
        if !allowed.contains(&(d.weekday().number_from_monday() as u8)) { return None; }
        Local.from_local_datetime(&d.and_hms_opt(hour, minute, 0)?).earliest()
            .filter(|dt| *dt > now && end_dt.is_none_or(|e| dt.fixed_offset() <= e))
            .map(format_dt)
    });
    info(cadence, next_run, None)
}

pub fn saved_run_session(run: &BotRunRecord) -> Option<(String, String)> {
    faro_core::agent_cli::extract_run_session(run).map(|s| (s.cli_id, s.model))
}

pub fn extract_run_error_text(lang: UiLanguage, run: &BotRunRecord) -> (String, String, Option<i64>, Option<i64>, i64) {
    let obs = run.output.payload.get("observations").and_then(Value::as_array);
    let first = obs.and_then(|a| a.first()).and_then(|o| o.get("payload"));
    let exit_code = first.and_then(|p| p.get("exit_code")).and_then(Value::as_i64);
    let duration_ms = first.and_then(|p| p.get("duration_ms")).and_then(Value::as_i64);
    let attempts = first.and_then(|p| p.get("attempts")).and_then(Value::as_i64).unwrap_or(0);
    let mut parts = Vec::new();
    let push_uniq = |parts: &mut Vec<String>, s: &str, dedup: bool| {
        let t = s.trim();
        if !t.is_empty() && (!dedup || !parts.iter().any(|x| x == t)) { parts.push(t.to_string()); }
    };
    if let Some(e) = run.error.as_deref() { push_uniq(&mut parts, e, false); }
    for item in obs.into_iter().flatten() {
        let p = item.get("payload");
        if let Some(s) = p.and_then(|v| v.get("stderr")).and_then(Value::as_str) { push_uniq(&mut parts, s, false); }
        if let Some(e) = p.and_then(|v| v.get("error")).and_then(Value::as_str) { push_uniq(&mut parts, e, true); }
    }
    for step in run.output.payload.get("steps").and_then(Value::as_array).into_iter().flatten() {
        if step.get("status").and_then(Value::as_str) == Some("ok") { continue; }
        let msg = ["tool_name", "error", "stderr"].iter()
            .filter_map(|k| step.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
            .collect::<Vec<_>>().join(": ");
        push_uniq(&mut parts, &msg, false);
    }
    let full = if !parts.is_empty() { parts.join("\n\n") }
        else if !run.output.summary.trim().is_empty() { run.output.summary.clone() }
        else { t(lang, "运行失败") };
    let mut summary = full.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).take(4).collect::<Vec<_>>().join("\n");
    if summary.chars().count() > 320 { summary = format!("{}…", summary.chars().take(320).collect::<String>()); }
    (summary, full, exit_code, duration_ms, attempts)
}

pub fn progress_step_index(logs: &[RunProgressEvent]) -> usize {
    match logs.last().map(|l| l.phase.as_str()) { Some("notify" | "complete") => 2, Some("judge" | "output") => 1, _ => 0 }
}

pub fn progress_phase_label(lang: UiLanguage, step: usize) -> String {
    match step { 2.. => t(lang, "生成结果"), 1 => t_en(lang, "处理任务", "Process"), _ => t_en(lang, "开始执行", "Start") }
}

pub fn format_elapsed_seconds(started_at_ms: i64) -> String {
    if started_at_ms <= 0 { return "0s".into(); }
    let secs = ((now_ms() - started_at_ms) / 1000).max(0);
    if secs < 60 { format!("{secs}s") } else { format!("{}m {:02}s", secs / 60, secs % 60) }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn format_time_slice(raw: &str) -> String { raw.replace('T', " ") }
