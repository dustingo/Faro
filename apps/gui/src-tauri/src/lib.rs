use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use faro_core::{
    config::{beijing_now, format_beijing_sec, AppSettings, RuntimePaths},
    current_scheduler_state, ensure_initialized, ingest_external_file,
    list_schedules_with_next, preview_bot_digest, run_bot, run_schedule_now, run_scheduler_loop,
    BotConfig, BotRecord, BotRunOptions, BotRunRecord, DailyDigest, Database, ScheduleRecord,
    SchedulerController, SchedulerState, SourceConfig, SourceRecord, StatusSummary, ToolRecord,
};
use faro_core::models::BotSpec;

struct AppState {
    paths: RuntimePaths,
    scheduler: SchedulerController,
}

#[derive(Serialize)]
struct WorkspaceBootstrapPayload {
    bots: Vec<BotRecord>,
    schedules: Vec<ScheduleRecord>,
    sources: Vec<SourceRecord>,
    tools: Vec<ToolRecord>,
    settings: AppSettings,
    latest_runs: HashMap<String, BotRunRecord>,
    status: StatusSummary,
    scheduler: SchedulerState,
    running_bot_ids: Vec<String>,
    reports_dir: String,
}

#[derive(Serialize)]
struct BotMutatedPayload {
    bot: BotRecord,
    bots: Vec<BotRecord>,
}

#[derive(Serialize)]
struct BotDeletedPayload {
    bots: Vec<BotRecord>,
    schedules: Vec<ScheduleRecord>,
}

#[derive(Serialize)]
struct ToolDeletedPayload {
    tools: Vec<ToolRecord>,
    bots: Vec<BotRecord>,
}

#[derive(Serialize)]
struct BotRunsMutatedPayload {
    runs: Vec<BotRunRecord>,
    latest_run: Option<BotRunRecord>,
    bots: Vec<BotRecord>,
}

#[derive(Serialize)]
struct RunBotPayload {
    run: BotRunRecord,
    bots: Vec<BotRecord>,
    status: StatusSummary,
    scheduler: SchedulerState,
}

#[derive(Serialize)]
struct RunSchedulePayload {
    runs: Vec<BotRunRecord>,
    bots: Vec<BotRecord>,
    schedules: Vec<ScheduleRecord>,
    status: StatusSummary,
    scheduler: SchedulerState,
}

#[derive(Serialize)]
struct IngestPayload {
    high_count: usize,
    new_count: usize,
    status: StatusSummary,
}

#[derive(Serialize)]
struct SettingsSavedPayload {
    settings: AppSettings,
    scheduler: SchedulerState,
}

fn slugify_id(raw_id: &str, name: &str, prefix: &str) -> String {
    let candidate: String = raw_id
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c.to_ascii_lowercase() } else { '_' })
        .collect();
    let trimmed = candidate.trim_matches('_');
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    let from_name: String = name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    let clean_name = from_name.trim_matches('_');
    if !clean_name.is_empty() {
        return format!("{prefix}_{clean_name}");
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{prefix}_{ts}")
}

fn workspace_bots(db: &Database) -> Result<Vec<BotRecord>, String> {
    let mut bots = db.list_bots().map_err(|err| err.to_string())?;
    for bot in &mut bots {
        if bot.spec.is_none() {
            bot.spec = Some(bot.effective_spec());
        }
    }
    Ok(bots)
}

#[tauri::command]
async fn bootstrap_workspace(
    state: State<'_, AppState>,
) -> Result<WorkspaceBootstrapPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    ensure_initialized(&db, &state.paths).map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    let schedules = list_schedules_with_next(&db).map_err(|e| e.to_string())?;
    let sources = db.list_sources(false).map_err(|e| e.to_string())?;
    let tools = db.list_tools().map_err(|e| e.to_string())?;
    let settings = db.get_settings().map_err(|e| e.to_string())?;
    let latest_runs = db.get_latest_bot_runs_map().map_err(|e| e.to_string())?;
    let status = db.status_summary().map_err(|e| e.to_string())?;
    let scheduler = current_scheduler_state(&db, state.scheduler.is_running())
        .map_err(|e| e.to_string())?;

    Ok(WorkspaceBootstrapPayload {
        bots,
        schedules,
        sources,
        tools,
        settings,
        latest_runs,
        status,
        scheduler,
        running_bot_ids: state.scheduler.running_bot_ids(),
        reports_dir: state.paths.reports_dir.display().to_string(),
    })
}

