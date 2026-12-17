use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Entity, FocusHandle, Focusable, Window};
use gpui_component::input::{InputEvent, InputState, TextareaState};

use crate::bridge::{Bridge, BridgeEvent, BootstrapPayload};
use crate::i18n::UiLanguage;
use crate::models::*;
use crate::prefs::GuiPrefs;

#[derive(Clone)]
pub enum InputRef {
    Single(Entity<InputState>),
    Multi(Entity<TextareaState>),
}

impl InputRef {
    pub fn value(&self, cx: &gpui::App) -> String {
        match self {
            InputRef::Single(e) => e.read(cx).value().to_string(),
            InputRef::Multi(e) => e.read(cx).value().to_string(),
        }
    }
    pub fn set_value(&self, value: &str, window: &mut Window, cx: &mut gpui::App) {
        match self {
            InputRef::Single(e) => {
                let value = value.to_string();
                e.update(cx, |state, cx| state.set_value(value, window, cx));
            }
            InputRef::Multi(e) => {
                let value = value.to_string();
                e.update(cx, |state, cx| state.set_value(value, window, cx));
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum ModelPickerTarget {
    BotAgent { bot_id: String },
    CreateAgent,
    FollowUp { run_id: i64, submit_question: Option<String> },
    TerminalModel { run_id: i64 },
}

#[derive(Debug, Clone)]
pub struct ModelPickerState {
    pub target: ModelPickerTarget,
    pub anchored: bool,
    pub level: u8, // 1 = CLI list, 2 = model list
    pub cli_id: Option<String>,
    pub runtime_id: String,
    pub runtime_label: String,
    pub filter: String,
    pub selected_index: usize,
    pub has_initial: bool,
    pub initial_cli_id: String,
    pub initial_model_id: String,
    pub initial_runtime_id: String,
}

pub type SelectCallback = Rc<dyn Fn(&mut AppState, &mut Context<AppState>) + 'static>;

#[derive(Clone)]
pub struct DropdownOption {
    #[allow(dead_code)]
    pub value: String,
    pub label: String,
    pub on_select: SelectCallback,
}

pub struct DropdownState {
    #[allow(dead_code)]
    pub id: String,
    pub options: Vec<DropdownOption>,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Default)]
pub struct PaletteState {
    pub index: usize,
    pub hits: Vec<RunEntry>,
    pub limit: usize,
    pub last_query: String,
}

#[derive(Debug, Clone)]
pub struct CompareAiState {
    pub stage: u8, // 1 = choose cli/model, 2 = loading, 3 = done, 4 = error
    pub cli_id: String,
    pub model: String,
    pub answer: Option<String>,
    pub error: Option<String>,
    pub request_id: u64,
}

pub type TrendSeries = (String, Vec<Option<f64>>, Vec<String>);
pub type TrendRows = Vec<TrendSeries>;

#[derive(Debug, Clone)]
pub struct CompareState {
    pub bot_id: String,
    pub runs: Vec<RunEntry>,
    pub left_id: i64,
    pub right_id: i64,
    pub loading: bool,
    pub failure: Option<String>,
    pub records: Option<(BotRunRecord, BotRunRecord)>,
    pub contents: Option<(crate::comparison::RunContent, crate::comparison::RunContent)>,
    pub diff: Vec<(char, String)>,
    pub diff_shown: usize,
    pub trends_open: bool,
    pub trends: Option<TrendRows>,
    pub trends_loading: bool,
    pub ai: Option<CompareAiState>,
    pub load_request: u64,
    pub trend_request: u64,
}

impl CompareState {
    pub fn new(bot_id: String, runs: Vec<RunEntry>, left_id: i64, right_id: i64) -> Self {
        Self {
            bot_id,
            runs,
            left_id,
            right_id,
            loading: true,
            failure: None,
            records: None,
            contents: None,
            diff: Vec::new(),
            diff_shown: 0,
            trends_open: false,
            trends: None,
            trends_loading: false,
            ai: None,
            load_request: 0,
            trend_request: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub enum BotUpdateContext {
    InspectorSave,
    CreateEditSave,
    ToggleEnabled { bot_id: String, enabled: bool },
}

#[derive(Debug, Clone)]
pub enum ScheduleActionContext {
    Upsert { name: String, no_weekdays: bool },
    Toggle { enabled: bool },
    Delete { name: String },
}

pub struct StudioUiState {
    pub world: crate::studio::DioramaWorld,
    pub focused_bot_id: Option<String>,
    pub move_desk: Option<String>,
    pub unread: HashSet<String>,
    pub last_frame: Option<Instant>,
    pub last_stroll_check: Instant,
    pub canvas: Rc<RefCell<crate::studio::canvas_view::StudioCanvasCache>>,
}

impl StudioUiState {
    pub fn new() -> Self {
        Self {
            world: crate::studio::DioramaWorld::new(),
            focused_bot_id: None,
            move_desk: None,
            unread: HashSet::new(),
            last_frame: None,
            last_stroll_check: Instant::now(),
            canvas: Rc::new(RefCell::new(crate::studio::canvas_view::StudioCanvasCache::new())),
        }
    }
}

pub struct AppState {
    pub bridge: Bridge,
    pub paths: crate::models::RuntimePaths,
    pub prefs: GuiPrefs,
    pub theme: crate::theme::ThemeKind,
    pub language: UiLanguage,
    pub loading: bool,
    pub center: CenterMode,
    pub last_non_settings_center: CenterMode,
    pub inspector_collapsed: bool,
    pub inspector_width: f32,
    pub bots_expanded: bool,
    pub bots: Vec<BotRecord>,
    pub schedules: Vec<ScheduleRecord>,
    pub settings: Option<AppSettings>,
    pub settings_draft: Option<AppSettings>,
    pub settings_dirty: bool,
    pub settings_section: String,
    pub status: Option<StatusSummary>,
    pub scheduler: Option<SchedulerState>,
    pub reports_dir: String,
    pub latest_runs: HashMap<String, BotRunRecord>,
    pub entries: Vec<RunEntry>,
    pub selected_snapshot: Option<BotRunRecord>,
    pub expanded_finding_id: Option<String>,
    pub running_bots: HashSet<String>,
    pub running_started_at: HashMap<String, i64>,
    pub group_run_started_at: HashMap<String, i64>,
    pub stopping_bots: HashSet<String>,
    pub run_logs: HashMap<String, Vec<RunProgressEvent>>,
    pub active_relays: HashMap<String, ChainRelayState>,
    pub node_pulse: HashMap<String, NodePulseState>,
    pub bot_memory_cache: HashMap<String, Option<BotMemoryRecord>>,
    pub agent_clis: Option<Vec<DetectedAgentCli>>,
    pub probing_agent_clis: bool,
    pub agent_cli_probe_error: bool,
    pub schedule_modal: Option<ScheduleDraft>,
    pub schedule_rule_kind: String,
    pub schedule_error: String,
    pub schedule_interval_hours: bool,
    pub schedule_interval_value: String,
    pub schedule_monthly_day: String,
    pub schedule_once: String,
    pub schedule_cron: String,
    pub create_draft: Option<CreateDraft>,
    pub edit_draft: Option<EditBotDraft>,
    pub terminal_dock: Option<TerminalDockState>,
    pub terminal_ui: Rc<RefCell<crate::terminal::TerminalUi>>,
    pub terminal_focus: FocusHandle,
    pub context_menu: Option<ContextMenuState>,
    pub confirm_dialog: Option<ConfirmDialogState>,
    pub toast: Option<(String, Instant)>,
    pub studio: StudioUiState,
    pub model_picker: Option<ModelPickerState>,
    pub palette: Option<PaletteState>,
    pub compare: Option<CompareState>,
    pub inputs: HashMap<String, InputRef>,
    subscriptions: Vec<gpui::Subscription>,
    pub focus_handle: FocusHandle,
    pub hydrated_run_bots: Vec<String>,
    pub hydrating_run_ids: HashSet<String>,
    pub inbox_filter: usize,
    pub inbox_page: usize,
    pub history_page: usize,
    pub schedule_search: String,
    pub new_notice_filter: crate::comparison::NoticeFilter,
    pub window_visible: bool,
    pub pending_bot_update: Option<BotUpdateContext>,
    pub pending_schedule_action: Option<ScheduleActionContext>,
    pub next_request_id: u64,
    pub tray: Option<crate::tray::TrayHandle>,
    pub last_tray_signature: String,
    pub terminal_last_notify: Instant,
    pub inspector_error: String,
    pub inspector_advanced_open: bool,
    pub task_drafts: HashMap<String, CreateDraft>,
    pub connection_test_pending: Option<(String, u64)>,
    pub connection_test_result: Option<(String, bool, String)>,
    pub dropdown: Option<DropdownState>,
    pub follow_up_choices: HashMap<i64, FollowUpModel>,
    pub follow_up_questions: HashMap<i64, String>,
    pub follow_up_sent_question: String,
    pub pending_snapshot: Option<(u64, String, i64, CenterMode)>,
    pub compare_trend_samples: Vec<(String, i64, String)>,
    pub pending_run_menu: Option<(u64, String, i64, f32, f32)>,
    pub execution_details_open: bool,
    pub history_modal_open: bool,
    pub history_selected_bot: Option<String>,
    pub exec_edits: HashMap<String, u8>,
    pub pending_focus_terminal: bool,
    pub pending_focus_root: bool,
    pub pending_focus_palette: bool,
    pub studio_focus: FocusHandle,
}

impl Focusable for AppState {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AppState {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        bridge: Bridge,
        rx: async_channel::Receiver<BridgeEvent>,
        prefs: GuiPrefs,
    ) -> Self {
        let paths = bridge.paths.clone();
        let theme = prefs
            .theme
            .as_deref()
            .and_then(crate::theme::ThemeKind::from_str)
            .unwrap_or_else(|| {
                if window.appearance() == gpui::WindowAppearance::Light {
                    crate::theme::ThemeKind::Light
                } else {
                    crate::theme::ThemeKind::Dark
                }
            });
        let language = prefs
            .language
            .as_deref()
            .map(UiLanguage::from_code)
            .unwrap_or(UiLanguage::Zh);
        let inspector_width = if (280.0..=640.0).contains(&prefs.inspector_width) {
            prefs.inspector_width
        } else {
            344.0
        };
        let focus_handle = cx.focus_handle();
        let state = Self {
            bridge,
            paths,
            prefs,
            theme,
            language,
            loading: true,
            center: CenterMode::Studio,
            last_non_settings_center: CenterMode::Studio,
            inspector_collapsed: true,
            inspector_width,
            bots_expanded: true,
            bots: Vec::new(),
            schedules: Vec::new(),
            settings: None,
            settings_draft: None,
            settings_dirty: false,
            settings_section: "general".to_string(),
            status: None,
            scheduler: None,
            reports_dir: String::new(),
            latest_runs: HashMap::new(),
            entries: Vec::new(),
            selected_snapshot: None,
            expanded_finding_id: None,
            running_bots: HashSet::new(),
            running_started_at: HashMap::new(),
            group_run_started_at: HashMap::new(),
            stopping_bots: HashSet::new(),
            run_logs: HashMap::new(),
            active_relays: HashMap::new(),
            node_pulse: HashMap::new(),
            bot_memory_cache: HashMap::new(),
            agent_clis: None,
            probing_agent_clis: false,
            agent_cli_probe_error: false,
            schedule_modal: None,
            schedule_rule_kind: String::new(),
            schedule_error: String::new(),
            schedule_interval_hours: false,
            schedule_interval_value: "30".to_string(),
            schedule_monthly_day: "1".to_string(),
            schedule_once: String::new(),
            schedule_cron: String::new(),
            create_draft: None,
            edit_draft: None,
            terminal_dock: None,
            terminal_ui: Rc::new(RefCell::new(crate::terminal::TerminalUi::new())),
            terminal_focus: cx.focus_handle(),
            context_menu: None,
            confirm_dialog: None,
            toast: None,
            studio: StudioUiState::new(),
            model_picker: None,
            palette: None,
            compare: None,
            inputs: HashMap::new(),
            subscriptions: Vec::new(),
            focus_handle,
            hydrated_run_bots: Vec::new(),
            hydrating_run_ids: HashSet::new(),
            inbox_filter: 0,
            inbox_page: 0,
            history_page: 0,
            schedule_search: String::new(),
            new_notice_filter: crate::comparison::NoticeFilter::new(),
            window_visible: true,
            pending_bot_update: None,
            pending_schedule_action: None,
            next_request_id: 1,
            tray: None,
            last_tray_signature: String::new(),
            terminal_last_notify: Instant::now(),
            inspector_error: String::new(),
            inspector_advanced_open: false,
            task_drafts: HashMap::new(),
            connection_test_pending: None,
            connection_test_result: None,
            dropdown: None,
            follow_up_choices: HashMap::new(),
            follow_up_questions: HashMap::new(),
            follow_up_sent_question: String::new(),
            pending_snapshot: None,
            compare_trend_samples: Vec::new(),
            pending_run_menu: None,
            execution_details_open: false,
            history_modal_open: false,
            history_selected_bot: None,
            exec_edits: HashMap::new(),
            pending_focus_terminal: false,
            pending_focus_root: false,
            pending_focus_palette: false,
            studio_focus: cx.focus_handle(),
        };
        crate::ui::sync_component_theme(crate::theme::palette(state.theme), state.theme, cx);

        // Background event loop
        cx.spawn(async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                let ok = this.update(cx, |this, cx| {
                    this.handle_event(ev, cx);
                    cx.notify();
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Studio animation ticker
        cx.spawn(async move |this, cx| loop {
            let wait_ms = this
                .update(cx, |this, cx| this.tick_studio(cx))
                .unwrap_or(120);
            let executor = cx.background_executor().clone();
            executor.timer(Duration::from_millis(wait_ms)).await;
        })
        .detach();

        // Elapsed timer for running bots (1s)
        cx.spawn(async move |this, cx| loop {
            let executor = cx.background_executor().clone();
            executor.timer(Duration::from_millis(1000)).await;
            let running = this.update(cx, |this, cx| {
                if !this.running_bots.is_empty() {
                    cx.notify();
                }
                !this.running_bots.is_empty() || this.terminal_dock.is_some()
            });
            if running.is_err() {
                break;
            }
            // terminal dirty polling
            let _ = this.update(cx, |this, cx| {
                let resize = this.terminal_ui.borrow_mut().pending_resize.take();
                if let Some((sid, cols, rows)) = resize {
                    this.bridge.pty_resize(sid, cols, rows);
                }
                if this.terminal_ui.borrow_mut().take_dirty() && this.terminal_dock.is_some() {
                    cx.notify();
                }
            });
        })
        .detach();

        state
    }

    pub fn keep_subscription(&mut self, sub: gpui::Subscription) {
        self.subscriptions.push(sub);
    }

    pub fn start_background(&self) {
        self.bridge.start_scheduler_loop();
        self.bridge.start_pty_gc();
        self.bridge.bootstrap();
        self.bridge.refresh_entries();
        self.bridge.detect_agent_clis();
    }

    pub fn handle_event(&mut self, ev: BridgeEvent, cx: &mut Context<Self>) {
        match ev {
            BridgeEvent::Bootstrapped(result) => match result {
                Ok(boot) => self.apply_bootstrap(boot, cx),
                Err(err) => {
                    self.loading = false;
                    self.toast(format!("{}: {err}", crate::i18n::t(self.language, "初始化失败")));
                }
            },
            BridgeEvent::Entries(result) => match result {
                Ok(entries) => {
                    self.entries = entries;
                    self.after_entries_changed(cx);
                }
                Err(err) => self.toast(err),
            },
            BridgeEvent::SearchResults { query, result } => {
                if let Some(palette) = self.palette.as_mut() {
                    if palette.last_query == query {
                        if let Ok(mut rows) = result {
                            rows.truncate(40);
                            palette.hits = rows;
                            palette.index = palette.index.min(palette.hits.len().saturating_sub(1));
                        }
                    }
                }
            }
            BridgeEvent::BotCreated(result) => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    self.bridge.refresh_entries();
                    self.handle_bot_created(payload.bot, cx);
                }
                Err(err) => {
                    if let Some(draft) = self.create_draft.as_mut() {
                        draft.pending = false;
                        draft.error = format!(
                            "{}。{}",
                            crate::i18n::t_en(self.language, "创建失败", "Creation failed"),
                            err
                        );
                    }
                    self.toast(format!(
                        "{}: {err}",
                        crate::i18n::t_en(self.language, "创建失败", "Creation failed")
                    ));
                }
            },
            BridgeEvent::BotUpdated(result) => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    self.bridge.refresh_entries();
                    self.handle_bot_updated(payload.bot, cx);
                }
                Err(err) => {
                    self.handle_bot_update_error(err);
                }
            },
            BridgeEvent::BotDeleted(result) => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    self.schedules = payload.schedules;
                    if let CenterMode::Bot { bot_id } = self.center.clone() {
                        if !self.bots.iter().any(|b| b.id == bot_id) {
                            self.center = match self.bots.first() {
                                Some(b) => CenterMode::Bot {
                                    bot_id: b.id.clone(),
                                },
                                None => CenterMode::Automations,
                            };
                            self.inspector_collapsed = true;
                        }
                    }
                    self.bridge.refresh_entries();
                }
                Err(err) => self.toast(err),
            },
            BridgeEvent::BotRunFinished { bot_id, result } => {
                self.handle_bot_run_finished(&bot_id, result, cx);
            }
            BridgeEvent::Progress(ev) => self.handle_progress_event(ev, cx),
            BridgeEvent::Chain(ev) => self.handle_chain_event(ev, cx),
            BridgeEvent::SchedulerTick {
                event: _,
                schedule_id: _,
                bot_ids: _,
                error,
                status,
            } => {
                self.bridge.bootstrap();
                self.bridge.refresh_entries();
                if let Some(err) = error {
                    self.toast(format!(
                        "{}：{err}",
                        crate::i18n::t(self.language, "定时计划执行失败")
                    ));
                } else if status.as_deref() == Some("failed") {
                    self.toast(crate::i18n::t_en(
                        self.language,
                        "定时计划失败，请查看计划状态",
                        "Schedule failed; check its status",
                    ));
                } else if status.as_deref() == Some("partial") {
                    self.toast(crate::i18n::t_en(
                        self.language,
                        "定时计划部分完成，请查看运行记录",
                        "Schedule partially completed; check run records",
                    ));
                } else if status.as_deref() == Some("ok") {
                    self.toast(crate::i18n::t_en(
                        self.language,
                        "定时计划已自动执行并更新最新结果",
                        "Schedule ran automatically and updated results",
                    ));
                }
            }
            BridgeEvent::AgentClis(result) => {
                self.probing_agent_clis = false;
                match result {
                    Ok(clis) => {
                        self.agent_clis = Some(clis);
                        self.agent_cli_probe_error = false;
                    }
                    Err(_) => {
                        self.agent_clis = Some(Vec::new());
                        self.agent_cli_probe_error = true;
                    }
                }
            }
            BridgeEvent::RunsRead { request_id, result } => {
                self.handle_runs_read(request_id, result, cx);
            }
            BridgeEvent::RunRead {
                bot_id,
                run_id,
                result,
            } => match result {
                Ok(run) => {
                    if self.latest_runs.get(&bot_id).map(|r| r.id) == Some(run_id) {
                        self.latest_runs.insert(bot_id.clone(), run);
                        self.record_hydrated_bot(&bot_id);
                        if self.center == (CenterMode::Bot { bot_id: bot_id.clone() }) {
                            cx.notify();
                        }
                    }
                    if self.hydrating_run_ids.remove(&format!("{bot_id}:{run_id}")) {
                        self.hydrating_run_ids.remove(&bot_id);
                    }
                    if let Some(compare) = self.compare.as_mut() {
                        if compare.bot_id == bot_id {
                            // compare dialog handles its own loads through separate events? see actions
                        }
                    }
                }
                Err(_) => {
                    self.hydrating_run_ids.remove(&bot_id);
                    if let Some(compare) = self.compare.as_mut() {
                        if compare.loading {
                            compare.loading = false;
                            compare.failure = None;
                        }
                    }
                }
            },
            BridgeEvent::RunMarked {
                bot_id: _,
                run_id,
                result,
            } => {
                if let Err(err) = result {
                    self.toast(err);
                } else {
                    self.bridge.refresh_entries();
                    if self.selected_snapshot.as_ref().map(|r| r.id) == Some(run_id) {
                        // nothing
                    }
                }
            }
            BridgeEvent::RunDeleted { bot_id, result } => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    if let Some(run) = payload.latest_run {
                        self.latest_runs.insert(bot_id.clone(), run);
                    } else {
                        self.latest_runs.remove(&bot_id);
                    }
                    if self.selected_snapshot.as_ref().map(|r| r.bot_id.as_str()) == Some(bot_id.as_str()) {
                        self.selected_snapshot = None;
                        self.expanded_finding_id = None;
                    }
                    self.toast(crate::i18n::t_en(self.language, "已删除该执行记录", "Run deleted"));
                    self.bridge.refresh_entries();
                }
                Err(err) => self.toast(format!(
                    "{}：{err}",
                    crate::i18n::t_en(self.language, "删除失败", "Delete failed")
                )),
            },
            BridgeEvent::RunsCleared { bot_id, result } => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    self.latest_runs.remove(&bot_id);
                    if self.selected_snapshot.as_ref().map(|r| r.bot_id.as_str()) == Some(bot_id.as_str()) {
                        self.selected_snapshot = None;
                        self.expanded_finding_id = None;
                    }
                    self.toast(crate::i18n::t_en(
                        self.language,
                        "已清空全部执行历史",
                        "All run history cleared",
                    ));
                    self.bridge.refresh_entries();
                }
                Err(err) => self.toast(format!(
                    "{}：{err}",
                    crate::i18n::t_en(self.language, "清空失败", "Clear failed")
                )),
            },
            BridgeEvent::SchedulesUpdated(result) => match result {
                Ok(schedules) => {
                    self.schedules = schedules;
                    let ctx = self.pending_schedule_action.take();
                    match ctx {
                        Some(ScheduleActionContext::Upsert { name, no_weekdays }) => {
                            self.schedule_modal = None;
                            if no_weekdays {
                                self.toast(if self.language == UiLanguage::En {
                                    format!("Saved \"{name}\" as paused (no weekdays selected)")
                                } else {
                                    format!("未选择重复星期，计划「{name}」已保存为暂停")
                                });
                            } else {
                                self.toast(if self.language == UiLanguage::En {
                                    format!("Saved schedule \"{name}\"")
                                } else {
                                    format!("定时计划「{name}」已保存")
                                });
                            }
                        }
                        Some(ScheduleActionContext::Toggle { enabled }) => {
                            self.toast(if enabled {
                                crate::i18n::t_en(self.language, "定时计划已启用", "Schedule enabled")
                            } else {
                                crate::i18n::t_en(self.language, "定时计划已暂停", "Schedule paused")
                            });
                        }
                        Some(ScheduleActionContext::Delete { name }) => {
                            self.schedule_modal = None;
                            self.toast(if self.language == UiLanguage::En {
                                format!("Deleted schedule \"{name}\"")
                            } else {
                                format!("已删除定时计划「{name}」")
                            });
                        }
                        None => {}
                    }
                }
                Err(err) => {
                    self.pending_schedule_action = None;
                    self.toast(format!(
                        "{}：{err}",
                        crate::i18n::t_en(self.language, "保存失败", "Save failed")
                    ));
                }
            },
            BridgeEvent::ScheduleExecuted(result) => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    let schedules_for_status = payload.schedules.clone();
                    self.schedules = payload.schedules;
                    self.status = Some(payload.status);
                    self.scheduler = Some(payload.scheduler);
                    for run in &payload.runs {
                        self.latest_runs.insert(run.bot_id.clone(), run.clone());
                    }
                    self.bridge.refresh_entries();
                    let status = schedules_for_status
                        .iter()
                        .find(|s| s.last_status.is_some())
                        .and_then(|s| s.last_status.clone());
                    let label = if status.as_deref() == Some("failed") {
                        "调度失败"
                    } else if status.as_deref() == Some("partial") {
                        "调度部分完成"
                    } else {
                        "调度完成"
                    };
                    if payload.runs.len() == 1 {
                        let bot_name = self
                            .bots
                            .iter()
                            .find(|b| b.id == payload.runs[0].bot_id)
                            .map(|b| b.name.clone())
                            .unwrap_or_else(|| payload.runs[0].bot_id.clone());
                        self.toast(format!("{label}：「{bot_name}」"));
                    } else {
                        self.toast(format!("{label}，共运行 {} 个 Bot", payload.runs.len()));
                    }
                }
                Err(err) => self.toast(format!(
                    "{}：{err}",
                    crate::i18n::t_en(self.language, "执行失败", "Execution failed")
                )),
            },
            BridgeEvent::SettingsSaved(result) => match result {
                Ok(payload) => {
                    self.settings = Some(payload.settings);
                    self.settings_draft = None;
                    self.settings_dirty = false;
                    self.scheduler = Some(payload.scheduler);
                    self.bridge.bootstrap();
                    self.toast(crate::i18n::t(self.language, "全局设置已保存"));
                }
                Err(err) => self.toast(format!(
                    "{}：{err}",
                    crate::i18n::t_en(self.language, "保存失败", "Save failed")
                )),
            },
            BridgeEvent::MemoryLoaded { bot_id, result } => {
                if let Ok(mem) = result {
                    self.bot_memory_cache.insert(bot_id, mem);
                }
            }
            BridgeEvent::MemoryCleared { bot_id, result } => match result {
                Ok(_) => {
                    self.bot_memory_cache.insert(bot_id, None);
                    self.toast(crate::i18n::t_en(
                        self.language,
                        "已清空该 Bot 的历史记忆",
                        "Bot memory cleared",
                    ));
                }
                Err(err) => self.toast(err),
            },
            BridgeEvent::ConsultResult { request_id, result } => {
                self.handle_consult_result(request_id, result);
            }
            BridgeEvent::TerminalSpawned { run_id, result } => {
                self.handle_terminal_spawned(run_id, result);
            }
            BridgeEvent::PtyBytes { session_id, bytes } => {
                if let Some(hint) = self.terminal_ui.borrow_mut().feed(&session_id, &bytes) {
                    if let Some(dock) = self.terminal_dock.as_mut() {
                        if dock.session_id.as_deref() == Some(session_id.as_str()) {
                            dock.error = hint;
                        }
                    }
                }
                if let Some(dock) = self.terminal_dock.as_mut() {
                    if dock.session_id.as_deref() == Some(session_id.as_str()) && !dock.has_output {
                        dock.has_output = true;
                    }
                }
                self.bridge.pty_parsed(&session_id);
                let now = Instant::now();
                if now.duration_since(self.terminal_last_notify) >= Duration::from_millis(16) {
                    self.terminal_last_notify = now;
                    cx.notify();
                }
            }
            BridgeEvent::PtyExit { session_id } => {
                self.terminal_ui.borrow_mut().mark_exited(&session_id);
                let mut exited_run = None;
                if let Some(dock) = self.terminal_dock.as_mut() {
                    if dock.session_id.as_deref() == Some(session_id.as_str()) {
                        dock.status = TerminalStatus::Exited;
                        dock.session_id = None;
                        exited_run = Some(dock.run_id);
                    }
                }
                if let Some(run_id) = exited_run {
                    self.schedule_terminal_cleanup(run_id, cx);
                }
                cx.notify();
            }
            BridgeEvent::Toast(message) => self.toast(message),
        }
        self.sync_tray(cx);
    }

    pub fn apply_bootstrap(&mut self, boot: BootstrapPayload, cx: &mut Context<Self>) {
        self.loading = false;
        self.bots = boot.bots;
        self.schedules = boot.schedules;
        self.settings = Some(boot.settings);
        let prev = self.latest_runs.clone();
        let mut next = boot.latest_runs;
        for (id, run) in next.iter_mut() {
            if let Some(prev_run) = prev.get(id) {
                if prev_run.id == run.id
                    && !is_slim_run(prev_run)
                    && is_slim_run(run)
                {
                    *run = prev_run.clone();
                }
            }
        }
        self.latest_runs = next;
        self.status = Some(boot.status);
        self.scheduler = Some(boot.scheduler);
        self.reports_dir = boot.reports_dir;
        self.sync_running_bots(&boot.running_bot_ids);
        if let CenterMode::Bot { bot_id } = self.center.clone() {
            if !self.bots.iter().any(|b| b.id == bot_id) {
                if let Some(first) = self.bots.first() {
                    self.center = CenterMode::Bot {
                        bot_id: first.id.clone(),
                    };
                    self.edit_draft = None;
                }
            }
        }
        if let CenterMode::Bot { bot_id } = self.center.clone() {
            self.prune_inactive_memory(Some(&bot_id));
            self.ensure_run_hydrated(&bot_id);
        }
        self.sync_studio(cx);
        self.sync_tray(cx);
    }

    pub fn active_bot(&self) -> Option<BotRecord> {
        if let CenterMode::Bot { bot_id } = &self.center {
            self.bots
                .iter()
                .find(|b| &b.id == bot_id)
                .or_else(|| self.bots.first())
                .cloned()
        } else {
            None
        }
    }

    pub fn current_run_for(&self, bot: &BotRecord) -> Option<BotRunRecord> {
        if let Some(snap) = &self.selected_snapshot {
            if snap.bot_id == bot.id {
                return Some(snap.clone());
            }
        }
        self.latest_runs.get(&bot.id).cloned()
    }

    pub fn mark_bot_running(&mut self, bot_id: &str, started_at: Option<i64>) {
        let ts = started_at.unwrap_or_else(now_ms);
        self.running_bots.insert(bot_id.to_string());
        self.running_started_at.entry(bot_id.to_string()).or_insert(ts);
    }

    pub fn mark_bot_stopped(&mut self, bot_id: &str) {
        self.running_bots.remove(bot_id);
        self.stopping_bots.remove(bot_id);
        self.running_started_at.remove(bot_id);
    }

    pub fn sync_running_bots(&mut self, ids: &[String]) {
        let next: HashSet<String> = ids.iter().cloned().collect();
        self.running_started_at
            .retain(|id, _| next.contains(id));
        let now = now_ms();
        for (idx, id) in ids.iter().enumerate() {
            self.running_started_at
                .entry(id.clone())
                .or_insert(now + idx as i64);
        }
        self.running_bots = next;
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.toast = Some((message, Instant::now()));
    }

    pub fn remember_non_settings_center(&mut self) {
        if !matches!(self.center, CenterMode::Settings) {
            self.last_non_settings_center = self.center.clone();
        }
    }

    pub fn close_settings(&mut self) {
        self.center = self.last_non_settings_center.clone();
        self.inspector_collapsed = true;
        self.pending_focus_root = true;
    }

    pub fn ensure_agent_clis_loaded(&mut self) {
        if self.agent_clis.is_none() && !self.probing_agent_clis {
            self.refresh_agent_clis();
        }
    }

    pub fn refresh_agent_clis(&mut self) {
        if self.probing_agent_clis {
            return;
        }
        self.probing_agent_clis = true;
        self.agent_clis = None;
        self.agent_cli_probe_error = false;
        self.bridge.detect_agent_clis();
    }

    pub fn remember_model(&mut self, model: &LocalModel) {
        self.prefs.remember_model(model);
        self.save_prefs();
    }

    pub fn save_prefs(&self) {
        self.prefs.save(&self.paths.data_dir);
    }

    pub fn set_theme(&mut self, theme: crate::theme::ThemeKind) {
        self.theme = theme;
        self.prefs.theme = Some(theme.as_str().to_string());
        self.save_prefs();
    }

    pub fn set_language(&mut self, lang: UiLanguage) {
        self.language = lang;
        self.prefs.language = Some(lang.as_str().to_string());
        self.save_prefs();
    }

    pub fn sync_studio(&mut self, _cx: &mut Context<Self>) {
        if self.schedules.is_empty() && self.bots.is_empty() && self.loading {
            return;
        }
        let partition = crate::studio::partition_studio_floors(
            &self.bots,
            &self.running_bots,
            &self.running_started_at,
            &self.active_relays_like(),
            None,
            8,
        );
        if partition.floors.is_empty() {
            self.prefs.studio_floor_index = 0;
        } else if self.prefs.studio_floor_index >= partition.floors.len() {
            self.prefs.studio_floor_index = partition.floors.len() - 1;
        }
        let floor_bots: Vec<BotRecord> = partition
            .floors
            .get(self.prefs.studio_floor_index)
            .map(|f| f.bots.clone())
            .unwrap_or_default();
        if let Some(move_id) = self.studio.move_desk.clone() {
            if !floor_bots.iter().any(|b| b.id == move_id) {
                self.studio.move_desk = None;
            }
        }
        if let Some(focused) = self.studio.focused_bot_id.clone() {
            if !floor_bots.iter().any(|b| b.id == focused) {
                self.studio.focused_bot_id = None;
            }
        }
        self.studio.unread = self
            .entries
            .iter()
            .filter(|r| !r.read)
            .map(|r| r.bot_id.clone())
            .collect();
        let attention = crate::models::collect_attention_items(
            self.language,
            &self.bots,
            &self.latest_runs,
            &self.entries,
        );
        let attention_ids: HashSet<String> = attention.into_iter().map(|a| a.bot_id).collect();
        let saved_desks: HashMap<String, (f32, f32)> = self
            .prefs
            .desk_positions
            .iter()
            .map(|(k, v)| (k.clone(), (v[0], v[1])))
            .collect();
        let targets = self
            .settings
            .as_ref()
            .map(|s| s.delivery_targets.clone())
            .unwrap_or_default();
        self.studio.world.sync_workspace(
            &floor_bots,
            &self.latest_runs,
            &self.running_bots,
            &targets,
            &attention_ids,
            &saved_desks,
            now_ms() as f64,
        );
    }

    pub fn active_relays_like(&self) -> HashMap<String, crate::studio::floors::ActiveRelayLike> {
        self.active_relays
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    crate::studio::floors::ActiveRelayLike {
                        from_bot_id: v.from_bot_id.clone(),
                        to_bot_id: v.to_bot_id.clone(),
                        phase: v.phase.clone(),
                        ts: v.ts,
                    },
                )
            })
            .collect()
    }

    pub fn tick_studio(&mut self, _cx: &mut Context<Self>) -> u64 {
        let now_ms_f = now_ms() as f64;
        if let Some((_, created)) = &self.toast {
            if created.elapsed() >= Duration::from_secs(4) {
                self.toast = None;
                _cx.notify();
            }
        }
        if matches!(self.center, CenterMode::Studio) && self.window_visible {
            let now = Instant::now();
            let dt = self
                .studio
                .last_frame
                .map(|last| (now.duration_since(last)).as_secs_f64().min(0.2))
                .unwrap_or(0.0);
            self.studio.last_frame = Some(now);
            // step in bounded increments for fidelity
            let mut remaining = dt;
            while remaining > 0.0001 {
                let step = remaining.min(0.05);
                self.studio.world.step(step, now_ms_f);
                remaining -= step;
            }
            // idle stroll every 7 seconds
            if self.studio.last_stroll_check.elapsed() >= Duration::from_secs(7) {
                self.studio.last_stroll_check = now;
                if !self.studio.world.has_urgent_motion() {
                    self.studio.world.trigger_idle_stroll(now_ms_f);
                }
            }
            let moving = !self.studio.world.packets.is_empty()
                || !self.studio.world.planes.is_empty()
                || self.studio.world.actors.iter().any(|a| {
                    matches!(
                        a.state,
                        crate::studio::ActorState::WalkingIdle | crate::studio::ActorState::ToDesk
                    )
                });
            let wait = if self.studio.world.has_urgent_motion() {
                if moving {
                    8
                } else {
                    50
                }
            } else if self.studio.world.has_idle_living_anim() {
                135
            } else {
                250
            };
            // only notify when something visibly changed
            if wait <= 50 || self.studio.world.has_idle_living_anim() {
                _cx.notify();
            }
            wait
        } else {
            self.studio.last_frame = None;
            200
        }
    }

    pub fn sync_tray(&mut self, _cx: &mut Context<Self>) {
        if let Some(tray) = self.tray.clone() {
            let recent: Vec<String> = {
                let mut ids: Vec<String> = Vec::new();
                for id in self.running_bots.iter() {
                    if !ids.contains(id) {
                        ids.push(id.clone());
                    }
                }
                for r in self.entries.iter() {
                    if !ids.contains(&r.bot_id) {
                        ids.push(r.bot_id.clone());
                    }
                }
                for b in self.bots.iter() {
                    if !ids.contains(&b.id) {
                        ids.push(b.id.clone());
                    }
                }
                ids.truncate(3);
                ids
            };
            let unread = self.entries.iter().filter(|r| !r.read).count();
            let errors = self
                .entries
                .iter()
                .filter(|r| !r.read && matches!(r.status.as_str(), "failed" | "partial"))
                .count();
            let recent_labels: Vec<String> = recent
                .iter()
                .map(|id| {
                    let name = self
                        .bots
                        .iter()
                        .find(|b| &b.id == id)
                        .map(|b| b.name.clone())
                        .unwrap_or_else(|| id.clone());
                    let item = self.entries.iter().find(|r| &r.bot_id == id);
                    let label = if self.running_bots.contains(id) {
                        crate::i18n::t(self.language, "运行中")
                    } else if let Some(item) = item {
                        format!(
                            "{} {}",
                            item.finished_at.get(11..16).unwrap_or(""),
                            run_status_label(self.language, &item.status)
                        )
                    } else {
                        crate::i18n::t_en(self.language, "尚未运行", "No runs yet")
                    };
                    format!("{name}    {label}")
                })
                .collect();
            let signature = format!(
                "{}|{}|{}|{}",
                self.running_bots.len(),
                unread,
                errors,
                recent_labels.join(";")
            );
            if signature != self.last_tray_signature {
                self.last_tray_signature = signature;
                let summary = format!(
                    "运行中 {}    未读 {}    异常 {}",
                    self.running_bots.len(),
                    unread,
                    errors
                );
                crate::tray::update_menu(&tray, &summary, &recent_labels, &recent, self.language);
            }
        }
    }

    // ---------- Entry / hydration helpers ----------

    pub fn after_entries_changed(&mut self, cx: &mut Context<Self>) {
        let policy = self.prefs.notices.clone();
        let added = self.new_notice_filter.filter(&self.entries, &policy);
        if !added.is_empty() {
            let message = if added.len() > 1 {
                format!(
                    "{} {} {}",
                    if self.language == UiLanguage::En { "There are" } else { "有" },
                    added.len(),
                    if self.language == UiLanguage::En {
                        "new results; check the inbox"
                    } else {
                        "条新结果，请查看收件箱"
                    }
                )
            } else {
                let bot_name = self
                    .bots
                    .iter()
                    .find(|b| b.id == added[0].bot_id)
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| "Bot".into());
                format!("{bot_name} · {}", run_status_label(self.language, &added[0].status))
            };
            self.bridge.notify_desktop(message);
        }
        self.sync_tray(cx);
        self.sync_studio(cx);
    }

    pub fn ensure_run_hydrated(&mut self, bot_id: &str) {
        let Some(latest) = self.latest_runs.get(bot_id).cloned() else {
            return;
        };
        if !is_slim_run(&latest) {
            self.record_hydrated_bot(bot_id);
            return;
        }
        if self.hydrating_run_ids.contains(bot_id) {
            return;
        }
        self.hydrating_run_ids.insert(bot_id.to_string());
        self.bridge.read_run(bot_id.to_string(), latest.id);
    }

    pub fn record_hydrated_bot(&mut self, bot_id: &str) {
        self.hydrated_run_bots.retain(|id| id != bot_id);
        self.hydrated_run_bots.push(bot_id.to_string());
        self.prune_inactive_memory(Some(bot_id));
    }

    pub fn prune_inactive_memory(&mut self, keep_bot_id: Option<&str>) {
        let current = keep_bot_id
            .map(str::to_string)
            .or_else(|| self.active_bot().map(|b| b.id));
        let current_id = current.clone();
        self.run_logs.retain(|id, _| {
            Some(id.as_str()) == current_id.as_deref() || self.running_bots.contains(id)
        });
        while self.hydrated_run_bots.len() > 4 {
            let idx = self.hydrated_run_bots.iter().position(|id| {
                Some(id.as_str()) != current_id.as_deref() && !self.running_bots.contains(id)
            });
            let Some(idx) = idx else { break };
            let evict_id = self.hydrated_run_bots.remove(idx);
            if let Some(old) = self.latest_runs.get(&evict_id).cloned() {
                if !is_slim_run(&old) {
                    self.latest_runs
                        .insert(evict_id, dehydrate_run(&old));
                }
            }
        }
    }

    // ---------- Input helpers ----------

    pub fn input_value(&self, key: &str, cx: &gpui::App) -> String {
        self.inputs
            .get(key)
            .map(|i| i.value(cx))
            .unwrap_or_default()
    }

    pub fn remove_inputs_with_prefix(&mut self, prefix: &str) {
        self.inputs.retain(|k, _| !k.starts_with(prefix));
    }

    pub fn single_input(
        &mut self,
        key: &str,
        default_value: &str,
        placeholder: &str,
        masked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(InputRef::Single(e)) = self.inputs.get(key) {
            return e.clone();
        }
        let placeholder = placeholder.to_string();
        let default_value = default_value.to_string();
        let state = cx.new(|cx| {
            let mut s = InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(default_value);
            if masked {
                s = s.masked(true);
            }
            s
        });
        let key_owned = key.to_string();
        let sub = cx.subscribe_in(&state, window, move |this, _entity, ev: &InputEvent, window, cx| {
            this.on_input_event(&key_owned, ev, window, cx);
        });
        self.subscriptions.push(sub);
        self.inputs
            .insert(key.to_string(), InputRef::Single(state.clone()));
        state
    }

    pub fn multi_input(
        &mut self,
        key: &str,
        default_value: &str,
        placeholder: &str,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        if let Some(InputRef::Multi(e)) = self.inputs.get(key) {
            return e.clone();
        }
        let placeholder = placeholder.to_string();
        let default_value = default_value.to_string();
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(placeholder)
                .default_value(default_value)
                .rows(rows)
        });
        let key_owned = key.to_string();
        let sub = cx.subscribe_in(&state, window, move |this, _entity, ev: &InputEvent, window, cx| {
            this.on_input_event(&key_owned, ev, window, cx);
        });
        self.subscriptions.push(sub);
        self.inputs
            .insert(key.to_string(), InputRef::Multi(state.clone()));
        state
    }

    pub fn input_ref(&self, key: &str) -> Option<InputRef> {
        self.inputs.get(key).cloned()
    }

    pub fn on_input_event(
        &mut self,
        key: &str,
        ev: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            InputEvent::Change => self.on_input_changed(key, cx),
            InputEvent::PressEnter { shift, .. } => {
                if key.starts_with("followup:ask") && !shift {
                    let q = self.input_value(key, cx).trim().to_string();
                    if !q.is_empty() {
                        self.send_follow_up_question(q, cx);
                    }
                } else if key == "palette" && !shift {
                    self.palette_activate_selected(window, cx);
                } else if key == "schedule:name" || key == "schedule:time" {
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    pub fn on_input_changed(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == "palette" {
            let value = self.input_value("palette", cx);
            if let Some(palette) = self.palette.as_mut() {
                palette.index = 0;
                palette.hits.clear();
                palette.limit = 20;
                palette.last_query = value.trim().to_string();
            }
            let query = value.trim().to_string();
            if !query.is_empty() {
                crate::actions::delay(cx, 150, move |this, _cx| {
                    if let Some(p) = this.palette.as_ref() {
                        if p.last_query == query {
                            this.bridge.search_runs(query.clone());
                        }
                    }
                });
            }
            cx.notify();
        } else if key.starts_with("settings:") {
            if !self.settings_dirty {
                self.settings_dirty = true;
                cx.notify();
            }
        } else if key == "mp:search" {
            let value = self.input_value(key, cx);
            if let Some(picker) = self.model_picker.as_mut() {
                picker.filter = value;
                picker.selected_index = 0;
            }
            cx.notify();
        } else if key == "automations:search" {
            self.schedule_search = self.input_value(key, cx);
            cx.notify();
        } else if key.starts_with("schedule:") || key.starts_with("followup:") {
            cx.notify();
        } else if key.starts_with("insp:") || key.starts_with("create:") {
            // draft collection happens on structural changes and save
        } else if key.starts_with("compare:") {
            cx.notify();
        }
    }
}

pub fn is_slim_run(run: &BotRunRecord) -> bool {
    run.output
        .payload
        .get("_slim")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub fn dehydrate_run(run: &BotRunRecord) -> BotRunRecord {
    let mut out = run.clone();
    let mut payload = out
        .output
        .payload
        .as_object()
        .cloned()
        .unwrap_or_default();
    payload.insert("_slim".to_string(), serde_json::Value::Bool(true));
    if let Some(obs) = payload
        .get_mut("observations")
        .and_then(|v| v.as_array_mut())
    {
        for item in obs {
            if let Some(obj) = item.as_object_mut() {
                if let Some(Value::Object(p)) = obj.get_mut("payload") {
                    for k in ["stdout", "stderr", "text", "raw"] {
                        p.remove(k);
                    }
                }
            }
        }
    }
    out.output.markdown.clear();
    out.output.payload = Value::Object(payload);
    out
}

use serde_json::Value;


impl Drop for AppState {
    fn drop(&mut self) {
        self.bridge.pty.close_all();
        self.bridge.scheduler.power.shutdown();
        self.prefs.save(&self.paths.data_dir);
    }
}
