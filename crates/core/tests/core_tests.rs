use chrono::TimeZone;
use faro_core::config::{beijing_tz, format_beijing_sec, AppSettings, RuntimePaths};
use faro_core::db::Database;
use faro_core::http::{assert_public_ip_literal, HttpClient};
use faro_core::models::{BotConfig, BotRunOutput, ScheduleRecord, ToolRecord};
use faro_core::notifiers::deliver_markdown_for_bot;
use faro_core::pipeline::{ensure_initialized, run_bot, BotRunOptions};
use faro_core::scheduler::{
    is_schedule_due, is_schedule_record_due, next_schedule_run_for, next_schedule_run_for_record,
    next_scheduled_run,
};
use faro_core::tools::{invoke_tool, validate_tool};
use serde_json::json;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "faro_test_{}_{}",
        name,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn ssrf_guard_blocks_private_and_cgnat_allows_public() {
    assert!(assert_public_ip_literal("http://127.0.0.1:8080/a", false).is_err());
    assert!(assert_public_ip_literal("http://10.0.0.5/a", false).is_err());
    assert!(assert_public_ip_literal("http://169.254.169.254/latest", false).is_err());
    assert!(assert_public_ip_literal("http://100.64.0.1/internal", false).is_err());
    assert!(assert_public_ip_literal("http://[::1]/a", false).is_err());
    assert!(assert_public_ip_literal("file:///etc/passwd", false).is_err());
    assert!(assert_public_ip_literal("https://1.1.1.1/feed.json", false).is_ok());
    assert!(assert_public_ip_literal("http://127.0.0.1:8080/a", true).is_ok());
}

#[test]
fn scheduler_due_and_next_run_logic() {
    let tz = beijing_tz();
    let before = tz.with_ymd_and_hms(2026, 12, 7, 8, 59, 0).unwrap();
    assert_eq!(is_schedule_due(before, None, 9, 0), None);
    let next1 = next_scheduled_run(before, 9, 0);
    assert_eq!(format_beijing_sec(next1), "2026-12-07T09:00:00+08:00");

    let after = tz.with_ymd_and_hms(2026, 12, 7, 9, 5, 0).unwrap();
    assert_eq!(
        is_schedule_due(after, None, 9, 0).as_deref(),
        Some("2026-12-07")
    );
    assert_eq!(is_schedule_due(after, Some("2026-12-07"), 9, 0), None);
    let next2 = next_scheduled_run(after, 9, 0);
    assert_eq!(format_beijing_sec(next2), "2026-12-08T09:00:00+08:00");
}

fn add_sample_bot_fixture(db: &Database) {
    db.upsert_bot(
        "sample_bot",
        "每日研发简报",
        "",
        "agent_task",
        true,
        &BotConfig::default(),
        "2026-12-08T08:00:00+08:00",
    )
    .unwrap();
}

