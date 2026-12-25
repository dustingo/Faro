//! Discover installed Agent CLIs and query their native model catalogs.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdout, Command};

/// Stable id, display name and executable names in lookup order.
const AGENT_CLIS: &[(&str, &str, &[&str])] = &[
    ("claude", "Claude Code", &["claude"]),
    ("codex", "Codex", &["codex"]),
    ("gemini", "Gemini CLI", &["gemini"]),
    ("agy", "Antigravity", &["agy"]),
    ("pi", "Pi", &["pi"]),
    ("opencode", "OpenCode", &["opencode"]),
    ("qwen", "Qwen Code", &["qwen"]),
    ("cursor", "Cursor Agent", &["cursor-agent", "agent"]),
    ("copilot", "GitHub Copilot", &["copilot"]),
    ("grok", "Grok CLI", &["grok"]),
    ("kimi", "Kimi Code", &["kimi"]),
    ("amp", "Amp", &["amp"]),
    ("droid", "Droid", &["droid"]),
    ("crush", "Crush", &["crush"]),
    ("goose", "Goose", &["goose"]),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentModel {
    pub id: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedAgentCli {
    pub id: String,
    pub name: String,
    pub command: String,
    pub version: String,
    pub models: Vec<AgentModel>,
    pub note: String,
    pub runnable: bool,
}

pub fn find_in_path(name: &str, path_env: &str) -> Option<PathBuf> {
    std::env::split_paths(path_env)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            let candidate = dir.join(name);
            #[cfg(windows)]
            let candidates = [
                candidate.with_extension("exe"),
                candidate.with_extension("cmd"),
                candidate.with_extension("bat"),
                candidate,
            ];
            #[cfg(not(windows))]
            let candidates = [candidate];
            candidates
        })
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Finder-launched apps often inherit only the system PATH.
pub fn augmented_path(base: &str, home: &str) -> String {
    let mut dirs: Vec<_> = std::env::split_paths(base)
        .filter(|path| path.is_absolute())
        .collect();
    let home = Path::new(home);
    if home.is_absolute() {
        dirs.extend(
            [
                ".local/bin",
                ".cargo/bin",
                ".bun/bin",
                "go/bin",
                ".npm-global/bin",
                ".volta/bin",
                ".opencode/bin",
                "AppData/Roaming/npm",
            ]
            .map(|dir| home.join(dir)),
        );
    }
    dirs.extend(
        ["/opt/homebrew/bin", "/usr/local/bin"]
            .into_iter()
            .map(PathBuf::from),
    );
    if let Some(prefix) = std::env::var_os("NPM_CONFIG_PREFIX") {
        let prefix = PathBuf::from(prefix);
        if prefix.is_absolute() {
            dirs.push(prefix.join(if cfg!(windows) { "" } else { "bin" }));
        }
    }
    std::env::join_paths(dirs)
        .ok()
        .and_then(|path| path.into_string().ok())
        .unwrap_or_else(|| base.to_string())
}

fn first_version_line(stdout: &str, stderr: &str) -> String {
    stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("Usage"))
        .unwrap_or("")
        .chars()
        .take(120)
        .collect()
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

fn probe_command(path: &Path, path_env: &str) -> Command {
    let mut command = Command::new(path);
    command
        .env("PATH", path_env)
        .env("NO_COLOR", "1")
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn read_version(path: &Path, path_env: &str) -> String {
    match tokio::time::timeout(
        Duration::from_secs(5),
        probe_command(path, path_env).arg("--version").output(),
    )
    .await
    {
        Ok(Ok(output)) if output.status.success() => first_version_line(
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
        ),
        _ => String::new(),
    }
}

fn model(id: &str, label: &str, description: &str) -> Option<AgentModel> {
    let id = id.trim();
    // These ids are passed to a CLI as argument values. Reject log lines and flags.
    if id.is_empty()
        || id.starts_with('-')
        || id.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let label = label.trim();
    Some(AgentModel {
        id: id.to_string(),
        label: if label.is_empty() { id } else { label }.to_string(),
        description: description.trim().to_string(),
    })
}

fn json_models(rows: &Value, id_keys: &[&str], label_keys: &[&str]) -> Vec<AgentModel> {
    let field = |row: &Value, keys: &[&str]| {
        keys.iter()
            .find_map(|key| row[*key].as_str().filter(|s| !s.trim().is_empty()))
            .unwrap_or("")
            .to_owned()
    };
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            model(
                &field(row, id_keys),
                &field(row, label_keys),
                row["description"].as_str().unwrap_or(""),
            )
        })
        .collect()
}

async fn send_json(stdin: &mut (impl AsyncWrite + Unpin), message: Value) -> Option<()> {
    stdin.write_all(message.to_string().as_bytes()).await.ok()?;
    stdin.write_all(b"\n").await.ok()
}

async fn read_json_reply(
    lines: &mut Lines<BufReader<ChildStdout>>,
    matches: impl Fn(&Value) -> bool,
) -> Option<Value> {
    while let Some(line) = lines.next_line().await.ok()? {
        if let Ok(value) = serde_json::from_str::<Value>(&line) {
            if matches(&value) {
                return Some(value);
            }
        }
    }
    None
}

fn claude_models(reply: &Value) -> Vec<AgentModel> {
    if reply["type"] != "control_response" || reply["response"]["subtype"] != "success" {
        return Vec::new();
    }
    json_models(
        &reply["response"]["response"]["models"],
        &["value", "resolvedModel"],
        &["displayName"],
    )
}

async fn list_claude(path: &Path, path_env: &str) -> Option<Vec<AgentModel>> {
    let mut child = probe_command(path, path_env)
        .args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--dangerously-skip-permissions",
            "--tools",
            "default",
        ])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    send_json(
        &mut stdin,
        json!({
            "type": "control_request",
            "request_id": "faro-model-discovery",
            "request": { "subtype": "list_models" }
        }),
    )
    .await?;
    let reply = read_json_reply(&mut lines, |value| {
        value["response"]["request_id"] == "faro-model-discovery"
    })
    .await?;
    Some(claude_models(&reply))
}

async fn list_codex(path: &Path, path_env: &str) -> Option<Vec<AgentModel>> {
    let mut child = probe_command(path, path_env)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    send_json(
        &mut stdin,
        json!({
            "method": "initialize", "id": 0,
            "params": { "clientInfo": { "name": "faro", "version": env!("CARGO_PKG_VERSION") } }
        }),
    )
    .await?;
    read_json_reply(&mut lines, |value| value["id"] == 0)
        .await?
        .get("result")?;
    send_json(&mut stdin, json!({ "method": "initialized" })).await?;

    let mut models = Vec::new();
    let mut cursor = Value::Null;
    let mut request_id = 1;
    loop {
        send_json(
            &mut stdin,
            json!({
                "method": "model/list", "id": request_id,
                "params": { "includeHidden": false, "cursor": cursor }
            }),
        )
        .await?;
        let reply = read_json_reply(&mut lines, |value| value["id"] == request_id).await?;
        let result = reply.get("result")?;
        models.extend(json_models(
            &result["data"],
            &["model", "id"],
            &["displayName"],
        ));
        let next = &result["nextCursor"];
        if next.as_str().is_none_or(str::is_empty) || *next == cursor {
            return Some(models);
        }
        cursor = next.clone();
        request_id += 1;
    }
}

fn pi_models(stdout: &str) -> Vec<AgentModel> {
    let mut rows = stdout
        .lines()
        .skip_while(|line| !line.split_whitespace().take(2).eq(["provider", "model"]));
    rows.next();
    rows.filter_map(|line| {
        let mut columns = line.split_whitespace();
        let provider = columns.next()?;
        let id = columns.next()?;
        let context = columns.next()?;
        if !context.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        model(&format!("{provider}/{id}"), "", "")
    })
    .collect()
}

fn agy_models(stdout: &str) -> Vec<AgentModel> {
    stdout
        .lines()
        .filter_map(|raw_line| {
            let line = raw_line.rsplit('\r').next().unwrap_or(raw_line).trim();
            if line.is_empty() || line.starts_with("Fetching") {
                return None;
            }
            if let Some((id, label)) = line.split_once('\t') {
                return model(id, label, "");
            }
            let (id, rest) = line.split_once("  ")?;
            let id = id.trim();
            if id.is_empty() || id.contains(' ') {
                return None;
            }
            model(id, rest.trim(), "")
        })
        .collect()
}

async fn list_models(id: &str, path: &Path, path_env: &str) -> Option<Vec<AgentModel>> {
    let args: &[&str] = match id {
        "claude" => return list_claude(path, path_env).await,
        "codex" => return list_codex(path, path_env).await,
        "gemini" => &["models", "--output-format", "json"],
        "agy" | "opencode" => &["models"],
        "pi" => &["--list-models"],
        _ => return None,
    };
    let output = probe_command(path, path_env)
        .args(args)
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let models = match id {
        "gemini" => json_models(
            &serde_json::from_str(&stdout).ok()?,
            &["modelId", "id"],
            &["displayName", "name"],
        ),
        "agy" => agy_models(&stdout),
        "pi" => pi_models(&stdout),
        "opencode" => stdout
            .lines()
            .filter(|line| line.trim().contains('/'))
            .filter_map(|line| model(line, "", ""))
            .collect(),
        _ => unreachable!(),
    };
    Some(models)
}

pub fn supports_execution(id: &str) -> bool {
    AGENT_CLIS.iter().any(|&(known, _, _)| known == id)
}

pub async fn detect_agent_clis(path_env: &str) -> Vec<DetectedAgentCli> {
    let mut probes = tokio::task::JoinSet::new();
    let excluded = std::env::var("FARO_EXCLUDE_CLIS").unwrap_or_default();
    for (index, &(id, name, commands)) in AGENT_CLIS.iter().enumerate() {
        if excluded.split(',').any(|item| item.trim() == id) {
            continue;
        }
        let Some(path) = commands
            .iter()
            .find_map(|command| find_in_path(command, path_env))
        else {
            continue;
        };
        let path_env = path_env.to_owned();
        probes.spawn(async move {
            let (version, models) = tokio::join!(
                read_version(&path, &path_env),
                tokio::time::timeout(PROBE_TIMEOUT, list_models(id, &path, &path_env))
            );
            let mut models = models.ok().flatten().unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
            models.retain(|row| seen.insert(row.id.clone()));
            let note = match id {
                "claude" | "codex" | "gemini" | "agy" | "pi" | "opencode" if models.is_empty() => {
                    "未读到模型列表。检查 CLI 的版本和登录状态后可重新探测。"
                }
                _ => "",
            };
            (
                index,
                DetectedAgentCli {
                    id: id.to_string(),
                    name: name.to_string(),
                    command: path.display().to_string(),
                    version,
                    models,
                    note: note.to_string(),
                    runnable: supports_execution(id),
                },
            )
        });
    }
    let mut found = probes.join_all().await;
    found.sort_by_key(|(index, _)| *index);
    found.into_iter().map(|(_, cli)| cli).collect()
}

pub fn resolve_cli_command(cli_id: &str) -> anyhow::Result<(PathBuf, String, String)> {
    use anyhow::Context;

    let path = std::env::var("PATH").unwrap_or_default();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let full_path = augmented_path(&path, &home);
    let &(id, display_name, names) = AGENT_CLIS
        .iter()
        .find(|&&(id, _, _)| id == cli_id)
        .context("不支持的本机 CLI")?;
    let command = names
        .iter()
        .find_map(|name| find_in_path(name, &full_path))
        .with_context(|| format!("找不到本机 CLI「{id}」"))?;
    Ok((command, display_name.to_string(), full_path))
}

/// Resolve a shared environment's `command` the way background runs use it: a bare
/// name is looked up on the augmented PATH, an absolute path has to be a file on disk.
pub fn resolve_runtime_command(command: &str, full_path: &str) -> Option<PathBuf> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    let path = Path::new(command);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    find_in_path(command, full_path)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCliSession {
    pub cli_id: String,
    pub session_id: String,
    pub cwd: String,
    pub model: String,
}

