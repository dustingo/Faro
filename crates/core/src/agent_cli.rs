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
            "--strict-mcp-config",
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
        .filter_map(|line| {
            let (id, label) = line.split_once('\t')?;
            model(id, label, "")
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
    matches!(id, "claude" | "codex" | "gemini" | "pi")
}

pub async fn detect_agent_clis(path_env: &str) -> Vec<DetectedAgentCli> {
    let mut probes = tokio::task::JoinSet::new();
    for (index, &(id, name, commands)) in AGENT_CLIS.iter().enumerate() {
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
                "agy" => "可用于交互探索，后台任务需要能强制限制工具的 CLI。",
                "claude" | "codex" | "gemini" | "pi" | "opencode" if models.is_empty() => {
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
        "claude" | "gemini" | "agy" => {
            if has_model {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            args.push("--resume".to_string());
            args.push(session_id.to_string());
            Some(args)
        }
        "codex" => {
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
    let prompt = prompt.trim();
    match cli_id {
        "claude" | "codex" | "pi" => {
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            if !prompt.is_empty() {
                args.push("--".to_string());
                args.push(prompt.to_string());
            }
        }
        "gemini" | "agy" => {
            if !model.is_empty() && model != "default" {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            if !prompt.is_empty() {
                args.push("-i".to_string());
                args.push(prompt.to_string());
            }
        }
        _ => {}
    }
    args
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
        if clean_bot.is_empty() { "bot" } else { &clean_bot },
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
        if bot.is_empty() || !bot.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !id.parse::<i64>().is_ok_and(|id| id > 0)
        {
            continue;
        }
        let directory = entry.path();
        let record = directory.join("run.json");
        if !record.symlink_metadata().is_ok_and(|metadata| metadata.is_file()) {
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

pub struct CliExecRequest<'a> {
    pub runtime: &'a crate::config::ResolvedAgentRuntime,
    pub bot_id: &'a str,
    pub instruction: &'a str,
    pub system_prompt: &'a str,
    pub cwd: Option<&'a Path>,
    pub text_only: bool,
    pub timeout_seconds: Option<u64>,
    pub progress: Option<crate::pipeline::ProgressCallback>,
    pub cancel: Option<crate::scheduler::CancelToken>,
}

pub struct CliExecResult {
    pub text: String,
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
                ["--print", "--restricted", "--safe-mode", "--strict-mcp-config", "--tools", ""]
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
                "--ask-for-approval".to_string(),
                "never".to_string(),
                "-c".to_string(),
                "features.shell_tool=false".to_string(),
                "-c".to_string(),
                "features.multi_agent=false".to_string(),
                "-c".to_string(),
                "features.hooks=false".to_string(),
                "-c".to_string(),
                "features.plugins=false".to_string(),
                "-c".to_string(),
                "web_search=\"disabled\"".to_string(),
                "exec".to_string(),
                "--ignore-user-config".to_string(),
                "--ignore-rules".to_string(),
                if text_only {
                    "--ephemeral".to_string()
                } else {
                    "--json".to_string()
                },
                "--skip-git-repo-check".to_string(),
                "--sandbox".to_string(),
                "read-only".to_string(),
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
            args.push("plan".to_string());
            args.push("--extensions=none".to_string());
            if !text_only && !session_hint.is_empty() {
                args.push("--session-id".to_string());
                args.push(session_hint.to_string());
            }
            if !model.is_empty() && model != "default" {
                args.push(format!("--model={model}"));
            }
            args.push(format!("--prompt={combined}"));
        }
        "pi" => {
            args.extend(
                ["--print", "--no-tools", "--no-extensions", "--no-mcp", "--no-skills"]
                    .map(str::to_owned),
            );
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
        _ => {}
    }
    args
}

fn summarize_tool_input(input: &Value) -> Option<String> {
    let obj = input.as_object()?;
    for key in [
        "command",
        "query",
        "url",
        "file_path",
        "path",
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
    let re = regex::Regex::new(r"(https?://[^\s?]+)\?[^\s]+").ok();
    let cleaned = match re {
        Some(r) => r.replace_all(&raw, "$1").into_owned(),
        None => raw,
    };
    cleaned.chars().take(500).collect()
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
        PathBuf::from(req.runtime.command.trim())
    } else {
        AGENT_CLIS
            .iter()
            .find(|&&(id, _, _)| id == cli_id)
            .and_then(|&(_, _, names)| names.iter().find_map(|name| find_in_path(name, &full_path)))
            .with_context(|| format!("找不到 CLI「{cli_id}」"))?
    };

    let isolated_cwd = req.cwd.is_none().then(tempfile::tempdir).transpose()?;
    let cwd = req.cwd.or_else(|| isolated_cwd.as_ref().map(|dir| dir.path()))
        .context("缺少 Agent 工作目录")?;
    let cwd_str = cwd.to_string_lossy().into_owned();
    let session_hint = if req.text_only {
        String::new()
    } else if cli_id == "gemini" {
        generate_uuid_v4()
    } else if cli_id == "pi" {
        let base = cwd;
        let uid = generate_uuid_v4();
        base.join(format!("pi-session-{}.jsonl", &uid[..8]))
            .to_string_lossy()
            .into_owned()
    } else {
        String::new()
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
    let gemini_policy = if cli_id == "gemini" {
        let directory = tempfile::tempdir()?;
        let policy = directory.path().join("faro.toml");
        std::fs::write(&policy, "[[rule]]
toolName = \"*\"
decision = \"deny\"
priority = 999
")?;
        cmd.arg(format!("--admin-policy={}", policy.display()));
        cmd.arg(format!("--allowed-mcp-server-names=faro-disabled-{}", generate_uuid_v4()));
        Some(directory)
    } else {
        None
    };
    cmd.args(&args)
        .env("PATH", &full_path)
        .env("CI", "1")
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.current_dir(cwd);
    let (mut child, mut process) = crate::child_process::ChildProcess::spawn(&mut cmd)
        .with_context(|| format!("Agent 启动失败: {}", binary.display()))?;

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
            Some(RunCliSession {
                cli_id: cli_id.to_string(),
                session_id: session_hint,
                cwd: cwd_str.clone(),
                model: req.runtime.model.trim().to_string(),
            })
        } else {
            None
        };

    let stream_json = !req.text_only && matches!(cli_id, "claude" | "codex" | "agy");
    let stderr_progress = !req.text_only && !stream_json;
    let progress_for_err = req.progress.clone();
    let bot_id_for_err = req.bot_id.to_string();
    let stderr_task = child.stderr.take().map(|err| {
        tokio::spawn(async move {
            let mut buf = String::new();
            let mut lines = BufReader::new(err).lines();
            let mut last_emit = std::time::Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(std::time::Instant::now);
            while let Ok(Some(line)) = lines.next_line().await {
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
    let mut fallback_lines = Vec::new();
    let mut stream_result: Option<String> = None;
    let mut stream_error: Option<String> = None;
    let mut last_out_emit = std::time::Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(std::time::Instant::now);

    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        loop {
            let next_line = match (&req.cancel, deadline) {
                (Some(cancel), Some(dl)) => tokio::select! {
                    res = lines.next_line() => res,
                    _ = cancel.cancelled() => {
                        drop(process);
                        let _ = child.kill().await;
                        bail!("任务已手动停止");
                    }
                    _ = tokio::time::sleep_until(dl) => {
                        drop(process);
                        let _ = child.kill().await;
                        bail!("Agent 执行超时");
                    }
                },
                (Some(cancel), None) => tokio::select! {
                    res = lines.next_line() => res,
                    _ = cancel.cancelled() => {
                        drop(process);
                        let _ = child.kill().await;
                        bail!("任务已手动停止");
                    }
                },
                (None, Some(dl)) => tokio::select! {
                    res = lines.next_line() => res,
                    _ = tokio::time::sleep_until(dl) => {
                        drop(process);
                        let _ = child.kill().await;
                        bail!("Agent 执行超时");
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
                let Ok(ev) = serde_json::from_str::<Value>(stripped) else {
                    fallback_lines.push(raw_line);
                    continue;
                };
                if !ev.is_object() {
                    fallback_lines.push(raw_line);
                    continue;
                }
                if cli_id == "codex" {
                    match ev["type"].as_str() {
                        Some("thread.started") => {
                            if let Some(tid) = ev["thread_id"]
                                .as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                session.get_or_insert_with(|| RunCliSession {
                                    cli_id: cli_id.to_string(),
                                    session_id: tid.to_string(),
                                    cwd: cwd_str.clone(),
                                    model: req.runtime.model.trim().to_string(),
                                });
                            }
                            emit_progress(
                                &req.progress,
                                req.bot_id,
                                "cli",
                                "Codex 会话已建立",
                                None,
                            );
                        }
                        Some(ev_type @ ("item.started" | "item.completed")) => {
                            let item = &ev["item"];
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
                                            Some(clip_compact(t, 120)),
                                        );
                                    }
                                }
                                Some("command_execution") => {
                                    let msg = if ev_type == "item.started" {
                                        "执行命令"
                                    } else {
                                        "命令已返回"
                                    };
                                    let detail = item["command"]
                                        .as_str()
                                        .map(|s| clip_compact(s, 120))
                                        .filter(|s| !s.is_empty());
                                    emit_progress(&req.progress, req.bot_id, "tool", msg, detail);
                                }
                                Some("reasoning") => {
                                    emit_progress(
                                        &req.progress,
                                        req.bot_id,
                                        "cli",
                                        "正在推理分析…",
                                        None,
                                    );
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
                            session = Some(RunCliSession {
                                cli_id: cli_id.to_string(),
                                session_id: sid.to_string(),
                                cwd: cwd_str.clone(),
                                model: req.runtime.model.trim().to_string(),
                            });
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
                                            emit_progress(
                                                &req.progress,
                                                req.bot_id,
                                                "tool",
                                                format!("调用工具 {name}"),
                                                summarize_tool_input(&block["input"]),
                                            );
                                        }
                                        Some("thinking") => {
                                            emit_progress(
                                                &req.progress,
                                                req.bot_id,
                                                "cli",
                                                "正在推理分析…",
                                                None,
                                            );
                                        }
                                        Some("text") => {
                                            if let Some(t) = block["text"]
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
                                                    Some(clip_compact(t, 120)),
                                                );
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        Some("user") => {
                            let has_tool_result = ev["message"]["content"]
                                .as_array()
                                .is_some_and(|arr| {
                                    arr.iter().any(|b| b["type"] == "tool_result")
                                });
                            if has_tool_result {
                                emit_progress(
                                    &req.progress,
                                    req.bot_id,
                                    "tool",
                                    "工具已返回结果",
                                    None,
                                );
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
                fallback_lines.push(raw_line.clone());
                if !req.text_only {
                    let clean = clip_compact(raw_line.trim(), 160);
                    if !clean.is_empty() && last_out_emit.elapsed() >= Duration::from_millis(200) {
                        last_out_emit = std::time::Instant::now();
                        emit_progress(&req.progress, req.bot_id, "output", clean, None);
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
                bail!("任务已手动停止");
            }
            _ = tokio::time::sleep_until(dl) => {
                drop(process);
                let _ = child.kill().await;
                bail!("Agent 执行超时");
            }
        },
        (Some(cancel), None) => tokio::select! {
            res = child.wait() => res.context("等待 Agent 进程失败")?,
            _ = cancel.cancelled() => {
                drop(process);
                let _ = child.kill().await;
                bail!("任务已手动停止");
            }
        },
        (None, Some(dl)) => tokio::select! {
            res = child.wait() => res.context("等待 Agent 进程失败")?,
            _ = tokio::time::sleep_until(dl) => {
                drop(process);
                let _ = child.kill().await;
                bail!("Agent 执行超时");
            }
        },
        (None, None) => child.wait().await.context("等待 Agent 进程失败")?,
    };
    let stderr = match stderr_task {
        Some(h) => match deadline {
            Some(dl) => tokio::time::timeout_at(dl, h)
                .await.context("Agent 执行超时")?.unwrap_or_default(),
            None => h.await.unwrap_or_default(),
        },
        None => String::new(),
    };
    process.disarm();
    drop(gemini_policy);
    if !req.text_only {
        emit_progress(&req.progress, req.bot_id, "complete", "CLI 已返回", None);
    }

    if let Some(err) = stream_error {
        bail!("{err}");
    }
    let fallback_joined = fallback_lines.join("\n");
    if !status.success() {
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "-".to_string());
        let detail = cli_failure_detail(cli_id, &stderr, &fallback_joined);
        bail!("Agent 退出码 {code}: {detail}");
    }

    let text = if stream_json {
        stream_result
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if !stream_texts.is_empty() {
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
    Ok(CliExecResult { text, session })
}

/// Invoke the chosen CLI in text-only mode for brief, summary and judgment prompts.
pub(crate) async fn complete_text(
    runtime: &crate::config::ResolvedAgentRuntime,
    system: &str,
    instruction: &str,
    timeout_seconds: u64,
) -> anyhow::Result<String> {
    let res = execute_cli(CliExecRequest {
        runtime,
        bot_id: "_text",
        instruction,
        system_prompt: system,
        cwd: None,
        text_only: true,
        timeout_seconds: Some(timeout_seconds.clamp(5, 1800)),
        progress: None,
        cancel: None,
    })
    .await?;
    if res.text.trim().is_empty() {
        anyhow::bail!("本机 CLI {} 未返回文本", runtime.cli_id);
    }
    Ok(res.text)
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

        let rows = agy_models("Fetching available models...\nmodel-high\tModel (High)");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "model-high");
        assert_eq!(rows[0].label, "Model (High)");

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
    fn interactive_cli_args_match_each_cli() {
        assert_eq!(
            interactive_cli_args("claude", "opus", "hello"),
            vec!["--model", "opus", "--", "hello"]
        );
        assert_eq!(
            interactive_cli_args("gemini", "gemini-2.5-pro", "check"),
            vec!["--model", "gemini-2.5-pro", "-i", "check"]
        );
        assert_eq!(
            interactive_cli_args("codex", "default", "hi"),
            vec!["--", "hi"]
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
            digest: None,
            deliveries: vec![],
            error: None,
            parent_run_id: None,
            parent_bot_id: None,
            root_run_id: None,
            chain_depth: 0,
        };
        let out_dir = prepare_explore_dir(&legacy_root, "测试 Bot", &run).unwrap();
        assert_eq!(out_dir.ends_with("my_bot_run_42"), true);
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
            Some(vec!["--model".into(), "opus".into(), "--resume".into(), "sid-1".into()])
        );
        assert_eq!(
            resume_cli_args("codex", "default", "tid-2"),
            Some(vec!["resume".into(), "tid-2".into()])
        );
        assert_eq!(
            resume_cli_args("gemini", "", "gid-3"),
            Some(vec!["--resume".into(), "gid-3".into()])
        );
        assert_eq!(
            resume_cli_args("pi", "p/m", "/tmp/s.jsonl"),
            Some(vec!["--model".into(), "p/m".into(), "--session".into(), "/tmp/s.jsonl".into()])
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
            digest: None,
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
    fn headless_cli_args_enforce_restrictions() {
        for text_only in [false, true] {
            let claude = build_headless_cli_args("claude", "opus", "sys", "do it", text_only, "");
            assert!(claude.iter().any(|arg| arg == "--restricted"));
            assert!(claude.windows(2).any(|args| args == ["--tools", ""]));
            assert!(claude.iter().any(|arg| arg == "--strict-mcp-config"));

            let codex = build_headless_cli_args("codex", "gpt-5", "sys", "do it", text_only, "");
            assert!(codex.windows(2).any(|args| args == ["--sandbox", "read-only"]));
            assert!(codex.iter().any(|arg| arg == "features.shell_tool=false"));

            let gemini = build_headless_cli_args("gemini", "", "sys", "do it", text_only, "u-1");
            assert!(gemini.windows(2).any(|args| args == ["--approval-mode", "plan"]));

            let pi = build_headless_cli_args("pi", "m", "", "do it", text_only, "/tmp/s.jsonl");
            for flag in ["--no-tools", "--no-extensions", "--no-mcp"] {
                assert!(pi.iter().any(|arg| arg == flag));
            }
        }
        assert!(!supports_execution("agy"));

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
        };
        let res = execute_cli(CliExecRequest {
            runtime: &runtime,
            bot_id: "b1",
            instruction: "check",
            system_prompt: "",
                cwd: Some(&dir),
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
        let sess = res.session.unwrap();
        assert_eq!(sess.session_id, "sess-99");
        assert_eq!(sess.cli_id, "claude");
        let msgs = events.lock().unwrap();
        assert!(msgs.iter().any(|m| m.contains("调用工具 WebFetch")));
        let _ = std::fs::remove_dir_all(dir);
    }
}