#[test]
fn bots_and_multi_target_schedules_crud_and_prune() {
    let dir = temp_dir("bot_crud");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    assert!(db.list_bots().unwrap().is_empty());
    assert!(db.list_schedules().unwrap().is_empty());
    add_sample_bot_fixture(&db);
    db.upsert_schedule(
        "morning_0900",
        "Daily",
        true,
        9,
        0,
        &[],
        &["sample_bot".into()],
        "2026-12-08T08:00:00+08:00",
    )
    .unwrap();
    ensure_initialized(&db, &paths).unwrap();
    let bots = db.list_bots().unwrap();
    assert_eq!(bots.len(), 1);
    assert_eq!(bots[0].id, "sample_bot");
    assert_eq!(bots[0].bot_type, "agent_task");

    let scheds = db.list_schedules().unwrap();
    assert_eq!(scheds.len(), 1);
    assert_eq!(scheds[0].bot_ids, vec!["sample_bot".to_string()]);

    let custom_cfg = BotConfig {
        params: json!({
            "script_command": "/usr/bin/printf",
            "script_args": ["ok"]
        }),
        ..BotConfig::default()
    };
    let created = db
        .upsert_bot(
            "custom_script_bot",
            "巡检脚本 Bot",
            "定时检查本地状态",
            "cli_task",
            true,
            &custom_cfg,
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();
    assert_eq!(created.id, "custom_script_bot");
    assert_eq!(created.bot_type, "cli_task");

    db.upsert_schedule(
        "morning_0900",
        "每日 09:00 晨间巡检",
        true,
        9,
        0,
        &[1, 2, 3, 4, 5],
        &["sample_bot".into(), "custom_script_bot".into()],
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    // Deleting a Bot prunes it from schedule targets
    assert!(db
        .delete_bot("custom_script_bot", "2026-12-08T09:01:00+08:00")
        .unwrap());
    let updated_sched = db.get_schedule("morning_0900").unwrap().unwrap();
    assert_eq!(updated_sched.bot_ids, vec!["sample_bot".to_string()]);

    assert!(db
        .delete_bot("sample_bot", "2026-12-08T09:02:00+08:00")
        .unwrap());
    assert!(db.delete_schedule("morning_0900").unwrap());
    ensure_initialized(&db, &paths).unwrap();
    assert!(db.list_bots().unwrap().is_empty());
    assert!(db.list_schedules().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn bot_markdown_delivery_isolation() {
    let dir = temp_dir("bot_iso");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let http = HttpClient::new(10, None, false).unwrap();
    let settings = AppSettings::default();
    let r1 = deliver_markdown_for_bot(
        "Bot A Report",
        "2026-12-08",
        "All good.",
        "# Bot A\n\nAll good.",
        "hash_a",
        &settings,
        &db,
        &http,
        &paths.reports_dir,
        "bot_a",
        false,
    )
    .await
    .unwrap();
    let r2 = deliver_markdown_for_bot(
        "Bot B Report",
        "2026-12-08",
        "All good.",
        "# Bot B\n\nAll good.",
        "hash_b",
        &settings,
        &db,
        &http,
        &paths.reports_dir,
        "bot_b",
        false,
    )
    .await
    .unwrap();
    assert_eq!(r1[0].status, "sent");
    assert_eq!(r2[0].status, "sent");
    assert!(paths.reports_dir.join("bot_a/2026-12-08.md").exists());
    assert!(paths.reports_dir.join("bot_b/2026-12-08.md").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn schedule_record_weekday_and_multi_bot_due_check() {
    let tz = beijing_tz();
    // 2026-12-08 is Tuesday (weekday = 2)
    let tue_0905 = tz.with_ymd_and_hms(2026, 12, 8, 9, 5, 0).unwrap();
    let sched_mon_only = ScheduleRecord {
        recurrence: String::new(),
        id: "s1".into(),
        name: "Mondays".into(),
        enabled: true,
        hour: 9,
        minute: 0,
        weekdays: vec![1],
        bot_ids: vec!["sample_bot".into()],
        last_run_date: None,
        last_run_at: None,
        last_status: None,
        next_run_at: String::new(),
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert_eq!(is_schedule_record_due(tue_0905, &sched_mon_only), None);
    let next_mon = next_schedule_run_for(tue_0905, 9, 0, &[1]);
    assert_eq!(format_beijing_sec(next_mon), "2026-12-14T09:00:00+08:00");

    let mut sched_tue = sched_mon_only.clone();
    sched_tue.weekdays = vec![2, 5];
    assert_eq!(
        is_schedule_record_due(tue_0905, &sched_tue).as_deref(),
        Some("2026-12-08")
    );
}

#[tokio::test]
async fn diverse_bots_execute_independently_and_share_schedules() {
    let dir = temp_dir("poly_bots");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    add_sample_bot_fixture(&db);

    // 1. Custom HTTP probe Bot (blocked private target raises a finding, run stays ok)
    let http_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "probe".into(),
            adapter: "http-probe".into(),
            target: "http://127.0.0.1:1/health".into(),
            params: json!({"name": "Self SSRF Blocked", "expect_status": 200, "timeout_seconds": 3}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "failed".into(),
                op: CompareOp::Gt,
                value: 0.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "接口探测异常".into(),
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "api_probe",
        "站点拨测",
        "接口健康检查",
        "custom",
        true,
        &BotConfig::default(),
        Some(&http_spec),
        "2026-12-08T10:00:00+08:00",
    )
    .unwrap();
    let http_run = run_bot(&db, &paths, "api_probe", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(http_run.output.kind, "observation");
    assert_eq!(http_run.status, "ok");
    assert!(
        http_run.focus_count >= 1,
        "blocked probe must raise a finding"
    );

    // 2. Direct script CLI Bot
    let cli_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "cli".into(),
            adapter: "cli".into(),
            params: json!({"script_command": "/usr/bin/printf", "script_args": ["Hello from Faro"]}),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "script_ping",
        "脚本检查",
        "本地脚本任务",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&cli_spec),
        "2026-12-08T10:00:00+08:00",
    )
    .unwrap();
    let cli_run = run_bot(&db, &paths, "script_ping", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(cli_run.output.kind, "observation");
    assert_eq!(cli_run.status, "ok");
    assert_eq!(
        cli_run.output.payload["observations"][0]["payload"]["stdout"],
        "Hello from Faro"
    );

    // Multi-bot schedule can target diverse Bot types together
    let sched = db
        .upsert_schedule(
            "poly_sched",
            "全能巡检",
            true,
            10,
            0,
            &[1, 2, 3, 4, 5],
            &[
                "sample_bot".into(),
                "api_probe".into(),
                "script_ping".into(),
            ],
            "2026-12-08T10:00:00+08:00",
        )
        .unwrap();
    assert_eq!(sched.bot_ids.len(), 3);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn scheduler_prevents_past_misfire_resets_future_edits_and_tracks_midnight() {
    let tz = beijing_tz();
    let dir = temp_dir("sched_timing");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    add_sample_bot_fixture(&db);

    // 1. Creating a schedule at 14:30 targeting 09:00 must NOT misfire immediately today.
    let s1 = db
        .upsert_schedule(
            "sched_past",
            "早间任务",
            true,
            9,
            0,
            &[1, 2, 3, 4, 5, 6, 7],
            &["sample_bot".into()],
            "2026-12-08T14:30:00+08:00",
        )
        .unwrap();
    let now_1435 = tz.with_ymd_and_hms(2026, 12, 8, 14, 35, 0).unwrap();
    assert_eq!(is_schedule_record_due(now_1435, &s1), None);
    let next_s1 = next_schedule_run_for_record(now_1435, &s1).unwrap();
    assert_eq!(format_beijing_sec(next_s1), "2026-12-09T09:00:00+08:00");

    // 2. Schedule runs today at 09:00 -> marks last_run_date, so won't re-run today.
    db.mark_schedule_run(
        "sched_past",
        "2026-12-08",
        "2026-12-08T09:00:05+08:00",
        "ok",
    )
    .unwrap();
    let ran_s1 = db.get_schedule("sched_past").unwrap().unwrap();
    assert_eq!(ran_s1.last_run_date.as_deref(), Some("2026-12-08"));
    let next_after_run =
        next_schedule_run_for_record(tz.with_ymd_and_hms(2026, 12, 8, 9, 1, 0).unwrap(), &ran_s1)
            .unwrap();
    assert_eq!(
        format_beijing_sec(next_after_run),
        "2026-12-09T09:00:00+08:00"
    );

    // 3. Editing schedule time forward to 16:00 clears last_run_date so 16:00 fires today!
    let edited = db
        .upsert_schedule(
            "sched_past",
            "早间任务",
            true,
            16,
            0,
            &[1, 2, 3, 4, 5, 6, 7],
            &["sample_bot".into()],
            "2026-12-08T14:35:00+08:00",
        )
        .unwrap();
    assert_eq!(edited.last_run_date, None);
    let now_1600 = tz.with_ymd_and_hms(2026, 12, 8, 16, 0, 1).unwrap();
    assert_eq!(
        is_schedule_record_due(now_1600, &edited).as_deref(),
        Some("2026-12-08")
    );

    // 4. Manual run does NOT block scheduled run on the same day.
    let s2 = db
        .upsert_schedule(
            "sched_future",
            "傍晚巡检",
            true,
            18,
            30,
            &[1, 2, 3, 4, 5, 6, 7],
            &["sample_bot".into()],
            "2026-12-08T14:00:00+08:00",
        )
        .unwrap();
    db.mark_schedule_manual_run("sched_future", "2026-12-08T14:05:00+08:00", "ok")
        .unwrap();
    let s2_after_manual = db.get_schedule("sched_future").unwrap().unwrap();
    assert_eq!(s2_after_manual.last_run_date, None);
    assert_eq!(s2_after_manual.hour, 18);
    assert_eq!(s2_after_manual.minute, 30);
    let now_1830 = tz.with_ymd_and_hms(2026, 12, 8, 18, 30, 0).unwrap();
    assert_eq!(
        is_schedule_record_due(now_1830, &s2_after_manual).as_deref(),
        Some("2026-12-08")
    );
    let _ = s2;

    // 5. Disabled schedule returns None for both due and next_run.
    db.set_schedule_enabled("sched_future", false, "2026-12-08T14:10:00+08:00")
        .unwrap();
    let disabled = db.get_schedule("sched_future").unwrap().unwrap();
    assert_eq!(is_schedule_record_due(now_1830, &disabled), None);
    assert_eq!(next_schedule_run_for_record(now_1435, &disabled), None);

    // 6. Midnight 00:00 schedule works without reverting to 09:00.
    let midnight = db
        .upsert_schedule(
            "sched_midnight",
            "零点巡检",
            true,
            0,
            0,
            &[1, 2, 3, 4, 5, 6, 7],
            &["sample_bot".into()],
            "2026-12-08T23:50:00+08:00",
        )
        .unwrap();
    assert_eq!(midnight.hour, 0);
    assert_eq!(midnight.minute, 0);
    let next_mid = next_schedule_run_for_record(
        tz.with_ymd_and_hms(2026, 12, 8, 23, 55, 0).unwrap(),
        &midnight,
    )
    .unwrap();
    assert_eq!(format_beijing_sec(next_mid), "2026-12-09T00:00:00+08:00");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn delete_and_clear_bot_runs_resyncs_bot_summary() {
    let dir = temp_dir("run_delete");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    add_sample_bot_fixture(&db);

    let out1 = BotRunOutput {
        kind: "observation".into(),
        title: "Run 1".into(),
        summary: "Run 1".into(),
        item_count: 2,
        markdown: "# Run 1".into(),
        payload: json!({}),
    };
    let out2 = BotRunOutput {
        kind: "observation".into(),
        title: "Run 2".into(),
        summary: "Run 2".into(),
        item_count: 0,
        markdown: "# Run 2".into(),
        payload: json!({}),
    };
    let r1 = db
        .save_bot_run(
            "sample_bot",
            None,
            "manual",
            "2026-12-08T09:00:00+08:00",
            "2026-12-08T09:01:00+08:00",
            "ok",
            "2026-12-08",
            "2026-12-07T09:00:00+08:00",
            "2026-12-08T09:00:00+08:00",
            2,
            1,
            false,
            &out1,
            &[],
            None,
        )
        .unwrap();
    db.update_bot_last_run(
        "sample_bot",
        "2026-12-08T09:01:00+08:00",
        "ok",
        2,
        1,
        None,
    )
    .unwrap();

    let r2 = db
        .save_bot_run(
            "sample_bot",
            None,
            "manual",
            "2026-12-08T10:00:00+08:00",
            "2026-12-08T10:02:00+08:00",
            "failed",
            "2026-12-08",
            "2026-12-07T10:00:00+08:00",
            "2026-12-08T10:00:00+08:00",
            0,
            0,
            true,
            &out2,
            &[],
            Some("network timeout"),
        )
        .unwrap();
    db.update_bot_last_run(
        "sample_bot",
        "2026-12-08T10:02:00+08:00",
        "failed",
        0,
        0,
        Some("network timeout"),
    )
    .unwrap();

    // Delete latest failed run r2 -> bot summary should revert to r1
    assert!(db.delete_bot_run("sample_bot", r2).unwrap());
    let bot_after_del = db.get_bot("sample_bot").unwrap().unwrap();
    assert_eq!(
        bot_after_del.last_run_at.as_deref(),
        Some("2026-12-08T09:01:00+08:00")
    );
    assert_eq!(bot_after_del.last_status.as_deref(), Some("ok"));
    assert_eq!(bot_after_del.last_focus_count, 2);
    assert_eq!(bot_after_del.last_error, None);

    // Clear remaining runs -> bot summary resets cleanly
    let cleared = db.clear_bot_runs("sample_bot").unwrap();
    assert_eq!(cleared, 1);
    let bot_after_clear = db.get_bot("sample_bot").unwrap().unwrap();
    assert_eq!(bot_after_clear.last_run_at, None);
    assert_eq!(bot_after_clear.last_status, None);
    assert_eq!(bot_after_clear.last_focus_count, 0);

    // Prune keeps only newest N runs and preserves avatar in BotConfig serde
    for i in 1..=5 {
        let out = BotRunOutput {
            kind: "observation".into(),
            title: format!("Run {i}"),
            summary: format!("Run {i}"),
            item_count: i,
            markdown: format!("# Run {i}"),
            payload: json!({}),
        };
        db.save_bot_run(
            "sample_bot",
            None,
            "manual",
            &format!("2026-12-08T1{i}:00:00+08:00"),
            &format!("2026-12-08T1{i}:01:00+08:00"),
            "ok",
            "2026-12-08",
            "2026-12-07T10:00:00+08:00",
            "2026-12-08T10:00:00+08:00",
            i,
            0,
            false,
            &out,
            &[],
            None,
        )
        .unwrap();
    }
    let pruned = db.prune_bot_runs("sample_bot", 2).unwrap();
    assert_eq!(pruned, 3);
    let remaining = db.list_bot_runs("sample_bot", 10).unwrap();
    assert_eq!(remaining.len(), 2);
    assert_eq!(remaining[0].focus_count, 5);
    assert_eq!(remaining[1].focus_count, 4);

    let cfg_with_avatar = BotConfig {
        avatar: "cat".into(),
        ..BotConfig::default()
    };
    let roundtrip: BotConfig =
        serde_json::from_str(&serde_json::to_string(&cfg_with_avatar).unwrap()).unwrap();
    assert_eq!(roundtrip.avatar, "cat");

    let _ = r1;
    let _ = std::fs::remove_dir_all(dir);
}

// ============================================================================
// Tool registry + cli_task / agent_task
// ============================================================================

#[test]
fn tool_registry_crud_and_bot_binding() {
    let dir = temp_dir("tool_crud");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    assert!(db.list_tools().unwrap().is_empty());

    let tool = ToolRecord {
        id: "echo_tool".into(),
        name: "Echo".into(),
        kind: "cli".into(),
        description: "回显参数".into(),
        enabled: true,
        command: "/bin/echo".into(),
        args_template: vec!["hello".into()],
        timeout_seconds: 10,
        allow_exec: true,
        ..ToolRecord::default()
    };
    let saved = db.upsert_tool(&tool, "2026-12-08T09:00:00+08:00").unwrap();
    assert_eq!(saved.id, "echo_tool");
    assert!(saved.allow_exec);

    // A Bot references the Tool by ID rather than copying its definition.
    let cfg = BotConfig {
        params: serde_json::json!({"steps": [], "max_output_chars": 1000, "stop_on_failure": true}),
        tool_ids: vec!["echo_tool".into()],
        ..BotConfig::default()
    };
    db.upsert_bot(
        "cli_bot",
        "CLI Bot",
        "",
        "cli_task",
        true,
        &cfg,
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let resolved = db.resolve_bot_tools(&["echo_tool".into()]).unwrap();
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0].command, "/bin/echo");

    // Unknown IDs resolve to nothing instead of failing the run.
    assert!(db
        .resolve_bot_tools(&["missing".into()])
        .unwrap()
        .is_empty());

    // Deleting a Tool must not leave dangling IDs on Bots.
    assert!(db.delete_tool("echo_tool").unwrap());
    let touched = db
        .detach_tool_from_bots("echo_tool", "2026-12-08T09:05:00+08:00")
        .unwrap();
    assert_eq!(touched, 1);
    let bot = db.get_bot("cli_bot").unwrap().unwrap();
    assert!(bot.config.tool_ids.is_empty());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tool_validation_rejects_bad_kinds_and_unauthorized_exec() {
    let bad_kind = ToolRecord {
        id: "x".into(),
        name: "X".into(),
        kind: "wat".into(),
        command: "/bin/echo".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&bad_kind).is_err());

    let empty_cmd = ToolRecord {
        id: "y".into(),
        name: "Y".into(),
        kind: "cli".into(),
        command: "   ".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&empty_cmd).is_err());

    let control_char = ToolRecord {
        id: "z".into(),
        name: "Z".into(),
        kind: "cli".into(),
        command: "/bin/echo\nrm -rf /".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&control_char).is_err());

    // A skill must point at a directory that exists.
    let skill = ToolRecord {
        id: "s".into(),
        name: "S".into(),
        kind: "skill".into(),
        command: "/definitely/not/a/dir".into(),
        ..ToolRecord::default()
    };
    assert!(validate_tool(&skill).is_err());
}

#[tokio::test]
async fn tool_without_allow_exec_is_blocked() {
    let dir = temp_dir("tool_blocked");
    let run_dir = dir.join("run");
    let tool = ToolRecord {
        id: "no_auth".into(),
        name: "NoAuth".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        allow_exec: false,
        ..ToolRecord::default()
    };
    let inv = invoke_tool(&tool, &[], &run_dir, None, false, 1000).await;
    assert_eq!(inv.status, "blocked");
    assert!(inv.error.unwrap().contains("allow_exec"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_tool_captures_output_and_nonzero_semantics() {
    let dir = temp_dir("tool_exec");
    let run_dir = dir.join("run");
    let tool = ToolRecord {
        id: "echo".into(),
        name: "Echo".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        args_template: vec!["fixed".into()],
        allow_exec: true,
        timeout_seconds: 10,
        ..ToolRecord::default()
    };

    let inv = invoke_tool(&tool, &["extra".into()], &run_dir, None, false, 1000).await;
    assert_eq!(inv.status, "ok");
    assert_eq!(inv.exit_code, Some(0));
    assert_eq!(inv.stdout.trim(), "fixed extra");

    // A failing command is "failed" by default but "ok" when nonzero is accepted.
    let failing = ToolRecord {
        id: "false".into(),
        name: "False".into(),
        kind: "cli".into(),
        command: "/bin/sh".into(),
        args_template: vec!["-c".into(), "exit 1".into()],
        allow_exec: true,
        ..ToolRecord::default()
    };
    let strict = invoke_tool(&failing, &[], &run_dir, None, false, 1000).await;
    assert_eq!(strict.status, "failed");
    assert_eq!(strict.exit_code, Some(1));
    let lenient = invoke_tool(&failing, &[], &run_dir, None, true, 1000).await;
    assert_eq!(lenient.status, "ok");
    assert_eq!(lenient.exit_code, Some(1));

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_tool_times_out_and_truncates() {
    let dir = temp_dir("tool_timeout");
    let run_dir = dir.join("run");

    let slow = ToolRecord {
        id: "sleep".into(),
        name: "Sleep".into(),
        kind: "cli".into(),
        command: "/bin/sleep".into(),
        args_template: vec!["10".into()],
        allow_exec: true,
        timeout_seconds: 60,
        ..ToolRecord::default()
    };
    let inv = invoke_tool(&slow, &[], &run_dir, Some(1), false, 1000).await;
    assert_eq!(inv.status, "timeout");

    #[cfg(unix)]
    {
        let wrapper = ToolRecord {
            command: "/bin/sh".into(),
            args_template: vec![
                "-c".into(),
                "/bin/sh -c '/bin/sleep 1.4; echo done > late-write' & wait".into(),
            ],
            ..slow.clone()
        };
        let inv = invoke_tool(&wrapper, &[], &run_dir, Some(1), false, 1000).await;
        assert_eq!(inv.status, "timeout");
        tokio::time::sleep(std::time::Duration::from_millis(550)).await;
        assert!(!run_dir.join("late-write").exists());
    }

    let long = ToolRecord {
        id: "long".into(),
        name: "Long".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        args_template: vec!["abcdefghij".into()],
        allow_exec: true,
        ..ToolRecord::default()
    };
    let capped = invoke_tool(&long, &[], &run_dir, None, false, 4).await;
    assert!(capped.truncated);
    assert_eq!(capped.stdout.chars().count(), 4);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_task_bot_runs_registered_tools_and_reports() {
    let dir = temp_dir("cli_task_bot");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    db.upsert_tool(
        &ToolRecord {
            id: "echo_tool".into(),
            name: "Echo".into(),
            exclusive: true,
            kind: "cli".into(),
            command: "/bin/echo".into(),
            allow_exec: true,
            timeout_seconds: 10,
            ..ToolRecord::default()
        },
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let cfg = BotConfig {
        params: serde_json::json!({
            "steps": [
                {"tool_id": "echo_tool", "args": ["step-one"], "timeout_seconds": null, "accept_nonzero": false},
                {"tool_id": "missing_tool", "args": [], "timeout_seconds": null, "accept_nonzero": false},
                {"tool_id": "echo_tool", "args": ["step-three"], "timeout_seconds": null, "accept_nonzero": false}
            ],
            "max_output_chars": 2000,
            "stop_on_failure": true
        }),
        tool_ids: vec!["echo_tool".into()],
        ..BotConfig::default()
    };
    db.upsert_bot(
        "cli_bot",
        "CLI Bot",
        "",
        "cli_task",
        true,
        &cfg,
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let rec = run_bot(
        &db,
        &paths,
        "cli_bot",
        &BotRunOptions {
            trigger_type: "test".into(),
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();

    // Step detail is carried as observations now, not a bespoke payload field.
    let steps = rec.output.payload["observations"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["payload"]["status"], "ok");
    assert_eq!(
        steps[0]["payload"]["stdout"].as_str().unwrap().trim(),
        "step-one"
    );
    // The unknown Tool degrades to a failed step rather than aborting the run.
    assert_eq!(steps[1]["payload"]["status"], "failed");
    // A failed step surfaces as a finding (the adapter itself observed fine).
    assert!(rec.focus_count >= 1, "failed step must raise a finding");

    let mut keep_going = cfg;
    keep_going.params["stop_on_failure"] = json!(false);
    db.upsert_bot(
        "cli_bot",
        "CLI Bot",
        "",
        "cli_task",
        true,
        &keep_going,
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();
    let uninterrupted = run_bot(
        &db,
        &paths,
        "cli_bot",
        &BotRunOptions {
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    let observed = uninterrupted.output.payload["observations"]
        .as_array()
        .unwrap();
    assert_eq!(observed.len(), 3);
    assert_eq!(
        observed[2]["payload"]["stdout"].as_str().unwrap().trim(),
        "step-three"
    );

    keep_going.tool_ids.clear();
    db.upsert_bot(
        "unbound_cli",
        "Unbound CLI",
        "",
        "cli_task",
        true,
        &keep_going,
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();
    let refused = run_bot(
        &db,
        &paths,
        "unbound_cli",
        &BotRunOptions {
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    let first = &refused.output.payload["observations"][0]["payload"];
    assert_eq!(first["status"], "failed");
    assert_eq!(first["error"], "独占工具未绑定到此 Bot");

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn unconfigured_custom_bot_refuses_to_run() {
    let dir = temp_dir("custom_bot");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    db.upsert_bot(
        "blank",
        "空白 Bot",
        "",
        "custom",
        false,
        &BotConfig::default(),
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let err = run_bot(&db, &paths, "blank", &BotRunOptions::default())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("尚未配置任何启用的数据源"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exclusive_tool_can_only_be_bound_to_one_bot() {
    let dir = temp_dir("tool_exclusive");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    db.upsert_tool(
        &ToolRecord {
            id: "solo".into(),
            name: "Solo".into(),
            kind: "cli".into(),
            command: "/bin/echo".into(),
            exclusive: true,
            ..ToolRecord::default()
        },
        now,
    )
    .unwrap();

    let cfg = BotConfig {
        tool_ids: vec!["solo".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("bot_a", "A", "", "cli_task", true, &cfg, now)
        .unwrap();

    // A second Bot must be refused, and must not have been written.
    let err = db
        .upsert_bot("bot_b", "B", "", "cli_task", true, &cfg, now)
        .unwrap_err();
    assert!(err.to_string().contains("独占"));
    assert!(db.get_bot("bot_b").unwrap().is_none());

    // The owner can keep updating its own binding.
    db.upsert_bot("bot_a", "A2", "", "cli_task", true, &cfg, now)
        .unwrap();
    assert_eq!(db.exclusive_owner_of("solo").unwrap().unwrap().id, "bot_a");

    // Non-exclusive Tools stay shareable.
    db.upsert_tool(
        &ToolRecord {
            id: "shared".into(),
            name: "Shared".into(),
            kind: "cli".into(),
            command: "/bin/echo".into(),
            ..ToolRecord::default()
        },
        now,
    )
    .unwrap();
    let shared_cfg = BotConfig {
        tool_ids: vec!["shared".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("bot_c", "C", "", "cli_task", true, &shared_cfg, now)
        .unwrap();
    db.upsert_bot("bot_d", "D", "", "cli_task", true, &shared_cfg, now)
        .unwrap();
    assert_eq!(db.list_bots().unwrap().len(), 3);

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn shared_tool_cannot_become_exclusive_while_multi_bound() {
    let dir = temp_dir("tool_make_exclusive");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    let shared = ToolRecord {
        id: "t".into(),
        name: "T".into(),
        kind: "cli".into(),
        command: "/bin/echo".into(),
        ..ToolRecord::default()
    };
    db.upsert_tool(&shared, now).unwrap();

    let cfg = BotConfig {
        tool_ids: vec!["t".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("a", "A", "", "cli_task", true, &cfg, now)
        .unwrap();
    db.upsert_bot("b", "B", "", "cli_task", true, &cfg, now)
        .unwrap();

    // Two owners -> cannot flip to exclusive.
    let err = db
        .upsert_tool(
            &ToolRecord {
                exclusive: true,
                ..shared.clone()
            },
            now,
        )
        .unwrap_err();
    assert!(err.to_string().contains("共用"));
    assert!(!db.get_tool("t").unwrap().unwrap().exclusive);

    // After one Bot releases it, flipping is allowed.
    db.upsert_bot("b", "B", "", "cli_task", true, &BotConfig::default(), now)
        .unwrap();
    db.upsert_tool(
        &ToolRecord {
            exclusive: true,
            ..shared
        },
        now,
    )
    .unwrap();
    assert!(db.get_tool("t").unwrap().unwrap().exclusive);

    let _ = std::fs::remove_dir_all(dir);
}

// ============================================================================
// Unified Bot: observe / judge / notify
// ============================================================================

use faro_core::models::{BotSpec, CompareOp, Finding, JudgeSpec, Predicate, Severity, SourceSpec};
use faro_core::runtime::{judge, observe};

fn obs(
    subject: &str,
    fp: &str,
    payload: serde_json::Value,
    at: &str,
) -> faro_core::models::Observation {
    faro_core::models::Observation {
        id: 0,
        bot_id: "b".into(),
        source_id: "s".into(),
        adapter: "test".into(),
        subject: subject.into(),
        kind: "test".into(),
        observed_at: at.into(),
        fingerprint: fp.into(),
        payload,
    }
}

#[test]
fn judge_is_a_pure_function_of_observations() {
    let specs = JudgeSpec {
        predicates: vec![Predicate {
            metric: "value".into(),
            op: CompareOp::Gt,
            value: 10.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "值过高".into(),
        }],
        ..JudgeSpec::default()
    };

    let observations = vec![
        obs(
            "a",
            "f1",
            json!({"value": 5.0}),
            "2026-12-08T09:00:00+08:00",
        ),
        obs(
            "b",
            "f2",
            json!({"value": 50.0}),
            "2026-12-08T09:00:00+08:00",
        ),
    ];

    let first = judge(&observations, &specs, &|_| None);
    // Same input, same output — this is what makes replay trustworthy.
    let second = judge(&observations, &specs, &|_| None);

    assert_eq!(first.len(), 1);
    assert_eq!(first.len(), second.len());
    assert_eq!(first[0].id, second[0].id);
    assert_eq!(first[0].subject, "b");
    assert_eq!(first[0].severity, Severity::High);
    assert_eq!(first[0].provenance, faro_core::models::Provenance::Rule);
}

#[test]
fn is_new_and_changed_operators_use_prior_observation() {
    let is_new = JudgeSpec {
        predicates: vec![Predicate {
            metric: "x".into(),
            op: CompareOp::IsNew,
            severity: Severity::Medium,
            require_windows: 1,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };
    let changed = JudgeSpec {
        predicates: vec![Predicate {
            metric: "x".into(),
            op: CompareOp::Changed,
            severity: Severity::Medium,
            require_windows: 1,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };

    let current = vec![obs("s1", "new_fp", json!({}), "2026-12-08T10:00:00+08:00")];

    // No prior -> is_new fires, changed does not.
    assert_eq!(judge(&current, &is_new, &|_| None).len(), 1);
    assert_eq!(judge(&current, &changed, &|_| None).len(), 0);

    // Identical prior fingerprint -> neither fires.
    let same = obs("s1", "new_fp", json!({}), "2026-12-08T09:00:00+08:00");
    assert_eq!(judge(&current, &is_new, &|_| Some(same.clone())).len(), 0);
    assert_eq!(judge(&current, &changed, &|_| Some(same.clone())).len(), 0);

    // Different prior fingerprint -> changed fires.
    let old = obs("s1", "old_fp", json!({}), "2026-12-08T09:00:00+08:00");
    assert_eq!(judge(&current, &changed, &|_| Some(old.clone())).len(), 1);
}

#[tokio::test]
async fn observe_persists_raw_data_and_judge_reads_it_back() {
    let dir = temp_dir("obs_roundtrip");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "t".into(),
            adapter: "test".into(),
            params: json!({"samples": [
                {"subject": "a", "value": 1.0},
                {"subject": "b", "value": 99.0}
            ]}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "value".into(),
                op: CompareOp::Gt,
                value: 50.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "过阈值".into(),
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };

    let bot = db
        .upsert_bot_with_spec(
            "unified",
            "统一 Bot",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();
    assert!(bot.spec.is_some());

    let (observations, errors) = observe(
        &db,
        &paths,
        &bot,
        &spec,
        &BotRunOptions {
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();

    assert!(errors.is_empty());
    assert_eq!(observations.len(), 2);

    // Raw data is on disk and can be re-judged without re-fetching.
    let stored = db
        .list_observations("unified", "2026-01-01T00:00:00+08:00")
        .unwrap();
    assert_eq!(stored.len(), 2);

    let findings = judge(&stored, &spec.judge, &|_| None);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].subject, "b");

    db.upsert_findings(&findings).unwrap();
    let back = db.list_findings("unified", 10).unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].severity, Severity::High);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_failing_source_never_reports_all_clear() {
    let dir = temp_dir("unknown_on_error");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    // Unknown adapter -> the run must surface an error, not zero findings.
    let spec = BotSpec {
        sources: vec![
            SourceSpec {
                id: "bad".into(),
                adapter: "http-probe".into(),
                ..SourceSpec::default()
            },
            SourceSpec {
                id: "off".into(),
                adapter: "test".into(),
                enabled: false,
                ..SourceSpec::default()
            },
        ],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "broken",
        "坏源",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&spec),
        "2026-12-08T09:00:00+08:00",
    )
    .unwrap();

    let rec = run_bot(
        &db,
        &paths,
        "broken",
        &BotRunOptions {
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(rec.status, "failed");
    assert!(rec.all_sources_failed);
    assert!(rec.error.is_some());

    let preview = run_bot(
        &db,
        &paths,
        "broken",
        &BotRunOptions {
            dry_run: true,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.status, "failed");
    assert!(!preview.error.unwrap().contains("退避中"));
    assert_eq!(db.list_bot_runs("broken", 10).unwrap().len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn default_specs_are_derived_from_bot_type_when_spec_missing() {
    let dir = temp_dir("default_spec");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let bot = db
        .upsert_bot(
            "script_only",
            "脚本 Bot",
            "",
            "cli_task",
            true,
            &BotConfig::default(),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();

    assert!(bot.spec.is_none());
    let spec = bot.effective_spec();
    assert!(spec.sources.iter().all(|s| s.adapter == "cli"));

    let _ = std::fs::remove_dir_all(dir);
}

// ============================================================================
// Anti-jitter & blackboard
// ============================================================================

#[test]
fn require_windows_suppresses_single_sample_spikes() {
    let mk = |n: u32| JudgeSpec {
        predicates: vec![Predicate {
            metric: "v".into(),
            op: CompareOp::Gt,
            value: 90.0,
            severity: Severity::High,
            require_windows: n,
            ..Predicate::default()
        }],
        ..JudgeSpec::default()
    };
    // A single spike as the most recent sample fires on window=1,
    // but requiring two consecutive windows suppresses it.
    let spike = vec![
        obs("s", "f1", json!({"v": 10.0}), "2026-12-08T09:00:00+08:00"),
        obs("s", "f2", json!({"v": 10.0}), "2026-12-08T09:01:00+08:00"),
        obs("s", "f3", json!({"v": 95.0}), "2026-12-08T09:02:00+08:00"),
    ];
    assert_eq!(judge(&spike, &mk(1), &|_| None).len(), 1);
    assert_eq!(judge(&spike, &mk(2), &|_| None).len(), 0);

    // A sustained condition does fire.
    let sustained = vec![
        obs("s", "f1", json!({"v": 10.0}), "2026-12-08T09:00:00+08:00"),
        obs("s", "f2", json!({"v": 95.0}), "2026-12-08T09:01:00+08:00"),
        obs("s", "f3", json!({"v": 96.0}), "2026-12-08T09:02:00+08:00"),
    ];
    assert_eq!(judge(&sustained, &mk(2), &|_| None).len(), 1);

    // Not enough evidence yet -> stays silent.
    let short = vec![obs(
        "s",
        "f1",
        json!({"v": 95.0}),
        "2026-12-08T09:01:00+08:00",
    )];
    assert_eq!(judge(&short, &mk(3), &|_| None).len(), 0);
}

#[tokio::test]
async fn bot_reads_another_bots_findings_through_the_blackboard() {
    use faro_core::runtime::downstream_of;

    let dir = temp_dir("blackboard");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();

    let now = "2026-12-08T09:00:00+08:00";

    // Upstream Bot produces a finding.
    let upstream_finding = Finding {
        id: "f-up".into(),
        bot_id: "up".into(),
        kind: "test".into(),
        subject: "svc".into(),
        severity: Severity::Critical,
        title: "上游发现".into(),
        summary: "s".into(),
        url: None,
        attributes: json!({}),
        confidence: 1.0,
        provenance: faro_core::models::Provenance::Rule,
        state: "new".into(),
        fingerprint: "fp".into(),
        first_seen_at: now.into(),
        last_seen_at: now.into(),
    };
    db.upsert_findings(std::slice::from_ref(&upstream_finding)).unwrap();

    // Downstream Bot declares the upstream as a source with event triggering on.
    let down_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "up".into(),
            adapter: "bot-findings".into(),
            target: "up".into(),
            window_seconds: 60 * 60 * 24 * 365,
            params: json!({"trigger_on_findings": true, "min_severity": "high", "limit": 50}),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    let down = db
        .upsert_bot_with_spec(
            "down",
            "下游",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&down_spec),
            now,
        )
        .unwrap();

    // Event trigger fires because the upstream finding is Critical >= high.
    let downs = downstream_of(&db, "up", std::slice::from_ref(&upstream_finding)).unwrap();
    assert_eq!(downs, vec!["down".to_string()]);

    // Data reference: the downstream Bot can read it as observations.
    let (observations, errors) = observe(
        &db,
        &paths,
        &down,
        &down_spec,
        &BotRunOptions {
            deliver: false,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    assert!(errors.is_empty(), "observe errors: {errors:?}");
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0].kind, "upstream_finding");
    assert_eq!(
        observations[0].payload["upstream_finding_id"],
        serde_json::json!("f-up")
    );

    let _ = std::fs::remove_dir_all(dir);
}

async fn http_fixture(
    replies: Vec<(&'static str, &'static str)>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut bodies = Vec::new();
        for (status, body) in replies {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = raw.trim().parse().unwrap();
                }
            }
            let mut request = vec![0; length];
            stream.read_exact(&mut request).await.unwrap();
            bodies.push(String::from_utf8(request).unwrap());
            stream
                .get_mut()
                .write_all(
                    format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
                    .as_bytes(),
                )
                .await
                .unwrap();
        }
        bodies
    });
    (url, task)
}

#[tokio::test]
async fn http_probe_bot_checks_real_status_and_keywords() {
    let dir = temp_dir("http_status_keyword");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();
    let (url, server) = http_fixture(vec![
        ("201 Created", ""),
        ("200 OK", "healthy"),
        ("404 Not Found", ""),
    ])
    .await;
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "probe".into(),
            adapter: "http-probe".into(),
            params: json!({"targets": [
                {"name": "Wrong status", "url": format!("{url}/status"), "expect_status": 200},
                {"name": "Missing keyword", "url": format!("{url}/body"), "keyword": "ready"},
                {"name": "Expected 404", "url": format!("{url}/missing"), "expect_status": 404}
            ]}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "failed".into(),
                op: CompareOp::Gt,
                value: 0.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "HTTP 探测异常".into(),
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "http_qa",
        "HTTP QA",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();

    let run = run_bot(
        &db,
        &paths,
        "http_qa",
        &BotRunOptions {
            dry_run: true,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    server.await.unwrap();
    let probes = run.output.payload["observations"].as_array().unwrap();
    assert_eq!(probes[0]["payload"]["status_code"], 201);
    assert_eq!(probes[0]["payload"]["ok"], false);
    assert_eq!(probes[1]["payload"]["name"], "Missing keyword");
    assert!(probes[1]["payload"]["error"]
        .as_str()
        .unwrap()
        .contains("ready"));
    assert_eq!(probes[2]["payload"]["status_code"], 404);
    assert_eq!(probes[2]["payload"]["ok"], true);
    assert_eq!(run.focus_count, 2);
    assert_eq!(run.id, 0);
    assert_eq!(run.deliveries[0].status, "preview");
    assert!(db.list_observations("http_qa", "").unwrap().is_empty());
    assert!(db.list_findings("http_qa", 10).unwrap().is_empty());
    assert!(db.list_bot_runs("http_qa", 10).unwrap().is_empty());
    assert!(!paths.reports_dir.join("http_qa").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn notification_routes_filter_and_dedupe_each_channel_independently() {
    use faro_core::models::RouteSpec;

    let dir = temp_dir("route_isolation");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let (url, server) = http_fixture(vec![("200 OK", "{}"), ("200 OK", "{}")]).await;
    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();
    let config = BotConfig {
        notify_enabled: true,
        notify_channels: vec!["file".into()],
        webhook_generic: url,
        ..BotConfig::default()
    };
    let mut spec = BotSpec {
        sources: vec![SourceSpec {
            id: "fixture".into(),
            adapter: "test".into(),
            params: json!({"samples":[
                {"subject": "webhook-only", "urgent": 1, "content": "v1"},
                {"subject": "archive-only", "info": 1},
            ]}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![
                Predicate {
                    metric: "urgent".into(),
                    severity: Severity::Critical,
                    title_template: "Webhook route".into(),
                    require_windows: 1,
                    ..Predicate::default()
                },
                Predicate {
                    metric: "info".into(),
                    severity: Severity::Medium,
                    title_template: "Archive route".into(),
                    require_windows: 1,
                    ..Predicate::default()
                },
            ],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::Medium,
            ..RouteSpec::default()
        }],
    };
    let save = |spec: &BotSpec| {
        db.upsert_bot_with_spec(
            "routes",
            "Routes QA",
            "",
            "custom",
            true,
            &config,
            Some(spec),
            now,
        )
        .unwrap();
    };
    save(&spec);
    let opts = BotRunOptions {
        date: Some("2026-12-08".into()),
        ..BotRunOptions::default()
    };
    let first = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert_eq!(first.deliveries[0].channel_id, "file");
    assert_eq!(first.focus_count + first.secondary_count, 2);

    spec.routes.push(RouteSpec {
        min_severity: Severity::Critical,
        channels: vec!["generic".into()],
        ..RouteSpec::default()
    });
    save(&spec);
    let second = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert_eq!(second.deliveries.len(), 1);
    assert_eq!(second.deliveries[0].channel_id, "generic");
    assert_eq!(second.deliveries[0].status, "sent");
    let repeat = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert!(repeat.deliveries.is_empty());

    spec.sources[0].params["samples"][0]["content"] = json!("v2");
    save(&spec);
    let changed = run_bot(&db, &paths, "routes", &opts).await.unwrap();
    assert!(changed
        .deliveries
        .iter()
        .any(|r| r.channel_id == "generic" && r.status == "sent"));
    let bodies = server.await.unwrap();
    assert_eq!(bodies.len(), 2);
    for body in bodies {
        assert!(body.contains("Webhook route"));
        assert!(!body.contains("Archive route"));
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn schedules_surface_partial_and_skipped_bot_runs() {
    use faro_core::scheduler::{run_schedule_now, SchedulerController};

    let dir = temp_dir("schedule_partial");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let spec = BotSpec {
        sources: vec![
            SourceSpec {
                id: "working".into(),
                adapter: "test".into(),
                ..SourceSpec::default()
            },
            SourceSpec {
                id: "missing".into(),
                adapter: "unknown".into(),
                ..SourceSpec::default()
            },
        ],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "mixed",
        "Mixed",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();
    db.upsert_schedule("qa", "QA", true, 9, 0, &[1], &["mixed".into()], now)
        .unwrap();
    let controller = SchedulerController::new();

    let runs = run_schedule_now(&db, &paths, &controller, "qa", "manual", None)
        .await
        .unwrap();
    assert_eq!(runs[0].status, "partial");
    assert_eq!(
        db.get_schedule("qa")
            .unwrap()
            .unwrap()
            .last_status
            .as_deref(),
        Some("partial")
    );

    assert!(controller.try_acquire_bot("mixed"));
    let blocked = run_schedule_now(&db, &paths, &controller, "qa", "manual", None)
        .await
        .unwrap();
    assert!(blocked.is_empty());
    assert_eq!(
        db.get_schedule("qa")
            .unwrap()
            .unwrap()
            .last_status
            .as_deref(),
        Some("failed")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn consecutive_windows_use_latest_persisted_samples() {
    let dir = temp_dir("window_history");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let mut spec = BotSpec {
        sources: vec![SourceSpec {
            id: "source".into(),
            adapter: "test".into(),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "value".into(),
                value: 10.0,
                require_windows: 2,
                ..Predicate::default()
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    for (value, expected) in [(20, 0), (5, 0), (30, 0), (40, 1)] {
        spec.sources[0].params = json!({"samples":[{"subject": "sample", "value": value}]});
        db.upsert_bot_with_spec(
            "windows",
            "Windows",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            "2026-12-08T09:00:00+08:00",
        )
        .unwrap();
        let run = run_bot(&db, &paths, "windows", &BotRunOptions::default())
            .await
            .unwrap();
        assert_eq!(run.output.item_count, expected, "value {value}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn agent_manifest_uses_bot_bindings_and_source_allowlist() {
    let dir = temp_dir("agent_manifest");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let bridge = dir.join("stub-bridge.sh");
    std::fs::write(
        &bridge,
        r#"request=$(cat)
case "$request" in
  *'"id":"unbound"'*|*'"id":"filtered"'*) exit 2 ;;
  *'"id":"bound"'*) printf '%s\n' '{"type":"text","text":"stub report"}' ;;
  *) exit 3 ;;
esac
"#,
    )
    .unwrap();
    for id in ["bound", "filtered", "unbound"] {
        db.upsert_tool(
            &ToolRecord {
                id: id.into(),
                name: id.into(),
                kind: "cli".into(),
                command: "/bin/echo".into(),
                allow_exec: true,
                ..ToolRecord::default()
            },
            now,
        )
        .unwrap();
    }
    let cfg = BotConfig {
        params: json!({
            "instruction": "Summarize test output",
            "bridge_command": "/bin/sh",
            "bridge_script": bridge,
            "tool_ids": ["bound", "unbound"],
        }),
        tool_ids: vec!["bound".into(), "filtered".into()],
        ..BotConfig::default()
    };
    db.upsert_bot("agent_qa", "Agent QA", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_qa", &BotRunOptions::default())
        .await
        .unwrap();
    let report = &run.output.payload["observations"][0]["payload"];
    assert_eq!(report["tools_available"], 1);
    assert_eq!(report["text"], "stub report");
    assert!(report["error"].is_null());
    let _ = std::fs::remove_dir_all(dir);
}

// ---- Agent 运行时权限与提示词 ------------------------------------------------

/// 桥接收到系统提示词和可选的 Faro 工具描述；原生 CLI 的权限不由 Faro allowlist 决定。
#[tokio::test]
async fn agent_bridge_gets_system_prompt_and_tool_manifest() {
    let dir = temp_dir("agent_bridge_wire");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";
    let bridge = dir.join("stub-bridge.sh");
    std::fs::write(
        &bridge,
        r#"request=$(cat)
case "$request" in *'"system_prompt":'*) ;; *) exit 2 ;; esac
case "$request" in *'"tools":['*) ;; *) exit 3 ;; esac
case "$request" in *'"id":"gh"'*) ;; *) exit 4 ;; esac
printf '%s\n' '{"type":"text","text":"ok"}'
"#,
    )
    .unwrap();
    db.upsert_tool(
        &ToolRecord {
            id: "gh".into(),
            name: "gh".into(),
            kind: "cli".into(),
            command: "/bin/echo".into(),
            allow_exec: true,
            ..ToolRecord::default()
        },
        now,
    )
    .unwrap();
    let cfg = BotConfig {
        params: json!({
            "instruction": "查一下今天的开源安全动态",
            "bridge_command": "/bin/sh",
            "bridge_script": bridge,
        }),
        tool_ids: vec!["gh".into()],
        ..BotConfig::default()
    };
    db.upsert_bot(
        "agent_wire",
        "Agent Wire",
        "",
        "agent_task",
        true,
        &cfg,
        now,
    )
    .unwrap();
    let run = run_bot(&db, &paths, "agent_wire", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(
        run.status, "ok",
        "stub 桥接退出码说明请求里缺了东西: {:?}",
        run.error
    );
    let _ = std::fs::remove_dir_all(dir);
}

// ---- 模型连接 ---------------------------------------------------------------

fn conn(
    id: &str,
    provider: &str,
    base_url: &str,
    model: &str,
) -> faro_core::config::ModelConnection {
    faro_core::config::ModelConnection {
        id: id.into(),
        name: id.into(),
        provider: provider.into(),
        base_url: base_url.into(),
        api_key: format!("key-{id}"),
        model: model.into(),
    }
}

#[test]
fn model_connection_resolves_bot_then_default_then_first() {
    let dir = temp_dir("model_conn");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    let settings = AppSettings {
        model_connections: vec![
            conn(
                "conn_claude",
                "anthropic",
                "https://api.anthropic.com",
                "claude-sonnet-4-5",
            ),
            conn(
                "conn_ds",
                "openai",
                "https://api.deepseek.com/v1",
                "deepseek-chat",
            ),
        ],
        default_connection_id: "conn_claude".into(),
        ..AppSettings::default()
    };

    let follow_default = db
        .upsert_bot(
            "b1",
            "B1",
            "",
            "agent_task",
            true,
            &BotConfig::default(),
            now,
        )
        .unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &follow_default);
    assert_eq!(eff.llm_model, "claude-sonnet-4-5");
    assert_eq!(eff.model_provider, "anthropic");
    assert!(
        eff.llm_enabled,
        "选了连接就等于开了模型，不该再要求用户点一次开关"
    );

    let pinned = db
        .upsert_bot(
            "b2",
            "B2",
            "",
            "agent_task",
            true,
            &BotConfig {
                model_connection_id: "conn_ds".into(),
                ..BotConfig::default()
            },
            now,
        )
        .unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &pinned);
    assert_eq!(eff.model_provider, "openai");
    assert_eq!(eff.llm_model, "deepseek-chat");
    assert_eq!(eff.llm_base_url, "https://api.deepseek.com/v1");
    assert_eq!(eff.llm_api_key, "key-conn_ds");

    // 默认连接被删掉（悬空 id）时回落到表里第一条，而不是干脆没有凭据。
    let dangling = AppSettings {
        default_connection_id: "gone".into(),
        ..settings.clone()
    };
    let eff = faro_core::bots::effective_settings_for_bot(&dangling, &follow_default);
    assert_eq!(eff.model_provider, "anthropic");

    let _ = std::fs::remove_dir_all(dir);
}

/// Agent 运行时只认 Anthropic 凭据。选错 provider 时必须当场说清楚，而不是拿着
/// 一个 OpenAI 兼容的 key 去连 Anthropic 然后以超时收场。
#[tokio::test]
async fn agent_bot_refuses_non_anthropic_connection() {
    let dir = temp_dir("agent_provider");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-08T09:00:00+08:00";

    db.save_settings(
        &AppSettings {
            model_connections: vec![conn(
                "conn_ds",
                "openai",
                "https://api.deepseek.com/v1",
                "deepseek-chat",
            )],
            default_connection_id: "conn_ds".into(),
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    let cfg = BotConfig {
        params: json!({ "instruction": "随便查点什么" }),
        ..BotConfig::default()
    };
    db.upsert_bot("agent_ds", "Agent DS", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_ds", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "failed");
    let err = run.error.unwrap_or_default();
    assert!(
        err.contains("Anthropic"),
        "错误文案要指出该换哪种连接: {err}"
    );
    assert!(
        err.contains("openai"),
        "错误文案要指出当前用的是哪种: {err}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 验证原生 Rust 执行路径无需 Python 即可直接启动 CLI 并提取会话。
#[cfg(unix)]
#[tokio::test]
async fn native_agent_bot_runs_cli_directly_without_python() {
    use faro_core::config::ResolvedAgentRuntime;
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("native_agent_bot");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T10:00:00+08:00";

    let stub = dir.join("claude");
    std::fs::write(
        &stub,
        r#"#!/bin/sh
printf '%s\n' '{"type":"system","subtype":"init","session_id":"s-native-1","model":"sonnet"}'
printf '%s\n' '{"type":"result","session_id":"s-native-1","result":"native ok"}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cfg = BotConfig {
        agent_runtime: Some(ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: stub.to_string_lossy().into_owned(),
            model: "sonnet".into(),
            env: Default::default(),
        }),
        params: json!({ "instruction": "跑一次原生 CLI", "timeout_seconds": 1 }),
        ..BotConfig::default()
    };
    db.upsert_bot(
        "native_bot",
        "Native Bot",
        "",
        "agent_task",
        true,
        &cfg,
        now,
    )
    .unwrap();
    let run = run_bot(&db, &paths, "native_bot", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "ok", "{:?}", run.error);
    let report = &run.output.payload["observations"][0]["payload"];
    assert_eq!(report["text"], "native ok");
    let sess = faro_core::agent_cli::extract_run_session(&run).unwrap();
    assert_eq!(sess.session_id, "s-native-1");

    std::fs::write(&stub, "#!/bin/sh\nprintf 'test error\n' >&2\nexit 23\n").unwrap();
    let failed = run_bot(&db, &paths, "native_bot", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(failed.status, "failed");
    assert!(failed.error.unwrap().contains("test error"));
    assert_eq!(
        db.get_bot_run("native_bot", failed.id)
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );

    std::fs::write(&stub, "#!/bin/sh\n/bin/sleep 10\n").unwrap();
    let timed_out = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        run_bot(&db, &paths, "native_bot", &BotRunOptions::default()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(timed_out.status, "failed");
    assert!(timed_out.error.unwrap().contains("超时"));
    let _ = std::fs::remove_dir_all(dir);
}

// ---- Agent 运行时（本机 CLI + 模型）------------------------------------------

fn agent_runtime(id: &str, cli: &str, model: &str) -> faro_core::config::AgentRuntime {
    faro_core::config::AgentRuntime {
        id: id.into(),
        name: format!("{cli} · {model}"),
        cli_id: cli.into(),
        command: format!("/usr/local/bin/{cli}"),
        model: model.into(),
        env: Default::default(),
    }
}

#[test]
fn agent_runtime_resolves_bot_then_default_then_first() {
    let dir = temp_dir("agent_runtime_resolve");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";

    let settings = AppSettings {
        agent_runtimes: vec![
            agent_runtime("rt_claude", "claude", "opus"),
            agent_runtime("rt_codex", "codex", "gpt-5"),
        ],
        default_agent_runtime_id: "rt_codex".into(),
        ..AppSettings::default()
    };

    // 没指定就跟随系统默认。
    let bot = db
        .upsert_bot(
            "a1",
            "A1",
            "",
            "agent_task",
            true,
            &BotConfig::default(),
            now,
        )
        .unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &bot);
    let rt = eff.agent_runtime.expect("应当解析出运行时");
    assert_eq!(rt.cli_id, "codex");
    assert_eq!(rt.model, "gpt-5");
    assert_eq!(rt.command, "/usr/local/bin/codex");

    // Bot 自己选的优先。
    let pinned = db
        .upsert_bot(
            "a2",
            "A2",
            "",
            "agent_task",
            true,
            &BotConfig {
                agent_runtime_id: "rt_claude".into(),
                ..BotConfig::default()
            },
            now,
        )
        .unwrap();
    let eff = faro_core::bots::effective_settings_for_bot(&settings, &pinned);
    assert_eq!(eff.agent_runtime.unwrap().model, "opus");

    // 一条都没配：None，调用方据此提示"去配一个"，而不是拿空命令去 spawn。
    let eff = faro_core::bots::effective_settings_for_bot(&AppSettings::default(), &bot);
    assert!(eff.agent_runtime.is_none());

    let _ = std::fs::remove_dir_all(dir);
}

/// 选中的 CLI 和模型必须原样出现在桥接收到的 JSON 里。
#[tokio::test]
async fn agent_bridge_receives_selected_cli_and_model() {
    let dir = temp_dir("agent_runtime_wire");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";

    let bridge = dir.join("stub-bridge.sh");
    std::fs::write(
        &bridge,
        r#"request=$(cat)
case "$request" in *'"cli_id":"claude"'*) ;; *) exit 2 ;; esac
case "$request" in *'"model":"opus"'*) ;; *) exit 3 ;; esac
case "$request" in *'/usr/local/bin/claude'*) ;; *) exit 4 ;; esac
printf '%s\n' '{"type":"text","text":"ok"}'
"#,
    )
    .unwrap();

    db.save_settings(
        &AppSettings {
            agent_runtimes: vec![agent_runtime("rt_codex", "codex", "other-model")],
            default_agent_runtime_id: "rt_codex".into(),
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    let cfg = BotConfig {
        agent_runtime: Some(faro_core::config::ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: "/usr/local/bin/claude".into(),
            model: "opus".into(),
            env: Default::default(),
        }),
        params: json!({
            "instruction": "查点东西",
            "bridge_command": "/bin/sh",
            "bridge_script": bridge,
        }),
        ..BotConfig::default()
    };
    db.upsert_bot("agent_rt", "Agent RT", "", "agent_task", true, &cfg, now)
        .unwrap();
    let run = run_bot(&db, &paths, "agent_rt", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(
        run.status, "ok",
        "stub 退出码说明请求里缺了字段: {:?}",
        run.error
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[tokio::test]
async fn scheduled_script_keeps_failed_exit_and_saved_logs() {
    use faro_core::models::{BotSpec, SourceSpec};
    use faro_core::{run_schedule_now, SchedulerController};

    let dir = temp_dir("script_bot_schedule");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "script".into(),
            adapter: "cli".into(),
            enabled: true,
            params: json!({
                "script_command": "/bin/sh",
                "script_args": ["-c", "printf 'checking backup\n'; printf 'backup index missing\n' >&2; exit 23"],
            }),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "backup",
        "备份检查",
        "",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();
    db.upsert_schedule(
        "backup_daily",
        "备份检查",
        true,
        9,
        0,
        &[1, 2, 3, 4, 5, 6, 7],
        &["backup".into()],
        now,
    )
    .unwrap();
    let controller = SchedulerController::default();
    let runs = run_schedule_now(&db, &paths, &controller, "backup_daily", "schedule", None)
        .await
        .unwrap();
    let run = &runs[0];
    assert_eq!(run.status, "failed");
    assert_eq!(run.trigger_type, "schedule");
    let stored = db.get_bot_run("backup", run.id).unwrap().unwrap();
    let payload = &stored.output.payload["observations"][0]["payload"];
    assert_eq!(payload["exit_code"], 23);
    assert_eq!(payload["stdout"], "checking backup\n");
    assert_eq!(payload["stderr"], "backup index missing\n");
    assert!(db.get_bot_run("other", run.id).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[tokio::test]
async fn two_agent_bots_use_their_own_cli_models() {
    use faro_core::config::ResolvedAgentRuntime;
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("brief_cli_models");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";
    let stub = r#"#!/bin/sh
if [ "$1" = mcp ]; then
    printf '[]'
    exit 0
fi
for arg in "$@"; do
    case "$arg" in
        --model=*) printf '%s:%s' "${0##*/}" "${arg#--model=}"; exit 0 ;;
    esac
done
exit 2
"#;
    for (bot, cli, model) in [
        ("morning", "claude", "sonnet"),
        ("evening", "codex", "gpt-test"),
    ] {
        let command = dir.join(cli);
        std::fs::write(&command, stub).unwrap();
        std::fs::set_permissions(&command, std::fs::Permissions::from_mode(0o755)).unwrap();
        let config = BotConfig {
            params: json!({ "instruction": "生成简报" }),
            agent_runtime: Some(ResolvedAgentRuntime {
                cli_id: cli.into(),
                command: command.to_string_lossy().into_owned(),
                model: model.into(),
                env: Default::default(),
            }),
            inherit_agent_runtime: false,
            ..BotConfig::default()
        };
        db.upsert_bot(bot, bot, "", "agent_task", true, &config, now)
            .unwrap();
    }

    for (bot, expected) in [("morning", "claude:sonnet"), ("evening", "codex:gpt-test")] {
        let run = run_bot(&db, &paths, bot, &BotRunOptions::default())
            .await
            .unwrap();
        assert_eq!(run.status, "ok", "{:?}", run.error);
        let text = run.output.payload["observations"][0]["payload"]["text"]
            .as_str()
            .unwrap_or("");
        assert!(text.contains(expected), "{text}");
    }
    assert!(db.get_settings().unwrap().agent_runtimes.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// 选了还没接通的 CLI 要当场说清楚，而不是起一个必然失败的子进程。
#[tokio::test]
async fn unsupported_cli_fails_with_actionable_message() {
    let dir = temp_dir("agent_runtime_unsupported");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-09T09:00:00+08:00";
    db.save_settings(
        &AppSettings {
            agent_runtimes: vec![agent_runtime("rt_unknown", "unknown_cli", "m1")],
            default_agent_runtime_id: "rt_unknown".into(),
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();
    let cfg = BotConfig {
        params: json!({ "instruction": "查点东西" }),
        ..BotConfig::default()
    };
    db.upsert_bot(
        "agent_unknown",
        "Agent Unknown",
        "",
        "agent_task",
        true,
        &cfg,
        now,
    )
    .unwrap();

    let bot = db.get_bot("agent_unknown").unwrap().unwrap();
    let settings = faro_core::bots::effective_settings_for_bot(&db.get_settings().unwrap(), &bot);
    assert_eq!(settings.agent_runtime.unwrap().cli_id, "unknown_cli");

    let run = run_bot(&db, &paths, "agent_unknown", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(run.status, "failed");
    let err = run.error.unwrap_or_default();
    assert!(err.contains("unknown_cli"), "错误要指出是哪个运行时: {err}");
    assert!(err.contains("尚未接入后台执行"), "错误要说明原因: {err}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn validate_chain_trigger_rejects_self_links_cycles_and_deep_chains() {
    let dir = temp_dir("chain_validation");
    let db = Database::open(dir.join("test.db")).unwrap();
    let now = "2026-12-11T10:00:00+08:00";

    db.upsert_bot("a", "Bot A", "", "custom", true, &BotConfig::default(), now)
        .unwrap();
    db.upsert_bot(
        "b",
        "Bot B",
        "",
        "custom",
        true,
        &BotConfig {
            chain_trigger: Some(faro_core::ChainTrigger {
                enabled: true,
                upstream_bot_id: "a".into(),
                when: "on_attention".into(),
            }),
            ..BotConfig::default()
        },
        now,
    )
    .unwrap();

    assert!(faro_core::validate_chain_trigger(
        &db,
        "a",
        &faro_core::ChainTrigger {
            enabled: true,
            upstream_bot_id: "a".into(),
            when: "always".into(),
        }
    )
    .is_err());

    assert!(faro_core::validate_chain_trigger(
        &db,
        "a",
        &faro_core::ChainTrigger {
            enabled: true,
            upstream_bot_id: "b".into(),
            when: "on_attention".into(),
        }
    )
    .is_err());

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn trigger_downstream_chains_executes_and_persists_provenance() {
    let dir = temp_dir("chain_exec");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T10:00:00+08:00";

    let up_spec = faro_core::BotSpec {
        sources: vec![faro_core::SourceSpec {
            id: "s1".into(),
            adapter: "test".into(),
            target: "up".into(),
            enabled: true,
            every_seconds: 60,
            window_seconds: 300,
            auth_ref: String::new(),
            params: json!({
                "samples": [{ "subject": "api/health", "failed": 1.0 }]
            }),
        }],
        judge: faro_core::JudgeSpec {
            predicates: vec![faro_core::Predicate {
                metric: "failed".into(),
                op: faro_core::CompareOp::Gt,
                value: 0.0,
                severity: faro_core::Severity::High,
                require_windows: 1,
                title_template: "服务异常".into(),
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    db.upsert_bot_with_spec(
        "up",
        "上游哨兵",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&up_spec),
        now,
    )
    .unwrap();

    let down_cfg = BotConfig {
        chain_trigger: Some(faro_core::ChainTrigger {
            enabled: true,
            upstream_bot_id: "up".into(),
            when: "on_attention".into(),
        }),
        ..BotConfig::default()
    };
    let down_spec = faro_core::BotSpec {
        sources: vec![faro_core::SourceSpec {
            id: "s_down".into(),
            adapter: "test".into(),
            target: "down".into(),
            enabled: true,
            every_seconds: 60,
            window_seconds: 300,
            auth_ref: String::new(),
            params: json!({ "observations": [{ "subject": "triage", "kind": "check", "payload": { "ok": 1 } }] }),
        }],
        ..Default::default()
    };
    db.upsert_bot_with_spec(
        "down",
        "下游排查",
        "",
        "custom",
        true,
        &down_cfg,
        Some(&down_spec),
        now,
    )
    .unwrap();

    // Test on_attention skips when upstream has 0 findings & status ok
    let mut clean_run = run_bot(&db, &paths, "down", &BotRunOptions::default())
        .await
        .unwrap();
    clean_run.focus_count = 0;
    clean_run.secondary_count = 0;
    clean_run.status = "ok".into();
    let (should, _) = faro_core::should_trigger_downstream("on_attention", &clean_run);
    assert!(!should);

    // Run upstream and fire chain
    let up_run = run_bot(&db, &paths, "up", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(up_run.focus_count, 1);
    let up_bot = db.get_bot("up").unwrap().unwrap();
    db.update_bot_run_chain_meta(up_run.id, None, None, Some(up_run.id), 0)
        .unwrap();

    let ctrl = faro_core::SchedulerController::new();
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let events_ref = events.clone();
    let cb = faro_core::ChainCallback::new(move |ev| {
        events_ref.lock().unwrap().push(ev.kind);
    });

    let produced = faro_core::trigger_downstream_chains(
        &paths,
        &ctrl,
        up_bot,
        up_run.clone(),
        up_run.id,
        0,
        None,
        Some(cb),
    )
    .await;

    assert_eq!(produced.len(), 1);
    let child_run = &produced[0];
    assert_eq!(child_run.bot_id, "down");
    assert_eq!(child_run.trigger_type, "chain");
    assert_eq!(child_run.parent_run_id, Some(up_run.id));
    assert_eq!(child_run.parent_bot_id.as_deref(), Some("up"));
    assert_eq!(child_run.root_run_id, Some(up_run.id));
    assert_eq!(child_run.chain_depth, 1);

    let saved = db.get_bot_run("down", child_run.id).unwrap().unwrap();
    assert_eq!(saved.parent_run_id, Some(up_run.id));
    assert_eq!(saved.chain_depth, 1);

    let kinds = events.lock().unwrap().clone();
    assert!(kinds.contains(&"handoff_start".to_string()));
    assert!(kinds.contains(&"bot_started".to_string()));
    assert!(kinds.contains(&"bot_finished".to_string()));
    assert!(kinds.contains(&"chain_completed".to_string()));

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn scheduled_occurrence_retries_busy_targets_without_repeating_completed_work() {
    use faro_core::{run_schedule_now, SchedulerController};

    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let started = "2025-01-01T00:00:00+08:00";
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "test".into(),
            adapter: "test".into(),
            ..SourceSpec::default()
        }],
        ..BotSpec::default()
    };
    for id in ["ready", "busy"] {
        db.upsert_bot_with_spec(
            id,
            id,
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            started,
        )
        .unwrap();
    }
    db.upsert_schedule(
        "both",
        "Both",
        true,
        0,
        0,
        &[],
        &["ready".into(), "busy".into()],
        started,
    )
    .unwrap();
    let desktop = SchedulerController::new();
    let daemon = SchedulerController::new();
    assert!(desktop.try_acquire_bot("busy"));

    let first = run_schedule_now(&db, &paths, &desktop, "both", "schedule", None)
        .await
        .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].bot_id, "ready");
    assert!(db
        .get_schedule("both")
        .unwrap()
        .unwrap()
        .last_run_date
        .is_none());

    desktop.release_bot("busy");
    let (second, competing) = tokio::join!(
        run_schedule_now(&db, &paths, &desktop, "both", "schedule", None),
        run_schedule_now(&db, &paths, &daemon, "both", "schedule", None),
    );
    let new_runs: Vec<_> = second
        .unwrap()
        .into_iter()
        .chain(competing.unwrap())
        .collect();
    assert_eq!(new_runs.len(), 1);
    assert_eq!(new_runs[0].bot_id, "busy");
    for id in ["ready", "busy"] {
        assert_eq!(db.list_bot_runs(id, 10).unwrap().len(), 1);
    }
    assert_eq!(
        db.get_schedule("both")
            .unwrap()
            .unwrap()
            .last_status
            .as_deref(),
        Some("ok")
    );
}

#[tokio::test]
async fn cli_script_faro_metric_triggers_custom_predicate() {
    let dir = temp_dir("faro_metric");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T15:30:00+08:00";

    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "script".into(),
            adapter: "cli".into(),
            target: String::new(),
            enabled: true,
            every_seconds: 300,
            window_seconds: 3600,
            auth_ref: String::new(),
            params: json!({
                "script_command": "/bin/sh",
                "script_args": ["-c", "printf 'ok\\nFARO_METRIC disk_pct=92\\n'"],
            }),
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "disk_pct".into(),
                op: CompareOp::Gt,
                value: 85.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "磁盘使用率过高".into(),
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "disk_metric_bot",
        "Disk Metric Bot",
        "",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();

    let run = run_bot(&db, &paths, "disk_metric_bot", &BotRunOptions::default())
        .await
        .unwrap();
    let obs_payload = &run.output.payload["observations"][0]["payload"];
    assert_eq!(obs_payload["disk_pct"], 92.0);
    assert_eq!(obs_payload["custom_metrics"], json!(["disk_pct"]));
    let findings = run.output.payload["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["severity"], "high");
    assert_eq!(findings[0]["title"], "磁盘使用率过高");

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn cli_script_faro_metric_survives_stdout_truncation() {
    let dir = temp_dir("faro_metric_truncated");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T15:35:00+08:00";

    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "script".into(),
            adapter: "cli".into(),
            target: String::new(),
            enabled: true,
            every_seconds: 300,
            window_seconds: 3600,
            auth_ref: String::new(),
            params: json!({
                "script_command": "/bin/sh",
                "script_args": ["-c", "head -c 25000 /dev/zero | tr '\\0' 'x'; printf '\\nFARO_METRIC disk_pct=94\\n'"],
                "max_output_chars": 2000,
            }),
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "disk_pct".into(),
                op: CompareOp::Gt,
                value: 85.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "磁盘使用率过高".into(),
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "disk_metric_truncated",
        "Disk Metric Truncated",
        "",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();

    let run = run_bot(
        &db,
        &paths,
        "disk_metric_truncated",
        &BotRunOptions::default(),
    )
    .await
    .unwrap();
    let obs_payload = &run.output.payload["observations"][0]["payload"];
    assert_eq!(obs_payload["truncated"], true);
    assert_eq!(obs_payload["disk_pct"], 94.0);
    assert_eq!(obs_payload["custom_metrics"], json!(["disk_pct"]));
    let findings = run.output.payload["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["severity"], "high");

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn delivery_targets_support_multiple_targets_per_channel_and_independent_dedupe() {
    use faro_core::config::DeliveryTarget;
    use faro_core::models::RouteSpec;

    let dir = temp_dir("delivery_targets");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-11T17:00:00+08:00";

    let (url1, srv1) = http_fixture(vec![("200 OK", "{}")]).await;
    let (url2, srv2) = http_fixture(vec![("200 OK", "{}")]).await;

    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            delivery_targets: vec![
                DeliveryTarget {
                    id: "dt_feishu_sec".into(),
                    name: "安全告警群".into(),
                    channel: "feishu".into(),
                    url: url1,
                    app_id: String::new(), app_secret: String::new(), target_kind: String::new(), target: String::new(),
                    enabled: true,
                },
                DeliveryTarget {
                    id: "dt_feishu_ops".into(),
                    name: "运维值班群".into(),
                    channel: "feishu".into(),
                    url: url2,
                    app_id: String::new(), app_secret: String::new(), target_kind: String::new(), target: String::new(),
                    enabled: true,
                },
                DeliveryTarget {
                    id: "dt_feishu_paused".into(),
                    name: "已暂停飞书群".into(),
                    channel: "feishu".into(),
                    url: "http://127.0.0.1:9/never".into(),
                    app_id: String::new(), app_secret: String::new(), target_kind: String::new(), target: String::new(),
                    enabled: false,
                },
            ],
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    let config = BotConfig {
        notify_enabled: false,
        ..BotConfig::default()
    };
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "fixture".into(),
            adapter: "test".into(),
            params: json!({"samples":[{"subject": "svc-api", "urgent": 1, "content": "v1"}]}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "urgent".into(),
                severity: Severity::Critical,
                title_template: "关键告警".into(),
                require_windows: 1,
                ..Predicate::default()
            }],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::High,
            channels: vec![
                "dt_feishu_sec".into(),
                "dt_feishu_ops".into(),
                "dt_feishu_paused".into(),
            ],
            ..RouteSpec::default()
        }],
    };
    db.upsert_bot_with_spec(
        "multi_target",
        "Multi Target",
        "",
        "custom",
        true,
        &config,
        Some(&spec),
        now,
    )
    .unwrap();

    let opts = BotRunOptions {
        date: Some("2026-12-11".into()),
        ..BotRunOptions::default()
    };
    let first = run_bot(&db, &paths, "multi_target", &opts).await.unwrap();
    let status_of = |id: &str| {
        first
            .deliveries
            .iter()
            .find(|d| d.channel_id == id)
            .map(|d| d.status.as_str())
    };
    assert_eq!(status_of("dt_feishu_sec"), Some("sent"));
    assert_eq!(status_of("dt_feishu_ops"), Some("sent"));
    assert_eq!(status_of("dt_feishu_paused"), Some("disabled"));

    // 第二次内容完全一致，已发送的两个目标走指纹去重跳过，暂停的目标仍为 disabled（不会误发）
    let second = run_bot(&db, &paths, "multi_target", &opts).await.unwrap();
    assert!(!second.deliveries.iter().any(|d| d.status == "sent"));
    assert_eq!(second.deliveries.len(), 1);
    assert_eq!(second.deliveries[0].channel_id, "dt_feishu_paused");
    assert_eq!(second.deliveries[0].status, "disabled");

    srv1.abort();
    srv2.abort();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn inbox_does_not_lose_old_failures_or_starred_records() {
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    ensure_initialized(&db, &paths).unwrap();
    add_sample_bot_fixture(&db);
    let bot = "sample_bot";
    for i in 0..37 {
        let output = BotRunOutput {
            kind: "observation".into(),
            title: "report".into(),
            summary: "summary".into(),
            item_count: 0,
            markdown: format!("报告第{i}次"),
            payload: json!({"observations":[{"payload":{"stderr": format!("disk-{i} failure")}}]}),
        };
        db.save_bot_run(
            bot,
            None,
            "manual",
            "a",
            "b",
            if i == 0 { "failed" } else { "ok" },
            "",
            "",
            "",
            0,
            0,
            false,
            &output,
            &[],
            None,
        )
        .unwrap();
    }
    assert_eq!(db.run_index("").unwrap().len(), 37);
    let hits = db.run_index("DISK-0 failure").unwrap();
    assert_eq!(hits.len(), 1);
    assert!(!hits[0].read);
    assert_eq!(hits[0].status, "failed");
    let id = hits[0].id;
    assert!(db.mark_run("wrong", id, None, Some(true)).is_err());
    assert!(db.get_bot_run("wrong", id).unwrap().is_none());
    db.mark_run(bot, id, Some(true), Some(true)).unwrap();
    db.prune_bot_runs(bot, 1).unwrap();
    let reopened = Database::open(&paths.db_path).unwrap();
    let found = reopened.run_index("报告第0次").unwrap();
    assert!(found[0].starred);
    assert!(found[0].read);
    assert_eq!(reopened.run_index("").unwrap().len(), 2);
    reopened.delete_bot_run(bot, id).unwrap();
    assert!(reopened.get_bot_run(bot, id).unwrap().is_none());
}

#[test]
fn extended_schedule_keys_allow_multiple_runs_and_coalesce_after_sleep() {
    use faro_core::scheduler::is_schedule_record_due_with_catchup as due;
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let start = "2026-12-01T09:00:35+08:00";
    let ids = ["backup".to_string()];
    let t = |h, m| {
        beijing_tz()
            .with_ymd_and_hms(2026, 12, 1, h, m, 15)
            .unwrap()
    };
    for rule in ["interval:15", "cron:*/15 * * * *"] {
        db.upsert_recurring_schedule("sched", "Demo", true, 9, 0, &[], &ids, start, rule)
            .unwrap();
        let mut s = db.get_schedule("sched").unwrap().unwrap();
        assert_eq!(s.recurrence, rule);
        assert_eq!(due(t(9, 1), &s, 6), None);
        assert_eq!(due(t(9, 15), &s, 0).as_deref(), Some("2026-12-01T09:15"));
        s.last_run_date = due(t(9, 15), &s, 0);
        assert_eq!(due(t(9, 16), &s, 6), None);
        assert_eq!(due(t(10, 7), &s, 6).as_deref(), Some("2026-12-01T10:00"));
        assert_eq!(due(t(10, 7), &s, 0), None);
    }
    let once = db
        .upsert_recurring_schedule(
            "sched",
            "once",
            true,
            9,
            0,
            &[],
            &ids,
            start,
            "once:2026-12-01T10:00",
        )
        .unwrap();
    assert_eq!(due(t(10, 1), &once, 1).as_deref(), Some("2026-12-01T10:00"));
    assert!(next_schedule_run_for_record(t(10, 1), &once).is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn script_environment_retry_and_cancel() {
    use faro_core::models::{BotSpec, SourceSpec};
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let mut cfg = BotConfig::default();
    let wd = dir.path().join("work");
    std::fs::create_dir(&wd).unwrap();
    cfg.execution.cwd = wd.display().to_string();
    cfg.execution.output_dir = dir.path().join("exports").display().to_string();
    cfg.execution
        .env
        .insert("EXAMPLE_VAR".into(), "Faro".into());
    cfg.execution.timeout = 3;
    cfg.execution.retries = 1;
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "script".into(),
            adapter: "cli".into(),
            enabled: true,
            params: json!({"script_command":"/bin/sh","script_args":["-c","echo 1 >> count; test -f ready || { touch ready; exit 2; }; echo $EXAMPLE_VAR; test -d \"$FARO_OUTPUT_DIR\""]}),
            ..Default::default()
        }],
        ..Default::default()
    };
    let now = "2026-12-01T00:00:00+08:00";
    db.upsert_bot_with_spec("ex", "Demo", "", "cli_task", true, &cfg, Some(&spec), now)
        .unwrap();
    let r = run_bot(&db, &paths, "ex", &BotRunOptions::default())
        .await
        .unwrap();
    assert_eq!(r.status, "ok");
    assert_eq!(
        r.output.payload["observations"][0]["payload"]["stdout"],
        "Faro\n"
    );
    assert_eq!(
        r.output.payload["observations"][0]["payload"]["attempts"],
        2
    );
    assert!(std::path::Path::new(r.output.payload["exported"].as_str().unwrap()).is_file());
    assert_eq!(db.list_bot_runs("ex", 10).unwrap().len(), 1);
    std::fs::remove_file(wd.join("ready")).unwrap();
    let token = faro_core::scheduler::CancelToken::new();
    let stop = token.clone();
    let marker = wd.join("ready");
    tokio::spawn(async move {
        for _ in 0..100 {
            if marker.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        stop.cancel();
    });
    let result = run_bot(
        &db,
        &paths,
        "ex",
        &BotRunOptions {
            cancel: Some(token),
            ..Default::default()
        },
    )
    .await;
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(wd.join("count"))
            .unwrap()
            .lines()
            .count(),
        3
    );
}

#[cfg(unix)]
#[tokio::test]
async fn one_shot_schedule_is_disabled_after_its_single_execution() {
    use faro_core::config::beijing_now;
    use faro_core::models::{BotSpec, SourceSpec};
    use faro_core::{run_schedule_now, SchedulerController};
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let now = beijing_now();
    let earlier = format_beijing_sec(now - chrono::Duration::minutes(3));
    let slot = (now - chrono::Duration::minutes(1))
        .format("%Y-%m-%dT%H:%M")
        .to_string();
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "s".into(),
            adapter: "cli".into(),
            enabled: true,
            params: json!({"script_command":"/usr/bin/printf","script_args":["once"]}),
            ..Default::default()
        }],
        ..Default::default()
    };
    db.upsert_bot_with_spec(
        "once",
        "Once",
        "",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&spec),
        &earlier,
    )
    .unwrap();
    db.upsert_recurring_schedule(
        "just_once",
        "Once",
        true,
        9,
        0,
        &[],
        &["once".into()],
        &earlier,
        &format!("once:{slot}"),
    )
    .unwrap();
    let ctrl = SchedulerController::default();
    for n in [1, 0] {
        let runs = run_schedule_now(
            &db,
            &paths,
            &ctrl,
            "just_once",
            "schedule",
            Some(slot.clone()),
        )
        .await
        .unwrap();
        assert_eq!(runs.len(), n);
    }
    assert!(!db.get_schedule("just_once").unwrap().unwrap().enabled);
}

#[tokio::test]
async fn unified_notification_templates_deliver_cards_and_rich_markdown() {
    use faro_core::config::DeliveryTarget;
    use faro_core::models::{BotSpec, JudgeSpec, Predicate, RouteSpec, Severity, SourceSpec};

    let dir = temp_dir("unified_notifications");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-16T11:20:00+08:00";

    // Target HTTP probe endpoint returning 503 so http_probe records rich error context + URL.
    let (probe_url, probe_srv) = http_fixture(vec![("503 Service Unavailable", "down")]).await;
    let (feishu_url, feishu_srv) = http_fixture(vec![("200 OK", r#"{"code":0}"#)]).await;
    let (ding_url, ding_srv) = http_fixture(vec![("200 OK", r#"{"errcode":0}"#)]).await;
    let (wecom_url, wecom_srv) = http_fixture(vec![("200 OK", r#"{"errcode":0}"#)]).await;
    let (generic_url, generic_srv) = http_fixture(vec![("200 OK", "{}")]).await;

    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            delivery_targets: vec![
                DeliveryTarget {
                    id: "dt_feishu".into(),
                    name: "飞书告警群".into(),
                    channel: "feishu".into(),
                    url: feishu_url,
                    app_id: String::new(),
                    app_secret: String::new(),
                    target_kind: String::new(),
                    target: String::new(),
                    enabled: true,
                },
                DeliveryTarget {
                    id: "dt_ding".into(),
                    name: "钉钉告警群".into(),
                    channel: "dingtalk".into(),
                    url: ding_url,
                    app_id: String::new(),
                    app_secret: String::new(),
                    target_kind: String::new(),
                    target: String::new(),
                    enabled: true,
                },
                DeliveryTarget {
                    id: "dt_wecom".into(),
                    name: "企微告警群".into(),
                    channel: "wecom".into(),
                    url: wecom_url,
                    app_id: String::new(),
                    app_secret: String::new(),
                    target_kind: String::new(),
                    target: String::new(),
                    enabled: true,
                },
                DeliveryTarget {
                    id: "dt_generic".into(),
                    name: "通用回调".into(),
                    channel: "generic".into(),
                    url: generic_url,
                    app_id: String::new(),
                    app_secret: String::new(),
                    target_kind: String::new(),
                    target: String::new(),
                    enabled: true,
                },
                DeliveryTarget {
                    id: "dt_tuitui".into(),
                    name: "推推机器人".into(),
                    channel: "tuitui".into(),
                    url: String::new(),
                    app_id: "app_1".into(),
                    app_secret: "sec_1".into(),
                    target_kind: "group".into(),
                    target: "grp_ops".into(),
                    enabled: true,
                },
            ],
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "probe".into(),
            adapter: "http-probe".into(),
            target: probe_url.clone(),
            params: json!({ "name": "核心 API", "expect_status": 200 }),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "failed".into(),
                op: faro_core::models::CompareOp::Gt,
                value: 0.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "接口不可用".into(),
            }],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::High,
            channels: vec![
                "file".into(),
                "dt_feishu".into(),
                "dt_ding".into(),
                "dt_wecom".into(),
                "dt_generic".into(),
            ],
            ..RouteSpec::default()
        }],
    };

    db.upsert_bot_with_spec(
        "site_watch",
        "官网可用性巡检",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&spec),
        now,
    )
    .unwrap();

    let opts = BotRunOptions {
        date: Some("2026-12-16".into()),
        ..BotRunOptions::default()
    };
    let run = run_bot(&db, &paths, "site_watch", &opts).await.unwrap();
    for ch in ["file", "dt_feishu", "dt_ding", "dt_wecom", "dt_generic"] {
        assert_eq!(
            run.deliveries
                .iter()
                .find(|d| d.channel_id == ch)
                .map(|d| d.status.as_str()),
            Some("sent"),
            "channel {ch} failed: {:?}",
            run.deliveries
        );
    }

    let _ = probe_srv.await.unwrap();
    let feishu_body: serde_json::Value =
        serde_json::from_str(&feishu_srv.await.unwrap()[0]).unwrap();
    assert_eq!(feishu_body["msg_type"], "interactive");
    assert_eq!(feishu_body["card"]["schema"], "2.0");
    assert_eq!(feishu_body["card"]["header"]["template"], "orange");
    assert!(feishu_body["card"]["body"]["elements"].is_array());
    let feishu_str = feishu_body.to_string();
    assert!(feishu_str.contains("核心 API"));
    assert!(feishu_str.contains("状态码 503"));
    assert!(feishu_str.contains(&probe_url));

    let ding_body: serde_json::Value = serde_json::from_str(&ding_srv.await.unwrap()[0]).unwrap();
    assert_eq!(ding_body["msgtype"], "actionCard");
    assert_eq!(ding_body["actionCard"]["btns"][0]["actionURL"], probe_url);
    assert!(ding_body["actionCard"]["text"]
        .as_str()
        .unwrap()
        .contains("核心 API"));

    let wecom_body: serde_json::Value =
        serde_json::from_str(&wecom_srv.await.unwrap()[0]).unwrap();
    assert_eq!(wecom_body["msgtype"], "markdown");
    let wecom_md = wecom_body["markdown"]["content"].as_str().unwrap();
    assert!(wecom_md.contains("<font color=\"warning\">[高危]</font>"));
    assert!(wecom_md.contains("核心 API"));
    assert!(wecom_md.contains("状态码 503"));

    let generic_body: serde_json::Value =
        serde_json::from_str(&generic_srv.await.unwrap()[0]).unwrap();
    assert_eq!(generic_body["title"], "官网可用性巡检");
    assert_eq!(generic_body["severity"], "high");
    assert_eq!(generic_body["item_count"], 1);
    assert!(generic_body["items"][0]["summary"]
        .as_str()
        .unwrap()
        .contains("核心 API"));

    let saved_file = std::fs::read_to_string(paths.reports_dir.join("site_watch/2026-12-16.md"))
        .unwrap();
    assert!(saved_file.contains("核心 API"));
    assert!(saved_file.contains("状态码 503"));

    // Verify tuitui dry_run produces interactive card JSON preview without network call.
    let tuitui_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "t".into(),
            adapter: "test".into(),
            params: json!({
                "samples": [{ "subject": "svc-1", "urgent": 1, "summary": "连接超时" }]
            }),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "urgent".into(),
                op: faro_core::models::CompareOp::Gt,
                value: 0.0,
                severity: Severity::Critical,
                require_windows: 1,
                title_template: "服务异常".into(),
            }],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::High,
            channels: vec!["dt_tuitui".into()],
            ..RouteSpec::default()
        }],
    };
    db.upsert_bot_with_spec(
        "tuitui_preview",
        "推推卡片预览",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&tuitui_spec),
        now,
    )
    .unwrap();
    let preview_run = run_bot(
        &db,
        &paths,
        "tuitui_preview",
        &BotRunOptions {
            date: Some("2026-12-16".into()),
            dry_run: true,
            ..BotRunOptions::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(preview_run.deliveries.len(), 1);
    assert_eq!(preview_run.deliveries[0].channel_id, "dt_tuitui");
    assert_eq!(preview_run.deliveries[0].status, "preview");
    assert!(preview_run.deliveries[0].detail.contains("\"head\""));
    assert!(preview_run.deliveries[0].detail.contains("#D93025"));

    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[tokio::test]
async fn always_mode_delivers_normal_cli_and_agent_reports_and_respects_day_dedupe_and_quiet() {
    use faro_core::config::{DeliveryTarget, ResolvedAgentRuntime};
    use faro_core::models::{BotSpec, JudgeSpec, Predicate, RouteSpec, Severity, SourceSpec};
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("always_delivery_mode");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now = "2026-12-16T09:00:00+08:00";

    // Expect 2 sends from the CLI "every run" route and 1 from the "day" deduped route + 1 from the Agent run.
    let (feishu_url, feishu_srv) = http_fixture(vec![
        ("200 OK", r#"{"code":0}"#),
        ("200 OK", r#"{"code":0}"#),
        ("200 OK", r#"{"code":0}"#),
        ("200 OK", r#"{"code":0}"#),
    ])
    .await;

    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            delivery_targets: vec![DeliveryTarget {
                id: "dt_feishu".into(),
                name: "值班飞书群".into(),
                channel: "feishu".into(),
                url: feishu_url,
                app_id: String::new(),
                app_secret: String::new(),
                target_kind: String::new(),
                target: String::new(),
                enabled: true,
            }],
            ..AppSettings::default()
        },
        now,
    )
    .unwrap();

    // 1) Normal CLI disk check with threshold > 85 (not triggered at 45%)
    let disk_script = dir.join("disk-check.sh");
    std::fs::write(
        &disk_script,
        "#!/bin/sh\nprintf 'FARO_METRIC disk_pct=45\\n'\nprintf '/dev/disk3s1 45%% used (healthy)\\n'\n",
    )
    .unwrap();
    std::fs::set_permissions(&disk_script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cli_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "cli".into(),
            adapter: "cli".into(),
            params: json!({
                "script_command": disk_script.to_string_lossy(),
                "script_args": []
            }),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "disk_pct".into(),
                op: faro_core::models::CompareOp::Gt,
                value: 85.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "磁盘告警".into(),
            }],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::High,
            channels: vec!["dt_feishu".into()],
            dedupe: "none".into(),
            mode: "always".into(),
            throttle_per_hour: 0,
            cooldown_minutes: 0,
        }],
    };
    db.upsert_bot_with_spec(
        "disk_every",
        "每日磁盘巡检",
        "",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&cli_spec),
        now,
    )
    .unwrap();

    let opts = BotRunOptions {
        date: Some("2026-12-16".into()),
        ..BotRunOptions::default()
    };
    let r1 = run_bot(&db, &paths, "disk_every", &opts).await.unwrap();
    let r2 = run_bot(&db, &paths, "disk_every", &opts).await.unwrap();
    assert_eq!(r1.deliveries[0].status, "sent");
    assert_eq!(r2.deliveries[0].status, "sent");

    // 2) Same CLI disk check with dedupe="day": delivered once on the same day, skipped on 2nd run
    let mut day_spec = cli_spec;
    day_spec.routes[0].dedupe = "day".into();
    db.upsert_bot_with_spec(
        "disk_daily",
        "每日一次磁盘巡检",
        "",
        "cli_task",
        true,
        &BotConfig::default(),
        Some(&day_spec),
        now,
    )
    .unwrap();
    let d1 = run_bot(&db, &paths, "disk_daily", &opts).await.unwrap();
    let d2 = run_bot(&db, &paths, "disk_daily", &opts).await.unwrap();
    assert_eq!(d1.deliveries[0].status, "sent");
    assert!(d2.deliveries.is_empty());

    // 3) Normal Agent report with mode="always" and quiet_when_unchanged=true
    let stub = dir.join("claude");
    std::fs::write(
        &stub,
        r#"#!/bin/sh
printf '%s\n' '{"type":"system","subtype":"init","session_id":"s-1","model":"sonnet"}'
printf '%s\n' '{"type":"result","session_id":"s-1","result":"今日竞品动态正常汇总。\n\n<!-- faro:delta=changed -->\n<!-- faro:memory -->\nbaseline\n<!-- /faro:memory -->"}'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();

    let agent_cfg = BotConfig {
        agent_runtime: Some(ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: stub.to_string_lossy().into_owned(),
            model: "sonnet".into(),
            env: Default::default(),
        }),
        quiet_when_unchanged: true,
        ..BotConfig::default()
    };
    let agent_spec = BotSpec {
        sources: vec![SourceSpec {
            id: "agent".into(),
            adapter: "agent".into(),
            params: json!({ "instruction": "生成日报" }),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec::default(),
        routes: vec![RouteSpec {
            min_severity: Severity::High,
            channels: vec!["dt_feishu".into()],
            dedupe: "none".into(),
            mode: "always".into(),
            throttle_per_hour: 0,
            cooldown_minutes: 0,
        }],
    };
    db.upsert_bot_with_spec(
        "agent_daily",
        "AI 日报助手",
        "",
        "agent_task",
        true,
        &agent_cfg,
        Some(&agent_spec),
        now,
    )
    .unwrap();

    let a1 = run_bot(&db, &paths, "agent_daily", &opts).await.unwrap();
    assert_eq!(a1.deliveries[0].status, "sent");

    // Second run returns unchanged -> quiet_when_unchanged silences delivery
    std::fs::write(
        &stub,
        r#"#!/bin/sh
printf '%s\n' '{"type":"system","subtype":"init","session_id":"s-2","model":"sonnet"}'
printf '%s\n' '{"type":"result","session_id":"s-2","result":"无变化。\n\n<!-- faro:delta=unchanged -->\n<!-- faro:memory -->\nbaseline\n<!-- /faro:memory -->"}'
"#,
    )
    .unwrap();
    let a2 = run_bot(&db, &paths, "agent_daily", &opts).await.unwrap();
    assert_eq!(a2.deliveries[0].status, "skipped_unchanged");

    let bodies = feishu_srv.await.unwrap();
    assert_eq!(bodies.len(), 4);
    for body_raw in &bodies[..3] {
        let v: serde_json::Value = serde_json::from_str(body_raw).unwrap();
        assert_eq!(v["msg_type"], "interactive");
        assert_eq!(v["card"]["schema"], "2.0");
        assert_eq!(v["card"]["header"]["template"], "green");
        assert!(v["card"]["body"]["elements"].is_array());
        let s = v.to_string();
        assert!(s.contains("disk_pct = 45"));
        assert!(s.contains("/dev/disk3s1 45% used (healthy)"));
    }
    let agent_v: serde_json::Value = serde_json::from_str(&bodies[3]).unwrap();
    assert_eq!(agent_v["card"]["schema"], "2.0");
    assert_eq!(agent_v["card"]["header"]["template"], "green");
    assert!(agent_v.to_string().contains("今日竞品动态正常汇总"));

    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn alert_cooldown_suppresses_changing_fingerprints_allows_escalation_and_resumes_after_expiry() {
    use faro_core::models::RouteSpec;

    let dir = temp_dir("alert_cooldown");
    let paths = RuntimePaths::from_data_dir(&dir);
    let db = Database::open(&paths.db_path).unwrap();
    let now_str = "2026-12-22T15:00:00+08:00";

    // Expect 3 actual deliveries:
    // 1) Initial High alert (ccu_drop = 1200)
    // 2) Escalated Critical alert during cooldown (ccu_drop = 2600 -> different finding.id)
    // 3) Repeat High alert after cooldown expires (backdated sent_at)
    let (url, server) = http_fixture(vec![
        ("200 OK", r#"{"code":0}"#),
        ("200 OK", r#"{"code":0}"#),
        ("200 OK", r#"{"code":0}"#),
    ])
    .await;
    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            delivery_targets: vec![faro_core::config::DeliveryTarget {
                id: "dt_alert".into(),
                name: "告警群".into(),
                channel: "generic".into(),
                url,
                enabled: true,
                ..Default::default()
            }],
            ..AppSettings::default()
        },
        now_str,
    )
    .unwrap();

    let make_spec = |drop_val: f64, note: &str| BotSpec {
        sources: vec![SourceSpec {
            id: "ccu".into(),
            adapter: "test".into(),
            params: json!({
                "samples": [{"subject": "online-ccu", "ccu_drop": drop_val, "note": note}]
            }),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![
                Predicate {
                    metric: "ccu_drop".into(),
                    op: CompareOp::Gt,
                    value: 1000.0,
                    severity: Severity::High,
                    require_windows: 1,
                    title_template: "CCU 跌幅超过 1000".into(),
                },
                Predicate {
                    metric: "ccu_drop".into(),
                    op: CompareOp::Gt,
                    value: 2000.0,
                    severity: Severity::Critical,
                    require_windows: 1,
                    title_template: "CCU 跌幅超过 2000（严重）".into(),
                },
            ],
            ..JudgeSpec::default()
        },
        routes: vec![RouteSpec {
            min_severity: Severity::High,
            channels: vec!["dt_alert".into()],
            dedupe: "fingerprint".into(),
            mode: "alerts".into(),
            cooldown_minutes: 30,
            ..RouteSpec::default()
        }],
    };

    let save = |spec: &BotSpec| {
        db.upsert_bot_with_spec(
            "ccu_watch",
            "CCU 监控",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(spec),
            now_str,
        )
        .unwrap();
    };

    let opts = BotRunOptions {
        date: Some("2026-12-22".into()),
        ..BotRunOptions::default()
    };

    // 1) First High alert -> sent
    save(&make_spec(1200.0, "run-1"));
    let r1 = run_bot(&db, &paths, "ccu_watch", &opts).await.unwrap();
    assert_eq!(r1.deliveries.len(), 1);
    assert_eq!(r1.deliveries[0].status, "sent");

    // 2) Second High alert immediately after with DIFFERENT value/note (different fingerprint!)
    //    -> suppressed by 30-min cooldown!
    save(&make_spec(1350.0, "run-2"));
    let r2 = run_bot(&db, &paths, "ccu_watch", &opts).await.unwrap();
    assert_eq!(r2.deliveries.len(), 1);
    assert_eq!(r2.deliveries[0].status, "skipped_cooldown");

    // 3) Escalation to Critical (ccu_drop = 2600): High is still in cooldown,
    //    but Critical has a distinct finding.id -> delivered immediately!
    save(&make_spec(2600.0, "run-3"));
    let r3 = run_bot(&db, &paths, "ccu_watch", &opts).await.unwrap();
    assert_eq!(r3.deliveries.len(), 1);
    assert_eq!(r3.deliveries[0].status, "sent");

    // 4) Simulate cooldown expiry by backdating finding_deliveries.sent_at by 45 minutes,
    //    then re-run with the exact same sample as run-1 (identical fingerprint!) -> delivered again!
    let expired = faro_core::config::format_local_sec(
        faro_core::config::local_now() - chrono::Duration::minutes(45),
    );
    let conn = rusqlite::Connection::open(&paths.db_path).unwrap();
    conn.execute("UPDATE finding_deliveries SET sent_at = ?", [&expired])
        .unwrap();
    drop(conn);

    save(&make_spec(1200.0, "run-1"));
    let r4 = run_bot(&db, &paths, "ccu_watch", &opts).await.unwrap();
    assert_eq!(r4.deliveries.len(), 1);
    assert_eq!(r4.deliveries[0].status, "sent");

    let bodies = server.await.unwrap();
    assert_eq!(bodies.len(), 3);
    assert!(bodies[1].contains("2000"));

    let _ = std::fs::remove_dir_all(dir);
}
