use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Entity, FocusHandle, Focusable, Window};
use gpui_component::diff::{DiffMode, DiffState};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::VirtualListScrollHandle;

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
    pub anchor_bounds: Option<gpui::Bounds<gpui::Pixels>>,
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
    pub diff_state: Option<Entity<DiffState>>,
    pub diff_mode: DiffMode,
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
            diff_state: None,
            diff_mode: DiffMode::Unified,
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
    pub snapshot: Rc<RefCell<crate::studio::canvas_view::StudioSnapshot>>,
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
            snapshot: Rc::new(RefCell::new(
                crate::studio::canvas_view::StudioSnapshot::empty(
                    crate::studio::types::StudioTheme::Dark,
                ),
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPhase {
    Intro {
        min_intro_done: bool,
        error: Option<String>,
    },
    Revealing,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActiveDrag {
    FollowUpHorizontal {
        start_x: f32,
        start_ratio: f32,
        avail_w: f32,
    },
    FollowUpVertical {
        start_y: f32,
        start_ratio: f32,
        avail_h: f32,
    },
    InspectorWidth {
        start_x: f32,
        start_width: f32,
    },
    TextareaHeight {
        key: String,
        start_y: f32,
        start_height: f32,
        min_height: f32,
    },
}

pub fn clamp_textarea_height(height: f32, min_height: f32) -> f32 {
    height.clamp(min_height.max(48.0), 560.0)
}

pub fn advance_launch_intro_done(phase: &mut LaunchPhase, loading: bool) -> bool {
    if let LaunchPhase::Intro {
        min_intro_done,
        error,
    } = phase
    {
        if error.is_some() {
            return false;
        }
        *min_intro_done = true;
        if !loading {
            *phase = LaunchPhase::Revealing;
            return true;
        }
    }
    false
}

pub fn advance_launch_bootstrap_ok(phase: &mut LaunchPhase) -> bool {
    if let LaunchPhase::Intro {
        min_intro_done: true,
        ..
    } = phase
    {
        *phase = LaunchPhase::Revealing;
        return true;
    }
    false
}

pub fn advance_launch_bootstrap_err(phase: &mut LaunchPhase, err: String) {
    if let LaunchPhase::Intro { error, .. } = phase {
        *error = Some(err);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EventEffects {
    pub notify: bool,
    pub sync_tray: bool,
}

impl Default for EventEffects {
    fn default() -> Self {
        Self {
            notify: true,
            sync_tray: true,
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
    pub launch_phase: LaunchPhase,
    pub center: CenterMode,
    pub last_non_settings_center: CenterMode,
    pub inspector_collapsed: bool,
    pub inspector_width: f32,
    pub follow_up_split_ratio: f32,
    pub active_drag: Option<ActiveDrag>,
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
    pub data_rev: u64,
    pub attention_cache: Option<(u64, UiLanguage, Rc<Vec<AttentionItem>>)>,
    pub rail_cache: Option<(u64, UiLanguage, Rc<crate::views::rail::RailDerived>)>,
    pub inbox_cache: Option<Rc<crate::views::inbox::InboxDerived>>,
    pub overview_cache: Option<crate::views::overview::OverviewCache>,
    pub studio_partition_cache:
        Option<(u64, Rc<crate::studio::floors::StudioFloorPartition<BotRecord>>)>,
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
    pub terminal_canvas_view: Entity<crate::terminal::TerminalCanvasView>,
    pub terminal_canvas_params: Rc<RefCell<crate::terminal::TerminalCanvasParams>>,
    pub context_menu: Option<ContextMenuState>,
    pub confirm_dialog: Option<ConfirmDialogState>,
    pub toast: Option<(String, Instant)>,
    pub studio: StudioUiState,
    pub studio_view: Entity<crate::views::studio_view::StudioCanvasView>,
    pub model_picker: Option<ModelPickerState>,
    pub palette: Option<PaletteState>,
    pub compare: Option<CompareState>,
    pub inputs: HashMap<String, InputRef>,
    subscriptions: Vec<gpui::Subscription>,
    pub focus_handle: FocusHandle,
    pub hydrated_run_bots: Vec<String>,
    pub hydrating_runs: HashMap<String, i64>,
    pub inbox_filter: usize,
    pub inbox_page: usize,
    pub history_page: usize,
    pub inbox_scroll: VirtualListScrollHandle,
    pub history_scroll: VirtualListScrollHandle,
    pub inbox_selected_index: Option<usize>,
    pub collapsed_chains: HashSet<String>,
    pub schedule_search: String,
    pub new_notice_filter: crate::comparison::NoticeFilter,
    pub window_visible: bool,
    pub pending_bot_update: Option<BotUpdateContext>,
    pub pending_schedule_action: Option<ScheduleActionContext>,
    pub next_request_id: u64,
    pub tray: Option<crate::tray::TrayHandle>,
    pub last_tray_signature: String,
    pub terminal_last_notify: Instant,
    pub terminal_flush_pending: bool,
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
    pub pending_focus_model_picker: bool,
    pub model_picker_focus: FocusHandle,
    pub studio_focus: FocusHandle,
    pub composer_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub terminal_model_btn_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub textarea_heights: HashMap<String, f32>,
    studio_wake_tx: async_channel::Sender<()>,
    activity_wake_tx: async_channel::Sender<()>,
    toast_wake_tx: async_channel::Sender<()>,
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
        let follow_up_split_ratio = if (0.25..=0.72).contains(&prefs.follow_up_split_ratio) {
            prefs.follow_up_split_ratio
        } else {
            0.40
        };
        let (studio_wake_tx, studio_wake_rx) = async_channel::bounded(1);
        let (activity_wake_tx, activity_wake_rx) = async_channel::bounded(1);
        let (toast_wake_tx, toast_wake_rx) = async_channel::bounded(1);
        let focus_handle = cx.focus_handle();
        let initial_center = if prefs.studio_enabled {
            CenterMode::Studio
        } else {
            CenterMode::Inbox
        };
        let studio = StudioUiState::new();
        let studio_view = cx.new(|_| {
            crate::views::studio_view::StudioCanvasView::new(
                studio.snapshot.clone(),
                studio.canvas.clone(),
            )
        });
        let terminal_focus = cx.focus_handle();
        let terminal_ui = Rc::new(RefCell::new(crate::terminal::TerminalUi::new()));
        let terminal_canvas_params =
            Rc::new(RefCell::new(crate::terminal::TerminalCanvasParams::new()));
        let terminal_bridge = bridge.clone();
        let app_weak = cx.weak_entity();
        let terminal_canvas_view = cx.new(|_| {
            crate::terminal::TerminalCanvasView::new(
                terminal_canvas_params.clone(),
                terminal_focus.clone(),
                terminal_ui.clone(),
                terminal_bridge,
                app_weak,
            )
        });
        let state = Self {
            bridge,
            paths,
            prefs,
            theme,
            language,
            loading: true,
            launch_phase: LaunchPhase::Intro {
                min_intro_done: false,
                error: None,
            },
            center: initial_center.clone(),
            last_non_settings_center: initial_center,
            inspector_collapsed: true,
            inspector_width,
            follow_up_split_ratio,
            active_drag: None,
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
            data_rev: 1,
            attention_cache: None,
            rail_cache: None,
            inbox_cache: None,
            overview_cache: None,
            studio_partition_cache: None,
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
            terminal_ui,
            terminal_focus,
            terminal_canvas_view,
            terminal_canvas_params,
            context_menu: None,
            confirm_dialog: None,
            toast: None,
            studio,
            studio_view,
            model_picker: None,
            palette: None,
            compare: None,
            inputs: HashMap::new(),
            subscriptions: Vec::new(),
            focus_handle,
            hydrated_run_bots: Vec::new(),
            hydrating_runs: HashMap::new(),
            inbox_filter: 0,
            inbox_page: 0,
            history_page: 0,
            inbox_scroll: VirtualListScrollHandle::new(),
            history_scroll: VirtualListScrollHandle::new(),
            inbox_selected_index: None,
            collapsed_chains: HashSet::new(),
            schedule_search: String::new(),
            new_notice_filter: crate::comparison::NoticeFilter::new(),
            window_visible: true,
            pending_bot_update: None,
            pending_schedule_action: None,
            next_request_id: 1,
            tray: None,
            last_tray_signature: String::new(),
            terminal_last_notify: Instant::now(),
            terminal_flush_pending: false,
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
            pending_focus_model_picker: false,
            model_picker_focus: cx.focus_handle(),
            studio_focus: cx.focus_handle(),
            composer_bounds: Rc::new(RefCell::new(None)),
            terminal_model_btn_bounds: Rc::new(RefCell::new(None)),
            textarea_heights: HashMap::new(),
            studio_wake_tx,
            activity_wake_tx,
            toast_wake_tx,
        };
        crate::ui::sync_component_theme(crate::theme::palette(state.theme), state.theme, cx);

        // Background event loop: drain bursts in one update and let each event
        // decide whether the window needs a repaint and the tray needs a refresh.
        cx.spawn(async move |this, cx| loop {
            let Ok(first) = rx.recv().await else {
                break;
            };
            let mut batch = Vec::with_capacity(8);
            batch.push(first);
            while batch.len() < 64 {
                match rx.try_recv() {
                    Ok(ev) => batch.push(ev),
                    Err(_) => break,
                }
            }
            let ok = this.update(cx, |this, cx| {
                let mut notify = false;
                let mut sync_tray = false;
                for ev in batch {
                    let effects = this.handle_event(ev, cx);
                    notify |= effects.notify;
                    sync_tray |= effects.sync_tray;
                }
                if sync_tray {
                    this.sync_tray(cx);
                }
                if notify {
                    cx.notify();
                }
            });
            if ok.is_err() {
                break;
            }
        })
        .detach();

        // Studio animation ticker (sleeps indefinitely on studio_wake_rx when not viewing Studio)
        cx.spawn(async move |this, cx| loop {
            let next_wait = this.update(cx, |this, cx| this.tick_studio(cx));
            match next_wait {
                Ok(Some(wait_ms)) => {
                    let executor = cx.background_executor().clone();
                    executor.timer(Duration::from_millis(wait_ms)).await;
                }
                Ok(None) => {
                    if studio_wake_rx.recv().await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        })
        .detach();

        // Launch splash minimum intro timer (1100ms, matching main)
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            executor.timer(Duration::from_millis(1100)).await;
            let _ = this.update(cx, |this, cx| {
                if advance_launch_intro_done(&mut this.launch_phase, this.loading) {
                    this.schedule_launch_reveal_finish(cx);
                }
                cx.notify();
            });
        })
        .detach();

        // Toast auto-dismiss timer (woken only when a toast is shown)
        cx.spawn(async move |this, cx| {
            while toast_wake_rx.recv().await.is_ok() {
                loop {
                    let remaining = this.update(cx, |this, cx| match &this.toast {
                        Some((_, created)) => {
                            let elapsed = created.elapsed();
                            if elapsed >= Duration::from_millis(3500) {
                                this.toast = None;
                                cx.notify();
                                None
                            } else {
                                Some(Duration::from_millis(3500).saturating_sub(elapsed))
                            }
                        }
                        None => None,
                    });
                    match remaining {
                        Ok(Some(wait)) => {
                            cx.background_executor().clone().timer(wait).await;
                        }
                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
            }
        })
        .detach();

        // Elapsed & terminal dirty ticker (sleeps on activity_wake_rx when idle)
        cx.spawn(async move |this, cx| loop {
            let active = this.update(cx, |this, _| {
                !this.running_bots.is_empty() || this.terminal_dock.is_some()
            });
            match active {
                Ok(true) => {
                    cx.background_executor()
                        .clone()
                        .timer(Duration::from_millis(1000))
                        .await;
                    let ok = this.update(cx, |this, cx| {
                        let dirty = this.terminal_dock.is_some()
                            && this.terminal_ui.borrow_mut().take_dirty();
                        if !this.running_bots.is_empty() || dirty {
                            cx.notify();
                        }
                    });
                    if ok.is_err() {
                        break;
                    }
                }
                Ok(false) => {
                    if activity_wake_rx.recv().await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        })
        .detach();

        state
    }

    pub fn keep_subscription(&mut self, sub: gpui::Subscription) {
        self.subscriptions.push(sub);
    }

    pub fn schedule_launch_reveal_finish(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            executor.timer(Duration::from_millis(780)).await;
            let _ = this.update(cx, |this, cx| {
                if matches!(this.launch_phase, LaunchPhase::Revealing) {
                    this.launch_phase = LaunchPhase::Done;
                    this.pending_focus_root = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn retry_launch_bootstrap(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.launch_phase = LaunchPhase::Intro {
            min_intro_done: true,
            error: None,
        };
        self.bridge.bootstrap();
        cx.notify();
    }

    pub fn start_background(&self) {
        self.bridge.start_scheduler_loop();
        self.bridge.start_pty_gc();
        self.bridge.bootstrap();
        self.bridge.refresh_entries();
        self.bridge.detect_agent_clis();
    }

    pub fn handle_event(&mut self, ev: BridgeEvent, cx: &mut Context<Self>) -> EventEffects {
        let mut effects = EventEffects::default();
        match ev {
            BridgeEvent::Bootstrapped(result) => match result {
                Ok(boot) => {
                    self.apply_bootstrap(boot, cx);
                    // apply_bootstrap already refreshed the tray.
                    effects.sync_tray = false;
                    if advance_launch_bootstrap_ok(&mut self.launch_phase) {
                        self.schedule_launch_reveal_finish(cx);
                    }
                }
                Err(err) => {
                    self.loading = false;
                    advance_launch_bootstrap_err(&mut self.launch_phase, err.clone());
                    self.toast(format!("{}: {err}", crate::i18n::t(self.language, "初始化失败")));
                }
            },
            BridgeEvent::Entries(result) => match result {
                Ok(entries) => {
                    self.entries = entries;
                    self.touch_data();
                    self.after_entries_changed(cx);
                    // after_entries_changed already synced the tray.
                    effects.sync_tray = false;
                }
                Err(err) => self.toast(err),
            },
            BridgeEvent::SearchResults { query, result } => {
                effects.sync_tray = false;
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
                    self.touch_data();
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
                    self.touch_data();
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
                    self.touch_data();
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
                self.touch_data();
            }
            BridgeEvent::Progress(ev) => {
                let bot_id = ev.bot_id.clone();
                let was_running = self.running_bots.contains(&bot_id);
                self.handle_progress_event(ev, cx);
                effects.sync_tray = was_running != self.running_bots.contains(&bot_id);
                if effects.sync_tray {
                    self.touch_data();
                }
            }
            BridgeEvent::Chain(ev) => {
                self.handle_chain_event(ev, cx);
                self.touch_data();
            }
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
                effects.sync_tray = false;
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
                effects.sync_tray = false;
                self.handle_runs_read(request_id, result, cx);
            }
            BridgeEvent::RunRead {
                bot_id,
                run_id,
                result,
            } => {
                effects.sync_tray = false;
                if self.hydrating_runs.get(&bot_id) == Some(&run_id) {
                    self.hydrating_runs.remove(&bot_id);
                }
                match result {
                    Ok(run) => {
                        if merge_latest_run(&mut self.latest_runs, &bot_id, run) {
                            self.record_hydrated_bot(&bot_id);
                            self.touch_data();
                        }
                    }
                    Err(_) => {
                        if let Some(compare) = self.compare.as_mut() {
                            if compare.loading {
                                compare.loading = false;
                                compare.failure = None;
                            }
                        }
                    }
                }
            }
            BridgeEvent::RunMarked {
                bot_id: _,
                run_id,
                result,
            } => {
                effects.sync_tray = false;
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
                    self.touch_data();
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
                    self.touch_data();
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
                    self.touch_data();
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
                    self.touch_data();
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
                effects.sync_tray = false;
                if let Ok(mem) = result {
                    self.bot_memory_cache.insert(bot_id, mem);
                }
            }
            BridgeEvent::MemoryCleared { bot_id, result } => {
                effects.sync_tray = false;
                match result {
                Ok(_) => {
                    self.bot_memory_cache.insert(bot_id, None);
                    self.toast(crate::i18n::t_en(
                        self.language,
                        "已清空该 Bot 的历史记忆",
                        "Bot memory cleared",
                    ));
                }
                Err(err) => self.toast(err),
                }
            }
            BridgeEvent::ConsultResult { request_id, result } => {
                effects.sync_tray = false;
                self.handle_consult_result(request_id, result);
            }
            BridgeEvent::TerminalSpawned { run_id, result } => {
                effects.sync_tray = false;
                self.handle_terminal_spawned(run_id, result);
            }
            BridgeEvent::PtyBytes { session_id, bytes } => {
                let (hint, replies) = self.terminal_ui.borrow_mut().feed(&session_id, &bytes);
                for reply in replies {
                    self.bridge.pty_write(session_id.clone(), reply);
                }
                let mut app_notify = false;
                if let Some(hint) = hint {
                    if let Some(dock) = self.terminal_dock.as_mut() {
                        if dock.session_id.as_deref() == Some(session_id.as_str())
                            && dock.error != hint
                        {
                            dock.error = hint;
                            app_notify = true;
                        }
                    }
                }
                if let Some(dock) = self.terminal_dock.as_mut() {
                    if dock.session_id.as_deref() == Some(session_id.as_str()) && !dock.has_output {
                        dock.has_output = true;
                        app_notify = true;
                    }
                }
                self.bridge.pty_parsed(&session_id);
                self.wake_activity_ticker();
                effects.sync_tray = false;
                let now = Instant::now();
                let elapsed = now.duration_since(self.terminal_last_notify);
                if elapsed >= Duration::from_millis(16) {
                    self.terminal_last_notify = now;
                    if app_notify {
                        effects.notify = true;
                    } else {
                        effects.notify = false;
                        let view = self.terminal_canvas_view.clone();
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }
                } else {
                    // Trailing-edge repaint so the last chunk within the 16ms
                    // window is still painted even if no more bytes arrive.
                    effects.notify = app_notify;
                    if !self.terminal_flush_pending {
                        self.terminal_flush_pending = true;
                        let delay = Duration::from_millis(16).saturating_sub(elapsed);
                        let executor = cx.background_executor().clone();
                        cx.spawn(async move |this, cx| {
                            executor.timer(delay).await;
                            let _ = this.update(cx, |this, cx| {
                                this.terminal_flush_pending = false;
                                this.terminal_last_notify = Instant::now();
                                let view = this.terminal_canvas_view.clone();
                                let _ = view.update(cx, |_, cx| cx.notify());
                            });
                        })
                        .detach();
                    }
                }
            }
            BridgeEvent::PtyExit { session_id } => {
                effects.sync_tray = false;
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
            }
            BridgeEvent::Toast(message) => {
                effects.sync_tray = false;
                self.toast(message);
            }
        }
        effects
    }

    pub fn apply_bootstrap(&mut self, boot: BootstrapPayload, cx: &mut Context<Self>) {
        self.loading = false;
        self.bots = boot.bots;
        self.schedules = boot.schedules;
        self.settings = Some(boot.settings);
        let bot_ids: Vec<String> = self.bots.iter().map(|b| b.id.clone()).collect();
        self.latest_runs = merge_bootstrap_runs(&self.latest_runs, boot.latest_runs, &bot_ids);
        self.status = Some(boot.status);
        self.scheduler = Some(boot.scheduler);
        self.reports_dir = boot.reports_dir;
        self.sync_running_bots(&boot.running_bot_ids);
        self.touch_data();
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
        self.touch_data();
        self.wake_activity_ticker();
    }

    pub fn mark_bot_stopped(&mut self, bot_id: &str) {
        self.running_bots.remove(bot_id);
        self.stopping_bots.remove(bot_id);
        self.running_started_at.remove(bot_id);
        self.touch_data();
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
        self.touch_data();
        if !self.running_bots.is_empty() {
            self.wake_activity_ticker();
        }
    }

    pub fn wake_studio_ticker(&self) {
        if !self.prefs.studio_enabled {
            return;
        }
        let _ = self.studio_wake_tx.try_send(());
    }

    pub fn wake_activity_ticker(&self) {
        let _ = self.activity_wake_tx.try_send(());
    }

    pub fn wake_toast_timer(&self) {
        let _ = self.toast_wake_tx.try_send(());
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.toast = Some((message, Instant::now()));
        self.wake_toast_timer();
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
        if matches!(self.center, CenterMode::Studio) && self.window_visible {
            self.wake_studio_ticker();
        }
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
        self.prefs.save_async(&self.paths.data_dir);
    }

    pub fn set_theme(&mut self, theme: crate::theme::ThemeKind) {
        self.theme = theme;
        self.prefs.theme = Some(theme.as_str().to_string());
        self.save_prefs();
        crate::tray::sync_window_appearance(theme);
    }

    pub fn set_language(&mut self, lang: UiLanguage) {
        self.language = lang;
        self.prefs.language = Some(lang.as_str().to_string());
        self.save_prefs();
        self.touch_data();
    }

    pub fn handle_drag_mouse_move(
        &mut self,
        ev: &gpui::MouseMoveEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.active_drag.clone() else {
            return;
        };
        if ev.pressed_button != Some(gpui::MouseButton::Left) {
            self.finish_active_drag(cx);
            return;
        }
        match drag {
            ActiveDrag::FollowUpHorizontal {
                start_x,
                start_ratio,
                avail_w,
            } => {
                let x: f32 = ev.position.x.into();
                let delta = x - start_x;
                let denom = avail_w.max(240.0);
                self.follow_up_split_ratio = (start_ratio + delta / denom).clamp(0.25, 0.72);
                cx.notify();
            }
            ActiveDrag::FollowUpVertical {
                start_y,
                start_ratio,
                avail_h,
            } => {
                let y: f32 = ev.position.y.into();
                let delta = y - start_y;
                let denom = avail_h.max(240.0);
                self.follow_up_split_ratio = (start_ratio + delta / denom).clamp(0.25, 0.72);
                cx.notify();
            }
            ActiveDrag::InspectorWidth {
                start_x,
                start_width,
            } => {
                let x: f32 = ev.position.x.into();
                self.inspector_width = (start_width + (start_x - x)).clamp(280.0, 640.0);
                cx.notify();
            }
            ActiveDrag::TextareaHeight {
                key,
                start_y,
                start_height,
                min_height,
            } => {
                let y: f32 = ev.position.y.into();
                let next_h =
                    clamp_textarea_height(start_height + (y - start_y), min_height);
                self.textarea_heights.insert(key, next_h);
                cx.notify();
            }
        }
    }

    pub fn finish_active_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.active_drag.take() {
            if !matches!(drag, ActiveDrag::TextareaHeight { .. }) {
                self.prefs.follow_up_split_ratio = self.follow_up_split_ratio;
                self.prefs.inspector_width = self.inspector_width;
                self.save_prefs();
            }
            cx.notify();
        }
    }

    pub fn set_studio_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {        if self.prefs.studio_enabled == enabled {
            return;
        }
        self.prefs.studio_enabled = enabled;
        self.save_prefs();
        if enabled {
            self.sync_studio(cx);
        } else {
            // Drop the world and image caches so disabling actually releases memory.
            self.studio = StudioUiState::new();
            let snapshot = self.studio.snapshot.clone();
            let cache = self.studio.canvas.clone();
            self.studio_view.update(cx, |view, _| view.rebind(snapshot, cache));
            if matches!(self.center, CenterMode::Studio) {
                self.center = CenterMode::Inbox;
            }
            if matches!(self.last_non_settings_center, CenterMode::Studio) {
                self.last_non_settings_center = CenterMode::Inbox;
            }
        }
        cx.notify();
    }

    pub fn sync_studio(&mut self, _cx: &mut Context<Self>) {
        if !self.prefs.studio_enabled {
            return;
        }
        if self.schedules.is_empty() && self.bots.is_empty() && self.loading {
            return;
        }
        let partition = self.studio_partition();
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
        let attention = self.attention_items();
        let attention_ids: HashSet<String> = attention.iter().map(|a| a.bot_id.clone()).collect();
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
        if matches!(self.center, CenterMode::Studio) && self.window_visible {
            self.wake_studio_ticker();
        }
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

    pub fn tick_studio(&mut self, cx: &mut Context<Self>) -> Option<u64> {
        if !self.prefs.studio_enabled {
            self.studio.last_frame = None;
            return None;
        }
        let now_ms_f = now_ms() as f64;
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
                    16
                } else {
                    50
                }
            } else if self.studio.world.has_idle_living_anim() {
                135
            } else {
                250
            };
            // only notify when something visibly changed; repaint only the
            // isolated studio canvas view instead of the whole window tree.
            if wait <= 50 || self.studio.world.has_idle_living_anim() {
                let pal = *crate::theme::palette(self.theme);
                let theme = if self.theme == crate::theme::ThemeKind::Light {
                    crate::studio::types::StudioTheme::Light
                } else {
                    crate::studio::types::StudioTheme::Dark
                };
                let next = crate::studio::canvas_view::StudioSnapshot {
                    desks: self.studio.world.desks.clone(),
                    actors: self.studio.world.actors.clone(),
                    pylons: self.studio.world.pylons.clone(),
                    packets: self.studio.world.packets.clone(),
                    planes: self.studio.world.planes.clone(),
                    time_sec: self.studio.world.time_sec,
                    theme,
                    selected_bot_id: self.studio.focused_bot_id.clone(),
                    unread: self.studio.unread.clone(),
                    palette: pal,
                };
                *self.studio.snapshot.borrow_mut() = next;
                let view = self.studio_view.clone();
                let _ = view.update(cx, |_, cx| cx.notify());
            }
            Some(wait)
        } else {
            self.studio.last_frame = None;
            None
        }
    }

    pub fn touch_data(&mut self) {
        self.data_rev = self.data_rev.wrapping_add(1);
    }

    pub fn attention_items(&mut self) -> Rc<Vec<AttentionItem>> {
        if let Some((rev, lang, items)) = &self.attention_cache {
            if *rev == self.data_rev && *lang == self.language {
                return items.clone();
            }
        }
        let items = Rc::new(collect_attention_items(
            self.language,
            &self.bots,
            &self.latest_runs,
            &self.entries,
        ));
        self.attention_cache = Some((self.data_rev, self.language, items.clone()));
        items
    }

    pub fn studio_partition(
        &mut self,
    ) -> Rc<crate::studio::floors::StudioFloorPartition<BotRecord>> {
        if let Some((rev, partition)) = &self.studio_partition_cache {
            if *rev == self.data_rev {
                return partition.clone();
            }
        }
        let relays = self.active_relays_like();
        let partition = Rc::new(crate::studio::partition_studio_floors(
            &self.bots,
            &self.running_bots,
            &self.running_started_at,
            &relays,
            Some(&mut self.group_run_started_at),
            8,
        ));
        self.studio_partition_cache = Some((self.data_rev, partition.clone()));
        partition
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
        if self.hydrating_runs.get(bot_id) == Some(&latest.id) {
            return;
        }
        self.hydrating_runs.insert(bot_id.to_string(), latest.id);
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


pub fn merge_latest_run(
    latest_runs: &mut HashMap<String, BotRunRecord>,
    bot_id: &str,
    run: BotRunRecord,
) -> bool {
    let should_insert = match latest_runs.get(bot_id) {
        None => true,
        Some(cur) => {
            cur.id < run.id || (cur.id == run.id && (is_slim_run(cur) || !is_slim_run(&run)))
        }
    };
    if should_insert {
        latest_runs.insert(bot_id.to_string(), run);
    }
    should_insert
}

pub fn merge_bootstrap_runs(
    prev: &HashMap<String, BotRunRecord>,
    mut next: HashMap<String, BotRunRecord>,
    bot_ids: &[String],
) -> HashMap<String, BotRunRecord> {
    for (id, run) in next.iter_mut() {
        if let Some(prev_run) = prev.get(id) {
            if prev_run.id > run.id
                || (prev_run.id == run.id && !is_slim_run(prev_run) && is_slim_run(run))
            {
                *run = prev_run.clone();
            }
        }
    }
    for id in bot_ids {
        if !next.contains_key(id) {
            if let Some(prev_run) = prev.get(id) {
                next.insert(id.clone(), prev_run.clone());
            }
        }
    }
    next
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.bridge.pty.close_all();
        self.bridge.scheduler.power.shutdown();
        self.prefs.save(&self.paths.data_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_run(bot_id: &str, id: i64, slim: bool, markdown: &str) -> BotRunRecord {
        let mut payload = serde_json::Map::new();
        if slim {
            payload.insert("_slim".to_string(), Value::Bool(true));
        }
        BotRunRecord {
            id,
            bot_id: bot_id.to_string(),
            schedule_id: None,
            trigger_type: "chain".to_string(),
            started_at: "2026-12-17T10:00:00".to_string(),
            finished_at: "2026-12-17T10:00:05".to_string(),
            status: "ok".to_string(),
            digest_date: "2026-12-17".to_string(),
            window_start: String::new(),
            window_end: String::new(),
            focus_count: 0,
            secondary_count: 0,
            all_sources_failed: false,
            output: BotRunOutput {
                kind: "markdown".to_string(),
                title: "Result".to_string(),
                summary: "summary".to_string(),
                item_count: 0,
                markdown: markdown.to_string(),
                payload: Value::Object(payload),
            },
            deliveries: Vec::new(),
            error: None,
            parent_run_id: Some(1),
            parent_bot_id: Some("upstream".to_string()),
            root_run_id: Some(1),
            chain_depth: 1,
        }
    }

    #[test]
    fn rehydrating_newer_run_for_same_bot_is_never_blocked_and_survives_bootstrap() {
        let mut latest_runs = HashMap::new();
        let mut hydrating: HashMap<String, i64> = HashMap::new();

        // First hydration completes and clears map entry.
        let run10 = sample_run("downstream", 10, false, "# First");
        assert!(merge_latest_run(&mut latest_runs, "downstream", run10));
        hydrating.insert("downstream".to_string(), 10);
        if hydrating.get("downstream") == Some(&10) {
            hydrating.remove("downstream");
        }
        assert!(!hydrating.contains_key("downstream"));

        // Second downstream run arrives via RunRead before bootstrap.
        let run11_full = sample_run("downstream", 11, false, "# Full downstream report");
        assert!(merge_latest_run(&mut latest_runs, "downstream", run11_full));
        assert_eq!(latest_runs.get("downstream").map(|r| r.id), Some(11));

        // Stale or slim bootstrap afterwards must NOT overwrite full run 11.
        let mut boot_map = HashMap::new();
        boot_map.insert(
            "downstream".to_string(),
            sample_run("downstream", 11, true, ""),
        );
        let merged = merge_bootstrap_runs(&latest_runs, boot_map, &["downstream".to_string()]);
        let after = merged.get("downstream").unwrap();
        assert!(!is_slim_run(after));
        assert_eq!(after.output.markdown, "# Full downstream report");

        // Older bootstrap run (id 10) must also not overwrite newer run 11.
        let mut older_boot = HashMap::new();
        older_boot.insert(
            "downstream".to_string(),
            sample_run("downstream", 10, false, "# Old"),
        );
        let merged_older = merge_bootstrap_runs(&latest_runs, older_boot, &["downstream".to_string()]);
        assert_eq!(merged_older.get("downstream").map(|r| r.id), Some(11));
        assert_eq!(
            merged_older.get("downstream").unwrap().output.markdown,
            "# Full downstream report"
        );
        let _ = json!({});
    }

    #[test]
    fn launch_phase_waits_for_both_min_intro_and_bootstrap() {
        // Case 1: bootstrap finishes before 1100ms intro timer -> stays in Intro until timer fires.
        let mut p1 = LaunchPhase::Intro {
            min_intro_done: false,
            error: None,
        };
        assert!(!advance_launch_bootstrap_ok(&mut p1));
        assert_eq!(
            p1,
            LaunchPhase::Intro {
                min_intro_done: false,
                error: None,
            }
        );
        assert!(advance_launch_intro_done(&mut p1, false));
        assert_eq!(p1, LaunchPhase::Revealing);

        // Case 2: 1100ms intro timer fires while still loading -> stays Intro with min_intro_done = true.
        let mut p2 = LaunchPhase::Intro {
            min_intro_done: false,
            error: None,
        };
        assert!(!advance_launch_intro_done(&mut p2, true));
        assert_eq!(
            p2,
            LaunchPhase::Intro {
                min_intro_done: true,
                error: None,
            }
        );
        assert!(advance_launch_bootstrap_ok(&mut p2));
        assert_eq!(p2, LaunchPhase::Revealing);

        // Case 3: bootstrap error surfaces error and does not reveal on timer.
        let mut p3 = LaunchPhase::Intro {
            min_intro_done: false,
            error: None,
        };
        advance_launch_bootstrap_err(&mut p3, "db locked".into());
        assert!(!advance_launch_intro_done(&mut p3, false));
        assert_eq!(
            p3,
            LaunchPhase::Intro {
                min_intro_done: false,
                error: Some("db locked".into()),
            }
        );
    }

    #[test]
    fn clamp_textarea_height_enforces_bounds() {
        assert!((clamp_textarea_height(10.0, 52.0) - 52.0).abs() < f32::EPSILON);
        assert!((clamp_textarea_height(20.0, 30.0) - 48.0).abs() < f32::EPSILON);
        assert!((clamp_textarea_height(220.0, 52.0) - 220.0).abs() < f32::EPSILON);
        assert!((clamp_textarea_height(900.0, 52.0) - 560.0).abs() < f32::EPSILON);
    }
}
