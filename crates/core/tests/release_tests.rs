use faro_core::{
    agent_cli::{actionable_error, execute_cli, resolve_cli_command, CliExecRequest},
    config::ResolvedAgentRuntime,
    scheduler::CancelToken,
    ProgressCallback,
};

#[test]
fn cli_failure_messages_are_actionable_and_clean() {
    for (detail, expected) in [
        ("not logged in", "登录"),
        ("Please set an Auth method", "登录"),
        ("403 Forbidden", "授权"),
        ("no credits remaining", "额度"),
        ("network timeout", "网络"),
        ("model_not_found", "模型不可用"),
        ("HTTP 429", "限流"),
    ] {
        let s = actionable_error("test", &format!("{detail} access_token=fixture-pass"));
        assert!(s.contains(expected), "{s}");
        assert!(!s.contains("fixture-pass"));
    }
}

#[cfg(unix)]
#[tokio::test]
async fn pipes_are_bounded_and_redacted_and_keep_late_metrics() {
    use faro_core::{tools::invoke_tool, ToolRecord};
    let dir = tempfile::tempdir().unwrap();
    let tool = ToolRecord {
        id: "check".into(),
        name: "Probe".into(),
        command: "/bin/sh".into(),
        enabled: true,
        allow_exec: true,
        env: vec![("API_TOKEN".into(), "hidden-text-value".into())],
        ..Default::default()
    };
    let run = |script: &str| vec!["-c".into(), script.into()];
    let inv=invoke_tool(&tool,&run("echo $API_TOKEN; echo $API_TOKEN >&2; /usr/bin/head -c 3200000 /dev/zero; printf '\\nFARO_METRIC count=8\\n'"),dir.path(),Some(8),false,128).await;
    assert!(inv.ok() && inv.truncated);
    assert!(!inv.stdout.contains("hidden-text-value") && !inv.stderr.contains("hidden-text-value"));
    assert_eq!(inv.custom_metrics, vec![("count".to_string(), 8.0)]);
    let timed = invoke_tool(
        &tool,
        &run("echo checkpoint; echo slow >&2; sleep 6"),
        dir.path(),
        Some(1),
        false,
        128,
    )
    .await;
    assert_eq!(timed.status, "timeout");
    assert!(timed.stdout.contains("checkpoint"));
    assert!(timed.stderr.contains("slow"));
}

#[tokio::test]
#[ignore = "starts four installed CLIs in their full native-permission background modes"]
async fn stop_real_background_clis() {
    for id in ["claude", "codex", "pi", "gemini"] {
        let (exe, _, _) = resolve_cli_command(id).unwrap();
        let rt = ResolvedAgentRuntime {
            cli_id: id.into(),
            command: exe.display().to_string(),
            model: String::new(),
            env: Default::default(),
        };
        let token = CancelToken::new();
        let stop = token.clone();
        let progress = ProgressCallback::new(move |ev| {
            if ev.phase == "prepare" {
                stop.cancel();
            }
        });
        let res = execute_cli(CliExecRequest {
            runtime: &rt,
            env: Default::default(),
            bot_id: "test",
            instruction: "Return OK",
            system_prompt: "Do not use tools.",
            cwd: None,
            session_dir: None,
            text_only: false,
            timeout_seconds: Some(10),
            progress: Some(progress),
            cancel: Some(token.clone()),
        })
        .await;
        assert!(
            token.is_cancelled()
                && res
                    .err()
                    .is_some_and(|e| e.to_string().contains("手动停止")),
            "{id}"
        );
        println!("{id} spawned and stopped");
    }
}

#[test]
fn index_stress_and_cross_bot_read() {
    use faro_core::Database;
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::open(tmp.path().join("stress.db")).unwrap();
    let conn = rusqlite::Connection::open(db.path()).unwrap();
    conn.execute_batch("BEGIN;
    WITH RECURSIVE counts(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM counts WHERE x<200)
    INSERT INTO bots(id,name,bot_type,created_at,updated_at) SELECT 'bot'||x,'Test '||x,'cli_task','a','b' FROM counts;
    WITH RECURSIVE counts(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM counts WHERE x<10000)
    INSERT INTO bot_runs(bot_id,trigger_type,started_at,finished_at,status,digest_date,window_start,window_end,digest_json,digest_search)
    SELECT 'bot'||(1+(x-1)%200),'manual','s','f','ok','d','s','f',
    json_object('kind','observation','summary','demo','markdown','report','payload',json_object('stdout',printf('%01024d',x)||' probe#'||x)),
    'demo report probe#'||x FROM counts; COMMIT;").unwrap();
    let start = std::time::Instant::now();
    assert_eq!(
        db.run_index("").unwrap().len(),
        faro_core::db::RUN_INDEX_LIMIT as usize
    );
    let index = start.elapsed();
    let start = std::time::Instant::now();
    let result = db.run_index("probe#9999").unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].id, 9999);
    println!(
        "200 Bots / 10000 records: index {:?}, search {:?}",
        index,
        start.elapsed()
    );
    assert!(db.get_bot_run("bot1", 9999).unwrap().is_none());
}

#[tokio::test]
async fn local_connection_drop_then_recovery_preserves_history() {
    use faro_core::{
        run_bot, AppSettings, BotConfig, BotRunOptions, BotSpec, CompareOp, Database, JudgeSpec,
        Predicate, RuntimePaths, Severity, SourceSpec,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let paths = RuntimePaths::from_data_dir(dir.path());
    let db = Database::open(&paths.db_path).unwrap();
    let stamp = "2026-12-13T09:00:00+08:00";
    db.save_settings(
        &AppSettings {
            allow_private_network: true,
            ..Default::default()
        },
        stamp,
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/health", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut bytes = [0; 4096];
        for ok in [false, true] {
            let (mut stream, _) = listener.accept().await.unwrap();
            stream.read(&mut bytes).await.unwrap();
            if ok {
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await
                    .unwrap();
            }
        }
    });
    let spec = BotSpec {
        sources: vec![SourceSpec {
            id: "local".into(),
            adapter: "http-probe".into(),
            target: url,
            params: serde_json::json!({"name": "local", "expect_status": 200, "timeout_seconds": 2}),
            ..SourceSpec::default()
        }],
        judge: JudgeSpec {
            predicates: vec![Predicate {
                metric: "failed".into(),
                op: CompareOp::Gt,
                value: 0.0,
                severity: Severity::High,
                require_windows: 1,
                title_template: "HTTP 探针异常".into(),
                ..Predicate::default()
            }],
            ..JudgeSpec::default()
        },
        ..BotSpec::default()
    };
    db.upsert_bot_with_spec(
        "local",
        "Local",
        "",
        "custom",
        true,
        &BotConfig::default(),
        Some(&spec),
        stamp,
    )
    .unwrap();
    for ok in [false, true] {
        let run = run_bot(
            &db,
            &paths,
            "local",
            &BotRunOptions {
                deliver: false,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(run.output.payload["observations"][0]["payload"]["ok"], ok);
        if !ok {
            assert!(run.focus_count > 0);
        }
    }
    server.await.unwrap();
    assert_eq!(db.list_bot_runs("local", 10).unwrap().len(), 2);
}