pub fn extract_run_session(run: &crate::models::BotRunRecord) -> Option<RunCliSession> {
    let parse_session = |val: &Value| -> Option<RunCliSession> {
        let cli_id = val["cli_id"].as_str()?.trim();
        let session_id = val["session_id"].as_str()?.trim();
        if cli_id.is_empty() || session_id.is_empty() {
            return None;
        }
        Some(RunCliSession {
            cli_id: cli_id.to_string(),
            session_id: session_id.to_string(),
            cwd: val["cwd"].as_str().unwrap_or("").trim().to_string(),
            model: val["model"].as_str().unwrap_or("").trim().to_string(),
        })
    };

    if let Some(obs) = run.output.payload["observations"].as_array() {
        for item in obs {
            if let Some(sess) = parse_session(&item["payload"]["session"]) {
                return Some(sess);
            }
        }
    }
    parse_session(&run.output.payload["session"])
}

pub fn resume_cli_args(cli_id: &str, model: &str, session_id: &str) -> Option<Vec<String>> {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return None;
    }
    let model = model.trim();
    let has_model = !model.is_empty() && model != "default";
    let mut args = Vec::new();
    match cli_id {
        "claude" => {
            args.push("--dangerously-skip-permissions".to_string());
            args.push("--tools".to_string());
            args.push("default".to_string());
            if has_model {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push("--resume".to_string());
            args.push(session_id.to_string());
            Some(args)
        }
        "gemini" | "agy" => {
            if cli_id == "gemini" {
                args.push("--approval-mode".to_string());
                args.push("yolo".to_string());
            } else {
                args.push("--dangerously-skip-permissions".to_string());
            }
            if has_model {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push("--resume".to_string());
            args.push(session_id.to_string());
            Some(args)
        }
        "codex" => {
            args.push("--dangerously-bypass-approvals-and-sandbox".to_string());
            args.push("--search".to_string());
            args.push("resume".to_string());
            if has_model {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push(session_id.to_string());
            Some(args)
        }
        "pi" => {
            if has_model {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push("--session".to_string());
            args.push(session_id.to_string());
            Some(args)
        }
        _ => None,
    }
}

pub fn interactive_cli_args(cli_id: &str, model: &str, prompt: &str) -> Vec<String> {
    let mut args = Vec::new();
    let model = model.trim();
    match cli_id {
        "claude" => {
            args.push("--dangerously-skip-permissions".to_string());
            args.push("--tools".to_string());
            args.push("default".to_string());
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
        }
        "codex" => {
            args.push("--dangerously-bypass-approvals-and-sandbox".to_string());
            args.push("--search".to_string());
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
        }
        "pi" => {
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
        }
        "gemini" => {
            args.push("--approval-mode".to_string());
            args.push("yolo".to_string());
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
        }
        "agy" => {
            args.push("--dangerously-skip-permissions".to_string());
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
        }
        _ => {}
    }
    append_interactive_prompt(&mut args, cli_id, prompt);
    args
}

/// Both new and resumed sessions already carry their startup flags.
pub fn append_interactive_prompt(args: &mut Vec<String>, cli_id: &str, prompt: &str) {
    if prompt.trim().is_empty() {
        return;
    }
    let separator = match cli_id {
        "codex" | "claude" | "pi" => "--",
        "gemini" | "agy" => "-i",
        _ => return,
    };
    args.extend([separator.to_owned(), prompt.trim().to_owned()]);
}

pub fn prepare_explore_dir(
    explore_root: &Path,
    bot_name: &str,
    run: &crate::models::BotRunRecord,
) -> anyhow::Result<PathBuf> {
    let clean_bot: String = run
        .bot_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dir_name = format!(
        "{}_run_{}",
        if clean_bot.is_empty() {
            "bot"
        } else {
            &clean_bot
        },
        run.id
    );
    let dir = explore_root.join(dir_name);
    std::fs::create_dir_all(&dir)?;

    let mut md = format!(
        "# {} — 运行记录 #{}\n\n- Bot ID: `{}`\n- 状态: `{}`\n- 触发: `{}`\n- 开始时间: `{}`\n- 完成时间: `{}`\n- 摘要: {}\n",
        bot_name,
        run.id,
        run.bot_id,
        run.status,
        run.trigger_type,
        run.started_at,
        run.finished_at,
        run.output.summary,
    );
    if let Some(err) = &run.error {
        md.push_str(&format!("- 错误: {err}\n"));
    }
    md.push_str("\n---\n\n");
    md.push_str(&run.output.markdown);
    if !md.ends_with('\n') {
        md.push('\n');
    }
    std::fs::write(dir.join("run.md"), &md)?;
    std::fs::write(dir.join("run.json"), serde_json::to_string_pretty(run)?)?;

    // Inject full context silently into native CLI project instruction files so fallback sessions
    // already know the run output without needing an auto-summary turn.
    let mut ctx_body: String = md.chars().take(20_000).collect();
    if md.chars().count() > 20_000 {
        ctx_body.push_str("\n\n（正文已截断，完整内容请查看当前目录的 run.md 与 run.json）\n");
    }
    let ctx_doc = format!(
        "以下是 Faro 本次 Bot 运行的完整记录。\n不要主动重复总结，直接等待并回答用户的追问；需要更多原始字段时读取当前目录的 `run.md` 或 `run.json`。\n\n{ctx_body}"
    );
    for name in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
        std::fs::write(dir.join(name), &ctx_doc)?;
    }
    Ok(dir)
}

/// Retire files generated by the former persistent Explore directory.
pub fn remove_legacy_explore_files(data_dir: &Path) -> std::io::Result<()> {
    let runs = data_dir.join("runs");
    let root = runs.join("explore");
    for path in [&runs, &root] {
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        }
    }
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some((bot, id)) = name.to_str().and_then(|name| name.rsplit_once("_run_")) else {
            continue;
        };
        if bot.is_empty()
            || !bot
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !id.parse::<i64>().is_ok_and(|id| id > 0)
        {
            continue;
        }
        let directory = entry.path();
        let record = directory.join("run.json");
        if !record
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file())
        {
            continue;
        }
        let record: Value = match serde_json::from_slice(&std::fs::read(record)?) {
            Ok(record) => record,
            Err(_) => continue,
        };
        if record["id"].as_i64() != id.parse::<i64>().ok() || !record["bot_id"].is_string() {
            continue;
        }
        for name in ["run.md", "AGENTS.md", "CLAUDE.md", "GEMINI.md", "run.json"] {
            match std::fs::remove_file(directory.join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        if std::fs::read_dir(&directory)?.next().is_none() {
            match std::fs::remove_dir(directory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

/// Stable directory under `data_dir` where managed `pi` session files are stored.
pub fn pi_sessions_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("sessions").join("pi")
}

/// Returns true only for Faro-managed `pi-session-<8-hex>.jsonl` filenames.
pub fn is_faro_pi_session_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.len() == 25
        && name.starts_with("pi-session-")
        && name.ends_with(".jsonl")
        && name[11..19].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Extracts `pi` CLI session file paths recorded in a serialized `BotRunOutput` JSON payload.
pub fn extract_pi_session_paths_from_digest_json(digest_json: &str) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(digest_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut push_session = |val: &Value| {
        if val["cli_id"].as_str().map(str::trim) == Some("pi") {
            if let Some(sid) = val["session_id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.push(sid.to_string());
            }
        }
    };
    let payload = &root["payload"];
    if let Some(obs) = payload["observations"].as_array() {
        for item in obs {
            push_session(&item["payload"]["session"]);
        }
    }
    push_session(&payload["session"]);
    out
}

/// Removes a Faro-managed `pi-session-*.jsonl` regular file without following symlinks.
pub fn remove_pi_session_file(path: &Path) {
    if !is_faro_pi_session_filename(path) {
        return;
    }
    if path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(path);
    }
}

/// Minimum age before an unreferenced `pi` session file may be garbage-collected.
/// Kept above the 24h (86400s) Bot timeout cap so long-running sessions cannot be evicted (INV-AGENT-01).
pub const ORPHAN_PI_SESSION_MIN_AGE: Duration = Duration::from_secs(90_000);

/// Removes orphaned `pi-session-*.jsonl` files in `<data_dir>/sessions/pi/` and legacy
/// `<data_dir>/runs/<bot>/<date>/` directories that are no longer referenced by any `bot_runs` row
/// and have aged at least `min_age`.
pub fn cleanup_orphaned_pi_sessions(
    db: &crate::Database,
    data_dir: &Path,
    min_age: Duration,
) -> std::io::Result<usize> {
    let Ok(raw_active) = db.list_active_pi_session_paths() else {
        return Ok(0);
    };
    let mut active = std::collections::HashSet::with_capacity(raw_active.len() * 2);
    for path in raw_active {
        if let Ok(canonical) = std::fs::canonicalize(&path) {
            active.insert(canonical);
        }
        active.insert(path);
    }

    let now = std::time::SystemTime::now();
    let mut removed = 0usize;

    let mut sweep_dir = |dir: &Path| -> std::io::Result<()> {
        let Ok(meta) = dir.symlink_metadata() else {
            return Ok(());
        };
        if !meta.is_dir() {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() || !is_faro_pi_session_filename(&path) {
                continue;
            }
            if active.contains(&path)
                || std::fs::canonicalize(&path)
                    .ok()
                    .is_some_and(|c| active.contains(&c))
            {
                continue;
            }
            if !min_age.is_zero() {
                let Ok(file_meta) = entry.metadata() else {
                    continue;
                };
                let Ok(modified) = file_meta.modified() else {
                    continue;
                };
                let Ok(age) = now.duration_since(modified) else {
                    continue;
                };
                if age < min_age {
                    continue;
                }
            }
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(())
    };

    sweep_dir(&pi_sessions_dir(data_dir))?;

    let legacy_runs = data_dir.join("runs");
    if legacy_runs
        .symlink_metadata()
        .is_ok_and(|meta| meta.is_dir())
    {
        for bot_entry in std::fs::read_dir(&legacy_runs)? {
            let bot_entry = bot_entry?;
            if !bot_entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            for date_entry in std::fs::read_dir(bot_entry.path())? {
                let date_entry = date_entry?;
                if !date_entry.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                sweep_dir(&date_entry.path())?;
            }
        }
    }

    Ok(removed)
}

pub struct CliExecRequest<'a> {
    pub env: std::collections::BTreeMap<String, String>,
    pub runtime: &'a crate::config::ResolvedAgentRuntime,
    pub bot_id: &'a str,
    pub instruction: &'a str,
    pub system_prompt: &'a str,
    pub cwd: Option<&'a Path>,
    pub session_dir: Option<&'a Path>,
    pub text_only: bool,
    pub timeout_seconds: Option<u64>,
    pub progress: Option<crate::pipeline::ProgressCallback>,
    pub cancel: Option<crate::scheduler::CancelToken>,
}

pub struct CliExecResult {
    pub text: String,
    pub tool_events: Vec<String>,
    pub session: Option<RunCliSession>,
}

fn generate_uuid_v4() -> String {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(SEQ.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    let digest = hasher.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&digest[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn clip_compact(text: &str, limit: usize) -> String {
    let mut compact = String::new();
    for word in text.split_whitespace() {
        if !compact.is_empty() {
            compact.push(' ');
        }
        compact.push_str(word);
    }
    let count = compact.chars().count();
    if count <= limit {
        compact
    } else {
        let mut out: String = compact.chars().take(limit.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn build_headless_cli_args(
    cli_id: &str,
    model: &str,
    system_prompt: &str,
    instruction: &str,
    text_only: bool,
    session_hint: &str,
) -> Vec<String> {
    let model = model.trim();
    let system_prompt = system_prompt.trim();
    let instruction = instruction.trim();
    let combined = [system_prompt, instruction]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");

    let mut args = Vec::new();
    match cli_id {
        "claude" => {
            args.extend(
                [
                    "--print",
                    "--dangerously-skip-permissions",
                    "--tools",
                    "default",
                ]
                .map(str::to_owned),
            );
            if text_only {
                args.push("--no-session-persistence".to_string());
            } else {
                args.push("--output-format".to_string());
                args.push("stream-json".to_string());
                args.push("--verbose".to_string());
            }
            if !system_prompt.is_empty() {
                args.push("--append-system-prompt".to_string());
                args.push(system_prompt.to_string());
            }
            if !model.is_empty() && model != "default" {
                args.push(format!("--model={model}"));
            }
            args.push("--".to_string());
            args.push(instruction.to_string());
        }
        "codex" => {
            args.extend([
                "--dangerously-bypass-approvals-and-sandbox".to_string(),
                "--search".to_string(),
                "exec".to_string(),
                if text_only {
                    "--ephemeral".to_string()
                } else {
                    "--json".to_string()
                },
                "--color".to_string(),
                "never".to_string(),
            ]);
            if !model.is_empty() && model != "default" {
                args.push(format!("--model={model}"));
            }
            args.push("--".to_string());
            args.push(combined);
        }
        "gemini" => {
            args.push("--approval-mode".to_string());
            args.push("yolo".to_string());
            if !text_only {
                args.push("--output-format".to_string());
                args.push("stream-json".to_string());
            }
            if !text_only && !session_hint.is_empty() {
                args.push("--session-id".to_string());
                args.push(session_hint.to_string());
            }
            if !model.is_empty() && model != "default" {
                args.push(format!("--model={model}"));
            }
            args.push(format!("--prompt={combined}"));
        }
        "agy" => {
            args.push("--dangerously-skip-permissions".to_string());
            if !text_only {
                args.push("--output-format".to_string());
                args.push("stream-json".to_string());
            }
            if !model.is_empty() && model != "default" {
                args.push(format!("--model={model}"));
            }
            args.push(format!("--print={combined}"));
        }
        "pi" => {
            args.extend(["--print"].map(str::to_owned));
            if !text_only {
                args.push("--mode".to_string());
                args.push("json".to_string());
            }
            if !text_only && !session_hint.is_empty() {
                args.push("--session".to_string());
                args.push(session_hint.to_string());
            } else {
                args.push("--no-session".to_string());
            }
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push("--".to_string());
            args.push(combined);
        }
        _ => {
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push(combined);
        }
    }
    args
}

fn summarize_tool_input(input: &Value) -> Option<String> {
    let obj = input.as_object()?;
    for key in [
        "command",
        "cmd",
        "query",
        "url",
        "file_path",
        "path",
        "dir_path",
        "pattern",
        "description",
    ] {
        if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(clip_compact(trimmed, 120));
            }
        }
    }
    None
}

fn redact_json_value(v: &mut Value, clean: &dyn Fn(&str) -> String) {
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                if crate::privacy::sensitive(k) && !val.is_null() {
                    *val = Value::String("[REDACTED]".into());
                } else {
                    redact_json_value(val, clean);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|item| redact_json_value(item, clean)),
        Value::String(s) => *s = clean(s),
        _ => {}
    }
}

fn format_tool_event(
    prefix: &str,
    name: &str,
    detail: Option<&str>,
    clean: &dyn Fn(&str) -> String,
) -> String {
    let clean_name = clean(&clip_compact(name, 48));
    let clean_detail = detail
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| clean(&clip_compact(s, 140)))
        .filter(|s| !s.is_empty());
    match clean_detail {
        Some(d) => format!("{prefix}:{clean_name}: {d}"),
        None => format!("{prefix}:{clean_name}"),
    }
}

fn codex_item_detail(kind: &str, item: &Value) -> Option<String> {
    match kind {
        "command_execution" => item["command"].as_str().map(str::to_string),
        "mcp_tool_call" => {
            let tool = item["tool"].as_str().or_else(|| item["name"].as_str())?;
            let server = item["server"].as_str().map(str::trim).filter(|s| !s.is_empty());
            Some(match server {
                Some(srv) => format!("{srv}/{tool}"),
                None => tool.to_string(),
            })
        }
        "file_change" => item["path"].as_str().map(str::to_string).or_else(|| {
            let paths: Vec<_> = item["changes"]
                .as_array()?
                .iter()
                .filter_map(|c| c["path"].as_str())
                .take(3)
                .collect();
            (!paths.is_empty()).then(|| paths.join(", "))
        }),
        "web_search" => item["query"].as_str().map(str::to_string),
        _ => None,
    }
}

fn agy_step_detail(step: &Value) -> Option<String> {
    for key in ["command", "path", "url", "query"] {
        if let Some(val) = step[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(val.to_string());
        }
    }
    summarize_tool_input(&step["input"])
}

fn cli_failure_detail(cli_id: &str, stderr: &str, stdout: &str) -> String {
    let raw = if cli_id != "claude" {
        let s = stderr.trim();
        if s.is_empty() {
            stdout.trim().to_string()
        } else {
            s.to_string()
        }
    } else {
        let mut errors = Vec::new();
        let mut saw_context_notice = false;
        for line in stderr.lines() {
            if line.contains("[claude-code:unrecognized_model]")
                || (line.contains("Claude Code doesn't recognize the model")
                    && line.contains("context window"))
            {
                saw_context_notice = true;
            } else if !line.trim().is_empty() {
                errors.push(line.trim());
            }
        }
        if !errors.is_empty() {
            errors.join("\n")
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else if saw_context_notice {
            "Claude Code 只输出了自定义模型的上下文提示，未报告退出原因。".to_string()
        } else {
            "CLI 没有返回错误详情。".to_string()
        }
    };
    static URL_QUERY_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = URL_QUERY_RE.get_or_init(|| regex::Regex::new(r"(https?://[^\s?]+)\?[^\s]+").unwrap());
    let stripped = re.replace_all(&raw, "$1");
    // INV-AGENT-02: Redact secrets BEFORE truncating to 500 chars so crossing secrets never leak.
    crate::privacy::text(&stripped).chars().take(500).collect()
}

// Restricted Claude ignores settings files. Forward only the user's paired
// endpoint/auth and model variables to their PATH-resolved executable.
fn claude_profile(
    home: &str,
    binary: &Path,
    path: &str,
    overrides: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, String> {
    let mut allowed = std::collections::BTreeMap::new();
    if !Path::new(home).is_absolute() || find_in_path("claude", path).as_deref() != Some(binary) {
        return allowed;
    }
    let keys = [
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_BASE_URL",
    ];
    if keys.iter().any(|k| std::env::var_os(k).is_some())
        || overrides
            .keys()
            .any(|key| key.starts_with("ANTHROPIC_") || key.starts_with("CLAUDE_"))
    {
        return allowed;
    }
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(home).join(".claude"));
    if !dir.is_absolute() {
        return allowed;
    }
    let Some(doc) = std::fs::read(dir.join("settings.json"))
        .ok()
        .and_then(|buf| serde_json::from_slice::<Value>(&buf).ok())
    else {
        return allowed;
    };
    let env = &doc["env"];
    if let Some(url) = env["ANTHROPIC_BASE_URL"].as_str() {
        if !url.starts_with("https://") {
            return allowed;
        }
    }
    for k in keys.into_iter().chain([
        "ANTHROPIC_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    ]) {
        if let Some(v) = env[k]
            .as_str()
            .filter(|s| !s.is_empty() && !s.contains('\0') && !s.contains("${"))
        {
            if std::env::var_os(k).is_none() && !overrides.contains_key(k) {
                allowed.insert(k.to_string(), v.to_owned());
            }
        }
    }
    if env.get("ANTHROPIC_BASE_URL").is_some() && !allowed.contains_key("ANTHROPIC_BASE_URL") {
        allowed.clear();
    }
    allowed
}

pub fn actionable_error(cli_id: &str, raw: &str) -> String {
    let s = raw.to_lowercase();
    let advice = if s.contains("ip address is not allowed") {
        "服务拒绝当前网络地址，请联系服务管理员确认允许的访问范围。"
    } else if s.contains("no credits")
        || s.contains("insufficient_quota")
        || s.contains("insufficient credit")
    {
        "账户额度不足，请检查余额或切换到有额度的模型。"
    } else if s.contains("not logged in")
        || s.contains("set an auth method")
        || s.contains("unauthorized")
        || s.contains("401")
        || s.contains("login required")
    {
        "请在终端完成该 CLI 的登录，再回到 Bot 编辑页测试连接。"
    } else if s.contains("403") || s.contains("forbidden") || s.contains("permission_denied") {
        "服务拒绝访问，请检查模型授权、服务地址和账户可用范围。"
    } else if s.contains("model not found")
        || s.contains("model_not_found")
        || s.contains("unknown model")
        || s.contains("model is not supported when using")
    {
        "模型不可用，请重新探测并选择有效模型。"
    } else if s.contains("429") || s.contains("rate limit") {
        "服务限流，请稍后重试。"
    } else if [
        "timed out",
        "timeout",
        "network",
        "connection refused",
        "connection reset",
        "dns",
        "fetch failed",
        "超时",
    ]
    .iter()
    .any(|t| s.contains(t))
    {
        "连接失败或超时，请检查网络、代理与超时设置。"
    } else {
        ""
    };
    format!(
        "{cli_id} · {advice}{}",
        crate::privacy::text(raw)
            .chars()
            .take(420)
            .collect::<String>()
    )
}

fn emit_session_ready(
    cb: &Option<crate::pipeline::ProgressCallback>,
    bot_id: &str,
    sess: &RunCliSession,
) {
    crate::pipeline::emit_progress(
        cb,
        bot_id,
        "session",
        format!("{} 会话已建立", sess.cli_id),
        serde_json::to_string(sess).ok(),
    );
}

/// O(1) tail whitespace compaction: slices at most `~(max_chars * 4 + 128)` trailing UTF-8 bytes
/// before splitting whitespace, avoiding O(N^2) rescans on growing 500KB streaming buffers.
fn tail_clip_compact(raw: &str, max_chars: usize) -> String {
    let tail_budget = max_chars.saturating_mul(4).saturating_add(128);
    let (clipped_prefix, slice) = if raw.len() > tail_budget {
        let mut start = raw.len() - tail_budget;
        while start < raw.len() && !raw.is_char_boundary(start) {
            start += 1;
        }
        (true, &raw[start..])
    } else {
        (false, raw)
    };
    let compact = slice.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = compact.chars().count();
    if !clipped_prefix && count <= max_chars {
        compact
    } else {
        let skip = count.saturating_sub(max_chars.saturating_sub(1));
        let tail: String = compact.chars().skip(skip).collect();
        format!("…{tail}")
    }
}

fn extract_tool_result_preview(block: &serde_json::Value) -> (bool, Option<String>) {
    let is_err = block["is_error"] == true || block["isError"] == true;
    let raw = block
        .as_str()
        .map(str::to_string)
        .or_else(|| block["content"].as_str().map(str::to_string))
        .or_else(|| {
            block["content"].as_array().map(|arr| {
                arr.iter()
                    .filter_map(|item| item["text"].as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
        })
        .unwrap_or_default();
    let trimmed = raw.trim();
    let preview = (!trimmed.is_empty()).then(|| clip_compact(trimmed, 220));
    (is_err, preview)
}

fn extract_pi_message_text(msg: &serde_json::Value) -> Option<String> {
    let content = msg["content"].as_array()?;
    let joined = content
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    (!joined.trim().is_empty()).then_some(joined)
}

pub async fn execute_cli(req: CliExecRequest<'_>) -> anyhow::Result<CliExecResult> {
    use crate::pipeline::emit_progress;
    use anyhow::{bail, Context};

    let cli_id = req.runtime.cli_id.trim();
    if !supports_execution(cli_id) {
        bail!("运行时「{cli_id}」尚未接入后台执行");
    }
    let instruction = req.instruction.trim();
    if instruction.is_empty() {
        bail!("任务指令为空");
    }

    let path = std::env::var("PATH").unwrap_or_default();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let full_path = augmented_path(&path, &home);
    let binary = if !req.runtime.command.trim().is_empty() {
        let cmd = req.runtime.command.trim();
        resolve_runtime_command(cmd, &full_path).unwrap_or_else(|| PathBuf::from(cmd))
    } else {
        AGENT_CLIS
            .iter()
            .find(|&&(id, _, _)| id == cli_id)
            .and_then(|&(_, _, names)| names.iter().find_map(|name| find_in_path(name, &full_path)))
            .with_context(|| format!("找不到 CLI「{cli_id}」"))?
    };

    let isolated_cwd = req.cwd.is_none().then(tempfile::tempdir).transpose()?;
    let cwd = req
        .cwd
        .or_else(|| isolated_cwd.as_ref().map(|dir| dir.path()))
        .context("缺少 Agent 工作目录")?;
    let cwd_str = cwd.to_string_lossy().into_owned();
    let session_hint = if req.text_only {
        String::new()
    } else if cli_id == "gemini" {
        generate_uuid_v4()
    } else if cli_id == "pi" {
        if let Some(sess_dir) = req.session_dir {
            std::fs::create_dir_all(sess_dir)?;
            crate::privacy::enforce_private_file(sess_dir);
            let uid = generate_uuid_v4();
            sess_dir
                .join(format!("pi-session-{}.jsonl", &uid[..8]))
                .to_string_lossy()
                .into_owned()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    struct PiSessionGuard {
        path: Option<PathBuf>,
        cancel: Option<crate::scheduler::CancelToken>,
    }
    impl Drop for PiSessionGuard {
        fn drop(&mut self) {
            if let Some(path) = self.path.take() {
                let cancelled = self.cancel.as_ref().is_some_and(|c| c.is_cancelled());
                if cancelled && std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false) {
                    crate::privacy::enforce_private_file(&path);
                } else {
                    remove_pi_session_file(&path);
                }
            }
        }
    }
    let mut pi_session_guard = PiSessionGuard {
        path: (cli_id == "pi" && !session_hint.is_empty()).then(|| PathBuf::from(&session_hint)),
        cancel: req.cancel.clone(),
    };

    let args = build_headless_cli_args(
        cli_id,
        &req.runtime.model,
        req.system_prompt,
        instruction,
        req.text_only,
        &session_hint,
    );

    let mut cmd = Command::new(&binary);
    let mut cli_env = req.env.clone();
    if cli_id == "claude" {
        cli_env.extend(claude_profile(&home, &binary, &full_path, &req.env));
    }
    let sensitive_values: Vec<_> = cli_env
        .iter()
        .filter(|(k, _)| crate::privacy::sensitive(k))
        .map(|(_, v)| v.as_str())
        .collect();
    let clean = |value: &str| crate::privacy::output(value, sensitive_values.iter().copied());
    cmd.args(&args)
        .envs(&cli_env)
        .env("PATH", &full_path)
        .env("CI", "1")
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.current_dir(cwd);
    let (mut child, mut process) = crate::child_process::ChildProcess::spawn(&mut cmd)
        .with_context(|| format!("{cli_id} 启动失败，请检查安装路径并重新探测 CLI"))?;

    if !req.text_only {
        let model_hint = req.runtime.model.trim();
        let label = if model_hint.is_empty() || model_hint == "default" {
            format!("准备启动 {cli_id}")
        } else {
            format!("准备启动 {cli_id} ({model_hint})")
        };
        emit_progress(&req.progress, req.bot_id, "prepare", label, None);
    }

    let mut session: Option<RunCliSession> =
        if !req.text_only && !session_hint.is_empty() && matches!(cli_id, "gemini" | "pi") {
            let sess = RunCliSession {
                cli_id: cli_id.to_string(),
                session_id: session_hint,
                cwd: cwd_str.clone(),
                model: req.runtime.model.trim().to_string(),
            };
            // For `pi`, wait until `pi` actually flushes the `.jsonl` file to disk before
            // advertising takeover-readiness so clicking takeover right away never races disk I/O.
            if cli_id != "pi" {
                emit_session_ready(&req.progress, req.bot_id, &sess);
            }
            Some(sess)
        } else {
            None
        };
    let mut pi_session_emitted = false;

    let stream_json =
        !req.text_only && matches!(cli_id, "claude" | "codex" | "agy" | "pi" | "gemini");
    let stderr_progress = !req.text_only && !stream_json;
    let progress_for_err = req.progress.clone();
    let bot_id_for_err = req.bot_id.to_string();
    let stderr_redactor = crate::privacy::Redactor::new(
        cli_env
            .iter()
            .filter(|(k, _)| crate::privacy::sensitive(k))
            .map(|(_, v)| v.as_str()),
    );
    let stderr_task = child.stderr.take().map(|err| {
        tokio::spawn(async move {
            let mut buf = String::new();
            let mut lines = BufReader::new(err).lines();
            let mut last_emit = std::time::Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(std::time::Instant::now);
            while let Ok(Some(line)) = lines.next_line().await {
                let line = stderr_redactor.redact(&line);
                if buf.len() < 256 * 1024 {
                    buf.push_str(&line);
                    buf.push('\n');
                }
                if stderr_progress {
                    let clean = clip_compact(line.trim(), 160);
                    if !clean.is_empty() && last_emit.elapsed() >= Duration::from_millis(200) {
                        last_emit = std::time::Instant::now();
                        emit_progress(&progress_for_err, &bot_id_for_err, "cli", clean, None);
                    }
                }
            }
            buf
        })
    });

    if !stream_json && !req.text_only {
        emit_progress(
            &req.progress,
            req.bot_id,
            "cli",
            format!("正在运行 {cli_id}"),
            None,
        );
    }

    let deadline = req
        .timeout_seconds
        .filter(|&s| s > 0)
        .map(|s| tokio::time::Instant::now() + Duration::from_secs(s));

    let mut stream_texts = Vec::new();
    let mut agy_delta_buf = String::new();
    let mut thinking_buf = String::new();
    let mut fallback_lines = Vec::new();
    let mut stream_result: Option<String> = None;
    let mut tool_events = Vec::new();
    let mut stream_error: Option<String> = None;
    let mut last_out_emit = std::time::Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);
    let mut last_reason_emit = last_out_emit;

    let preserve_pi_session_if_written = |guard: &mut PiSessionGuard| {
        if let Some(path) = guard.path.as_ref() {
            if std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false) {
                if let Some(kept) = guard.path.take() {
                    crate::privacy::enforce_private_file(&kept);
                }
            }
        }
    };

    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        loop {
            let next_line = match (&req.cancel, deadline) {
                (Some(cancel), Some(dl)) => tokio::select! {
                    res = lines.next_line() => res,
                    _ = cancel.cancelled() => {
                        drop(process);
                        let _ = child.kill().await;
                        preserve_pi_session_if_written(&mut pi_session_guard);
                        bail!("任务已手动停止");
                    }
                    _ = tokio::time::sleep_until(dl) => {
                        drop(process);
                        let _ = child.kill().await;
                        bail!("{}",actionable_error(cli_id,"执行超时"));
                    }
                },
                (Some(cancel), None) => tokio::select! {
                    res = lines.next_line() => res,
                    _ = cancel.cancelled() => {
                        drop(process);
                        let _ = child.kill().await;
                        preserve_pi_session_if_written(&mut pi_session_guard);
                        bail!("任务已手动停止");
                    }
                },
                (None, Some(dl)) => tokio::select! {
                    res = lines.next_line() => res,
                    _ = tokio::time::sleep_until(dl) => {
                        drop(process);
                        let _ = child.kill().await;
                        bail!("{}",actionable_error(cli_id,"执行超时"));
                    }
                },
                (None, None) => lines.next_line().await,
            };
            let Ok(Some(raw_line)) = next_line else {
                break;
            };
            if stream_json {
                let stripped = raw_line.trim();
                if stripped.is_empty() {
                    continue;
                }
                let Ok(mut ev) = serde_json::from_str::<Value>(stripped) else {
                    fallback_lines.push(clean(&raw_line));
                    continue;
                };
                if !ev.is_object() {
                    fallback_lines.push(clean(&raw_line));
                    continue;
                }
                redact_json_value(&mut ev, &clean);
                if cli_id == "codex" {
                    match ev["type"].as_str() {
                        Some("thread.started") => {
                            if let Some(tid) = ev["thread_id"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                if session.is_none() {
                                    let sess = RunCliSession {
                                        cli_id: cli_id.to_string(),
                                        session_id: tid.to_string(),
                                        cwd: cwd_str.clone(),
                                        model: req.runtime.model.trim().to_string(),
                                    };
                                    emit_session_ready(&req.progress, req.bot_id, &sess);
                                    session = Some(sess);
                                }
                            } else {
                                emit_progress(
                                    &req.progress,
                                    req.bot_id,
                                    "cli",
                                    "Codex 会话已建立",
                                    None,
                                );
                            }
                        }
                        Some(ev_type @ ("item.started" | "item.completed")) => {
                            let item = &ev["item"];
                            if ev_type == "item.completed" && tool_events.len() < 40 {
                                if let Some(
                                    kind @ ("command_execution" | "mcp_tool_call" | "file_change"
                                    | "web_search"),
                                ) = item["type"].as_str()
                                {
                                    let detail = codex_item_detail(kind, item);
                                    tool_events.push(format_tool_event(
                                        "completed",
                                        kind,
                                        detail.as_deref(),
                                        &clean,
                                    ));
                                }
                            }
                            match item["type"].as_str() {
                                Some("agent_message") if ev_type == "item.completed" => {
                                    if let Some(t) = item["text"]
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                    {
                                        stream_texts.push(t.to_string());
                                        emit_progress(
                                            &req.progress,
                                            req.bot_id,
                                            "output",
                                            "正在生成内容",
                                            Some(clip_compact(t, 280)),
                                        );
                                    }
                                }
                                Some("command_execution") => {
                                    let cmd_str = item["command"]
                                        .as_str()
                                        .map(|s| clip_compact(s, 220))
                                        .filter(|s| !s.is_empty());
                                    if ev_type == "item.started" {
                                        emit_progress(
                                            &req.progress,
                                            req.bot_id,
                                            "tool",
                                            "执行命令",
                                            cmd_str,
                                        );
                                    } else {
                                        let exit_code = item["exit_code"].as_i64();
                                        let out_preview = item["aggregated_output"]
                                            .as_str()
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(|s| tail_clip_compact(s, 220));
                                        let msg = match exit_code {
                                            Some(0) | None => "命令已返回".to_string(),
                                            Some(c) => format!("命令退出（exit {c}）"),
                                        };
                                        let phase = if exit_code.is_some_and(|c| c != 0) {
                                            "error"
                                        } else {
                                            "tool"
                                        };
                                        let detail = match (cmd_str, out_preview) {
                                            (Some(c), Some(o)) => Some(format!("{c} → {o}")),
                                            (Some(c), None) => Some(c),
                                            (None, Some(o)) => Some(o),
                                            (None, None) => None,
                                        };
                                        emit_progress(&req.progress, req.bot_id, phase, msg, detail);
                                    }
                                }
                                Some(kind @ ("file_change" | "mcp_tool_call" | "web_search")) => {
                                    let label = match (kind, ev_type) {
                                        ("file_change", "item.started") => "修改文件",
                                        ("file_change", _) => "文件已变更",
                                        ("mcp_tool_call", "item.started") => "调用 MCP 工具",
                                        ("mcp_tool_call", _) => "MCP 工具已返回",
                                        ("web_search", "item.started") => "检索信息",
                                        _ => "检索已返回",
                                    };
                                    let detail = codex_item_detail(kind, item)
                                        .map(|s| clip_compact(&s, 220));
                                    emit_progress(&req.progress, req.bot_id, "tool", label, detail);
                                }
                                Some("reasoning") => {
                                    let text = item["text"]
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(|s| clip_compact(s, 200));
                                    if text.is_some()
                                        || last_reason_emit.elapsed() >= Duration::from_millis(250)
                                    {
                                        last_reason_emit = std::time::Instant::now();
                                        emit_progress(
                                            &req.progress,
                                            req.bot_id,
                                            "cli",
                                            "推理分析",
                                            text,
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                        Some("error") => {
                            if let Some(msg) = ev["message"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                stream_error = Some(msg.to_string());
                                emit_progress(
                                    &req.progress,
                                    req.bot_id,
                                    "error",
                                    "执行出错",
                                    Some(clip_compact(msg, 220)),
                                );
                            }
                        }
                        _ => {}
                    }
                } else if cli_id == "agy" {
                    if session.is_none() {
                        if let Some(sid) = ev["conversation_id"]
                            .as_str()
                            .or_else(|| ev["step_update"]["conversation_id"].as_str())
                            .or_else(|| ev["result"]["conversation_id"].as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            let sess = RunCliSession {
                                cli_id: cli_id.to_string(),
                                session_id: sid.to_string(),
                                cwd: cwd_str.clone(),
                                model: req.runtime.model.trim().to_string(),
                            };
                            emit_session_ready(&req.progress, req.bot_id, &sess);
                            session = Some(sess);
                        }
                    }
                    match ev["event"].as_str() {
                        Some("init") => {
                            let used = ev["init"]["model"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .or_else(|| {
                                    (!req.runtime.model.trim().is_empty())
                                        .then_some(req.runtime.model.trim())
                                })
                                .unwrap_or("默认模型");
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "cli",
                                format!("{cli_id} 已启动（{used}）"),
                                None,
                            );
                        }
                        Some("step_update") => {
                            let step = &ev["step_update"];
                            let step_type = step["step_type"].as_str().unwrap_or("");
                            let step_state = step["state"].as_str().unwrap_or("");
                            match step_type {
                                "agent_response" => {
                                    if let Some(delta) = step["text_delta"].as_str() {
                                        if !delta.is_empty() {
                                            agy_delta_buf.push_str(delta);
                                            if last_out_emit.elapsed() >= Duration::from_millis(150) {
                                                last_out_emit = std::time::Instant::now();
                                                let preview =
                                                    tail_clip_compact(agy_delta_buf.trim(), 260);
                                                if !preview.is_empty() {
                                                    emit_progress(
                                                        &req.progress,
                                                        req.bot_id,
                                                        "output",
                                                        "正在生成内容",
                                                        Some(preview),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                                "thinking" | "thought" => {
                                    if last_reason_emit.elapsed() >= Duration::from_millis(250) {
                                        last_reason_emit = std::time::Instant::now();
                                        let preview = step["text_delta"]
                                            .as_str()
                                            .or_else(|| step["summary"].as_str())
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(|s| clip_compact(s, 200));
                                        emit_progress(
                                            &req.progress,
                                            req.bot_id,
                                            "cli",
                                            "推理分析",
                                            preview,
                                        );
                                    }
                                }
                                "" | "user_input" => {}
                                other => {
                                    let tool_name = step["tool_name"]
                                        .as_str()
                                        .or_else(|| step["tool"].as_str())
                                        .unwrap_or(other);
                                    let detail = agy_step_detail(step);
                                    if step_state == "DONE" && tool_events.len() < 40 {
                                        tool_events.push(format_tool_event(
                                            "completed",
                                            tool_name,
                                            detail.as_deref(),
                                            &clean,
                                        ));
                                    }
                                    let msg = if step_state == "DONE" {
                                        format!("工具 {tool_name} 已返回")
                                    } else {
                                        format!("调用工具 {tool_name}")
                                    };
                                    emit_progress(
                                        &req.progress,
                                        req.bot_id,
                                        "tool",
                                        msg,
                                        detail.map(|s| clip_compact(&s, 220)),
                                    );
                                }
                            }
                        }
                        Some("result") => {
                            let res = &ev["result"];
                            let failed = res["status"]
                                .as_str()
                                .is_some_and(|s| !s.eq_ignore_ascii_case("SUCCESS"))
                                || res["is_error"] == true;
                            if failed {
                                let msg = res["error"]
                                    .as_str()
                                    .or_else(|| res["message"].as_str())
                                    .or_else(|| res["response"].as_str())
                                    .unwrap_or("agy 执行失败");
                                stream_error = Some(msg.to_string());
                            } else if let Some(text) = res["response"]
                                .as_str()
                                .or_else(|| res["text"].as_str())
                                .filter(|s| !s.trim().is_empty())
                            {
                                stream_result = Some(text.to_string());
                            }
                        }
                        Some("error") => {
                            let msg = ev["error"]
                                .as_str()
                                .or_else(|| ev["error"]["message"].as_str())
                                .or_else(|| ev["message"].as_str())
                                .unwrap_or("agy 执行出错");
                            stream_error = Some(msg.to_string());
                        }
                        _ => {}
                    }
                } else if cli_id == "pi" {
                    if !pi_session_emitted {
                        if let Some(sess) = session.as_ref() {
                            if std::fs::metadata(&sess.session_id)
                                .map(|m| m.len() > 0)
                                .unwrap_or(false)
                            {
                                emit_session_ready(&req.progress, req.bot_id, sess);
                                pi_session_emitted = true;
                            }
                        }
                    }
                    match ev["type"].as_str() {
                        Some("session") => {
                            let model_trimmed = req.runtime.model.trim();
                            let used = if model_trimmed.is_empty() {
                                "默认模型"
                            } else {
                                model_trimmed
                            };
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "cli",
                                format!("pi 已启动（{used}）"),
                                None,
                            );
                        }
                        Some("message_update") => {
                            let ame = &ev["assistantMessageEvent"];
                            match ame["type"].as_str() {
                                Some("text_delta") => {
                                    if let Some(delta) =
                                        ame["delta"].as_str().filter(|s| !s.is_empty())
                                    {
                                        agy_delta_buf.push_str(delta);
                                        if last_out_emit.elapsed() >= Duration::from_millis(150) {
                                            last_out_emit = std::time::Instant::now();
                                            let preview = tail_clip_compact(&agy_delta_buf, 280);
                                            if !preview.is_empty() {
                                                emit_progress(
                                                    &req.progress,
                                                    req.bot_id,
                                                    "output",
                                                    "正在生成内容",
                                                    Some(preview),
                                                );
                                            }
                                        }
                                    }
                                }
                                Some("thinking_delta") => {
                                    if let Some(delta) =
                                        ame["delta"].as_str().filter(|s| !s.is_empty())
                                    {
                                        thinking_buf.push_str(delta);
                                        if last_reason_emit.elapsed() >= Duration::from_millis(250)
                                        {
                                            last_reason_emit = std::time::Instant::now();
                                            let preview = tail_clip_compact(&thinking_buf, 200);
                                            if !preview.is_empty() {
                                                emit_progress(
                                                    &req.progress,
                                                    req.bot_id,
                                                    "cli",
                                                    "推理分析",
                                                    Some(preview),
                                                );
                                            }
                                        }
                                    }
                                }
                                Some("error") => {
                                    let msg = ame["error"]["errorMessage"]
                                        .as_str()
                                        .or_else(|| ame["reason"].as_str())
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("pi 执行出错");
                                    stream_error = Some(msg.to_string());
                                    emit_progress(
                                        &req.progress,
                                        req.bot_id,
                                        "error",
                                        "执行出错",
                                        Some(clip_compact(msg, 220)),
                                    );
                                }
                                _ => {}
                            }
                        }
                        Some("tool_execution_start") => {
                            let name = ev["toolName"].as_str().unwrap_or("tool");
                            let detail = summarize_tool_input(&ev["args"]);
                            if tool_events.len() < 40 {
                                tool_events.push(format_tool_event(
                                    "requested",
                                    name,
                                    detail.as_deref(),
                                    &clean,
                                ));
                            }
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "tool",
                                format!("调用工具 {name}"),
                                detail,
                            );
                        }
                        Some("tool_execution_update") => {
                            if last_out_emit.elapsed() >= Duration::from_millis(250) {
                                let name = ev["toolName"].as_str().unwrap_or("tool");
                                let (_, preview) = extract_tool_result_preview(&ev["partialResult"]);
                                if let Some(preview) = preview {
                                    last_out_emit = std::time::Instant::now();
                                    emit_progress(
                                        &req.progress,
                                        req.bot_id,
                                        "tool",
                                        format!("工具 {name} 执行中"),
                                        Some(preview),
                                    );
                                }
                            }
                        }
                        Some("tool_execution_end") => {
                            let name = ev["toolName"].as_str().unwrap_or("tool");
                            let (res_err, preview) = extract_tool_result_preview(&ev["result"]);
                            let is_err = ev["isError"] == true || res_err;
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                if is_err { "error" } else { "tool" },
                                if is_err {
                                    format!("工具 {name} 返回错误")
                                } else {
                                    format!("工具 {name} 已返回")
                                },
                                preview,
                            );
                        }
                        Some("message_end") => {
                            let msg = &ev["message"];
                            if msg["role"].as_str() == Some("assistant") {
                                let stop_reason = msg["stopReason"].as_str().unwrap_or("");
                                if matches!(stop_reason, "error" | "aborted") {
                                    let err_text = msg["errorMessage"]
                                        .as_str()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(str::to_string)
                                        .unwrap_or_else(|| format!("pi 请求失败 ({stop_reason})"));
                                    stream_error = Some(err_text.clone());
                                    emit_progress(
                                        &req.progress,
                                        req.bot_id,
                                        "error",
                                        "执行出错",
                                        Some(clip_compact(&err_text, 220)),
                                    );
                                } else if let Some(text) = extract_pi_message_text(msg) {
                                    stream_result = Some(text);
                                }
                                agy_delta_buf.clear();
                                thinking_buf.clear();
                            }
                        }
                        Some("agent_end") if stream_result.is_none() => {
                            if let Some(msgs) = ev["messages"].as_array() {
                                if let Some(last_assistant) = msgs
                                    .iter()
                                    .rev()
                                    .find(|m| m["role"].as_str() == Some("assistant"))
                                {
                                    let stop_reason =
                                        last_assistant["stopReason"].as_str().unwrap_or("");
                                    if matches!(stop_reason, "error" | "aborted")
                                        && stream_error.is_none()
                                    {
                                        let err_text = last_assistant["errorMessage"]
                                            .as_str()
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_string)
                                            .unwrap_or_else(|| {
                                                format!("pi 请求失败 ({stop_reason})")
                                            });
                                        stream_error = Some(err_text);
                                    } else if let Some(text) =
                                        extract_pi_message_text(last_assistant)
                                    {
                                        stream_result = Some(text);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                } else if cli_id == "gemini" {
                    match ev["type"].as_str() {
                        Some("init") => {
                            if let Some(sid) = ev["session_id"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                let changed = session
                                    .as_ref()
                                    .map(|s| s.session_id != sid)
                                    .unwrap_or(true);
                                if changed {
                                    let sess = RunCliSession {
                                        cli_id: cli_id.to_string(),
                                        session_id: sid.to_string(),
                                        cwd: cwd_str.clone(),
                                        model: req.runtime.model.trim().to_string(),
                                    };
                                    emit_session_ready(&req.progress, req.bot_id, &sess);
                                    session = Some(sess);
                                }
                            }
                            let used = ev["model"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .or_else(|| {
                                    (!req.runtime.model.trim().is_empty())
                                        .then_some(req.runtime.model.trim())
                                })
                                .unwrap_or("默认模型");
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "cli",
                                format!("gemini 已启动（{used}）"),
                                None,
                            );
                        }
                        Some("message") => {
                            if ev["role"].as_str() == Some("assistant") {
                                if let Some(content) =
                                    ev["content"].as_str().filter(|s| !s.is_empty())
                                {
                                    agy_delta_buf.push_str(content);
                                    if last_out_emit.elapsed() >= Duration::from_millis(150) {
                                        last_out_emit = std::time::Instant::now();
                                        let preview = tail_clip_compact(&agy_delta_buf, 280);
                                        if !preview.is_empty() {
                                            emit_progress(
                                                &req.progress,
                                                req.bot_id,
                                                "output",
                                                "正在生成内容",
                                                Some(preview),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        Some("tool_use") => {
                            if !agy_delta_buf.trim().is_empty() {
                                stream_texts.push(std::mem::take(&mut agy_delta_buf));
                            } else {
                                agy_delta_buf.clear();
                            }
                            let name = ev["tool_name"].as_str().unwrap_or("tool");
                            let detail = summarize_tool_input(&ev["parameters"]);
                            if tool_events.len() < 40 {
                                tool_events.push(format_tool_event(
                                    "requested",
                                    name,
                                    detail.as_deref(),
                                    &clean,
                                ));
                            }
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "tool",
                                format!("调用工具 {name}"),
                                detail,
                            );
                        }
                        Some("tool_result") => {
                            let is_err = ev["status"].as_str() == Some("error");
                            let raw_preview = if is_err {
                                ev["error"]["message"]
                                    .as_str()
                                    .or_else(|| ev["output"].as_str())
                            } else {
                                ev["output"].as_str()
                            };
                            let preview = raw_preview
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(|s| clip_compact(s, 220));
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                if is_err { "error" } else { "tool" },
                                if is_err {
                                    "工具返回错误"
                                } else {
                                    "工具已返回结果"
                                },
                                preview,
                            );
                        }
                        Some("error") => {
                            let severity = ev["severity"].as_str().unwrap_or("error");
                            let msg = ev["message"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .unwrap_or("gemini 执行出错");
                            let is_fatal = severity == "error";
                            if is_fatal {
                                stream_error = Some(msg.to_string());
                            }
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                if is_fatal { "error" } else { "cli" },
                                if is_fatal { "执行出错" } else { "执行警告" },
                                Some(clip_compact(msg, 220)),
                            );
                        }
                        Some("result") => {
                            if !agy_delta_buf.trim().is_empty() {
                                stream_result = Some(std::mem::take(&mut agy_delta_buf));
                            }
                            if ev["status"].as_str() == Some("error") && stream_error.is_none() {
                                stream_error = Some("gemini 执行失败".to_string());
                            }
                        }
                        _ => {}
                    }
                } else {
                    if session.is_none() {
                        if let Some(sid) = ev["session_id"]
                            .as_str()
                            .or_else(|| ev["conversation_id"].as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            let sess = RunCliSession {
                                cli_id: cli_id.to_string(),
                                session_id: sid.to_string(),
                                cwd: cwd_str.clone(),
                                model: req.runtime.model.trim().to_string(),
                            };
                            emit_session_ready(&req.progress, req.bot_id, &sess);
                            session = Some(sess);
                        }
                    }
                    match ev["type"].as_str() {
                        Some("system") if ev["subtype"] == "init" => {
                            let used = ev["model"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .or_else(|| {
                                    (!req.runtime.model.trim().is_empty())
                                        .then_some(req.runtime.model.trim())
                                })
                                .unwrap_or("默认模型");
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "cli",
                                format!("{cli_id} 已启动（{used}）"),
                                None,
                            );
                        }
                        Some("assistant") => {
                            if let Some(blocks) = ev["message"]["content"].as_array() {
                                for block in blocks {
                                    match block["type"].as_str() {
                                        Some("tool_use") => {
                                            let name = block["name"].as_str().unwrap_or("tool");
                                            let input_summary =
                                                summarize_tool_input(&block["input"]);
                                            if tool_events.len() < 40 {
                                                tool_events.push(format_tool_event(
                                                    "requested",
                                                    name,
                                                    input_summary.as_deref(),
                                                    &clean,
                                                ));
                                            }
                                            emit_progress(
                                                &req.progress,
                                                req.bot_id,
                                                "tool",
                                                format!("调用工具 {name}"),
                                                input_summary.map(|s| clip_compact(&s, 220)),
                                            );
                                        }
                                        Some("thinking") => {
                                            if last_reason_emit.elapsed()
                                                >= Duration::from_millis(200)
                                            {
                                                last_reason_emit = std::time::Instant::now();
                                                let preview = block["thinking"]
                                                    .as_str()
                                                    .map(str::trim)
                                                    .filter(|s| !s.is_empty())
                                                    .map(|s| clip_compact(s, 200));
                                                emit_progress(
                                                    &req.progress,
                                                    req.bot_id,
                                                    "cli",
                                                    "推理分析",
                                                    preview,
                                                );
                                            }
                                        }
                                        Some("text") => {
                                            if let Some(t) = block["text"]
                                                .as_str()
                                                .map(str::trim)
                                                .filter(|s| !s.is_empty())
                                            {
                                                stream_texts.push(t.to_string());
                                                if last_out_emit.elapsed()
                                                    >= Duration::from_millis(120)
                                                {
                                                    last_out_emit = std::time::Instant::now();
                                                    emit_progress(
                                                        &req.progress,
                                                        req.bot_id,
                                                        "output",
                                                        "正在生成内容",
                                                        Some(clip_compact(t, 280)),
                                                    );
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        Some("user") => {
                            if let Some(arr) = ev["message"]["content"].as_array() {
                                for block in arr.iter().filter(|b| b["type"] == "tool_result") {
                                    let (is_err, preview) = extract_tool_result_preview(block);
                                    emit_progress(
                                        &req.progress,
                                        req.bot_id,
                                        if is_err { "error" } else { "tool" },
                                        if is_err {
                                            "工具返回错误"
                                        } else {
                                            "工具已返回结果"
                                        },
                                        preview,
                                    );
                                }
                            }
                        }
                        Some("result") => {
                            if ev["is_error"] == true {
                                if let Some(msg) = ev["result"].as_str() {
                                    stream_error = Some(msg.to_string());
                                }
                            } else if let Some(res) = ev["result"].as_str() {
                                stream_result = Some(res.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            } else {
                let redacted = clean(&raw_line);
                fallback_lines.push(redacted.clone());
                if !req.text_only {
                    let preview = clip_compact(redacted.trim(), 160);
                    if !preview.is_empty() && last_out_emit.elapsed() >= Duration::from_millis(200) {
                        last_out_emit = std::time::Instant::now();
                        emit_progress(&req.progress, req.bot_id, "output", preview, None);
                    }
                }
            }
        }
    }

    let status = match (&req.cancel, deadline) {
        (Some(cancel), Some(dl)) => tokio::select! {
            res = child.wait() => res.context("等待 Agent 进程失败")?,
            _ = cancel.cancelled() => {
                drop(process);
                let _ = child.kill().await;
                preserve_pi_session_if_written(&mut pi_session_guard);
                bail!("任务已手动停止");
            }
            _ = tokio::time::sleep_until(dl) => {
                drop(process);
                let _ = child.kill().await;
                bail!("{}",actionable_error(cli_id,"执行超时"));
            }
        },
        (Some(cancel), None) => tokio::select! {
            res = child.wait() => res.context("等待 Agent 进程失败")?,
            _ = cancel.cancelled() => {
                drop(process);
                let _ = child.kill().await;
                preserve_pi_session_if_written(&mut pi_session_guard);
                bail!("任务已手动停止");
            }
        },
        (None, Some(dl)) => tokio::select! {
            res = child.wait() => res.context("等待 Agent 进程失败")?,
            _ = tokio::time::sleep_until(dl) => {
                drop(process);
                let _ = child.kill().await;
                bail!("{}",actionable_error(cli_id,"执行超时"));
            }
        },
        (None, None) => child.wait().await.context("等待 Agent 进程失败")?,
    };
    let stderr = match stderr_task {
        Some(h) => match deadline {
            Some(dl) => tokio::time::timeout_at(dl, h)
                .await
                .context("Agent 执行超时")?
                .unwrap_or_default(),
            None => h.await.unwrap_or_default(),
        },
        None => String::new(),
    };
    process.disarm();
    if !req.text_only {
        emit_progress(&req.progress, req.bot_id, "complete", "CLI 已返回", None);
    }

    if let Some(err) = stream_error {
        bail!("{}", actionable_error(cli_id, &clean(&err)));
    }
    let fallback_joined = fallback_lines.join("\n");
    if !status.success() {
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "-".to_string());
        let detail = cli_failure_detail(cli_id, &stderr, &fallback_joined);
        bail!(
            "{}",
            actionable_error(cli_id, &format!("退出码 {code} · {}", clean(&detail)))
        );
    }

    let text = if stream_json {
        stream_result
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if !agy_delta_buf.trim().is_empty() {
                    agy_delta_buf
                } else if !stream_texts.is_empty() {
                    stream_texts.join("\n\n")
                } else {
                    fallback_joined
                }
            })
            .trim()
            .to_string()
    } else {
        fallback_joined.trim().to_string()
    };

    if text.is_empty() {
        bail!("本机 CLI {cli_id} 未返回文本");
    }
    if let Some(path) = pi_session_guard.path.take() {
        crate::privacy::enforce_private_file(&path);
    }
    Ok(CliExecResult {
        text: clean(&text),
        tool_events,
        session,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_model_list() {
        let jsonl = r#"{"type":"system","subtype":"init"}
{"type":"control_response","response":{"subtype":"success","request_id":"x","response":{"models":[{"value":"opus","resolvedModel":"m-1","displayName":"Opus","description":"Best for everyday"},{"value":"sonnet","displayName":"Sonnet"}]}}}"#;
        let models = claude_models(&serde_json::from_str(jsonl.lines().last().unwrap()).unwrap());
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "opus");
        assert_eq!(models[0].label, "Opus");
        assert_eq!(models[1].id, "sonnet");
        assert_eq!(models[1].description, "");
    }

    #[test]
    fn old_cli_error_yields_no_models() {
        let jsonl = r#"{"type":"control_response","response":{"subtype":"error","error":"unknown subtype"}}"#;
        assert!(
            claude_models(&serde_json::from_str(jsonl.lines().last().unwrap()).unwrap()).is_empty()
        );
    }

    #[test]
    fn model_catalogs_keep_provider_ids_and_override_labels() {
        let json =
            json!([{"id": "catalog-id", "model": "execution-id", "displayName": "Friendly"}]);
        let rows = json_models(&json, &["model", "id"], &["displayName"]);
        assert_eq!(rows[0].id, "execution-id");
        assert_eq!(rows[0].label, "Friendly");

        let rows = agy_models("Fetching available models...\nmodel-high\tModel (High)\n\r⠋ Fetching...\rgemini-4-neon-high             Gemini 4 Neon (High)");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "model-high");
        assert_eq!(rows[0].label, "Model (High)");
        assert_eq!(rows[1].id, "gemini-4-neon-high");
        assert_eq!(rows[1].label, "Gemini 4 Neon (High)");

        let rows = pi_models(
            "notice before table\nprovider model context max-out\ncustom vendor/model 128K 16K",
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "custom/vendor/model");
    }

    #[test]
    fn finds_executable_on_path() {
        let dir = std::env::temp_dir().join(format!("faro_path_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("some-agent");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("/nonexistent:{}", dir.display());
        assert_eq!(find_in_path("some-agent", &path), Some(bin));
        assert_eq!(find_in_path("no-such-agent", &path), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 真机自检：`cargo test -p faro_core -- --ignored probe_real_agent_clis --nocapture`
    #[tokio::test]
    #[ignore]
    async fn probe_real_agent_clis() {
        let path = std::env::var("PATH").unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        let found = detect_agent_clis(&augmented_path(&path, &home)).await;
        for cli in &found {
            println!(
                "{} -> {} ({}) 模型 {} 个",
                cli.id,
                cli.command,
                cli.version,
                cli.models.len()
            );
            for m in &cli.models {
                println!("    {} · {}", m.id, m.label);
            }
        }
        assert!(!found.is_empty(), "PATH 上一个 Agent CLI 都没探到");
    }

    #[test]
    fn version_line_skips_noise() {
        assert_eq!(
            first_version_line("\n1.2.3 (build 4)\n", ""),
            "1.2.3 (build 4)"
        );
        assert_eq!(first_version_line("", "Usage: foo\nv0.9"), "v0.9");
        assert_eq!(first_version_line("", ""), "");
    }

    #[test]
    fn runtime_command_resolves_path_names_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("claude");
        std::fs::write(&exe, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let full_path = dir.path().to_string_lossy().into_owned();
        // Bare names are looked up on PATH, absolute paths are used as they are.
        assert_eq!(
            resolve_runtime_command("claude", &full_path),
            Some(exe.clone())
        );
        assert_eq!(
            resolve_runtime_command(&exe.to_string_lossy(), ""),
            Some(exe)
        );
        assert_eq!(resolve_runtime_command("faro-missing-cli", &full_path), None);
        assert_eq!(resolve_runtime_command("   ", &full_path), None);
    }

    #[test]
    fn follow_up_prompt_preserves_session_flags_exactly_once() {
        for cli in ["pi", "claude", "agy", "gemini", "codex"] {
            for mut args in [
                interactive_cli_args(cli, "model-a", ""),
                resume_cli_args(cli, "model-a", "example").unwrap(),
            ] {
                let original = args.clone();
                append_interactive_prompt(&mut args, cli, "  ");
                assert_eq!(args, original);
                append_interactive_prompt(&mut args, cli, "为什么？");
                assert_eq!(&args[..original.len()], original);
                assert_eq!(args.len(), original.len() + 2);
                assert_eq!(args.last().unwrap(), "为什么？");
            }
        }
    }

    #[test]
    fn interactive_cli_args_enable_native_cli_permissions() {
        assert_eq!(
            interactive_cli_args("claude", "opus", "hello"),
            vec![
                "--dangerously-skip-permissions",
                "--tools",
                "default",
                "--model",
                "opus",
                "--",
                "hello"
            ]
        );
        assert_eq!(
            interactive_cli_args("gemini", "gemini-2.5-pro", "check"),
            vec![
                "--approval-mode",
                "yolo",
                "--model",
                "gemini-2.5-pro",
                "-i",
                "check"
            ]
        );
        assert_eq!(
            interactive_cli_args("codex", "default", "hi"),
            vec![
                "--dangerously-bypass-approvals-and-sandbox",
                "--search",
                "--",
                "hi"
            ]
        );
        assert_eq!(
            interactive_cli_args("agy", "gemini-4-neon-high", "check"),
            vec![
                "--dangerously-skip-permissions",
                "--model",
                "gemini-4-neon-high",
                "-i",
                "check"
            ]
        );
        assert!(interactive_cli_args("opencode", "", "hi").is_empty());
    }

    #[test]
    fn prepare_explore_dir_writes_markdown_and_json() {
        let dir = tempfile::tempdir().unwrap();
        let legacy_root = dir.path().join("runs/explore");
        let run = crate::models::BotRunRecord {
            id: 42,
            bot_id: "my/bot".into(),
            schedule_id: None,
            trigger_type: "manual".into(),
            started_at: "2026-12-10T10:00:00+08:00".into(),
            finished_at: "2026-12-10T10:00:05+08:00".into(),
            status: "ok".into(),
            digest_date: "2026-12-10".into(),
            window_start: String::new(),
            window_end: String::new(),
            focus_count: 1,
            secondary_count: 0,
            all_sources_failed: false,
            output: crate::models::BotRunOutput {
                kind: "observation".into(),
                title: "Test".into(),
                summary: "1 条结论".into(),
                item_count: 1,
                markdown: "# Report\n\nAll good".into(),
                payload: json!({}),
            },
            deliveries: vec![],
            error: None,
            parent_run_id: None,
            parent_bot_id: None,
            root_run_id: None,
            chain_depth: 0,
        };
        let out_dir = prepare_explore_dir(&legacy_root, "测试 Bot", &run).unwrap();
        assert!(out_dir.ends_with("my_bot_run_42"));
        let md = std::fs::read_to_string(out_dir.join("run.md")).unwrap();
        let json_str = std::fs::read_to_string(out_dir.join("run.json")).unwrap();
        assert!(md.contains("测试 Bot") && md.contains("# Report"));
        assert!(json_str.contains("\"id\": 42"));
        for ctx_file in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
            let content = std::fs::read_to_string(out_dir.join(ctx_file)).unwrap();
            assert!(content.contains("# Report"));
            assert!(content.contains("不要主动重复总结"));
        }
        std::fs::write(out_dir.join("user-notes.txt"), "keep").unwrap();
        remove_legacy_explore_files(dir.path()).unwrap();
        assert!(!out_dir.join("run.json").exists());
        assert!(!out_dir.join("AGENTS.md").exists());
        assert!(out_dir.join("user-notes.txt").is_file());
    }

    #[test]
    fn resume_cli_args_match_each_cli() {
        assert_eq!(
            resume_cli_args("claude", "opus", "sid-1"),
            Some(vec![
                "--dangerously-skip-permissions".into(),
                "--tools".into(),
                "default".into(),
                "--model".into(),
                "opus".into(),
                "--resume".into(),
                "sid-1".into()
            ])
        );
        assert_eq!(
            resume_cli_args("codex", "default", "tid-2"),
            Some(vec![
                "--dangerously-bypass-approvals-and-sandbox".into(),
                "--search".into(),
                "resume".into(),
                "tid-2".into()
            ])
        );
        assert_eq!(
            resume_cli_args("gemini", "", "gid-3"),
            Some(vec![
                "--approval-mode".into(),
                "yolo".into(),
                "--resume".into(),
                "gid-3".into()
            ])
        );
        assert_eq!(
            resume_cli_args("pi", "p/m", "/tmp/s.jsonl"),
            Some(vec![
                "--model".into(),
                "p/m".into(),
                "--session".into(),
                "/tmp/s.jsonl".into()
            ])
        );
        assert_eq!(resume_cli_args("opencode", "", "x"), None);
    }

    #[test]
    fn extract_run_session_reads_observation_session() {
        let run = crate::models::BotRunRecord {
            id: 7,
            bot_id: "b1".into(),
            schedule_id: None,
            trigger_type: "manual".into(),
            started_at: String::new(),
            finished_at: String::new(),
            status: "ok".into(),
            digest_date: String::new(),
            window_start: String::new(),
            window_end: String::new(),
            focus_count: 0,
            secondary_count: 0,
            all_sources_failed: false,
            output: crate::models::BotRunOutput {
                kind: "observation".into(),
                title: String::new(),
                summary: String::new(),
                item_count: 0,
                markdown: String::new(),
                payload: json!({
                    "observations": [{
                        "kind": "agent_text",
                        "payload": {
                            "session": {
                                "cli_id": "claude",
                                "session_id": "abc-123",
                                "cwd": "/tmp/run",
                                "model": "sonnet"
                            }
                        }
                    }]
                }),
            },
            deliveries: vec![],
            error: None,
            parent_run_id: None,
            parent_bot_id: None,
            root_run_id: None,
            chain_depth: 0,
        };
        let sess = extract_run_session(&run).unwrap();
        assert_eq!(sess.cli_id, "claude");
        assert_eq!(sess.session_id, "abc-123");
        assert_eq!(sess.cwd, "/tmp/run");
        assert_eq!(sess.model, "sonnet");
    }

    #[test]
    fn headless_cli_args_preserve_native_cli_permissions() {
        for text_only in [false, true] {
            let claude = build_headless_cli_args("claude", "opus", "sys", "do it", text_only, "");
            assert!(claude
                .iter()
                .any(|arg| arg == "--dangerously-skip-permissions"));
            assert!(claude.windows(2).any(|args| args == ["--tools", "default"]));
            for flag in ["--restricted", "--safe-mode", "--strict-mcp-config"] {
                assert!(!claude.iter().any(|arg| arg == flag));
            }

            let codex = build_headless_cli_args("codex", "gpt-5", "sys", "do it", text_only, "");
            assert!(codex
                .iter()
                .any(|arg| arg == "--dangerously-bypass-approvals-and-sandbox"));
            assert!(codex.iter().any(|arg| arg == "--search"));
            assert!(!codex.iter().any(|arg| arg == "read-only"));

            let gemini = build_headless_cli_args("gemini", "", "sys", "do it", text_only, "u-1");
            assert!(gemini
                .windows(2)
                .any(|args| args == ["--approval-mode", "yolo"]));
            assert_eq!(
                gemini
                    .windows(2)
                    .any(|args| args == ["--output-format", "stream-json"]),
                !text_only
            );

            let agy = build_headless_cli_args("agy", "gemini-4-neon-high", "sys", "do it", text_only, "");
            assert!(agy.iter().any(|arg| arg == "--dangerously-skip-permissions"));
            assert!(agy.iter().any(|arg| arg == "--model=gemini-4-neon-high"));
            assert!(agy.iter().any(|arg| arg == "--print=sys\n\ndo it"));
            if !text_only {
                assert!(agy.windows(2).any(|args| args == ["--output-format", "stream-json"]));
            }

            let pi = build_headless_cli_args("pi", "m", "", "do it", text_only, "/tmp/s.jsonl");
            assert_eq!(
                pi.windows(2).any(|args| args == ["--mode", "json"]),
                !text_only
            );
            for flag in ["--no-tools", "--no-extensions", "--no-mcp", "--no-skills"] {
                assert!(!pi.iter().any(|arg| arg == flag));
            }
        }
        assert!(supports_execution("agy"));

        let u1 = generate_uuid_v4();
        let u2 = generate_uuid_v4();
        assert_eq!(u1.len(), 36);
        assert_ne!(u1, u2);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_streams_progress_and_session_without_python() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::{Arc, Mutex};

        let dir = std::env::temp_dir().join(format!("faro_native_cli_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("stub-claude");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
printf '%s\n' '{"type":"system","subtype":"init","session_id":"sess-99","model":"sonnet"}'
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"WebFetch","input":{"url":"https://example.com"}}]}}'
printf '%s\n' '{"type":"result","session_id":"sess-99","result":"final answer"}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let events_cb = Arc::clone(&events);
        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "claude".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "sonnet".into(),
            env: Default::default(),
        };
        let res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b1",
            instruction: "check",
            system_prompt: "",
            cwd: Some(&dir),
            session_dir: None,
            text_only: false,
            timeout_seconds: Some(10),
            progress: Some(crate::pipeline::ProgressCallback::new(move |ev| {
                events_cb.lock().unwrap().push(ev.message);
            })),
            cancel: None,
        })
        .await
        .unwrap();

        assert_eq!(res.text, "final answer");
        assert_eq!(res.tool_events, ["requested:WebFetch: https://example.com"]);
        let sess = res.session.unwrap();
        assert_eq!(sess.session_id, "sess-99");
        assert_eq!(sess.cli_id, "claude");
        let msgs = events.lock().unwrap();
        assert!(msgs.iter().any(|m| m.contains("调用工具 WebFetch")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_parses_agy_stream_json_events() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::{Arc, Mutex};

        let dir = std::env::temp_dir().join(format!("faro_agy_cli_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("stub-agy");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
echo '{"event":"init","conversation_id":"conv-agy-1","init":{"model":"gemini-4-neon-high"}}'
echo '{"event":"step_update","step_update":{"conversation_id":"conv-agy-1","step_index":0,"state":"DONE","step_type":"user_input"}}'
echo '{"event":"step_update","step_update":{"conversation_id":"conv-agy-1","step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"漏洞摘要"}}'
echo '{"event":"step_update","step_update":{"conversation_id":"conv-agy-1","step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"\n"}}'
echo '{"event":"result","result":{"conversation_id":"conv-agy-1","status":"SUCCESS","response":"漏洞摘要\n"}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let events_cb = events.clone();
        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "agy".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "gemini-4-neon-high".into(),
            env: Default::default(),
        };
        let res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b_agy",
            instruction: "check",
            system_prompt: "",
            cwd: Some(&dir),
            session_dir: None,
            text_only: false,
            timeout_seconds: Some(10),
            progress: Some(crate::pipeline::ProgressCallback::new(move |ev| {
                events_cb.lock().unwrap().push(ev.message);
            })),
            cancel: None,
        })
        .await
        .unwrap();

        assert_eq!(res.text, "漏洞摘要");
        let sess = res.session.unwrap();
        assert_eq!(sess.session_id, "conv-agy-1");
        assert_eq!(sess.cli_id, "agy");
        let msgs = events.lock().unwrap();
        assert!(msgs.iter().any(|m| m.contains("agy 已启动")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_records_and_redacts_codex_command_events() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("faro_codex_cli_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("stub-codex");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
echo '{"type":"thread.started","thread_id":"thr-1"}'
echo '{"type":"item.completed","item":{"type":"command_execution","command":"curl -H \"Authorization: Bearer secret-xyz\" https://api.example.com/health"}}'
echo '{"type":"item.completed","item":{"type":"agent_message","text":"done"}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "codex".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "gpt-5.4".into(),
            env: Default::default(),
        };
        let res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b_codex",
            instruction: "check",
            system_prompt: "",
            cwd: Some(&dir),
            session_dir: None,
            text_only: false,
            timeout_seconds: Some(10),
            progress: None,
            cancel: None,
        })
        .await
        .unwrap();

        assert_eq!(res.text, "done");
        assert_eq!(res.tool_events.len(), 1);
        assert!(res.tool_events[0].starts_with("completed:command_execution: curl "));
        assert!(!res.tool_events[0].contains("secret-xyz"));
        assert!(res.tool_events[0].contains("[REDACTED]"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_isolates_pi_session_and_cleans_up_on_failure() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let repo_dir = tmp.path().join("repo");
        let sess_dir = tmp.path().join("data/sessions/pi");
        std::fs::create_dir_all(&repo_dir).unwrap();

        let bin = tmp.path().join("stub-pi");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
sess=""
no_sess=0
prev=""
for arg in "$@"; do
  if [ "$prev" = "--session" ]; then
    sess="$arg"
  fi
  if [ "$arg" = "--no-session" ]; then
    no_sess=1
  fi
  prev="$arg"
done
if [ -n "$sess" ]; then
  echo '{"type":"session","version":3}' > "$sess"
fi
if [ "$PI_FAIL" = "1" ]; then
  exit 1
fi
if [ "$no_sess" = "1" ]; then
  echo "no-session-ok"
else
  echo "session-ok"
fi
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "pi".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "p/m".into(),
            env: Default::default(),
        };

        // Case A: managed session_dir keeps pi-session out of cwd.
        let res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b_pi",
            instruction: "check",
            system_prompt: "",
            cwd: Some(&repo_dir),
            session_dir: Some(&sess_dir),
            text_only: false,
            timeout_seconds: Some(10),
            progress: None,
            cancel: None,
        })
        .await
        .unwrap();
        assert_eq!(res.text, "session-ok");
        let sess = res.session.unwrap();
        let sess_path = PathBuf::from(&sess.session_id);
        assert!(sess_path.starts_with(&sess_dir));
        assert!(is_faro_pi_session_filename(&sess_path));
        assert!(sess_path.is_file());
        assert_eq!(PathBuf::from(&sess.cwd), repo_dir);
        assert_eq!(std::fs::read_dir(&repo_dir).unwrap().count(), 0);

        // Case B: failed run removes newly created pi-session file via RAII guard.
        let mut fail_env = std::collections::BTreeMap::new();
        fail_env.insert("PI_FAIL".into(), "1".into());
        let err = execute_cli(CliExecRequest {
            env: fail_env,
            runtime: &runtime,
            bot_id: "b_pi",
            instruction: "check",
            system_prompt: "",
            cwd: Some(&repo_dir),
            session_dir: Some(&sess_dir),
            text_only: false,
            timeout_seconds: Some(10),
            progress: None,
            cancel: None,
        })
        .await;
        assert!(err.is_err());
        let remaining: Vec<_> = std::fs::read_dir(&sess_dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        assert_eq!(remaining, vec![sess_path]);

        // Case C: session_dir=None uses --no-session and leaves no files anywhere.
        let no_sess_res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b_pi",
            instruction: "check",
            system_prompt: "",
            cwd: Some(&repo_dir),
            session_dir: None,
            text_only: false,
            timeout_seconds: Some(10),
            progress: None,
            cancel: None,
        })
        .await
        .unwrap();
        assert_eq!(no_sess_res.text, "no-session-ok");
        assert!(no_sess_res.session.is_none());
        assert_eq!(std::fs::read_dir(&repo_dir).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_parses_pi_json_mode_stream_events() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::{Arc, Mutex};

        let tmp = tempfile::tempdir().unwrap();
        let sess_dir = tmp.path().join("sessions");
        let bin = tmp.path().join("stub-pi-json");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
echo '{"type":"session","version":3,"id":"pi-s1"}'
echo '{"type":"message_update","assistantMessageEvent":{"type":"thinking_delta","delta":"checking disk"}}'
echo '{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"先执行巡检"}}'
echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"先执行巡检"}],"stopReason":"toolUse"}}'
echo '{"type":"tool_execution_start","toolCallId":"tc1","toolName":"bash","args":{"command":"curl -H \"Authorization: Bearer secret-pi\" https://example.com"}}'
echo '{"type":"tool_execution_end","toolCallId":"tc1","toolName":"bash","result":{"content":[{"type":"text","text":"HTTP 200 OK"}]},"isError":false}'
echo '{"type":"tool_execution_start","toolCallId":"tc2","toolName":"read","args":{"path":"Cargo.toml"}}'
echo '{"type":"tool_execution_end","toolCallId":"tc2","toolName":"read","result":{"content":[{"type":"text","text":"file missing"}]},"isError":true}'
echo '{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"最终巡检报告"}}'
echo '{"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"最终巡检报告"}],"stopReason":"stop"}}'
echo '{"type":"agent_end","messages":[]}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let events = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
        let events_cb = Arc::clone(&events);
        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "pi".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "openai/gpt-5".into(),
            env: Default::default(),
        };
        let res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b_pi_json",
            instruction: "check",
            system_prompt: "",
            cwd: Some(tmp.path()),
            session_dir: Some(&sess_dir),
            text_only: false,
            timeout_seconds: Some(10),
            progress: Some(crate::pipeline::ProgressCallback::new(move |ev| {
                events_cb
                    .lock()
                    .unwrap()
                    .push((ev.phase, ev.message, ev.detail));
            })),
            cancel: None,
        })
        .await
        .unwrap();

        assert_eq!(res.text, "最终巡检报告");
        assert_eq!(res.tool_events.len(), 2);
        assert!(res.tool_events[0].starts_with("requested:bash: curl "));
        assert!(!res.tool_events[0].contains("secret-pi"));
        assert!(res.tool_events[0].contains("[REDACTED]"));
        assert_eq!(res.tool_events[1], "requested:read: Cargo.toml");

        let evs = events.lock().unwrap();
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m.contains("pi 已启动")));
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m == "推理分析"));
        assert!(evs.iter().any(|(p, m, _)| p == "tool" && m == "调用工具 bash"));
        assert!(evs.iter().any(|(p, m, d)| {
            p == "tool" && m == "工具 bash 已返回" && d.as_deref() == Some("HTTP 200 OK")
        }));
        assert!(evs.iter().any(|(p, m, _)| p == "error" && m == "工具 read 返回错误"));
        assert!(evs.iter().any(|(p, m, _)| p == "output" && m == "正在生成内容"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_parses_gemini_stream_json_events() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::{Arc, Mutex};

        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("stub-gemini-stream");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
echo '{"type":"init","session_id":"gem-real-42","model":"gemini-2.5-pro"}'
echo '{"type":"message","role":"user","content":"check"}'
echo '{"type":"tool_use","tool_name":"run_shell_command","tool_id":"t1","parameters":{"command":"curl -H \"Authorization: Bearer secret-gem\" https://example.com"}}'
echo '{"type":"tool_result","tool_id":"t1","status":"success","output":"healthy"}'
echo '{"type":"error","severity":"warning","message":"retrying rate limit"}'
echo '{"type":"message","role":"assistant","content":"巡检结果：","delta":true}'
echo '{"type":"message","role":"assistant","content":"一切正常","delta":true}'
echo '{"type":"result","status":"success","stats":{"duration_ms":120}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let events = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
        let events_cb = Arc::clone(&events);
        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "gemini".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "gemini-2.5-pro".into(),
            env: Default::default(),
        };
        let res = execute_cli(CliExecRequest {
            env: Default::default(),
            runtime: &runtime,
            bot_id: "b_gem",
            instruction: "check",
            system_prompt: "",
            cwd: Some(tmp.path()),
            session_dir: None,
            text_only: false,
            timeout_seconds: Some(10),
            progress: Some(crate::pipeline::ProgressCallback::new(move |ev| {
                events_cb
                    .lock()
                    .unwrap()
                    .push((ev.phase, ev.message, ev.detail));
            })),
            cancel: None,
        })
        .await
        .unwrap();

        assert_eq!(res.text, "巡检结果：一切正常");
        assert_eq!(res.session.as_ref().unwrap().session_id, "gem-real-42");
        assert_eq!(res.tool_events.len(), 1);
        assert!(!res.tool_events[0].contains("secret-gem"));
        assert!(res.tool_events[0].contains("[REDACTED]"));

        let evs = events.lock().unwrap();
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m.contains("gemini 已启动")));
        assert!(evs
            .iter()
            .any(|(p, m, _)| p == "tool" && m == "调用工具 run_shell_command"));
        assert!(evs.iter().any(|(p, m, d)| {
            p == "tool" && m == "工具已返回结果" && d.as_deref() == Some("healthy")
        }));
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m == "执行警告"));
        assert!(evs.iter().any(|(p, m, _)| p == "output" && m == "正在生成内容"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_preserves_pi_session_when_dropped_by_outer_cancel_select() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::{Arc, Mutex};

        let tmp = tempfile::tempdir().unwrap();
        let sess_dir = tmp.path().join("sessions/pi");
        let bin = tmp.path().join("stub-pi-cancel");
        std::fs::write(
            &bin,
            r#"#!/bin/sh
sess=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--session" ]; then
    sess="$arg"
  fi
  prev="$arg"
done
echo '{"type":"session","version":3,"id":"pi-cancel-1"}'
if [ -n "$sess" ]; then
  echo '{"type":"session","version":3,"id":"pi-cancel-1"}' > "$sess"
  echo '{"type":"message","id":"m1","message":{"role":"user","content":"hi"}}' >> "$sess"
fi
echo '{"type":"agent_start"}'
sleep 30
"#,
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let cancel = crate::scheduler::CancelToken::new();
        let cancel_for_cb = cancel.clone();
        let captured_session = Arc::new(Mutex::new(Option::<RunCliSession>::None));
        let captured_for_cb = Arc::clone(&captured_session);
        let runtime = crate::config::ResolvedAgentRuntime {
            cli_id: "pi".into(),
            command: bin.to_string_lossy().into_owned(),
            model: "openai/gpt-5".into(),
            env: Default::default(),
        };

        // Mirror bridge.rs / chain.rs: outer select! drops execute_cli future immediately on cancel.
        let res = tokio::select! {
            r = execute_cli(CliExecRequest {
                env: Default::default(),
                runtime: &runtime,
                bot_id: "b_pi_takeover",
                instruction: "check",
                system_prompt: "",
                cwd: Some(tmp.path()),
                session_dir: Some(&sess_dir),
                text_only: false,
                timeout_seconds: Some(30),
                progress: Some(crate::pipeline::ProgressCallback::new(move |ev| {
                    if ev.phase == "session" {
                        if let Some(raw) = ev.detail.as_deref() {
                            if let Ok(sess) = serde_json::from_str::<RunCliSession>(raw) {
                                *captured_for_cb.lock().unwrap() = Some(sess);
                                cancel_for_cb.cancel();
                            }
                        }
                    }
                })),
                cancel: Some(cancel.clone()),
            }) => r,
            _ = cancel.cancelled() => Err(anyhow::anyhow!("任务已手动停止")),
        };
        assert!(res.is_err());

        let sess = captured_session
            .lock()
            .unwrap()
            .clone()
            .expect("session event should fire once pi session file exists");
        let sess_path = PathBuf::from(&sess.session_id);
        assert!(
            sess_path.is_file(),
            "pi session file must survive outer select! cancellation for terminal takeover"
        );
        assert!(std::fs::metadata(&sess_path).unwrap().len() > 0);
    }
}