#[tauri::command]
async fn create_bot(
    state: State<'_, AppState>,
    id: String,
    name: String,
    description: String,
    bot_type: String,
    enabled: bool,
    config: BotConfig,
    spec: Option<BotSpec>,
) -> Result<BotMutatedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    ensure_initialized(&db, &state.paths).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    let mut final_id = slugify_id(&id, &name, "bot");
    if db.get_bot(&final_id).map_err(|e| e.to_string())?.is_some() {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() % 10000)
            .unwrap_or(1);
        final_id = format!("{final_id}_{suffix}");
    }
    let bot = db
        .upsert_bot_with_spec(
            &final_id,
            name.trim(),
            description.trim(),
            &bot_type,
            enabled,
            &config,
            spec.as_ref(),
            &now_iso,
        )
        .map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    Ok(BotMutatedPayload { bot, bots })
}

#[tauri::command]
async fn update_bot(
    state: State<'_, AppState>,
    id: String,
    name: String,
    description: String,
    bot_type: String,
    enabled: bool,
    config: BotConfig,
    spec: Option<BotSpec>,
) -> Result<BotMutatedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    let bot = db
        .upsert_bot_with_spec(
            id.trim(),
            name.trim(),
            description.trim(),
            &bot_type,
            enabled,
            &config,
            spec.as_ref(),
            &now_iso,
        )
        .map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    state.scheduler.wake();
    Ok(BotMutatedPayload { bot, bots })
}

#[tauri::command]
async fn delete_bot(
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<BotDeletedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    db.delete_bot(&bot_id, &now_iso)
        .map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    let schedules = list_schedules_with_next(&db).map_err(|e| e.to_string())?;
    state.scheduler.wake();
    Ok(BotDeletedPayload { bots, schedules })
}

#[tauri::command]
async fn run_bot_now(
    state: State<'_, AppState>,
    bot_id: String,
    hours: Option<i64>,
    all_high: Option<bool>,
    dry_run: Option<bool>,
) -> Result<RunBotPayload, String> {
    if !state.scheduler.try_acquire_bot(&bot_id) {
        return Err(format!("Bot '{bot_id}' 正在执行中，请稍候"));
    }

    let db = match Database::open(&state.paths.db_path) {
        Ok(d) => d,
        Err(e) => {
            state.scheduler.release_bot(&bot_id);
            return Err(e.to_string());
        }
    };

    if let Ok(Some(bot)) = db.get_bot(&bot_id) {
        if !bot.enabled {
            state.scheduler.release_bot(&bot_id);
            return Err("该 Bot 已暂停，请先在右键菜单中启用后再运行".to_string());
        }
    }

    let opts = BotRunOptions {
        lookback_hours: hours,
        all_high,
        dry_run: dry_run.unwrap_or(false),
        deliver: true,
        schedule_id: None,
        trigger_type: "manual".to_string(),
        ..BotRunOptions::default()
    };
    let res = run_bot(&db, &state.paths, &bot_id, &opts).await;
    state.scheduler.release_bot(&bot_id);

    let run = res.map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    let status = db.status_summary().map_err(|e| e.to_string())?;
    let scheduler = current_scheduler_state(&db, state.scheduler.is_running())
        .map_err(|e| e.to_string())?;

    Ok(RunBotPayload {
        run,
        bots,
        status,
        scheduler,
    })
}

