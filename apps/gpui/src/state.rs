use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Entity, FocusHandle, Focusable, Window};
use gpui_component::diff::{DiffMode, DiffState};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use gpui_component::VirtualListScrollHandle;
use serde_json::Value;

use crate::bridge::{BootstrapPayload, Bridge, BridgeEvent};
use crate::i18n::{t, t_en, UiLanguage};
use crate::models::*;
use crate::prefs::GuiPrefs;

#[derive(Clone)]
pub enum InputRef { Single(Entity<InputState>), Multi(Entity<TextareaState>) }

impl InputRef {
    pub fn value(&self, cx: &gpui::App) -> String {
        match self { Self::Single(e) => e.read(cx).value().to_string(), Self::Multi(e) => e.read(cx).value().to_string() }
    }
    pub fn set_value(&self, value: &str, window: &mut Window, cx: &mut gpui::App) {
        let v = value.to_string();
        match self {
            Self::Single(e) => e.update(cx, |s, cx| s.set_value(v, window, cx)),
            Self::Multi(e) => e.update(cx, |s, cx| s.set_value(v, window, cx)),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ModelPickerTarget {
    BotAgent { bot_id: String }, BotFallbackAdd { bot_id: String }, CreateAgent, BotBuilder,
    FollowUp { run_id: i64, submit_question: Option<String> }, TerminalModel { run_id: i64 },
}

#[derive(Debug, Clone)]
pub struct ModelPickerState {
    pub target: ModelPickerTarget, pub anchored: bool, pub anchor_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    pub level: u8, pub cli_id: Option<String>, pub runtime_id: String, pub runtime_label: String,
    pub filter: String, pub selected_index: usize, pub has_initial: bool,
    pub initial_cli_id: String, pub initial_model_id: String, pub initial_runtime_id: String,
}

pub type SelectCallback = Rc<dyn Fn(&mut AppState, &mut Context<AppState>) + 'static>;

#[derive(Clone)]
pub struct DropdownOption { #[allow(dead_code)] pub value: String, pub label: String, pub on_select: SelectCallback }

pub struct DropdownState { #[allow(dead_code)] pub id: String, pub options: Vec<DropdownOption>, pub x: f32, pub y: f32 }

#[derive(Debug, Clone, Default)]
pub struct PaletteState { pub index: usize, pub hits: Vec<RunEntry>, pub limit: usize, pub last_query: String }

#[derive(Debug, Clone)]
pub struct CompareAiState {
    pub stage: u8, pub cli_id: String, pub model: String,
    pub answer: Option<String>, pub error: Option<String>, pub request_id: u64,
}

pub type TrendSeries = (String, Vec<Option<f64>>, Vec<String>);
pub type TrendRows = Vec<TrendSeries>;

#[derive(Debug, Clone)]
pub struct CompareState {
    pub bot_id: String, pub runs: Vec<RunEntry>, pub left_id: i64, pub right_id: i64,
    pub loading: bool, pub failure: Option<String>,
    pub records: Option<(BotRunRecord, BotRunRecord)>,
    pub contents: Option<(crate::comparison::RunContent, crate::comparison::RunContent)>,
    pub diff: Vec<(char, String)>, pub diff_shown: usize,
    pub diff_state: Option<Entity<DiffState>>, pub diff_mode: DiffMode,
    pub trends_open: bool, pub trends: Option<TrendRows>, pub trends_loading: bool,
    pub ai: Option<CompareAiState>, pub load_request: u64, pub trend_request: u64,
}

impl CompareState {
    pub fn new(bot_id: String, runs: Vec<RunEntry>, left_id: i64, right_id: i64) -> Self {
        Self {
            bot_id, runs, left_id, right_id, loading: true, failure: None, records: None,
            contents: None, diff: Vec::new(), diff_shown: 0, diff_state: None,
            diff_mode: DiffMode::Unified, trends_open: false, trends: None,
            trends_loading: false, ai: None, load_request: 0, trend_request: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AvatarPickerState { pub bot_id: String, pub x: f32, pub y: f32 }

#[derive(Debug, Clone)]
pub enum BotUpdateContext { InspectorSave, CreateEditSave, ToggleEnabled { bot_id: String, enabled: bool }, AvatarChange { bot_id: String } }

#[derive(Debug, Clone)]
pub enum ScheduleActionContext { Upsert { name: String, no_weekdays: bool }, Toggle { enabled: bool }, Delete { name: String } }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchPhase { Intro { min_intro_done: bool, error: Option<String> }, Revealing, Done }

#[derive(Clone, Debug, PartialEq)]
pub enum ActiveDrag {
    FollowUpHorizontal { start_x: f32, start_ratio: f32, avail_w: f32 },
    FollowUpVertical { start_y: f32, start_ratio: f32, avail_h: f32 },
    InspectorWidth { start_x: f32, start_width: f32 },
    TextareaHeight { key: String, start_y: f32, start_height: f32, min_height: f32 },
}

pub fn clamp_textarea_height(height: f32, min_height: f32) -> f32 { height.clamp(min_height.max(48.0), 560.0) }

pub fn advance_launch_intro_done(phase: &mut LaunchPhase, loading: bool) -> bool {
    if let LaunchPhase::Intro { min_intro_done, error } = phase {
        if error.is_some() { return false; }
        *min_intro_done = true;
        if !loading { *phase = LaunchPhase::Revealing; return true; }
    }
    false
}

pub fn advance_launch_bootstrap_ok(phase: &mut LaunchPhase) -> bool {
    if matches!(phase, LaunchPhase::Intro { min_intro_done: true, .. }) { *phase = LaunchPhase::Revealing; return true; }
    false
}

pub fn advance_launch_bootstrap_err(phase: &mut LaunchPhase, err: String) {
    if let LaunchPhase::Intro { error, .. } = phase { *error = Some(err); }
}

#[derive(Clone, Copy, Debug)]
pub struct EventEffects { pub notify: bool, pub sync_tray: bool }
impl Default for EventEffects { fn default() -> Self { Self { notify: true, sync_tray: true } } }

#[derive(Clone, Copy, Debug, Default)]
pub struct ExecEditState { pub retries: Option<u8>, pub no_timeout: Option<bool> }

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateInstallState {
    #[default] Idle, Downloading { received: u64, total: u64 },
    Verifying, Extracting, Applying, Failed(String),
}

pub struct AppState {
    pub bridge: Bridge, pub paths: crate::models::RuntimePaths, pub prefs: GuiPrefs,
    pub theme: crate::theme::ThemeKind, pub language: UiLanguage, pub loading: bool,
    pub reduced_motion: bool,
    pub launch_phase: LaunchPhase, pub center: CenterMode, pub last_non_settings_center: CenterMode,
    pub inspector_collapsed: bool, pub inspector_width: f32, pub follow_up_split_ratio: f32,
    pub active_drag: Option<ActiveDrag>, pub bots_expanded: bool,
    pub avatar_picker: Option<AvatarPickerState>,
    pub avatar_hover_bounce: HashMap<String, u64>,
    pub avatar_hover_seq: u64,
    pub chain_stage_expanded: HashSet<String>,
    pub chain_stage_collapsed_live: HashSet<String>,
    pub recent_completions: HashMap<String, i64>,
    pub pending_template_import: Option<(String, bool)>,
    pub bots: Vec<BotRecord>, pub schedules: Vec<ScheduleRecord>,
    pub settings: Option<AppSettings>, pub settings_draft: Option<AppSettings>,
    pub settings_dirty: bool, pub settings_section: String,
    pub status: Option<StatusSummary>, pub scheduler: Option<SchedulerState>, pub reports_dir: String,
    pub latest_runs: HashMap<String, BotRunRecord>, pub entries: Vec<RunEntry>,
    pub overview_stats: Option<faro_core::db::OverviewStats>,
    pub storage_stats: faro_core::StorageStats, pub compacting_storage: bool,
    pub overview_refresh_requested_day: Option<String>, pub data_rev: u64,
    pub attention_cache: Option<(u64, UiLanguage, Rc<Vec<AttentionItem>>)>,
    pub rail_cache: Option<(u64, UiLanguage, Rc<crate::views::rail::RailDerived>)>,
    pub inbox_cache: Option<Rc<crate::views::inbox::InboxDerived>>,
    pub overview_cache: Option<crate::views::overview::OverviewCache>,
    pub selected_snapshot: Option<BotRunRecord>, pub expanded_finding_id: Option<String>,
    pub running_bots: HashSet<String>, pub running_started_at: HashMap<String, i64>,
    pub stopping_bots: HashSet<String>, pub run_logs: HashMap<String, Vec<RunProgressEvent>>,
    pub running_sessions: HashMap<String, faro_core::agent_cli::RunCliSession>,
    pub live_stream_collapsed: HashSet<String>, pub active_relays: HashMap<String, ChainRelayState>,
    pub node_pulse: HashMap<String, NodePulseState>, pub bot_memory_cache: HashMap<String, Option<BotMemoryRecord>>,
    pub agent_clis: Option<Vec<DetectedAgentCli>>, pub probing_agent_clis: bool, pub agent_cli_probe_error: bool,
    pub schedule_modal: Option<ScheduleDraft>, pub schedule_rule_kind: String, pub schedule_error: String,
    pub schedule_interval_hours: bool, pub schedule_interval_value: String,
    pub schedule_monthly_day: String, pub schedule_once: String, pub schedule_cron: String,
    pub create_draft: Option<CreateDraft>, pub import_modal: Option<ImportModalState>,
    pub edit_draft: Option<EditBotDraft>, pub bot_builder: BotBuilderState,
    pub terminal_dock: Option<TerminalDockState>, pub terminal_ui: Rc<RefCell<crate::terminal::TerminalUi>>,
    pub terminal_focus: FocusHandle, pub terminal_canvas_view: Entity<crate::terminal::TerminalCanvasView>,
    pub terminal_canvas_params: Rc<RefCell<crate::terminal::TerminalCanvasParams>>,
    pub context_menu: Option<ContextMenuState>, pub confirm_dialog: Option<ConfirmDialogState>,
    pub toast: Option<(String, Instant)>, pub model_picker: Option<ModelPickerState>,
    pub palette: Option<PaletteState>, pub compare: Option<CompareState>,
    pub inputs: HashMap<String, InputRef>,
    input_subscriptions: HashMap<String, gpui::Subscription>,
    subscriptions: Vec<gpui::Subscription>,
    pub focus_handle: FocusHandle, pub hydrated_run_bots: Vec<String>, pub hydrating_runs: HashMap<String, i64>,
    pub inbox_filter: usize, pub inbox_bot_filter: Option<String>,
    pub inbox_scroll: VirtualListScrollHandle, pub history_scroll: VirtualListScrollHandle,
    pub inbox_selected_index: Option<usize>, pub collapsed_chains: HashSet<String>,
    pub schedule_search: String, pub new_notice_filter: crate::comparison::NoticeFilter,
    pub pending_bot_update: Option<BotUpdateContext>, pub pending_schedule_action: Option<ScheduleActionContext>,
    pub next_request_id: u64, pub tray: Option<crate::tray::TrayHandle>, pub last_tray_signature: String,
    pub terminal_last_notify: Instant, pub terminal_flush_pending: bool,
    pub inspector_error: String, pub inspector_advanced_open: bool, pub task_drafts: HashMap<String, CreateDraft>,
    pub connection_test_pending: Option<(String, u64)>, pub connection_test_result: Option<(String, bool, String)>,
    pub dropdown: Option<DropdownState>, pub follow_up_choices: HashMap<i64, FollowUpModel>,
    pub follow_up_questions: HashMap<i64, String>, pub follow_up_sent_question: String,
    pub pending_snapshot: Option<(u64, String, i64, CenterMode)>,
    pub compare_trend_samples: Vec<(String, i64, String)>, pub pending_run_menu: Option<(u64, String, i64, f32, f32)>,
    pub execution_details_open: bool, pub history_modal_open: bool, pub history_selected_bot: Option<String>,
    pub chart_table_modes: HashSet<String>,
    pub overview_tab: u8,
    pub usage_stats: faro_core::db::UsageStats,
    pub custom_themes: Vec<crate::theme::LoadedCustomTheme>,
    pub themes_sig: Vec<(String, u64, u128)>,
    pub pinned_metric_series: HashMap<(String, String), faro_core::db::MetricSeries>,
    pub pin_metric_picker_open: bool,
    pub pin_metric_bot_id: Option<String>,
    pub bot_metric_keys_cache: HashMap<String, Vec<String>>,
    pub expanded_inbox_groups: HashSet<String>,
    pub expanded_inbox_groups_rev: u64,
    pub pending_approvals: Vec<PendingChainApproval>,
    pub exec_edits: HashMap<String, ExecEditState>,
    pub pending_focus_terminal: bool, pub pending_focus_root: bool,
    pub pending_focus_palette: bool, pub pending_focus_model_picker: bool,
    pub model_picker_focus: FocusHandle,
    pub composer_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub terminal_model_btn_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pub textarea_heights: HashMap<String, f32>, pub launch_at_login: bool,
    pub update_checking: bool, pub startup_update_checked: bool, pub update_banner_dismissed: bool,
    pub update_result: Option<Result<faro_core::http::ReleaseCheckResult, String>>,
    pub update_eligibility: faro_core::updater::UpdateEligibility,
    pub update_install: UpdateInstallState, pub update_cancel: Option<Arc<AtomicBool>>, pub update_request_id: u64,
    activity_wake_tx: async_channel::Sender<()>, toast_wake_tx: async_channel::Sender<()>,
}

impl Focusable for AppState { fn focus_handle(&self, _: &gpui::App) -> FocusHandle { self.focus_handle.clone() } }

impl AppState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, bridge: Bridge, rx: async_channel::Receiver<BridgeEvent>, prefs: GuiPrefs) -> Self {
        let paths = bridge.paths.clone();
        let mut theme = prefs.theme.as_deref().and_then(crate::theme::ThemeKind::from_str).unwrap_or_else(|| {
            if window.appearance() == gpui::WindowAppearance::Light { crate::theme::ThemeKind::Light } else { crate::theme::ThemeKind::Dark }
        });
        let (custom_themes, _) = crate::theme::load_custom_themes(&paths.data_dir);
        let themes_sig = crate::theme::themes_dir_signature(&paths.data_dir);
        if let Some(cid) = prefs.custom_theme.as_deref() {
            if let Some(ct) = custom_themes.iter().find(|t| t.id == cid) {
                theme = ct.base;
                crate::theme::apply_custom_theme(Some(ct.palette));
            } else {
                crate::theme::apply_custom_theme(None);
            }
        } else {
            crate::theme::apply_custom_theme(None);
        }
        let language = prefs.language.as_deref().map(UiLanguage::from_code).unwrap_or(UiLanguage::Zh);
        let inspector_width = if (280.0..=640.0).contains(&prefs.inspector_width) { prefs.inspector_width } else { 344.0 };
        let follow_up_split_ratio = if (0.25..=0.72).contains(&prefs.follow_up_split_ratio) { prefs.follow_up_split_ratio } else { 0.40 };
        let (activity_wake_tx, activity_wake_rx) = async_channel::bounded(1);
        let (toast_wake_tx, toast_wake_rx) = async_channel::bounded(1);
        let (focus_handle, terminal_focus) = (cx.focus_handle(), cx.focus_handle());
        let terminal_ui = Rc::new(RefCell::new(crate::terminal::TerminalUi::new()));
        let terminal_canvas_params = Rc::new(RefCell::new(crate::terminal::TerminalCanvasParams::new()));
        let (tb, weak) = (bridge.clone(), cx.weak_entity());
        let terminal_canvas_view = cx.new(|_| crate::terminal::TerminalCanvasView::new(terminal_canvas_params.clone(), terminal_focus.clone(), terminal_ui.clone(), tb, weak));
        let state = Self {
            bridge, paths, prefs, theme, language, loading: true,
            reduced_motion: crate::tray::prefers_reduced_motion(),
            launch_phase: LaunchPhase::Intro { min_intro_done: false, error: None },
            center: CenterMode::Inbox, last_non_settings_center: CenterMode::Inbox,
            inspector_collapsed: true, inspector_width, follow_up_split_ratio, active_drag: None,
            bots_expanded: true,
            avatar_picker: None,
            avatar_hover_bounce: HashMap::new(),
            avatar_hover_seq: 0,
            chain_stage_expanded: HashSet::new(),
            chain_stage_collapsed_live: HashSet::new(),
            recent_completions: HashMap::new(),
            pending_template_import: None,
            bots: Vec::new(), schedules: Vec::new(), settings: None,
            settings_draft: None, settings_dirty: false, settings_section: "general".into(),
            status: None, scheduler: None, reports_dir: String::new(), latest_runs: HashMap::new(),
            entries: Vec::new(), overview_stats: None, storage_stats: Default::default(),
            compacting_storage: false, overview_refresh_requested_day: None, data_rev: 1,
            attention_cache: None, rail_cache: None, inbox_cache: None, overview_cache: None,
            selected_snapshot: None, expanded_finding_id: None, running_bots: HashSet::new(),
            running_started_at: HashMap::new(), stopping_bots: HashSet::new(), run_logs: HashMap::new(),
            running_sessions: HashMap::new(), live_stream_collapsed: HashSet::new(),
            active_relays: HashMap::new(), node_pulse: HashMap::new(), bot_memory_cache: HashMap::new(),
            agent_clis: None, probing_agent_clis: false, agent_cli_probe_error: false,
            schedule_modal: None, schedule_rule_kind: String::new(), schedule_error: String::new(),
            schedule_interval_hours: false, schedule_interval_value: "30".into(),
            schedule_monthly_day: "1".into(), schedule_once: String::new(), schedule_cron: String::new(),
            create_draft: None, import_modal: None, edit_draft: None, bot_builder: Default::default(),
            terminal_dock: None, terminal_ui, terminal_focus, terminal_canvas_view, terminal_canvas_params,
            context_menu: None, confirm_dialog: None, toast: None, model_picker: None,
            palette: None, compare: None, inputs: HashMap::new(), input_subscriptions: HashMap::new(),
            subscriptions: Vec::new(), focus_handle, hydrated_run_bots: Vec::new(),
            hydrating_runs: HashMap::new(), inbox_filter: 0, inbox_bot_filter: None,
            inbox_scroll: VirtualListScrollHandle::new(), history_scroll: VirtualListScrollHandle::new(),
            inbox_selected_index: None, collapsed_chains: HashSet::new(), schedule_search: String::new(),
            new_notice_filter: crate::comparison::NoticeFilter::new(),
            pending_bot_update: None, pending_schedule_action: None, next_request_id: 1,
            tray: None, last_tray_signature: String::new(), terminal_last_notify: Instant::now(),
            terminal_flush_pending: false, inspector_error: String::new(), inspector_advanced_open: false,
            task_drafts: HashMap::new(), connection_test_pending: None, connection_test_result: None,
            dropdown: None, follow_up_choices: HashMap::new(), follow_up_questions: HashMap::new(),
            follow_up_sent_question: String::new(), pending_snapshot: None,
            compare_trend_samples: Vec::new(), pending_run_menu: None,
            execution_details_open: false, history_modal_open: false, history_selected_bot: None,
            chart_table_modes: HashSet::new(),
            overview_tab: 0,
            usage_stats: Default::default(),
            custom_themes,
            themes_sig,
            pinned_metric_series: HashMap::new(),
            pin_metric_picker_open: false,
            pin_metric_bot_id: None,
            bot_metric_keys_cache: HashMap::new(),
            expanded_inbox_groups: HashSet::new(),
            expanded_inbox_groups_rev: 0,
            pending_approvals: Vec::new(),
            exec_edits: HashMap::new(), pending_focus_terminal: false, pending_focus_root: false,
            pending_focus_palette: false, pending_focus_model_picker: false,
            model_picker_focus: cx.focus_handle(),
            composer_bounds: Rc::new(RefCell::new(None)),
            terminal_model_btn_bounds: Rc::new(RefCell::new(None)),
            textarea_heights: HashMap::new(), launch_at_login: crate::launch_agent::is_enabled(),
            update_checking: false, startup_update_checked: false, update_banner_dismissed: false,
            update_result: None,
            update_eligibility: faro_core::updater::UpdateEligibility::Ineligible { reason_zh: String::new(), reason_en: String::new() },
            update_install: UpdateInstallState::Idle, update_cancel: None, update_request_id: 0,
            activity_wake_tx, toast_wake_tx,
        };
        crate::ui::sync_component_theme(&crate::theme::palette(state.theme), state.theme, cx);

        let watch_dir = state.paths.data_dir.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let wd = watch_dir.clone();
            let sig = cx.background_executor().spawn(async move { crate::theme::themes_dir_signature(&wd) }).await;
            let ok = this.update(cx, |this, cx| {
                if sig != this.themes_sig {
                    this.reload_custom_themes(false, cx);
                }
            });
            if ok.is_err() { break; }
        }).detach();

        cx.spawn(async move |this, cx| {
            let elig = cx.background_executor().spawn(async { faro_core::updater::inspect_current_app() }).await;
            let _ = this.update(cx, |this, cx| { this.update_eligibility = elig; cx.notify(); });
        }).detach();

        cx.spawn(async move |this, cx| loop {
            let Ok(first) = rx.recv().await else { break };
            let mut batch = Vec::with_capacity(8);
            batch.push(first);
            while batch.len() < 64 { match rx.try_recv() { Ok(ev) => batch.push(ev), Err(_) => break } }
            let ok = this.update(cx, |this, cx| {
                let (mut notify, mut sync_tray) = (false, false);
                for ev in batch { let eff = this.handle_event(ev, cx); notify |= eff.notify; sync_tray |= eff.sync_tray; }
                if sync_tray { this.sync_tray(cx); }
                if notify { cx.notify(); }
            });
            if ok.is_err() { break; }
        }).detach();

        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1100)).await;
            let _ = this.update(cx, |this, cx| {
                if advance_launch_intro_done(&mut this.launch_phase, this.loading) { this.schedule_launch_reveal_finish(cx); }
                cx.notify();
            });
        }).detach();

        cx.spawn(async move |this, cx| {
            while toast_wake_rx.recv().await.is_ok() {
                loop {
                    let remaining = this.update(cx, |this, cx| match &this.toast {
                        Some((_, created)) if created.elapsed() >= Duration::from_millis(3500) => { this.toast = None; cx.notify(); None }
                        Some((_, created)) => Some(Duration::from_millis(3500).saturating_sub(created.elapsed())),
                        None => None,
                    });
                    match remaining {
                        Ok(Some(wait)) => cx.background_executor().timer(wait).await,
                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
            }
        }).detach();

        cx.spawn(async move |this, cx| loop {
            let active = this.update(cx, |this, _| !this.running_bots.is_empty() || this.terminal_dock.is_some() || this.bot_builder.work_dir.is_some());
            match active {
                Ok(true) => {
                    cx.background_executor().timer(Duration::from_millis(1000)).await;
                    let ok = this.update(cx, |this, cx| {
                        let has_running = !this.running_bots.is_empty();
                        let term_dirty = this.terminal_dock.is_some() && this.terminal_ui.borrow_mut().take_dirty();
                        this.poll_builder_bundle_if_needed();
                        if has_running { cx.notify(); }
                        if term_dirty { this.notify_terminal_canvas(cx); }
                    });
                    if ok.is_err() { break; }
                }
                Ok(false) => if activity_wake_rx.recv().await.is_err() { break },
                Err(_) => break,
            }
        }).detach();
        state
    }

    pub fn keep_subscription(&mut self, sub: gpui::Subscription) { self.subscriptions.push(sub); }

    pub fn schedule_launch_reveal_finish(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(780)).await;
            let _ = this.update(cx, |this, cx| {
                if matches!(this.launch_phase, LaunchPhase::Revealing) {
                    this.launch_phase = LaunchPhase::Done;
                    this.pending_focus_root = true;
                    cx.notify();
                }
            });
        }).detach();
    }

    pub fn retry_launch_bootstrap(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.launch_phase = LaunchPhase::Intro { min_intro_done: true, error: None };
        self.bridge.bootstrap();
        cx.notify();
    }

    pub fn start_background(&mut self) {
        self.bridge.cleanup_stale_updates();
        self.bridge.start_scheduler_loop();
        self.bridge.start_pty_gc();
        self.bridge.bootstrap();
        self.refresh_agent_clis();
    }

    pub fn update_proxy_settings(&self) -> (Option<String>, bool, bool) {
        self.settings.as_ref().map(|s| (
            (!s.egress_proxy_url.trim().is_empty()).then(|| s.egress_proxy_url.clone()),
            s.allow_private_network, s.proxy_filters_destinations,
        )).unwrap_or((None, false, false))
    }

    pub fn trigger_update_check(&mut self, silent: bool) {
        if self.update_checking || !matches!(self.update_install, UpdateInstallState::Idle | UpdateInstallState::Failed(_)) { return; }
        self.update_checking = true;
        if !silent {
            self.update_result = None;
            if matches!(self.update_install, UpdateInstallState::Failed(_)) { self.update_install = UpdateInstallState::Idle; }
        }
        let (proxy, allow_private, proxy_filters) = self.update_proxy_settings();
        self.bridge.check_for_updates(env!("CARGO_PKG_VERSION").into(), proxy, allow_private, proxy_filters, silent);
    }

    pub fn start_self_update(&mut self, cx: &mut Context<Self>) {
        if matches!(self.update_install, UpdateInstallState::Downloading { .. } | UpdateInstallState::Verifying | UpdateInstallState::Extracting | UpdateInstallState::Applying) { return; }
        if !self.running_bots.is_empty() {
            let n = self.running_bots.len();
            self.toast(if self.language == UiLanguage::En { format!("{n} Bot(s) are currently running. Wait for them to finish before updating.") } else { format!("当前有 {n} 个 Bot 正在运行，请等待结束后再更新") });
            cx.notify();
            return;
        }
        let Some(Ok(ref res)) = self.update_result else { return };
        if !res.update_available { return; }
        let Some(asset) = res.asset.clone() else { return };
        let version = res.latest.clone();
        self.update_request_id = self.update_request_id.wrapping_add(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.update_cancel = Some(cancel.clone());
        self.update_install = UpdateInstallState::Downloading { received: 0, total: asset.size };
        let (proxy, allow_private, proxy_filters) = self.update_proxy_settings();
        self.bridge.install_update(self.update_request_id, version, asset, proxy, allow_private, proxy_filters, cancel);
        cx.notify();
    }

    pub fn cancel_self_update(&mut self, cx: &mut Context<Self>) {
        self.update_request_id = self.update_request_id.wrapping_add(1);
        if let Some(cancel) = self.update_cancel.take() { cancel.store(true, Ordering::Relaxed); }
        self.update_install = UpdateInstallState::Idle;
        cx.notify();
    }

    pub fn handle_event(&mut self, ev: BridgeEvent, cx: &mut Context<Self>) -> EventEffects {
        let mut effects = EventEffects::default();
        match ev {
            BridgeEvent::Bootstrapped(Ok(boot)) => {
                self.apply_bootstrap(boot, cx);
                effects.sync_tray = false;
                if advance_launch_bootstrap_ok(&mut self.launch_phase) { self.schedule_launch_reveal_finish(cx); }
            }
            BridgeEvent::Bootstrapped(Err(err)) => {
                self.loading = false;
                advance_launch_bootstrap_err(&mut self.launch_phase, err.clone());
                self.toast(format!("{}: {err}", t(self.language, "初始化失败")));
            }
            BridgeEvent::Entries(Ok((entries, overview_stats))) => {
                self.entries = entries;
                self.overview_stats = Some(overview_stats);
                self.touch_data();
                self.after_entries_changed(cx);
                effects.sync_tray = false;
            }
            BridgeEvent::Entries(Err(err)) => self.toast(err),
            BridgeEvent::SearchResults { query, result } => {
                effects.sync_tray = false;
                if let Some(p) = self.palette.as_mut().filter(|p| p.last_query == query) {
                    if let Ok(mut rows) = result {
                        rows.truncate(40);
                        p.hits = rows;
                        p.index = p.index.min(p.hits.len().saturating_sub(1));
                    }
                }
            }
            BridgeEvent::BotCreated(Ok(payload)) => {
                self.bots = payload.bots; self.touch_data(); self.bridge.refresh_entries();
                self.handle_bot_created(payload.bot, cx);
            }
            BridgeEvent::BotCreated(Err(err)) => {
                let prefix = t_en(self.language, "创建失败", "Creation failed");
                if let Some(d) = self.create_draft.as_mut() { d.pending = false; d.error = format!("{prefix}。{err}"); }
                self.toast(format!("{prefix}: {err}"));
            }
            BridgeEvent::BotUpdated(Ok(payload)) => {
                self.bots = payload.bots; self.touch_data(); self.bridge.refresh_entries();
                self.handle_bot_updated(payload.bot, cx);
            }
            BridgeEvent::BotUpdated(Err(err)) => self.handle_bot_update_error(err),
            BridgeEvent::BotDeleted(Ok(payload)) => {
                self.bots = payload.bots; self.schedules = payload.schedules; self.touch_data();
                if let CenterMode::Bot { bot_id } = self.center.clone() {
                    if !self.bots.iter().any(|b| b.id == bot_id) {
                        self.center = self.bots.first().map(|b| CenterMode::Bot { bot_id: b.id.clone() }).unwrap_or(CenterMode::Automations);
                        self.inspector_collapsed = true;
                    }
                }
                self.bridge.refresh_entries();
            }
            BridgeEvent::BotDeleted(Err(err)) => self.toast(err),
            BridgeEvent::BotRunFinished { bot_id, result } => { self.handle_bot_run_finished(&bot_id, result, cx); self.refresh_pinned_metrics(); self.touch_data(); }
            BridgeEvent::Progress(ev) => {
                let bot_id = ev.bot_id.clone();
                let was_running = self.running_bots.contains(&bot_id);
                self.handle_progress_event(ev, cx);
                effects.sync_tray = was_running != self.running_bots.contains(&bot_id);
                if effects.sync_tray { self.touch_data(); }
            }
            BridgeEvent::Chain(ev) => { self.handle_chain_event(ev, cx); self.touch_data(); }
            BridgeEvent::SchedulerTick { event, schedule_id, error, .. } => {
                if matches!(event.as_str(), "schedule_auto_paused" | "schedule_ended") {
                    let sname = schedule_id.as_deref()
                        .and_then(|sid| self.schedules.iter().find(|s| s.id == sid).map(|s| s.name.as_str()))
                        .unwrap_or("定时计划");
                    let reason = error.unwrap_or_else(|| if event == "schedule_ended" { "已到达截止时间".into() } else { "连续失败已自动暂停".into() });
                    let msg = format!("{sname} · {reason}");
                    self.toast(msg.clone());
                    if self.prefs.notices != "off" {
                        self.bridge.notify_desktop(msg);
                    }
                }
                self.bridge.bootstrap();
            }
            BridgeEvent::AgentClis(result) => {
                effects.sync_tray = false;
                self.probing_agent_clis = false;
                match result {
                    Ok(clis) => { self.agent_clis = Some(clis); self.agent_cli_probe_error = false; }
                    Err(_) => { self.agent_clis = Some(Vec::new()); self.agent_cli_probe_error = true; }
                }
            }
            BridgeEvent::RunsRead { request_id, result } => { effects.sync_tray = false; self.handle_runs_read(request_id, result, cx); }
            BridgeEvent::RunRead { bot_id, run_id, result } => {
                effects.sync_tray = false;
                if self.hydrating_runs.get(&bot_id) == Some(&run_id) { self.hydrating_runs.remove(&bot_id); }
                if let Ok(run) = result {
                    if merge_latest_run(&mut self.latest_runs, &bot_id, run) { self.record_hydrated_bot(&bot_id); self.touch_data(); }
                }
            }
            BridgeEvent::RunMarked { bot_id, run_id, read, starred, result } => {
                match result {
                    Err(err) => { effects.sync_tray = false; self.toast(err); self.bridge.refresh_entries(); }
                    Ok(()) => {
                        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == run_id && e.bot_id == bot_id) {
                            if let Some(r) = read {
                                if entry.read != r {
                                    entry.read = r;
                                    if let Some(ov) = self.overview_stats.as_mut() {
                                        ov.unread = if r { ov.unread.saturating_sub(1) } else { ov.unread + 1 };
                                    }
                                }
                            }
                            if let Some(s) = starred { entry.starred = s; }
                            self.touch_data();
                        }
                    }
                }
            }
            BridgeEvent::AllRunsMarkedRead { bot_id, result } => match result {
                Ok(count) => {
                    for e in &mut self.entries {
                        if bot_id.as_deref().is_none_or(|b| b == e.bot_id) { e.read = true; }
                    }
                    self.touch_data();
                    if count > 0 {
                        self.toast(if self.language == UiLanguage::En {
                            format!("Marked {count} run{} as read", if count == 1 { "" } else { "s" })
                        } else { format!("已将 {count} 条记录标为已读") });
                    }
                    self.bridge.refresh_entries();
                }
                Err(err) => { self.toast(format!("{}：{err}", t_en(self.language, "批量标记失败", "Failed to mark all read"))); self.bridge.refresh_entries(); }
            },
            BridgeEvent::BotsExported(Ok((json, n, san))) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(json));
                let msg = match (self.language, san > 0) {
                    (UiLanguage::En, true) => format!("Copied {n} Bot config(s) to clipboard ({san} secret env sanitized)"),
                    (UiLanguage::En, false) => format!("Copied {n} Bot config(s) to clipboard"),
                    (UiLanguage::Zh, true) => format!("已复制 {n} 个 Bot 配置到剪贴板（{san} 项敏感变量已脱敏为 ${{KEY}}）"),
                    (UiLanguage::Zh, false) => format!("已复制 {n} 个 Bot 配置到剪贴板"),
                };
                self.toast(msg);
            }
            BridgeEvent::BotsExported(Err(err)) => self.toast(format!("{}：{err}", t_en(self.language, "导出失败", "Export failed"))),
            BridgeEvent::BotsImported(Ok(outcome)) => {
                self.import_modal = None;
                self.remove_inputs_with_prefix("import:");
                let pending_tpl = self.pending_template_import.take();
                if let (Some((title, ai_enabled)), Some(first_id)) = (pending_tpl, outcome.imported_bot_ids.first().cloned()) {
                    self.selected_snapshot = None;
                    self.inspector_collapsed = true;
                    self.center = CenterMode::Bot { bot_id: first_id };
                    self.toast(if ai_enabled {
                        if self.language == UiLanguage::En {
                            format!("Imported \"{title}\" — run the upstream Bot to see the chain live")
                        } else {
                            format!("已导入「{title}」，点「立即运行」体验脚本 → AI 联动")
                        }
                    } else if self.language == UiLanguage::En {
                        format!("Imported \"{title}\" — upstream check is ready; downstream AI Bot paused (no local AI CLI detected)")
                    } else {
                        format!("已导入「{title}」：上游只读巡检已就绪，未检测到本机 AI CLI，下游 AI Bot 已暂存为暂停")
                    });
                    self.bridge.bootstrap();
                } else {
                    self.bridge.bootstrap();
                    let (c, w) = (outcome.imported_bot_ids.len(), outcome.warnings.len());
                    let suffix = if w == 0 { String::new() } else if self.language == UiLanguage::En {
                        format!(" ({w} warning(s) — check delivery targets)")
                    } else { format!("（{w} 条提示：请检查投递目标绑定）") };
                    self.toast(if self.language == UiLanguage::En { format!("Imported {c} Bot(s){suffix}") } else { format!("已导入 {c} 个 Bot{suffix}") });
                }
            }
            BridgeEvent::BotsImported(Err(err)) => {
                self.pending_template_import = None;
                if let Some(m) = self.import_modal.as_mut() { m.pending = false; m.error = err; }
                else { self.toast(format!("{}：{err}", t_en(self.language, "导入失败", "Import failed"))); }
            }
            BridgeEvent::BuilderBundleInspected { stamp, result } => {
                effects.sync_tray = false;
                if self.bot_builder.bundle_stamp != Some(stamp) { return effects; }
                self.bot_builder.bundle_status = match result {
                    Ok(Some((bundle, preview))) => {
                        if !self.bot_builder.imported_bot_ids.is_empty() {
                            self.bot_builder.bundle_dirty_since_import = self.bot_builder.committed_stamp != Some(stamp);
                        }
                        BuilderBundleStatus::Ready { bundle, preview }
                    }
                    Ok(None) => BuilderBundleStatus::Idle,
                    Err(err) => BuilderBundleStatus::Error(err),
                };
            }
            BridgeEvent::BuilderBundleCommitted { stamp, result } => {
                self.bot_builder.importing = false;
                match result {
                    Ok(payload) => {
                        let was_update = !self.bot_builder.imported_bot_ids.is_empty();
                        self.bots = payload.bots; self.schedules = payload.schedules;
                        self.touch_data(); self.bridge.refresh_entries();
                        let out = payload.outcome;
                        let count = out.imported_bot_ids.len();
                        self.bot_builder.bot_remaps.extend(out.id_remaps);
                        self.bot_builder.schedule_remaps.extend(out.schedule_id_remaps);
                        for id in out.imported_bot_ids { if !self.bot_builder.imported_bot_ids.contains(&id) { self.bot_builder.imported_bot_ids.push(id); } }
                        for sid in out.imported_schedule_ids { if !self.bot_builder.imported_schedule_ids.contains(&sid) { self.bot_builder.imported_schedule_ids.push(sid); } }
                        let warn_n = out.warnings.len();
                        self.bot_builder.last_import_warnings = out.warnings;
                        self.bot_builder.bundle_dirty_since_import = false;
                        if stamp.is_some() {
                            self.bot_builder.bundle_stamp = stamp;
                            self.bot_builder.committed_stamp = stamp;
                        }
                        if let (Some(work_dir), Some(st)) = (self.bot_builder.work_dir.clone(), self.bot_builder.bundle_stamp) {
                            self.bridge.inspect_builder_bundle(
                                work_dir.join(faro_core::bot_builder::BUILDER_BUNDLE_FILENAME), st,
                                self.bot_builder.imported_bot_ids.iter().cloned().collect(),
                                self.bot_builder.imported_schedule_ids.iter().cloned().collect(),
                                self.bot_builder.bot_remaps.clone(), self.bot_builder.schedule_remaps.clone(),
                            );
                        }
                        let ws = if warn_n == 0 { String::new() } else if self.language == UiLanguage::En { format!(" ({warn_n} warning(s))") } else { format!("（{warn_n} 条提示）") };
                        self.toast(match (self.language, was_update) {
                            (UiLanguage::En, true) => format!("Updated {count} Bot(s) in place{ws}"),
                            (UiLanguage::En, false) => format!("Imported {count} Bot(s){ws}"),
                            (UiLanguage::Zh, true) => format!("已原地更新 {count} 个 Bot{ws}"),
                            (UiLanguage::Zh, false) => format!("已导入 {count} 个 Bot{ws}"),
                        });
                    }
                    Err(err) => self.toast(format!("{}：{err}", t_en(self.language, "应用配置失败", "Apply failed"))),
                }
            }
            BridgeEvent::RunDeleted { bot_id, run_id, result } => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    match payload.latest_run {
                        Some(run) => { self.latest_runs.insert(bot_id.clone(), run); }
                        None => { self.latest_runs.remove(&bot_id); }
                    }
                    self.touch_data();
                    // INV-STATE-03: clear selected_snapshot only if it is the deleted run.
                    if self.selected_snapshot.as_ref().is_some_and(|r| r.id == run_id) {
                        self.selected_snapshot = None;
                        self.expanded_finding_id = None;
                    }
                    self.toast(t_en(self.language, "已删除该执行记录", "Run deleted"));
                    self.bridge.refresh_entries();
                }
                Err(err) => self.toast(format!("{}：{err}", t_en(self.language, "删除失败", "Delete failed"))),
            },
            BridgeEvent::RunsCleared { bot_id, result } => match result {
                Ok(payload) => {
                    self.bots = payload.bots;
                    self.latest_runs.remove(&bot_id);
                    self.touch_data();
                    if self.selected_snapshot.as_ref().is_some_and(|r| r.bot_id == bot_id) {
                        self.selected_snapshot = None;
                        self.expanded_finding_id = None;
                    }
                    self.toast(t_en(self.language, "已清空全部执行历史", "All run history cleared"));
                    self.bridge.refresh_entries();
                }
                Err(err) => self.toast(format!("{}：{err}", t_en(self.language, "清空失败", "Clear failed"))),
            },
            BridgeEvent::SchedulesUpdated(Ok(schedules)) => {
                self.schedules = schedules; self.touch_data();
                match self.pending_schedule_action.take() {
                    Some(ScheduleActionContext::Upsert { name, no_weekdays }) => {
                        self.schedule_modal = None;
                        self.toast(match (self.language, no_weekdays) {
                            (UiLanguage::En, true) => format!("Saved \"{name}\" as paused (no weekdays selected)"),
                            (UiLanguage::En, false) => format!("Saved schedule \"{name}\""),
                            (UiLanguage::Zh, true) => format!("未选择重复星期，计划「{name}」已保存为暂停"),
                            (UiLanguage::Zh, false) => format!("定时计划「{name}」已保存"),
                        });
                    }
                    Some(ScheduleActionContext::Toggle { enabled }) => self.toast(if enabled { t_en(self.language, "定时计划已启用", "Schedule enabled") } else { t_en(self.language, "定时计划已暂停", "Schedule paused") }),
                    Some(ScheduleActionContext::Delete { name }) => {
                        self.schedule_modal = None;
                        self.toast(if self.language == UiLanguage::En { format!("Deleted schedule \"{name}\"") } else { format!("已删除定时计划「{name}」") });
                    }
                    None => {}
                }
            }
            BridgeEvent::SchedulesUpdated(Err(err)) => { self.pending_schedule_action = None; self.toast(format!("{}：{err}", t_en(self.language, "保存失败", "Save failed"))); }
            BridgeEvent::ScheduleExecuted(Ok(payload)) => {
                self.bots = payload.bots; self.schedules = payload.schedules;
                self.status = Some(payload.status); self.scheduler = Some(payload.scheduler);
                for run in payload.runs { self.latest_runs.insert(run.bot_id.clone(), run); }
                self.refresh_pinned_metrics();
                self.touch_data(); self.bridge.refresh_entries();
            }
            BridgeEvent::ScheduleExecuted(Err(err)) => self.toast(format!("{}：{err}", t_en(self.language, "执行失败", "Execution failed"))),
            BridgeEvent::SettingsSaved(Ok(payload)) => {
                self.settings = Some(payload.settings); self.settings_draft = None; self.settings_dirty = false;
                self.scheduler = Some(payload.scheduler); self.storage_stats = payload.storage_stats;
                self.bridge.bootstrap();
                self.toast(t(self.language, "全局设置已保存"));
            }
            BridgeEvent::SettingsSaved(Err(err)) => self.toast(format!("{}：{err}", t_en(self.language, "保存失败", "Save failed"))),
            BridgeEvent::StorageCompacted(result) => {
                self.compacting_storage = false;
                match result {
                    Ok(report) => {
                        let freed = report.before.db_bytes.saturating_sub(report.after.db_bytes);
                        let total = report.pruned_runs + report.pruned_observations + report.pruned_findings + report.pruned_deliveries + report.pruned_files;
                        self.storage_stats = report.after;
                        self.bridge.refresh_entries();
                        let sz = crate::views::settings::format_bytes(freed);
                        self.toast(if self.language == UiLanguage::En { format!("Cleaned {total} expired item(s), freed {sz}") } else { format!("已清理 {total} 项过期数据，释放 {sz}") });
                    }
                    Err(err) => self.toast(format!("{}：{err}", t_en(self.language, "压缩失败", "Compact failed"))),
                }
            }
            BridgeEvent::MemoryLoaded { bot_id, result } => { effects.sync_tray = false; if let Ok(m) = result { self.bot_memory_cache.insert(bot_id, m); } }
            BridgeEvent::MemoryCleared { bot_id, result } => {
                effects.sync_tray = false;
                match result {
                    Ok(_) => { self.bot_memory_cache.insert(bot_id, None); self.toast(t_en(self.language, "已清空该 Bot 的历史记忆", "Bot memory cleared")); }
                    Err(err) => self.toast(err),
                }
            }
            BridgeEvent::ConsultResult { request_id, result } => { effects.sync_tray = false; self.handle_consult_result(request_id, result); }
            BridgeEvent::TerminalSpawned { run_id, result } => { effects.sync_tray = false; self.handle_terminal_spawned(run_id, result); }
            BridgeEvent::PtyBytes { session_id, bytes } => {
                let (hint, replies) = self.terminal_ui.borrow_mut().feed(&session_id, &bytes);
                for reply in replies { self.bridge.pty_write(session_id.clone(), reply.into_bytes()); }
                let mut app_notify = false;
                if let Some(dock) = self.terminal_dock.as_mut().filter(|d| d.session_id.as_deref() == Some(session_id.as_str())) {
                    if let Some(h) = hint.filter(|h| dock.error != *h) { dock.error = h; app_notify = true; }
                    if !dock.has_output { dock.has_output = true; app_notify = true; }
                }
                self.bridge.pty_parsed(&session_id);
                self.wake_activity_ticker();
                effects.sync_tray = false;
                let elapsed = Instant::now().duration_since(self.terminal_last_notify);
                if elapsed >= Duration::from_millis(16) {
                    self.terminal_last_notify = Instant::now();
                    effects.notify = app_notify;
                    if !app_notify { let v = self.terminal_canvas_view.clone(); v.update(cx, |_, cx| cx.notify()); }
                } else {
                    effects.notify = app_notify;
                    if !self.terminal_flush_pending {
                        self.terminal_flush_pending = true;
                        let delay = Duration::from_millis(16).saturating_sub(elapsed);
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(delay).await;
                            let _ = this.update(cx, |this, cx| {
                                this.terminal_flush_pending = false;
                                this.terminal_last_notify = Instant::now();
                                let v = this.terminal_canvas_view.clone();
                                v.update(cx, |_, cx| cx.notify());
                            });
                        }).detach();
                    }
                }
            }
            BridgeEvent::PtyExit { session_id } => {
                effects.sync_tray = false;
                self.terminal_ui.borrow_mut().mark_exited(&session_id);
                let exited = self.terminal_dock.as_mut().filter(|d| d.session_id.as_deref() == Some(session_id.as_str())).map(|d| {
                    d.status = TerminalStatus::Exited; d.session_id = None; d.run_id
                });
                if let Some(run_id) = exited { self.schedule_terminal_cleanup(run_id, cx); }
                self.notify_terminal_canvas(cx);
            }
            BridgeEvent::UpdateChecked { silent, result } => {
                effects.sync_tray = false; self.update_checking = false;
                match result {
                    Ok(res) => { if res.update_available { self.update_banner_dismissed = false; } self.update_result = Some(Ok(res)); }
                    Err(err) if !silent => self.update_result = Some(Err(err)),
                    Err(_) => {}
                }
            }
            BridgeEvent::UpdateStage(id, stage) => {
                effects.sync_tray = false;
                if id != self.update_request_id { return effects; }
                self.update_install = match stage {
                    faro_core::updater::UpdateStage::Downloading { received, total } => UpdateInstallState::Downloading { received, total },
                    faro_core::updater::UpdateStage::Verifying => UpdateInstallState::Verifying,
                    faro_core::updater::UpdateStage::Extracting => UpdateInstallState::Extracting,
                    faro_core::updater::UpdateStage::Applying => UpdateInstallState::Applying,
                };
            }
            BridgeEvent::UpdateInstallFailed(id, err) => {
                effects.sync_tray = false;
                if id != self.update_request_id { return effects; }
                self.update_cancel = None;
                self.update_install = if err.contains("下载已取消") { UpdateInstallState::Idle } else { UpdateInstallState::Failed(err) };
            }
            BridgeEvent::UpdateReadyToRelaunch(id) => {
                effects.sync_tray = false;
                if id != self.update_request_id { return effects; }
                self.update_cancel = None; self.update_install = UpdateInstallState::Applying;
                self.prefs.save(&self.paths.data_dir); cx.quit();
            }
            BridgeEvent::MetricSeriesLoaded(Ok(list)) => {
                effects.sync_tray = false;
                for s in list {
                    self.pinned_metric_series.insert((s.bot_id.clone(), s.metric_key.clone()), s);
                }
                self.touch_data();
            }
            BridgeEvent::MetricSeriesLoaded(Err(_)) => { effects.sync_tray = false; }
            BridgeEvent::BotMetricKeysLoaded { bot_id, keys } => {
                effects.sync_tray = false;
                self.bot_metric_keys_cache.insert(bot_id, keys);
            }
            BridgeEvent::FallbackBulkApplied(Ok((count, bots))) => {
                self.bots = bots; self.touch_data();
                self.toast(if self.language == UiLanguage::En {
                    format!("Copied backup models to {count} matching Bot(s)")
                } else {
                    format!("已将备用模型套用到 {count} 个同主模型 Bot")
                });
            }
            BridgeEvent::FallbackBulkApplied(Err(err)) => {
                self.toast(format!("{}：{err}", t_en(self.language, "批量套用失败", "Bulk apply failed")));
            }
            BridgeEvent::ChainApprovalActionFinished { approved, result } => {
                match result {
                    Ok(n) => {
                        self.toast(if approved {
                            if self.language == UiLanguage::En { format!("Approved & executed ({n} run(s))") } else { format!("已批准并执行（共 {n} 次运行）") }
                        } else {
                            t_en(self.language, "已拒绝此次交棒请求", "Handoff request rejected")
                        });
                    }
                    Err(err) => self.toast(format!("{}：{err}", t_en(self.language, "审批处理失败", "Approval failed"))),
                }
                self.bridge.bootstrap();
            }
            BridgeEvent::Toast(msg) => { effects.sync_tray = false; self.toast(msg); }
        }
        effects
    }

    pub fn refresh_pinned_metrics(&self) {
        if self.prefs.pinned_metrics.is_empty() { return; }
        let items = self.prefs.pinned_metrics.iter().map(|c| (c.bot_id.clone(), c.metric_key.clone())).collect();
        self.bridge.load_metric_series(items);
    }

    pub fn pin_metric(&mut self, bot_id: String, metric_key: String, label: String, cx: &mut Context<Self>) {
        if !self.prefs.pinned_metrics.iter().any(|c| c.bot_id == bot_id && c.metric_key == metric_key) {
            self.prefs.pinned_metrics.push(crate::prefs::PinnedMetricCard { bot_id, metric_key, label });
            self.prefs.save(&self.paths.data_dir);
            self.refresh_pinned_metrics();
            self.toast(t_en(self.language, "已置顶到指标看板", "Pinned to metrics board"));
        }
        cx.notify();
    }

    pub fn unpin_metric(&mut self, bot_id: &str, metric_key: &str, cx: &mut Context<Self>) {
        self.prefs.pinned_metrics.retain(|c| !(c.bot_id == bot_id && c.metric_key == metric_key));
        self.prefs.save(&self.paths.data_dir);
        self.pinned_metric_series.remove(&(bot_id.to_string(), metric_key.to_string()));
        self.touch_data();
        cx.notify();
    }

    pub fn apply_bootstrap(&mut self, boot: BootstrapPayload, cx: &mut Context<Self>) {
        self.pin_active_terminal_snapshot();
        self.loading = false;
        self.bots = boot.bots; self.schedules = boot.schedules; self.settings = Some(boot.settings);
        let bot_ids: Vec<String> = self.bots.iter().map(|b| b.id.clone()).collect();
        self.latest_runs = merge_bootstrap_runs(&self.latest_runs, boot.latest_runs, &bot_ids);
        self.entries = boot.entries;
        self.status = Some(boot.status); self.overview_stats = Some(boot.overview_stats);
        self.usage_stats = boot.usage_stats;
        self.storage_stats = boot.storage_stats; self.scheduler = Some(boot.scheduler);
        self.reports_dir = boot.reports_dir;
        self.pending_approvals = boot.pending_approvals;
        self.sync_running_bots(&boot.running_bot_ids);
        self.refresh_pinned_metrics();
        self.touch_data();
        if let CenterMode::Bot { bot_id } = self.center.clone() {
            if !self.bots.iter().any(|b| b.id == bot_id) {
                if let Some(first) = self.bots.first() { self.center = CenterMode::Bot { bot_id: first.id.clone() }; self.edit_draft = None; }
            }
        }
        if let CenterMode::Bot { bot_id } = self.center.clone() { self.prune_inactive_memory(Some(&bot_id)); self.ensure_run_hydrated(&bot_id); }
        self.after_entries_changed(cx);
        if self.prefs.auto_check_updates && !self.startup_update_checked { self.startup_update_checked = true; self.trigger_update_check(true); }
    }

    pub fn active_bot(&self) -> Option<BotRecord> {
        let CenterMode::Bot { bot_id } = &self.center else { return None };
        self.bots.iter().find(|b| &b.id == bot_id).or_else(|| self.bots.first()).cloned()
    }

    pub fn current_run_for(&self, bot: &BotRecord) -> Option<BotRunRecord> {
        self.selected_snapshot.as_ref().filter(|s| s.bot_id == bot.id).cloned().or_else(|| self.latest_runs.get(&bot.id).cloned())
    }

    pub fn mark_bot_running(&mut self, bot_id: &str, started_at: Option<i64>) {
        self.running_bots.insert(bot_id.into());
        self.running_started_at.entry(bot_id.into()).or_insert_with(|| started_at.unwrap_or_else(now_ms));
        self.touch_data(); self.wake_activity_ticker();
    }

    pub fn mark_bot_stopped(&mut self, bot_id: &str) {
        self.running_bots.remove(bot_id); self.stopping_bots.remove(bot_id);
        self.running_started_at.remove(bot_id); self.running_sessions.remove(bot_id);
        self.touch_data();
    }

    pub fn sync_running_bots(&mut self, ids: &[String]) {
        let next: HashSet<String> = ids.iter().cloned().collect();
        self.running_started_at.retain(|id, _| next.contains(id));
        // INV-STATE-02: stopping_bots & running_sessions remain strict subsets of running_bots.
        self.stopping_bots.retain(|id| next.contains(id));
        self.running_sessions.retain(|id, _| next.contains(id));
        let now = now_ms();
        for (i, id) in ids.iter().enumerate() { self.running_started_at.entry(id.clone()).or_insert(now + i as i64); }
        self.running_bots = next;
        self.touch_data();
        if !self.running_bots.is_empty() { self.wake_activity_ticker(); }
    }

    pub fn wake_activity_ticker(&self) { let _ = self.activity_wake_tx.try_send(()); }
    pub fn notify_terminal_canvas(&self, cx: &mut Context<Self>) { let v = self.terminal_canvas_view.clone(); v.update(cx, |_, cx| cx.notify()); }
    pub fn wake_toast_timer(&self) { let _ = self.toast_wake_tx.try_send(()); }
    pub fn toast(&mut self, message: impl Into<String>) { self.toast = Some((message.into(), Instant::now())); self.wake_toast_timer(); }
    pub fn remember_non_settings_center(&mut self) { if !matches!(self.center, CenterMode::Settings) { self.last_non_settings_center = self.center.clone(); } }
    pub fn close_settings(&mut self) { self.center = self.last_non_settings_center.clone(); self.inspector_collapsed = true; self.pending_focus_root = true; }
    pub fn ensure_agent_clis_loaded(&mut self) { if self.agent_clis.is_none() && !self.probing_agent_clis { self.refresh_agent_clis(); } }
    pub fn refresh_agent_clis(&mut self) {
        if self.probing_agent_clis { return; }
        self.probing_agent_clis = true; self.agent_clis = None; self.agent_cli_probe_error = false;
        self.bridge.detect_agent_clis();
    }
    pub fn remember_model(&mut self, model: &LocalModel) { self.prefs.remember_model(model); self.save_prefs(); }
    pub fn save_prefs(&self) { self.prefs.save_async(&self.paths.data_dir); }
    pub fn set_theme(&mut self, theme: crate::theme::ThemeKind) {
        self.theme = theme; self.prefs.theme = Some(theme.as_str().into()); self.save_prefs();
        crate::tray::sync_window_appearance(theme);
    }
    pub fn select_builtin_theme(&mut self, kind: crate::theme::ThemeKind, cx: &mut Context<Self>) {
        self.prefs.custom_theme = None;
        crate::theme::apply_custom_theme(None);
        self.set_theme(kind);
        crate::ui::sync_component_theme(&crate::theme::palette(kind), kind, cx);
        cx.notify();
    }
    pub fn select_custom_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(ct) = self.custom_themes.iter().find(|t| t.id == id).cloned() else { return };
        self.prefs.custom_theme = Some(ct.id);
        self.theme = ct.base;
        self.prefs.theme = Some(ct.base.as_str().into());
        self.save_prefs();
        crate::tray::sync_window_appearance(ct.base);
        crate::theme::apply_custom_theme(Some(ct.palette));
        crate::ui::sync_component_theme(&crate::theme::palette(self.theme), self.theme, cx);
        cx.notify();
    }
    pub fn reload_custom_themes(&mut self, notify_errors: bool, cx: &mut Context<Self>) {
        let (themes, warnings) = crate::theme::load_custom_themes(&self.paths.data_dir);
        self.themes_sig = crate::theme::themes_dir_signature(&self.paths.data_dir);
        self.custom_themes = themes;
        if let Some(cid) = self.prefs.custom_theme.clone() {
            if let Some(ct) = self.custom_themes.iter().find(|t| t.id == cid).cloned() {
                self.theme = ct.base;
                crate::theme::apply_custom_theme(Some(ct.palette));
                crate::tray::sync_window_appearance(ct.base);
            } else {
                self.prefs.custom_theme = None;
                self.save_prefs();
                crate::theme::apply_custom_theme(None);
            }
        }
        crate::ui::sync_component_theme(&crate::theme::palette(self.theme), self.theme, cx);
        if notify_errors && !warnings.is_empty() {
            self.toast(format!("{}：{}", t_en(self.language, "部分主题 JSON 无效", "Some theme JSON failed"), warnings[0]));
        }
        cx.notify();
    }
    pub fn set_language(&mut self, lang: UiLanguage) {
        self.language = lang; self.prefs.language = Some(lang.as_str().into()); self.save_prefs(); self.touch_data();
    }
    pub fn touch_data(&mut self) { self.data_rev = self.data_rev.wrapping_add(1); }
    pub fn trigger_avatar_hover(&mut self, key: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if !self.reduced_motion {
                self.avatar_hover_seq = self.avatar_hover_seq.wrapping_add(1);
                self.avatar_hover_bounce.insert(key.to_string(), self.avatar_hover_seq);
                cx.notify();
            }
        } else if self.avatar_hover_bounce.remove(key).is_some() {
            cx.notify();
        }
    }

    pub fn handle_drag_mouse_move(&mut self, ev: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.active_drag.clone() else { return };
        if ev.pressed_button != Some(gpui::MouseButton::Left) { self.finish_active_drag(cx); return; }
        match drag {
            ActiveDrag::FollowUpHorizontal { start_x, start_ratio, avail_w } => self.follow_up_split_ratio = (start_ratio + (f32::from(ev.position.x) - start_x) / avail_w.max(240.0)).clamp(0.25, 0.72),
            ActiveDrag::FollowUpVertical { start_y, start_ratio, avail_h } => self.follow_up_split_ratio = (start_ratio + (f32::from(ev.position.y) - start_y) / avail_h.max(240.0)).clamp(0.25, 0.72),
            ActiveDrag::InspectorWidth { start_x, start_width } => self.inspector_width = (start_width + (start_x - f32::from(ev.position.x))).clamp(280.0, 640.0),
            ActiveDrag::TextareaHeight { key, start_y, start_height, min_height } => { self.textarea_heights.insert(key, clamp_textarea_height(start_height + (f32::from(ev.position.y) - start_y), min_height)); }
        }
        cx.notify();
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

    pub fn attention_items(&mut self) -> Rc<Vec<AttentionItem>> {
        if let Some((rev, lang, items)) = &self.attention_cache {
            if *rev == self.data_rev && *lang == self.language { return items.clone(); }
        }
        let items = Rc::new(collect_attention_items(self.language, &self.bots, &self.latest_runs, &self.entries));
        self.attention_cache = Some((self.data_rev, self.language, items.clone()));
        items
    }

    pub fn sync_tray(&mut self, _cx: &mut Context<Self>) {
        let Some(tray) = self.tray.clone() else { return };
        let mut recent: Vec<String> = Vec::new();
        for id in self.running_bots.iter().chain(self.entries.iter().map(|r| &r.bot_id)).chain(self.bots.iter().map(|b| &b.id)) {
            if !recent.contains(id) { recent.push(id.clone()); if recent.len() == 3 { break; } }
        }
        let unread = self.entries.iter().filter(|r| !r.read).count();
        let errors = self.entries.iter().filter(|r| !r.read && matches!(r.status.as_str(), "failed" | "partial")).count();
        let labels: Vec<String> = recent.iter().map(|id| {
            let name = self.bots.iter().find(|b| &b.id == id).map(|b| b.name.as_str()).unwrap_or(id);
            let status = if self.running_bots.contains(id) { t(self.language, "运行中") }
                else if let Some(it) = self.entries.iter().find(|r| &r.bot_id == id) {
                    format!("{} {}", it.finished_at.get(11..16).unwrap_or(""), run_status_label(self.language, &it.status))
                } else { t_en(self.language, "尚未运行", "No runs yet") };
            format!("{name}    {status}")
        }).collect();
        let sig = format!("{}|{unread}|{errors}|{}", self.running_bots.len(), labels.join(";"));
        if sig != self.last_tray_signature {
            self.last_tray_signature = sig;
            crate::tray::update_menu(&tray, &format!("运行中 {}    未读 {unread}    异常 {errors}", self.running_bots.len()), &labels, &recent, self.language);
        }
    }

    pub fn after_entries_changed(&mut self, cx: &mut Context<Self>) {
        let added = self.new_notice_filter.filter(&self.entries, &self.prefs.notices.clone());
        if !added.is_empty() {
            let msg = if added.len() > 1 {
                if self.language == UiLanguage::En { format!("There are {} new results; check the inbox", added.len()) }
                else { format!("有 {} 条新结果，请查看收件箱", added.len()) }
            } else {
                let name = self.bots.iter().find(|b| b.id == added[0].bot_id).map(|b| b.name.as_str()).unwrap_or("Bot");
                format!("{name} · {}", run_status_label(self.language, &added[0].status))
            };
            self.bridge.notify_desktop(msg);
        }
        self.sync_tray(cx);
    }

    pub fn ensure_run_hydrated(&mut self, bot_id: &str) {
        let Some(latest) = self.latest_runs.get(bot_id).cloned() else { return };
        if !is_slim_run(&latest) { self.record_hydrated_bot(bot_id); return; }
        if self.hydrating_runs.get(bot_id) == Some(&latest.id) { return; }
        self.hydrating_runs.insert(bot_id.into(), latest.id);
        self.bridge.read_run(bot_id.into(), latest.id);
    }

    pub fn record_hydrated_bot(&mut self, bot_id: &str) {
        self.hydrated_run_bots.retain(|id| id != bot_id);
        self.hydrated_run_bots.push(bot_id.into());
        self.prune_inactive_memory(Some(bot_id));
    }

    pub fn prune_inactive_memory(&mut self, keep_bot_id: Option<&str>) {
        let cur = keep_bot_id.map(str::to_string).or_else(|| self.active_bot().map(|b| b.id));
        self.run_logs.retain(|id, _| cur.as_deref() == Some(id.as_str()) || self.running_bots.contains(id));
        while self.hydrated_run_bots.len() > 4 {
            let Some(idx) = self.hydrated_run_bots.iter().position(|id| cur.as_deref() != Some(id.as_str()) && !self.running_bots.contains(id)) else { break };
            let evict_id = self.hydrated_run_bots.remove(idx);
            if let Some(old) = self.latest_runs.get(&evict_id).filter(|r| !is_slim_run(r)).cloned() {
                self.latest_runs.insert(evict_id, dehydrate_run(&old));
            }
        }
    }

    pub fn input_value(&self, key: &str, cx: &gpui::App) -> String { self.inputs.get(key).map(|i| i.value(cx)).unwrap_or_default() }
    pub fn input_ref(&self, key: &str) -> Option<InputRef> { self.inputs.get(key).cloned() }
    pub fn remove_inputs_with_prefix(&mut self, prefix: &str) {
        self.inputs.retain(|k, _| !k.starts_with(prefix));
        self.input_subscriptions.retain(|k, _| !k.starts_with(prefix));
    }

    pub fn single_input(&mut self, key: &str, default_value: &str, placeholder: &str, masked: bool, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(InputRef::Single(e)) = self.inputs.get(key) { return e.clone(); }
        let (ph, dv) = (placeholder.to_string(), default_value.to_string());
        let state = cx.new(|cx| { let s = InputState::new(window, cx).placeholder(ph).default_value(dv); if masked { s.masked(true) } else { s } });
        let ko = key.to_string();
        let sub = cx.subscribe_in(&state, window, move |this, _, ev: &InputEvent, w, cx| this.on_input_event(&ko, ev, w, cx));
        self.input_subscriptions.insert(key.into(), sub);
        self.inputs.insert(key.into(), InputRef::Single(state.clone()));
        state
    }

    pub fn multi_input(&mut self, key: &str, default_value: &str, placeholder: &str, rows: usize, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        if let Some(InputRef::Multi(e)) = self.inputs.get(key) { return e.clone(); }
        let (ph, dv) = (placeholder.to_string(), default_value.to_string());
        let state = cx.new(|cx| TextareaState::new(window, cx).placeholder(ph).default_value(dv).rows(rows));
        let ko = key.to_string();
        let sub = cx.subscribe_in(&state, window, move |this, _, ev: &InputEvent, w, cx| this.on_input_event(&ko, ev, w, cx));
        self.input_subscriptions.insert(key.into(), sub);
        self.inputs.insert(key.into(), InputRef::Multi(state.clone()));
        state
    }

    pub fn on_input_event(&mut self, key: &str, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            InputEvent::Change => self.on_input_changed(key, cx),
            InputEvent::PressEnter { shift, .. } => {
                if key.starts_with("followup:ask") && !shift {
                    let q = self.input_value(key, cx).trim().to_string();
                    if !q.is_empty() { self.send_follow_up_question(q, cx); }
                } else if key == "palette" && !shift { self.palette_activate_selected(window, cx); }
                else if key == "schedule:name" || key == "schedule:time" { cx.notify(); }
            }
            _ => {}
        }
    }

    pub fn on_input_changed(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == "palette" {
            let query = self.input_value("palette", cx).trim().to_string();
            if let Some(p) = self.palette.as_mut() { p.index = 0; p.hits.clear(); p.limit = 20; p.last_query = query.clone(); }
            if !query.is_empty() {
                crate::actions::delay(cx, 150, move |this, _| {
                    if this.palette.as_ref().is_some_and(|p| p.last_query == query) { this.bridge.search_runs(query); }
                });
            }
            cx.notify();
        } else if key.starts_with("settings:") {
            if !self.settings_dirty { self.settings_dirty = true; cx.notify(); }
        } else if key == "mp:search" {
            let val = self.input_value(key, cx);
            if let Some(p) = self.model_picker.as_mut() { p.filter = val; p.selected_index = 0; }
            cx.notify();
        } else if key == "automations:search" {
            self.schedule_search = self.input_value(key, cx); cx.notify();
        } else if key.starts_with("schedule:") || key.starts_with("followup:") || key.starts_with("compare:") {
            cx.notify();
        }
    }
}

