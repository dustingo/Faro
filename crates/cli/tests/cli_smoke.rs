use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "faro_cli_smoke_{prefix}_{}_{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn faro_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_faro"))
}

#[test]
fn cli_version_matches_package_version() {
    let out = faro_bin().arg("--version").output().expect("run faro --version");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "expected version {}, got: {stdout}",
        env!("CARGO_PKG_VERSION")
    );
}

#[test]
fn cli_end_to_end_bot_schedule_and_error_exit_codes() {
    let dir = TempDir::new("e2e");
    let data_dir = dir.0.to_string_lossy().to_string();

    // Create a local script bot
    let create = faro_bin()
        .args([
            "--data-dir",
            &data_dir,
            "bots",
            "create",
            "--id",
            "hello",
            "--name",
            "Hello",
            "--bot-type",
            "cli_task",
            "--params",
            r#"{"script_command":"/usr/bin/printf","script_args":["Hello from Faro CLI"]}"#,
        ])
        .output()
        .expect("create bot");
    assert!(
        create.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&create.stderr)
    );

    // Run the bot and verify JSON output
    let run = faro_bin()
        .args(["--data-dir", &data_dir, "bots", "run", "hello", "--json"])
        .output()
        .expect("run bot");
    assert!(
        run.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let run_json: serde_json::Value =
        serde_json::from_slice(&run.stdout).expect("valid bot run JSON");
    assert_eq!(run_json["bot_id"], "hello");
    assert_eq!(run_json["status"], "ok");
    let stdout_str = run_json["output"]["payload"]["observations"][0]["payload"]["stdout"]
        .as_str()
        .unwrap_or("");
    let markdown_str = run_json["output"]["markdown"].as_str().unwrap_or("");
    assert!(
        stdout_str.contains("Hello from Faro CLI") || markdown_str.contains("Hello from Faro CLI"),
        "expected script output in payload/markdown, got: {run_json}"
    );

    // Create and list a schedule
    let sched_create = faro_bin()
        .args([
            "--data-dir",
            &data_dir,
            "schedules",
            "create",
            "--id",
            "morning",
            "--name",
            "Morning",
            "--time",
            "09:00",
            "--bots",
            "hello",
        ])
        .output()
        .expect("create schedule");
    assert!(
        sched_create.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&sched_create.stderr)
    );

    let sched_list = faro_bin()
        .args(["--data-dir", &data_dir, "schedules", "list", "--json"])
        .output()
        .expect("list schedules");
    assert!(sched_list.status.success());
    let scheds: serde_json::Value =
        serde_json::from_slice(&sched_list.stdout).expect("valid schedule JSON");
    assert_eq!(scheds.as_array().map(Vec::len), Some(1));
    assert_eq!(scheds[0]["id"], "morning");
    assert!(!scheds[0]["next_run_at"].as_str().unwrap_or("").is_empty());

    // Status & config show return valid JSON
    let status = faro_bin()
        .args(["--data-dir", &data_dir, "status", "--json"])
        .output()
        .expect("status");
    assert!(status.status.success());
    let status_json: serde_json::Value =
        serde_json::from_slice(&status.stdout).expect("valid status JSON");
    assert_eq!(status_json["status"]["bots_total"], 1);
    assert_eq!(status_json["status"]["runs_total"], 1);

    let cfg = faro_bin()
        .args(["--data-dir", &data_dir, "config", "show", "--json"])
        .output()
        .expect("config show");
    assert!(cfg.status.success());
    let _: serde_json::Value = serde_json::from_slice(&cfg.stdout).expect("valid config JSON");

    // Inspect runs via `faro runs list` and `faro runs show`
    let runs_list = faro_bin()
        .args([
            "--data-dir",
            &data_dir,
            "runs",
            "list",
            "--bot",
            "hello",
            "--json",
        ])
        .output()
        .expect("runs list");
    assert!(runs_list.status.success());
    let runs_arr: serde_json::Value =
        serde_json::from_slice(&runs_list.stdout).expect("valid runs list JSON");
    let run_id = runs_arr[0]["id"].as_i64().expect("run id");

    let run_show = faro_bin()
        .args([
            "--data-dir",
            &data_dir,
            "runs",
            "show",
            &run_id.to_string(),
            "--json",
        ])
        .output()
        .expect("runs show");
    assert!(run_show.status.success());
    let shown: serde_json::Value =
        serde_json::from_slice(&run_show.stdout).expect("valid run show JSON");
    assert_eq!(shown["id"], run_id);

    // Export and import bots cleanly into a second isolated data dir
    let export_file = dir.0.join("exported.json");
    let export_out = faro_bin()
        .args([
            "--data-dir",
            &data_dir,
            "bots",
            "export",
            "hello",
            "--with-schedules",
            "-o",
            export_file.to_str().unwrap(),
        ])
        .output()
        .expect("bots export");
    assert!(
        export_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&export_out.stderr)
    );
    let dir2 = TempDir::new("e2e_import");
    let data_dir2 = dir2.0.to_string_lossy().to_string();
    let import_out = faro_bin()
        .args([
            "--data-dir",
            &data_dir2,
            "bots",
            "import",
            export_file.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("bots import");
    assert!(
        import_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&import_out.stderr)
    );
    let import_json: serde_json::Value =
        serde_json::from_slice(&import_out.stdout).expect("valid import JSON");
    assert_eq!(import_json["imported_bot_ids"][0], "hello");
    assert_eq!(import_json["imported_schedule_ids"][0], "morning");

    // Deleting a non-existent bot fails with non-zero exit code
    let missing = faro_bin()
        .args(["--data-dir", &data_dir, "bots", "delete", "does_not_exist"])
        .output()
        .expect("delete missing bot");
    assert!(!missing.status.success());
}