#[tauri::command]
async fn get_bot_runs(
    state: State<'_, AppState>,
    bot_id: String,
    limit: Option<usize>,
) -> Result<Vec<BotRunRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    db.list_bot_runs(&bot_id, limit.unwrap_or(20))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_bot_run(
    state: State<'_, AppState>,
    bot_id: String,
    run_id: i64,
) -> Result<BotRunsMutatedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    db.delete_bot_run(&bot_id, run_id)
        .map_err(|e| e.to_string())?;
    let runs = db.list_bot_runs(&bot_id, 25).map_err(|e| e.to_string())?;
    let latest_run = runs.first().cloned();
    let bots = workspace_bots(&db)?;
    Ok(BotRunsMutatedPayload {
        runs,
        latest_run,
        bots,
    })
}

#[tauri::command]
async fn clear_bot_runs(
    state: State<'_, AppState>,
    bot_id: String,
) -> Result<BotRunsMutatedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    db.clear_bot_runs(&bot_id).map_err(|e| e.to_string())?;
    let runs = Vec::new();
    let bots = workspace_bots(&db)?;
    Ok(BotRunsMutatedPayload {
        runs,
        latest_run: None,
        bots,
    })
}

#[tauri::command]
async fn preview_bot_window(
    state: State<'_, AppState>,
    bot_id: String,
    date: Option<String>,
    hours: Option<i64>,
    all_high: Option<bool>,
) -> Result<DailyDigest, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    preview_bot_digest(&db, &state.paths, &bot_id, date.as_deref(), hours, all_high)
        .await
        .map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn upsert_schedule(
    state: State<'_, AppState>,
    id: String,
    name: String,
    enabled: bool,
    hour: u32,
    minute: u32,
    weekdays: Vec<u8>,
    bot_ids: Vec<String>,
) -> Result<Vec<ScheduleRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    let final_id = if id.trim().is_empty() {
        slugify_id("", &name, "sched")
    } else {
        id.trim().to_string()
    };
    db.upsert_schedule(
        &final_id,
        name.trim(),
        enabled,
        hour,
        minute,
        &weekdays,
        &bot_ids,
        &now_iso,
    )
    .map_err(|e| e.to_string())?;
    state.scheduler.wake();
    list_schedules_with_next(&db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn toggle_schedule(
    state: State<'_, AppState>,
    schedule_id: String,
    enabled: bool,
) -> Result<Vec<ScheduleRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    db.set_schedule_enabled(&schedule_id, enabled, &now_iso)
        .map_err(|e| e.to_string())?;
    state.scheduler.wake();
    list_schedules_with_next(&db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_schedule(
    state: State<'_, AppState>,
    schedule_id: String,
) -> Result<Vec<ScheduleRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    db.delete_schedule(&schedule_id).map_err(|e| e.to_string())?;
    state.scheduler.wake();
    list_schedules_with_next(&db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn execute_schedule_now(
    state: State<'_, AppState>,
    schedule_id: String,
) -> Result<RunSchedulePayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let runs = run_schedule_now(
        &db,
        &state.paths,
        &state.scheduler,
        &schedule_id,
        "manual",
        None,
    )
    .await
    .map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    let schedules = list_schedules_with_next(&db).map_err(|e| e.to_string())?;
    let status = db.status_summary().map_err(|e| e.to_string())?;
    let scheduler = current_scheduler_state(&db, state.scheduler.is_running())
        .map_err(|e| e.to_string())?;
    Ok(RunSchedulePayload {
        runs,
        bots,
        schedules,
        status,
        scheduler,
    })
}

#[tauri::command]
async fn toggle_source(
    state: State<'_, AppState>,
    source_id: String,
    enabled: bool,
) -> Result<Vec<SourceRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    db.set_source_enabled(&source_id, enabled, &now_iso)
        .map_err(|e| e.to_string())?;
    db.list_sources(false).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_custom_source(
    state: State<'_, AppState>,
    id: String,
    name: String,
    kind: String,
    tier: String,
    config_json: String,
) -> Result<Vec<SourceRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let cfg: Value =
        serde_json::from_str(&config_json).map_err(|e| format!("配置 JSON 格式有误: {e}"))?;
    let now_iso = format_beijing_sec(beijing_now());
    db.upsert_source(
        &SourceConfig {
            id,
            name,
            kind,
            tier,
            enabled: true,
            config: cfg,
        },
        &now_iso,
    )
    .map_err(|e| e.to_string())?;
    db.list_sources(false).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ingest_external_json(
    state: State<'_, AppState>,
    source_id: String,
    raw_json: String,
) -> Result<IngestPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let imports_dir = state.paths.data_dir.join("imports");
    std::fs::create_dir_all(&imports_dir).map_err(|e| e.to_string())?;
    let clean_id: String = source_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let target = imports_dir.join(format!("{clean_id}.json"));
    std::fs::write(&target, raw_json.as_bytes()).map_err(|e| e.to_string())?;
    let (high_count, new_count) =
        ingest_external_file(&db, &state.paths, &source_id, &target).map_err(|e| e.to_string())?;
    let status = db.status_summary().map_err(|e| e.to_string())?;
    Ok(IngestPayload {
        high_count,
        new_count,
        status,
    })
}

#[tauri::command]
async fn save_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<SettingsSavedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    db.save_settings(&settings, &now_iso)
        .map_err(|e| e.to_string())?;
    if settings.max_runs_per_bot > 0 {
        if let Ok(bots) = db.list_bots() {
            for b in bots {
                let _ = db.prune_bot_runs(&b.id, settings.max_runs_per_bot);
            }
        }
    }
    state.scheduler.wake();
    let scheduler = current_scheduler_state(&db, state.scheduler.is_running())
        .map_err(|e| e.to_string())?;
    Ok(SettingsSavedPayload {
        settings,
        scheduler,
    })
}

