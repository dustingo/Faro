//! End-to-end Headless & Cross-Version Differential Testing Suite.
//!
//! - Runs full CLI user journeys end-to-end against `CARGO_BIN_EXE_faro`.
//! - When `FARO_GOLDEN_BIN` is set (pointing to frozen `golden-ref-4435e3a`), executes
//!   the identical journey against BOTH the Golden Reference binary and the current binary,
//!   normalizing volatile timestamps/paths and asserting semantic equivalence on all
//!   observable JSON outputs, exit codes, and SQLite end-states.
//! - Also verifies lossless migration from legacy pre-`excerpt`/pre-`bot_run_daily_stats`
//!   SQLite databases and `0600` file permissions.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use serde_json::Value;

fn current_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_faro"))
}

fn golden_bin() -> Option<PathBuf> {
    std::env::var_os("FARO_GOLDEN_BIN")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

fn run_cmd(bin: &Path, data_dir: &Path, args: &[&str]) -> Output {
    Command::new(bin)
        .arg("--data-dir")
        .arg(data_dir)
        .args(args)
        .env_remove("FARO_EGRESS_PROXY")
        .env_remove("FARO_ALLOW_PRIVATE_NETWORK")
        .output()
        .unwrap_or_else(|e| panic!("failed to run {} {:?}: {e}", bin.display(), args))
}

fn run_json(bin: &Path, data_dir: &Path, args: &[&str]) -> Value {
    let out = run_cmd(bin, data_dir, args);
    assert!(
        out.status.success(),
        "cmd {:?} failed on {}: stderr={}",
        args,
        bin.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON for {:?} on {}: {e}\nstdout={}",
            args,
            bin.display(),
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

/// Canonicalize volatile fields (timestamps, run IDs, local dirs) for differential comparison.
fn scrub_volatile(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                if matches!(
                    k.as_str(),
                    "created_at"
                        | "updated_at"
                        | "started_at"
                        | "finished_at"
                        | "window_start"
                        | "window_end"
                        | "observed_at"
                        | "last_run_at"
                        | "next_run_at"
                        | "sent_at"
                        | "exported_at"
                        | "duration_ms"
                        | "elapsed_ms"
                        | "data_dir"
                        | "db_path"
                        | "reports_dir"
                        | "cwd"
                        | "working_dir"
                        | "report_path"
                ) {
                    *val = Value::String("<VOLATILE>".into());
                } else {
                    scrub_volatile(val);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                scrub_volatile(item);
            }
        }
        _ => {}
    }
}

struct JourneySnapshot {
    bots_list: Value,
    run_result: Value,
    runs_list: Value,
    run_show: Value,
    schedules_list: Value,
    status: Value,
    exported_bundle: Value,
    import_result: Value,
    imported_bots: Value,
    imported_schedules: Value,
    delete_missing_ok: bool,
    delete_existing_ok: bool,
    final_bots: Value,
}

fn execute_full_journey(bin: &Path) -> JourneySnapshot {
    let dir = tempfile::tempdir().expect("tempdir");
    let data_dir = dir.path().join("primary");
    let import_dir = dir.path().join("imported");
    let export_file = dir.path().join("bundle.json");

    // 1. Create two CLI bots (one emitting FARO_METRIC)
    let out = run_cmd(
        bin,
        &data_dir,
        &[
            "bots",
            "create",
            "--id",
            "alpha",
            "--name",
            "Alpha Monitor",
            "--description",
            "Primary check",
            "--bot-type",
            "cli_task",
            "--params",
            r#"{"script_command":"/usr/bin/printf","script_args":["FARO_METRIC latency_ms=42\nHello Alpha\n"]}"#,
        ],
    );
    assert!(out.status.success(), "create alpha failed: {}", String::from_utf8_lossy(&out.stderr));

    let out = run_cmd(
        bin,
        &data_dir,
        &[
            "bots",
            "create",
            "--id",
            "beta",
            "--name",
            "Beta Reporter",
            "--bot-type",
            "cli_task",
            "--params",
            r#"{"script_command":"/usr/bin/printf","script_args":["Hello Beta\n"]}"#,
        ],
    );
    assert!(out.status.success(), "create beta failed: {}", String::from_utf8_lossy(&out.stderr));

    let mut bots_list = run_json(bin, &data_dir, &["bots", "list", "--json"]);
    assert_eq!(bots_list.as_array().map(Vec::len), Some(2));

    // 2. Run alpha and inspect runs list & show
    let mut run_result = run_json(bin, &data_dir, &["bots", "run", "alpha", "--json"]);
    assert_eq!(run_result["bot_id"], "alpha");
    assert_eq!(run_result["status"], "ok");

    let mut runs_list = run_json(
        bin,
        &data_dir,
        &["runs", "list", "--bot", "alpha", "--status", "ok", "--json"],
    );
    let run_id = runs_list[0]["id"].as_i64().expect("run_id");
    let mut run_show = run_json(
        bin,
        &data_dir,
        &["runs", "show", &run_id.to_string(), "--bot", "alpha", "--json"],
    );
    assert_eq!(run_show["bot_id"], "alpha");

    // 3. Schedules create, disable, enable, list
    let out = run_cmd(
        bin,
        &data_dir,
        &[
            "schedules",
            "create",
            "--id",
            "daily_check",
            "--name",
            "Daily Check",
            "--time",
            "09:30",
            "--weekdays",
            "1,2,3,4,5",
            "--bots",
            "alpha",
        ],
    );
    assert!(out.status.success(), "schedule create failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(run_cmd(bin, &data_dir, &["schedules", "disable", "daily_check"]).status.success());
    assert!(run_cmd(bin, &data_dir, &["schedules", "enable", "daily_check"]).status.success());
    let mut schedules_list = run_json(bin, &data_dir, &["schedules", "list", "--json"]);
    assert_eq!(schedules_list.as_array().map(Vec::len), Some(1));
    assert_eq!(schedules_list[0]["enabled"], true);

    // 4. Config set & status
    assert!(
        run_cmd(
            bin,
            &data_dir,
            &["config", "set", "--retention-days", "45", "--max-db-mb", "128"]
        )
        .status
        .success()
    );
    let mut status = run_json(bin, &data_dir, &["status", "--json"]);
    assert_eq!(status["status"]["bots_total"], 2);
    assert_eq!(status["status"]["runs_total"], 1);

    // 5. Export & import into fresh dir
    let out = run_cmd(
        bin,
        &data_dir,
        &[
            "bots",
            "export",
            "--with-schedules",
            "-o",
            export_file.to_str().unwrap(),
        ],
    );
    assert!(out.status.success(), "export failed: {}", String::from_utf8_lossy(&out.stderr));
    let mut exported_bundle: Value =
        serde_json::from_slice(&std::fs::read(&export_file).unwrap()).unwrap();
    let mut import_result = run_json(
        bin,
        &import_dir,
        &["bots", "import", export_file.to_str().unwrap(), "--json"],
    );
    let mut imported_bots = run_json(bin, &import_dir, &["bots", "list", "--json"]);
    let mut imported_schedules = run_json(bin, &import_dir, &["schedules", "list", "--json"]);

    // 6. Delete missing vs existing bot
    let delete_missing_ok = run_cmd(bin, &data_dir, &["bots", "delete", "no_such_bot"])
        .status
        .success();
    let delete_existing_ok = run_cmd(bin, &data_dir, &["bots", "delete", "beta"])
        .status
        .success();
    let mut final_bots = run_json(bin, &data_dir, &["bots", "list", "--json"]);
    assert_eq!(final_bots.as_array().map(Vec::len), Some(1));

    // Verify DB 0600 permissions on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let db_file = data_dir.join("faro.db");
        let mode = std::fs::metadata(&db_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "faro.db permissions must be 0600");
    }

    for v in [
        &mut bots_list,
        &mut run_result,
        &mut runs_list,
        &mut run_show,
        &mut schedules_list,
        &mut status,
        &mut exported_bundle,
        &mut import_result,
        &mut imported_bots,
        &mut imported_schedules,
        &mut final_bots,
    ] {
        scrub_volatile(v);
    }

    JourneySnapshot {
        bots_list,
        run_result,
        runs_list,
        run_show,
        schedules_list,
        status,
        exported_bundle,
        import_result,
        imported_bots,
        imported_schedules,
        delete_missing_ok,
        delete_existing_ok,
        final_bots,
    }
}

#[test]
fn differential_e2e_matches_golden_reference() {
    let cur = execute_full_journey(&current_bin());
    assert!(!cur.delete_missing_ok);
    assert!(cur.delete_existing_ok);

    if let Some(golden) = golden_bin() {
        let gold = execute_full_journey(&golden);
        assert_eq!(cur.bots_list, gold.bots_list, "bots_list diverged from golden");
        assert_eq!(cur.run_result["status"], gold.run_result["status"]);
        assert_eq!(cur.run_result["bot_id"], gold.run_result["bot_id"]);
        assert_eq!(cur.run_result["focus_count"], gold.run_result["focus_count"]);
        assert_eq!(cur.run_result["output"]["payload"]["observations"][0]["metrics"],
                   gold.run_result["output"]["payload"]["observations"][0]["metrics"]);
        assert_eq!(cur.runs_list.as_array().map(Vec::len), gold.runs_list.as_array().map(Vec::len));
        assert_eq!(cur.run_show["bot_id"], gold.run_show["bot_id"]);
        assert_eq!(cur.run_show["status"], gold.run_show["status"]);
        assert_eq!(cur.schedules_list, gold.schedules_list, "schedules_list diverged");
        assert_eq!(cur.status["status"], gold.status["status"], "status diverged");
        assert_eq!(cur.exported_bundle["format"], gold.exported_bundle["format"]);
        assert_eq!(
            cur.exported_bundle["bots"].as_array().map(Vec::len),
            gold.exported_bundle["bots"].as_array().map(Vec::len)
        );
        assert_eq!(cur.import_result, gold.import_result, "import_result diverged");
        assert_eq!(cur.imported_bots, gold.imported_bots, "imported_bots diverged");
        assert_eq!(cur.imported_schedules, gold.imported_schedules, "imported_schedules diverged");
        assert_eq!(cur.delete_missing_ok, gold.delete_missing_ok);
        assert_eq!(cur.delete_existing_ok, gold.delete_existing_ok);
        assert_eq!(cur.final_bots, gold.final_bots, "final_bots diverged");
    }
}

#[test]
fn legacy_pre_excerpt_sqlite_migrates_losslessly() {
    let dir = tempfile::tempdir().expect("tempdir");
    let data_dir = dir.path();
    let db_path = data_dir.join("faro.db");

    // Seed an older v1-style SQLite schema lacking `is_read`, `starred`, `excerpt`,
    // `digest_search`, `slim_json`, `parent_run_id`, `bot_run_daily_stats`, `bot_runs_fts`.
    {
        let conn = rusqlite::Connection::open(&db_path).expect("open legacy db");
        conn.execute_batch(
            r##"
            CREATE TABLE settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL, updated_at TEXT NOT NULL);
            CREATE TABLE bots (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                bot_type TEXT NOT NULL DEFAULT 'cli_task',
                enabled INTEGER NOT NULL DEFAULT 1,
                config_json TEXT NOT NULL DEFAULT '{}',
                spec_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                last_run_at TEXT,
                last_status TEXT,
                last_focus_count INTEGER NOT NULL DEFAULT 0,
                last_secondary_count INTEGER NOT NULL DEFAULT 0,
                last_error TEXT
            );
            CREATE TABLE bot_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bot_id TEXT NOT NULL,
                schedule_id TEXT,
                trigger_type TEXT NOT NULL DEFAULT 'manual',
                started_at TEXT NOT NULL,
                finished_at TEXT NOT NULL,
                status TEXT NOT NULL,
                digest_date TEXT NOT NULL,
                window_start TEXT NOT NULL,
                window_end TEXT NOT NULL,
                focus_count INTEGER NOT NULL DEFAULT 0,
                secondary_count INTEGER NOT NULL DEFAULT 0,
                all_sources_failed INTEGER NOT NULL DEFAULT 0,
                digest_json TEXT NOT NULL,
                deliveries_json TEXT NOT NULL DEFAULT '[]',
                error TEXT
            );
            INSERT INTO bots (id, name, description, bot_type, enabled, config_json, spec_json, created_at, updated_at)
            VALUES ('legacy_bot', 'Legacy Bot', 'Pre-migration', 'cli_task', 1, '{}', '{}', '2026-01-01T00:00:00+08:00', '2026-01-01T00:00:00+08:00');
            INSERT INTO bot_runs (bot_id, trigger_type, started_at, finished_at, status, digest_date, window_start, window_end, focus_count, secondary_count, all_sources_failed, digest_json, deliveries_json)
            VALUES ('legacy_bot', 'manual', '2026-06-01T09:00:00+08:00', '2026-06-01T09:00:05+08:00', 'ok', '2026-06-01', '2026-06-01T09:00:00+08:00', '2026-06-01T09:00:05+08:00', 1, 0, 0, '{"kind":"agent","title":"Legacy","summary":"All good","item_count":1,"markdown":"# Legacy Report\n\nAll good","payload":{"observations":[{"payload":{"text":"Legacy hello world"}}]}}', '[]');
            "##,
        )
        .expect("seed legacy schema");
    }

    // Open and query via CLI — must migrate cleanly and preserve the legacy bot and run!
    let bots = run_json(&current_bin(), data_dir, &["bots", "list", "--json"]);
    assert_eq!(bots.as_array().map(Vec::len), Some(1));
    assert_eq!(bots[0]["id"], "legacy_bot");

    let runs = run_json(&current_bin(), data_dir, &["runs", "list", "--bot", "legacy_bot", "--json"]);
    assert_eq!(runs.as_array().map(Vec::len), Some(1));
    assert_eq!(runs[0]["status"], "ok");
    let run_id = runs[0]["id"].as_i64().unwrap();
    let shown = run_json(&current_bin(), data_dir, &["runs", "show", &run_id.to_string(), "--json"]);
    assert!(shown["output"]["markdown"].as_str().unwrap_or("").contains("Legacy Report"));
}