pub fn is_slim_run(run: &BotRunRecord) -> bool {
    run.output.payload.get("_slim").and_then(Value::as_bool).unwrap_or(false)
}

pub fn dehydrate_run(run: &BotRunRecord) -> BotRunRecord {
    let mut out = run.clone();
    let mut payload = out.output.payload.as_object().cloned().unwrap_or_default();
    payload.insert("_slim".into(), Value::Bool(true));
    if let Some(obs) = payload.get_mut("observations").and_then(Value::as_array_mut) {
        for p in obs.iter_mut().filter_map(|o| o.get_mut("payload").and_then(Value::as_object_mut)) {
            for k in ["stdout", "stderr", "text", "raw"] { p.remove(k); }
        }
    }
    out.output.markdown.clear();
    out.output.payload = Value::Object(payload);
    out
}

pub fn merge_latest_run(latest_runs: &mut HashMap<String, BotRunRecord>, bot_id: &str, run: BotRunRecord) -> bool {
    let should = latest_runs.get(bot_id).is_none_or(|cur| {
        cur.id < run.id || (cur.id == run.id && (is_slim_run(cur) || !is_slim_run(&run)))
    });
    if should { latest_runs.insert(bot_id.into(), run); }
    should
}

pub fn merge_bootstrap_runs(prev: &HashMap<String, BotRunRecord>, mut next: HashMap<String, BotRunRecord>, _bot_ids: &[String]) -> HashMap<String, BotRunRecord> {
    // INV-STATE-01: DB bootstrap is authoritative for deletion while keeping newer or hydrated runs.
    for (id, run) in &mut next {
        if let Some(p) = prev.get(id) {
            if p.id > run.id || (p.id == run.id && !is_slim_run(p) && is_slim_run(run)) { *run = p.clone(); }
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
        let run10 = sample_run("downstream", 10, false, "# First");
        assert!(merge_latest_run(&mut latest_runs, "downstream", run10));
        hydrating.insert("downstream".to_string(), 10);
        if hydrating.get("downstream") == Some(&10) { hydrating.remove("downstream"); }
        assert!(!hydrating.contains_key("downstream"));

        let run11_full = sample_run("downstream", 11, false, "# Full downstream report");
        assert!(merge_latest_run(&mut latest_runs, "downstream", run11_full));
        assert_eq!(latest_runs.get("downstream").map(|r| r.id), Some(11));

        let mut boot_map = HashMap::new();
        boot_map.insert("downstream".to_string(), sample_run("downstream", 11, true, ""));
        let merged = merge_bootstrap_runs(&latest_runs, boot_map, &["downstream".to_string()]);
        let after = merged.get("downstream").unwrap();
        assert!(!is_slim_run(after));
        assert_eq!(after.output.markdown, "# Full downstream report");

        let mut older_boot = HashMap::new();
        older_boot.insert("downstream".to_string(), sample_run("downstream", 10, false, "# Old"));
        let merged_older = merge_bootstrap_runs(&latest_runs, older_boot, &["downstream".to_string()]);
        assert_eq!(merged_older.get("downstream").map(|r| r.id), Some(11));
        assert_eq!(merged_older.get("downstream").unwrap().output.markdown, "# Full downstream report");
        let _ = json!({});
    }

    #[test]
    fn launch_phase_waits_for_both_min_intro_and_bootstrap() {
        let mut p1 = LaunchPhase::Intro { min_intro_done: false, error: None };
        assert!(!advance_launch_bootstrap_ok(&mut p1));
        assert_eq!(p1, LaunchPhase::Intro { min_intro_done: false, error: None });
        assert!(advance_launch_intro_done(&mut p1, false));
        assert_eq!(p1, LaunchPhase::Revealing);

        let mut p2 = LaunchPhase::Intro { min_intro_done: false, error: None };
        assert!(!advance_launch_intro_done(&mut p2, true));
        assert_eq!(p2, LaunchPhase::Intro { min_intro_done: true, error: None });
        assert!(advance_launch_bootstrap_ok(&mut p2));
        assert_eq!(p2, LaunchPhase::Revealing);

        let mut p3 = LaunchPhase::Intro { min_intro_done: false, error: None };
        advance_launch_bootstrap_err(&mut p3, "db locked".into());
        assert!(!advance_launch_intro_done(&mut p3, false));
        assert_eq!(p3, LaunchPhase::Intro { min_intro_done: false, error: Some("db locked".into()) });
    }

    #[test]
    fn clamp_textarea_height_enforces_bounds() {
        assert!((clamp_textarea_height(10.0, 52.0) - 52.0).abs() < f32::EPSILON);
        assert!((clamp_textarea_height(20.0, 30.0) - 48.0).abs() < f32::EPSILON);
        assert!((clamp_textarea_height(220.0, 52.0) - 220.0).abs() < f32::EPSILON);
        assert!((clamp_textarea_height(900.0, 52.0) - 560.0).abs() < f32::EPSILON);
    }
}