#[tauri::command]
async fn list_tools(state: State<'_, AppState>) -> Result<Vec<ToolRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    db.list_tools().map_err(|e| e.to_string())
}

/// What the `agent` adapter would actually launch on this machine.
///
/// The adapter shells out to a bridge script that prefers the Python
/// `claude-agent-sdk` and falls back to the `claude` CLI. Which of those exist
/// is machine-specific, so the editor asks rather than guessing — "Agent" is
/// not a vendor picker, it is "whatever this box has".
#[derive(serde::Serialize)]
struct AgentRuntimeInfo {
    python: Option<String>,
    sdk: bool,
    cli: Option<String>,
    bridge_script: String,
    /// Human-readable summary of what will be used, or what is missing.
    summary: String,
    available: bool,
}

#[tauri::command]
async fn detect_agent_runtime(state: State<'_, AppState>) -> Result<AgentRuntimeInfo, String> {
    use std::process::Command;

    let which = |bin: &str| -> Option<String> {
        let out = Command::new("sh")
            .arg("-c")
            .arg(format!("command -v {bin}"))
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!path.is_empty()).then_some(path)
    };

    let python = which("python3");
    // The SDK is imported by the bridge, so ask that same interpreter.
    let sdk = python
        .as_ref()
        .map(|py| {
            Command::new(py)
                .args(["-c", "import claude_agent_sdk"])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
        .unwrap_or(false);
    let cli = which("claude");

    let bridge = faro_core::bots::agent_task::resolve_bridge_script("", &state.paths);

    let (summary, available) = if sdk {
        ("通过 Python SDK（claude-agent-sdk）在进程内运行".to_string(), true)
    } else if cli.is_some() {
        ("通过本机 claude 命令行运行".to_string(), true)
    } else if python.is_none() {
        ("本机未找到 python3，Agent 数据源无法运行".to_string(), false)
    } else {
        (
            "既无 claude-agent-sdk 也无 claude 命令，Agent 数据源无法运行".to_string(),
            false,
        )
    };

    Ok(AgentRuntimeInfo {
        python,
        sdk,
        cli,
        bridge_script: bridge.display().to_string(),
        summary,
        available,
    })
}

#[tauri::command]
async fn upsert_tool(
    state: State<'_, AppState>,
    tool: ToolRecord,
) -> Result<Vec<ToolRecord>, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    db.upsert_tool(&tool, &now_iso).map_err(|e| e.to_string())?;
    db.list_tools().map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_tool(
    state: State<'_, AppState>,
    tool_id: String,
) -> Result<ToolDeletedPayload, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let now_iso = format_beijing_sec(beijing_now());
    db.delete_tool(&tool_id).map_err(|e| e.to_string())?;
    // Bots that referenced the Tool must not keep a dangling ID.
    db.detach_tool_from_bots(&tool_id, &now_iso)
        .map_err(|e| e.to_string())?;
    let tools = db.list_tools().map_err(|e| e.to_string())?;
    let bots = workspace_bots(&db)?;
    Ok(ToolDeletedPayload { tools, bots })
}

/// Dry-run a Tool so the user can confirm the command works before wiring it
/// into a schedule. Never writes to the DB.
#[tauri::command]
async fn test_tool(
    state: State<'_, AppState>,
    tool_id: String,
    args: Option<Vec<String>>,
) -> Result<faro_core::tools::ToolInvocation, String> {
    let db = Database::open(&state.paths.db_path).map_err(|e| e.to_string())?;
    let tool = db
        .get_tool(&tool_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Tool '{tool_id}' 不存在"))?;
    let run_dir = state.paths.data_dir.join("runs").join("_tool_test");
    Ok(faro_core::tools::invoke_tool(
        &tool,
        args.as_deref().unwrap_or(&[]),
        &run_dir,
        None,
        false,
        20000,
    )
    .await)
}

#[tauri::command]
async fn open_reports_folder(state: State<'_, AppState>) -> Result<String, String> {
    std::fs::create_dir_all(&state.paths.reports_dir).map_err(|e| e.to_string())?;
    let path = &state.paths.reports_dir;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

pub fn run() {
    let paths = RuntimePaths::discover(None, None);
    let controller = SchedulerController::new();

    tauri::Builder::default()
        .manage(AppState {
            paths: paths.clone(),
            scheduler: controller.clone(),
        })
        .setup(move |app| {
            let db = Database::open(&paths.db_path)?;
            ensure_initialized(&db, &paths)?;

            let show_i = MenuItem::with_id(app, "show", "打开 Faro", true, None::<&str>)?;
            let run_i = MenuItem::with_id(app, "run_now", "运行当前 Bot", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "退出程序", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &run_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Faro — 确定性优先的观察系统")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "run_now" => {
                        show_main_window(app);
                        let _ = app.emit("tray-run-now", ());
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            let app_handle = app.handle().clone();
            let paths_bg = paths.clone();
            let ctrl_bg = controller.clone();
            tauri::async_runtime::spawn(async move {
                run_scheduler_loop(paths_bg, ctrl_bg, move |tick| {
                    let payload = serde_json::json!({
                        "event": tick.event,
                        "schedule_id": tick.schedule_id,
                        "bot_ids": tick.runs.iter().map(|r| r.bot_id.clone()).collect::<Vec<_>>(),
                        "error": tick.error,
                    });
                    let _ = app_handle.emit("scheduler-event", payload);
                })
                .await;
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap_workspace,
            create_bot,
            update_bot,
            delete_bot,
            run_bot_now,
            get_bot_runs,
            delete_bot_run,
            clear_bot_runs,
            preview_bot_window,
            upsert_schedule,
            toggle_schedule,
            delete_schedule,
            execute_schedule_now,
            toggle_source,
            add_custom_source,
            ingest_external_json,
            save_settings,
            list_tools,
            upsert_tool,
            delete_tool,
            test_tool,
            detect_agent_runtime,
            open_reports_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
