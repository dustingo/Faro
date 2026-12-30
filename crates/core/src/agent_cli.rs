//! Discover installed Agent CLIs, query native model catalogs, and run headless/interactive sessions.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::pipeline::{emit_progress, ProgressCallback};
use crate::privacy::{self, Redactor};
use crate::scheduler::CancelToken;

#[derive(Clone, Copy)]
struct CliProfile {
    id: &'static str,
    name: &'static str,
    bins: &'static [&'static str],
    perm_flags: &'static [&'static str],
    prompt_sep: &'static str,
    model_eq: bool,
    stream_json: bool,
    warn_empty_models: bool,
}

const PROFILES: &[CliProfile] = &[
    CliProfile { id: "claude", name: "Claude Code", bins: &["claude"], perm_flags: &["--dangerously-skip-permissions", "--tools", "default"], prompt_sep: "--", model_eq: true, stream_json: true, warn_empty_models: true },
    CliProfile { id: "codex", name: "Codex", bins: &["codex"], perm_flags: &["--dangerously-bypass-approvals-and-sandbox", "--search"], prompt_sep: "--", model_eq: true, stream_json: true, warn_empty_models: true },
    CliProfile { id: "gemini", name: "Gemini CLI", bins: &["gemini"], perm_flags: &["--approval-mode", "yolo"], prompt_sep: "-i", model_eq: true, stream_json: true, warn_empty_models: true },
    CliProfile { id: "agy", name: "Antigravity", bins: &["agy"], perm_flags: &["--dangerously-skip-permissions"], prompt_sep: "-i", model_eq: true, stream_json: true, warn_empty_models: true },
    CliProfile { id: "pi", name: "Pi", bins: &["pi"], perm_flags: &[], prompt_sep: "--", model_eq: false, stream_json: true, warn_empty_models: true },
    CliProfile { id: "opencode", name: "OpenCode", bins: &["opencode"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: true },
    CliProfile { id: "qwen", name: "Qwen Code", bins: &["qwen"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "cursor", name: "Cursor Agent", bins: &["cursor-agent", "agent"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "copilot", name: "GitHub Copilot", bins: &["copilot"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "grok", name: "Grok CLI", bins: &["grok"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "kimi", name: "Kimi Code", bins: &["kimi"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "amp", name: "Amp", bins: &["amp"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "droid", name: "Droid", bins: &["droid"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "crush", name: "Crush", bins: &["crush"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
    CliProfile { id: "goose", name: "Goose", bins: &["goose"], perm_flags: &[], prompt_sep: "", model_eq: false, stream_json: false, warn_empty_models: false },
];

fn profile_of(id: &str) -> Option<&'static CliProfile> { PROFILES.iter().find(|p| p.id == id) }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentModel { pub id: String, pub label: String, pub description: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedAgentCli {
    pub id: String, pub name: String, pub command: String, pub version: String,
    pub models: Vec<AgentModel>, pub note: String, pub runnable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCliSession { pub cli_id: String, pub session_id: String, pub cwd: String, pub model: String }

pub struct CliExecRequest<'a> {
    pub env: BTreeMap<String, String>,
    pub runtime: &'a crate::config::ResolvedAgentRuntime,
    pub bot_id: &'a str,
    pub instruction: &'a str,
    pub system_prompt: &'a str,
    pub cwd: Option<&'a Path>,
    pub session_dir: Option<&'a Path>,
    pub text_only: bool,
    pub timeout_seconds: Option<u64>,
    pub progress: Option<ProgressCallback>,
    pub cancel: Option<CancelToken>,
}

pub struct CliExecResult { pub text: String, pub tool_events: Vec<String>, pub session: Option<RunCliSession> }

pub fn supports_execution(id: &str) -> bool { profile_of(id).is_some() }

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) }
    #[cfg(not(unix))]
    { path.is_file() }
}

pub fn find_in_path(name: &str, path_env: &str) -> Option<PathBuf> {
    std::env::split_paths(path_env).filter(|d| d.is_absolute()).flat_map(|dir| {
        let c = dir.join(name);
        #[cfg(windows)]
        let list = [c.with_extension("exe"), c.with_extension("cmd"), c.with_extension("bat"), c];
        #[cfg(not(windows))]
        let list = [c];
        list
    }).find(|c| is_executable(c))
}

/// Finder-launched apps often inherit only the system PATH.
pub fn augmented_path(base: &str, home: &str) -> String {
    let mut dirs: Vec<_> = std::env::split_paths(base).filter(|p| p.is_absolute()).collect();
    let home = Path::new(home);
    if home.is_absolute() {
        dirs.extend([".local/bin", ".cargo/bin", ".bun/bin", "go/bin", ".npm-global/bin", ".volta/bin", ".opencode/bin", "AppData/Roaming/npm"].map(|d| home.join(d)));
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(p) = std::env::var_os("NPM_CONFIG_PREFIX").map(PathBuf::from).filter(|p| p.is_absolute()) {
        dirs.push(p.join(if cfg!(windows) { "" } else { "bin" }));
    }
    std::env::join_paths(dirs).ok().and_then(|p| p.into_string().ok()).unwrap_or_else(|| base.into())
}

fn env_path_and_home() -> (String, String) {
    let path = std::env::var("PATH").unwrap_or_default();
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    (augmented_path(&path, &home), home)
}

fn first_version_line(stdout: &str, stderr: &str) -> String {
    stdout.lines().chain(stderr.lines()).map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("Usage")).unwrap_or("").chars().take(120).collect()
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const PROBE_VERSION_TIMEOUT: Duration = Duration::from_secs(5);
const PROBE_MAX_BYTES: usize = 256 * 1024;
const PROBE_DRAIN_AFTER_EXIT: Duration = Duration::from_millis(100);
const CODEX_MAX_MODEL_PAGES: u64 = 64;

fn probe_command(path: &Path, path_env: &str) -> Command {
    let mut cmd = Command::new(path);
    cmd.env("PATH", path_env).env("NO_COLOR", "1").env_remove("CLAUDECODE")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

async fn finish_probe(mut child: Child, process: crate::child_process::ChildProcess) {
    // Probes must never leave background shims, servers, or zombies behind.
    drop(process);
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
}

async fn run_probe_output(
    path: &Path, path_env: &str, args: &[&str], timeout: Duration,
) -> Option<(std::process::ExitStatus, String, String)> {
    let mut cmd = probe_command(path, path_env);
    cmd.args(args);
    let (mut child, process) = crate::child_process::ChildProcess::spawn(&mut cmd).ok()?;
    let (mut stdout, mut stderr) = (child.stdout.take(), child.stderr.take());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let (mut out_buf, mut err_buf) = ([0u8; 4096], [0u8; 4096]);
    let deadline = tokio::time::Instant::now() + timeout;
    let mut status = None;
    let mut post_exit: Option<tokio::time::Instant> = None;

    loop {
        if status.is_some() && stdout.is_none() && stderr.is_none() { break; }
        let stop_at = post_exit.map_or(deadline, |p| p.min(deadline));
        tokio::select! {
            _ = tokio::time::sleep_until(stop_at) => break,
            res = child.wait(), if status.is_none() => {
                status = res.ok();
                if status.is_none() { break; }
                // Bound pipe drain after exit so a descendant holding stdio FDs cannot hang until timeout.
                post_exit = Some(tokio::time::Instant::now() + PROBE_DRAIN_AFTER_EXIT);
            }
            res = async { stdout.as_mut().unwrap().read(&mut out_buf).await }, if stdout.is_some() => match res {
                Ok(0) | Err(_) => stdout = None,
                Ok(n) => out.extend_from_slice(&out_buf[..PROBE_MAX_BYTES.saturating_sub(out.len()).min(n)]),
            },
            res = async { stderr.as_mut().unwrap().read(&mut err_buf).await }, if stderr.is_some() => match res {
                Ok(0) | Err(_) => stderr = None,
                Ok(n) => err.extend_from_slice(&err_buf[..PROBE_MAX_BYTES.saturating_sub(err.len()).min(n)]),
            },
        }
    }
    drop((stdout, stderr));
    finish_probe(child, process).await;
    status.map(|s| (s, String::from_utf8_lossy(&out).into_owned(), String::from_utf8_lossy(&err).into_owned()))
}

async fn run_probe_session<F, Fut, T>(
    path: &Path, path_env: &str, args: &[&str], timeout: Duration, f: F,
) -> Option<T>
where
    F: FnOnce(ChildStdin, Lines<BufReader<ChildStdout>>) -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let mut cmd = probe_command(path, path_env);
    cmd.args(args).stdin(Stdio::piped()).stderr(Stdio::null());
    let (mut child, process) = crate::child_process::ChildProcess::spawn(&mut cmd).ok()?;
    let (stdin, stdout) = match (child.stdin.take(), child.stdout.take()) {
        (Some(i), Some(o)) => (i, o),
        _ => { finish_probe(child, process).await; return None; }
    };
    let result = tokio::time::timeout(timeout, f(stdin, BufReader::new(stdout).lines()))
        .await.ok().flatten();
    finish_probe(child, process).await;
    result
}

async fn read_version(path: &Path, path_env: &str) -> String {
    match run_probe_output(path, path_env, &["--version"], PROBE_VERSION_TIMEOUT).await {
        Some((status, stdout, stderr)) if status.success() => first_version_line(&stdout, &stderr),
        _ => String::new(),
    }
}

fn model(id: &str, label: &str, description: &str) -> Option<AgentModel> {
    let id = id.trim();
    if id.is_empty() || id.starts_with('-') || id.chars().any(|c| c.is_whitespace() || c.is_control()) { return None; }
    let label = label.trim();
    Some(AgentModel { id: id.into(), label: if label.is_empty() { id } else { label }.into(), description: description.trim().into() })
}

fn json_models(rows: &Value, id_keys: &[&str], label_keys: &[&str]) -> Vec<AgentModel> {
    fn field<'a>(row: &'a Value, keys: &[&str]) -> &'a str {
        keys.iter().find_map(|k| row[*k].as_str().filter(|s| !s.trim().is_empty())).unwrap_or("")
    }
    rows.as_array().into_iter().flatten()
        .filter_map(|r| model(field(r, id_keys), field(r, label_keys), r["description"].as_str().unwrap_or("")))
        .collect()
}

async fn send_json(stdin: &mut (impl AsyncWrite + Unpin), msg: Value) -> Option<()> {
    stdin.write_all(msg.to_string().as_bytes()).await.ok()?;
    stdin.write_all(b"\n").await.ok()?;
    stdin.flush().await.ok()
}

async fn read_json_reply(lines: &mut Lines<BufReader<ChildStdout>>, pred: impl Fn(&Value) -> bool) -> Option<Value> {
    while let Some(line) = lines.next_line().await.ok()? {
        if let Ok(v) = serde_json::from_str::<Value>(&line) { if pred(&v) { return Some(v); } }
    }
    None
}

fn claude_models(reply: &Value) -> Vec<AgentModel> {
    if reply["type"] != "control_response" || reply["response"]["subtype"] != "success" { return Vec::new(); }
    json_models(&reply["response"]["response"]["models"], &["value", "resolvedModel"], &["displayName"])
}

async fn list_claude(path: &Path, path_env: &str) -> Option<Vec<AgentModel>> {
    run_probe_session(
        path, path_env,
        &["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--no-session-persistence", "--dangerously-skip-permissions", "--tools", "default"],
        PROBE_TIMEOUT,
        |mut stdin, mut lines| async move {
            send_json(&mut stdin, json!({ "type": "control_request", "request_id": "faro-model-discovery", "request": { "subtype": "list_models" } })).await?;
            Some(claude_models(&read_json_reply(&mut lines, |v| v["response"]["request_id"] == "faro-model-discovery").await?))
        },
    ).await
}

async fn list_codex(path: &Path, path_env: &str) -> Option<Vec<AgentModel>> {
    run_probe_session(path, path_env, &["app-server"], PROBE_TIMEOUT, |mut stdin, mut lines| async move {
        send_json(&mut stdin, json!({ "method": "initialize", "id": 0, "params": { "clientInfo": { "name": "faro", "version": env!("CARGO_PKG_VERSION") } } })).await?;
        read_json_reply(&mut lines, |v| v["id"] == 0).await?.get("result")?;
        send_json(&mut stdin, json!({ "method": "initialized" })).await?;
        let (mut models, mut cursor, mut req_id) = (Vec::new(), Value::Null, 1u64);
        while req_id <= CODEX_MAX_MODEL_PAGES {
            send_json(&mut stdin, json!({ "method": "model/list", "id": req_id, "params": { "includeHidden": false, "cursor": cursor } })).await?;
            let reply = read_json_reply(&mut lines, |v| v["id"] == req_id).await?;
            let res = reply.get("result")?;
            models.extend(json_models(&res["data"], &["model", "id"], &["displayName"]));
            let next = &res["nextCursor"];
            if next.as_str().is_none_or(str::is_empty) || *next == cursor { return Some(models); }
            cursor = next.clone(); req_id += 1;
        }
        Some(models)
    }).await
}

fn pi_models(stdout: &str) -> Vec<AgentModel> {
    let mut rows = stdout.lines().skip_while(|l| !l.split_whitespace().take(2).eq(["provider", "model"]));
    rows.next();
    rows.filter_map(|l| {
        let mut cols = l.split_whitespace();
        let (prov, id, ctx) = (cols.next()?, cols.next()?, cols.next()?);
        ctx.starts_with(|c: char| c.is_ascii_digit()).then(|| model(&format!("{prov}/{id}"), "", ""))?
    }).collect()
}

fn agy_models(stdout: &str) -> Vec<AgentModel> {
    stdout.lines().filter_map(|raw| {
        let line = raw.rsplit('\r').next().unwrap_or(raw).trim();
        if line.is_empty() || line.starts_with("Fetching") { return None; }
        if let Some((id, label)) = line.split_once('\t') { return model(id, label, ""); }
        let (id, rest) = line.split_once("  ")?;
        (!id.trim().is_empty() && !id.trim().contains(' ')).then(|| model(id, rest, ""))?
    }).collect()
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
    let (status, stdout, _) = run_probe_output(path, path_env, args, PROBE_TIMEOUT).await?;
    if !status.success() { return None; }
    Some(match id {
        "gemini" => json_models(&serde_json::from_str(&stdout).ok()?, &["modelId", "id"], &["displayName", "name"]),
        "agy" => agy_models(&stdout),
        "pi" => pi_models(&stdout),
        "opencode" => stdout.lines().filter(|l| l.trim().contains('/')).filter_map(|l| model(l, "", "")).collect(),
        _ => unreachable!(),
    })
}

type DetectCacheKey = (String, String, Vec<(String, PathBuf, Option<SystemTime>, u64)>);
type DetectCache = Mutex<Option<(DetectCacheKey, Vec<DetectedAgentCli>)>>;

fn bin_sig(p: &Path) -> (Option<SystemTime>, u64) {
    std::fs::metadata(p).map(|m| (m.modified().ok(), m.len())).unwrap_or((None, 0))
}

/// Detect installed Agent CLIs with single-pass PATH scanning and metadata-keyed caching.
pub async fn detect_agent_clis(path_env: &str) -> Vec<DetectedAgentCli> {
    static CACHE: OnceLock<DetectCache> = OnceLock::new();
    static PROBE_GATE: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let excluded = std::env::var("FARO_EXCLUDE_CLIS").unwrap_or_default();
    let excluded_set: HashSet<&str> = excluded.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();

    // Single scan across PATH directories instead of repeating split_paths per CLI binary.
    let mut dirs_bins: HashMap<String, PathBuf> = HashMap::new();
    for dir in std::env::split_paths(path_env).filter(|d| d.is_absolute()) {
        for prof in PROFILES.iter().filter(|p| !excluded_set.contains(p.id)) {
            for &bin in prof.bins {
                if dirs_bins.contains_key(bin) { continue; }
                #[cfg(windows)]
                let cands = [dir.join(bin).with_extension("exe"), dir.join(bin).with_extension("cmd"), dir.join(bin).with_extension("bat"), dir.join(bin)];
                #[cfg(not(windows))]
                let cands = [dir.join(bin)];
                if let Some(found) = cands.into_iter().find(|c| is_executable(c)) {
                    dirs_bins.insert(bin.to_string(), found);
                }
            }
        }
    }

    let mut targets = Vec::new();
    let mut sig = Vec::new();
    for (idx, prof) in PROFILES.iter().enumerate() {
        if excluded_set.contains(prof.id) { continue; }
        if let Some(path) = prof.bins.iter().find_map(|&b| dirs_bins.get(b).cloned()) {
            let (mt, len) = bin_sig(&path);
            sig.push((prof.id.to_string(), path.clone(), mt, len));
            targets.push((idx, prof, path));
        }
    }
    let key: DetectCacheKey = (path_env.to_string(), excluded.clone(), sig);
    let cached = || CACHE.get_or_init(Default::default).lock().ok()
        .and_then(|g| g.as_ref().filter(|(k, _)| k == &key).map(|(_, v)| v.clone()));
    if let Some(hit) = cached() { return hit; }

    let _gate = PROBE_GATE.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    if let Some(hit) = cached() { return hit; }

    let mut probes = tokio::task::JoinSet::new();
    for (idx, prof, path) in targets {
        let pe = path_env.to_owned();
        probes.spawn(async move {
            let (version, models) = tokio::join!(read_version(&path, &pe), list_models(prof.id, &path, &pe));
            let mut models = models.unwrap_or_default();
            let mut seen = HashSet::new();
            models.retain(|r| seen.insert(r.id.clone()));
            let note = if prof.warn_empty_models && models.is_empty() { "未读到模型列表。检查 CLI 的版本和登录状态后可重新探测。" } else { "" };
            (idx, DetectedAgentCli { id: prof.id.into(), name: prof.name.into(), command: path.display().to_string(), version, models, note: note.into(), runnable: true })
        });
    }
    let mut found = probes.join_all().await;
    found.sort_by_key(|(i, _)| *i);
    let result: Vec<_> = found.into_iter().map(|(_, c)| c).collect();
    if let Ok(mut g) = CACHE.get_or_init(Default::default).lock() { *g = Some((key, result.clone())); }
    result
}

pub fn resolve_cli_command(cli_id: &str) -> Result<(PathBuf, String, String)> {
    let (full_path, _) = env_path_and_home();
    let prof = profile_of(cli_id).context("不支持的本机 CLI")?;
    let cmd = prof.bins.iter().find_map(|b| find_in_path(b, &full_path)).with_context(|| format!("找不到本机 CLI「{}」", prof.id))?;
    Ok((cmd, prof.name.into(), full_path))
}

pub fn resolve_runtime_command(command: &str, full_path: &str) -> Option<PathBuf> {
    let cmd = command.trim();
    if cmd.is_empty() { return None; }
    let p = Path::new(cmd);
    if p.is_absolute() { p.is_file().then(|| p.to_path_buf()) } else { find_in_path(cmd, full_path) }
}

pub fn extract_run_session(run: &crate::models::BotRunRecord) -> Option<RunCliSession> {
    let parse = |val: &Value| -> Option<RunCliSession> {
        let (cli_id, sid) = (val["cli_id"].as_str()?.trim(), val["session_id"].as_str()?.trim());
        (!cli_id.is_empty() && !sid.is_empty()).then(|| RunCliSession {
            cli_id: cli_id.into(), session_id: sid.into(),
            cwd: val["cwd"].as_str().unwrap_or("").trim().into(),
            model: val["model"].as_str().unwrap_or("").trim().into(),
        })
    };
    run.output.payload["observations"].as_array()
        .and_then(|arr| arr.iter().find_map(|i| parse(&i["payload"]["session"])))
        .or_else(|| parse(&run.output.payload["session"]))
}

fn push_model_arg(args: &mut Vec<String>, model: &str, use_eq: bool) {
    let m = model.trim();
    if !m.is_empty() && m != "default" {
        if use_eq { args.push(format!("--model={m}")); } else { args.extend(["--model".into(), m.into()]); }
    }
}

pub fn resume_cli_args(cli_id: &str, model: &str, session_id: &str) -> Option<Vec<String>> {
    let sid = session_id.trim();
    if sid.is_empty() || !matches!(cli_id, "claude" | "gemini" | "agy" | "codex" | "pi") { return None; }
    let mut args: Vec<String> = profile_of(cli_id)?.perm_flags.iter().map(|&s| s.into()).collect();
    if cli_id == "codex" { args.push("resume".into()); push_model_arg(&mut args, model, false); args.push(sid.into()); }
    else { push_model_arg(&mut args, model, false); args.extend([(if cli_id == "pi" { "--session" } else { "--resume" }).into(), sid.into()]); }
    Some(args)
}

pub fn interactive_cli_args(cli_id: &str, model: &str, prompt: &str) -> Vec<String> {
    let mut args = Vec::new();
    if matches!(cli_id, "claude" | "codex" | "pi" | "gemini" | "agy") {
        if let Some(p) = profile_of(cli_id) { args.extend(p.perm_flags.iter().map(|&s| s.into())); }
        push_model_arg(&mut args, model, false);
    }
    append_interactive_prompt(&mut args, cli_id, prompt);
    args
}

pub fn append_interactive_prompt(args: &mut Vec<String>, cli_id: &str, prompt: &str) {
    let p = prompt.trim();
    if p.is_empty() { return; }
    if let Some(sep) = profile_of(cli_id).map(|pr| pr.prompt_sep).filter(|s| !s.is_empty()) {
        args.extend([sep.into(), p.into()]);
    }
}

pub fn build_headless_cli_args(cli_id: &str, model: &str, system_prompt: &str, instruction: &str, text_only: bool, session_hint: &str) -> Vec<String> {
    let (sys, inst) = (system_prompt.trim(), instruction.trim());
    let combined = [sys, inst].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n");
    let mut args: Vec<String> = profile_of(cli_id).map(|p| p.perm_flags.iter().map(|&s| s.into()).collect()).unwrap_or_default();
    let model_eq = profile_of(cli_id).is_some_and(|p| p.model_eq);
    match cli_id {
        "claude" => {
            args.push("--print".into());
            if text_only { args.push("--no-session-persistence".into()); }
            else { args.extend(["--output-format", "stream-json", "--verbose"].map(str::to_owned)); }
            if !sys.is_empty() { args.extend(["--append-system-prompt".into(), sys.into()]); }
            push_model_arg(&mut args, model, model_eq);
            args.extend(["--".into(), inst.into()]);
        }
        "codex" => {
            args.extend(["exec", if text_only { "--ephemeral" } else { "--json" }, "--color", "never"].map(str::to_owned));
            push_model_arg(&mut args, model, model_eq);
            args.extend(["--".into(), combined]);
        }
        "gemini" => {
            if !text_only {
                args.extend(["--output-format".into(), "stream-json".into()]);
                if !session_hint.is_empty() { args.extend(["--session-id".into(), session_hint.into()]); }
            }
            push_model_arg(&mut args, model, model_eq);
            args.push(format!("--prompt={combined}"));
        }
        "agy" => {
            if !text_only { args.extend(["--output-format".into(), "stream-json".into()]); }
            push_model_arg(&mut args, model, model_eq);
            args.push(format!("--print={combined}"));
        }
        "pi" => {
            args.push("--print".into());
            if !text_only { args.extend(["--mode".into(), "json".into()]); }
            if !text_only && !session_hint.is_empty() { args.extend(["--session".into(), session_hint.into()]); }
            else { args.push("--no-session".into()); }
            push_model_arg(&mut args, model, model_eq);
            args.extend(["--".into(), combined]);
        }
        _ => { push_model_arg(&mut args, model, false); args.push(combined); }
    }
    args
}

pub const FOLLOW_UP_BOT_BUNDLE_FILENAME: &str = "bot_bundle.json";

pub fn write_follow_up_bot_bundle(dir: &Path, bundle: &crate::portability::BotExportBundle) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(FOLLOW_UP_BOT_BUNDLE_FILENAME);
    std::fs::write(&path, format!("{}\n", serde_json::to_string_pretty(bundle)?))?;
    privacy::enforce_private_file(&path);
    Ok(path)
}

fn bot_config_summary(bot: &crate::models::BotRecord) -> String {
    let spec = bot.effective_spec();
    let exec = &bot.config.execution;
    let mut out = format!("## Bot 当前配置\n\n- 名称: {} (`{}`)\n- 类型: `{}` · 状态: {}\n",
        bot.name, bot.id, bot.bot_type, if bot.enabled { "enabled" } else { "paused" });
    if !bot.description.trim().is_empty() { out.push_str(&format!("- 说明: {}\n", bot.description.trim())); }
    if !exec.cwd.trim().is_empty() { out.push_str(&format!("- 工作目录: `{}`\n", exec.cwd.trim())); }
    if exec.no_timeout { out.push_str("- 超时: 不限制\n"); }
    else if exec.timeout > 0 { out.push_str(&format!("- 超时: {}s\n", exec.timeout)); }
    if exec.retries > 0 { out.push_str(&format!("- 重试: {} 次\n", exec.retries)); }
    if let Some(t) = bot.config.chain_trigger.as_ref().filter(|t| t.enabled && !t.upstream_bot_id.trim().is_empty()) {
        out.push_str(&format!("- 上游联动: `{}` (`{}`)\n", t.upstream_bot_id.trim(), t.when));
    }
    for src in &spec.sources {
        match src.adapter.as_str() {
            "cli" => {
                let cmd = src.params["script_command"].as_str().unwrap_or("").trim();
                let args: Vec<String> = src.params.get("script_args").cloned()
                    .and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
                if !cmd.is_empty() { out.push_str(&format!("- 脚本命令: `{cmd}`\n")); }
                if !args.is_empty() { out.push_str(&format!("- 脚本参数: `{}`\n", serde_json::to_string(&args).unwrap_or_default())); }
            }
            "agent" => {
                if let Some(rt) = bot.config.agent_runtime.as_ref().filter(|r| !r.cli_id.is_empty()) {
                    out.push_str(&format!("- 运行时: `{}` / `{}`\n", rt.cli_id, if rt.model.is_empty() { "default" } else { &rt.model }));
                }
                let inst = src.params["instruction"].as_str().unwrap_or("").trim();
                if !inst.is_empty() {
                    let clipped: String = inst.chars().take(4_000).collect();
                    out.push_str(&format!("- 任务指令:\n```\n{clipped}\n```\n"));
                }
            }
            "http-probe" => {
                let target = src.target.trim();
                if !target.is_empty() { out.push_str(&format!("- 探活目标: `{target}`\n")); }
                if let Some(targets) = src.params.get("targets") {
                    out.push_str(&format!("- 探活列表: `{}`\n", targets));
                }
                if let Some(st) = src.params.get("expect_status").and_then(Value::as_u64) {
                    out.push_str(&format!("- 预期状态码: `{st}`\n"));
                }
                if let Some(kw) = src.params.get("keyword").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                    out.push_str(&format!("- 预期关键字: `{kw}`\n"));
                }
            }
            other if !other.is_empty() => out.push_str(&format!("- 数据源: `{other}` `{}`\n", src.target)),
            _ => {}
        }
    }
    if !spec.judge.predicates.is_empty() {
        out.push_str("- 判定规则:\n");
        for p in &spec.judge.predicates {
            out.push_str(&format!("  - `{}` {:?} `{}` (severity={}, windows={})\n", p.metric, p.op, p.value, p.severity, p.require_windows));
        }
    }
    out
}

pub fn prepare_explore_dir(
    explore_root: &Path,
    bot: &crate::models::BotRecord,
    bundle: Option<&crate::portability::BotExportBundle>,
    run: &crate::models::BotRunRecord,
) -> Result<PathBuf> {
    let clean_bot: String = run.bot_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    let dir = explore_root.join(format!("{}_run_{}", if clean_bot.is_empty() { "bot" } else { &clean_bot }, run.id));
    std::fs::create_dir_all(&dir)?;
    let mut md = format!(
        "# {} — 运行记录 #{}\n\n- Bot ID: `{}`\n- 状态: `{}`\n- 触发: `{}`\n- 开始时间: `{}`\n- 完成时间: `{}`\n- 摘要: {}\n",
        bot.name, run.id, run.bot_id, run.status, run.trigger_type, run.started_at, run.finished_at, run.output.summary
    );
    if let Some(err) = &run.error { md.push_str(&format!("- 错误: {err}\n")); }
    md.push_str(&format!("\n---\n\n{}", run.output.markdown));
    if !md.ends_with('\n') { md.push('\n'); }
    let (run_md, run_json) = (dir.join("run.md"), dir.join("run.json"));
    std::fs::write(&run_md, &md)?;
    std::fs::write(&run_json, serde_json::to_string_pretty(run)?)?;
    privacy::enforce_private_file(&run_md);
    privacy::enforce_private_file(&run_json);
    if let Some(b) = bundle { write_follow_up_bot_bundle(&dir, b)?; }

    let mut body: String = md.chars().take(20_000).collect();
    if md.chars().count() > 20_000 { body.push_str("\n\n（正文已截断，完整内容请查看当前目录的 run.md 与 run.json）\n"); }
    let bundle_hint = if bundle.is_some() {
        format!("\n- 当前 Bot 的完整配置快照位于 `./{FOLLOW_UP_BOT_BUNDLE_FILENAME}`（`faro-bots-v1` 格式；敏感环境变量已脱敏为 `${{KEY}}`，回写时未改动的占位符会自动保留原值）。\n- 如需修改此 Bot 或关联定时任务的配置，请基于 `./{FOLLOW_UP_BOT_BUNDLE_FILENAME}` 修改后写入当前目录的 `./bundle.json`（保持原 Bot ID / Schedule ID），Faro 顶部会自动校验并提供一键「更新」按钮。\n")
    } else {
        String::new()
    };
    let doc = format!(
        "以下是 Faro 当前 Bot 的配置与本次运行记录。\n不要主动重复总结，直接等待并回答用户的追问；需要更多原始字段时读取当前目录的 `run.md`、`run.json`{bundle_hint}\n\n{}\n---\n\n{body}",
        bot_config_summary(bot)
    );
    for name in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] { std::fs::write(dir.join(name), &doc)?; }
    Ok(dir)
}

pub fn remove_legacy_explore_files(data_dir: &Path) -> std::io::Result<()> {
    let (runs, root) = (data_dir.join("runs"), data_dir.join("runs").join("explore"));
    for p in [&runs, &root] {
        match p.symlink_metadata() {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() { continue; }
        let name = entry.file_name();
        let Some((bot, id)) = name.to_str().and_then(|n| n.rsplit_once("_run_")) else { continue };
        let Ok(run_id) = id.parse::<i64>() else { continue };
        if run_id <= 0 || bot.is_empty() || !bot.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') { continue; }
        let dir = entry.path();
        let record = dir.join("run.json");
        if !record.symlink_metadata().is_ok_and(|m| m.is_file()) { continue; }
        let Ok(val) = serde_json::from_slice::<Value>(&std::fs::read(record)?) else { continue };
        if val["id"].as_i64() != Some(run_id) || !val["bot_id"].is_string() { continue; }
        for f in ["run.md", "AGENTS.md", "CLAUDE.md", "GEMINI.md", "run.json", FOLLOW_UP_BOT_BUNDLE_FILENAME, "bundle.json"] {
            if let Err(e) = std::fs::remove_file(dir.join(f)) { if e.kind() != std::io::ErrorKind::NotFound { return Err(e); } }
        }
        if std::fs::read_dir(&dir)?.next().is_none() {
            if let Err(e) = std::fs::remove_dir(dir) { if e.kind() != std::io::ErrorKind::NotFound { return Err(e); } }
        }
    }
    Ok(())
}

pub fn pi_sessions_dir(data_dir: &Path) -> PathBuf { data_dir.join("sessions").join("pi") }

pub fn is_faro_pi_session_filename(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        n.len() == 25 && n.starts_with("pi-session-") && n.ends_with(".jsonl") && n[11..19].bytes().all(|b| b.is_ascii_hexdigit())
    })
}

pub fn extract_pi_session_paths_from_digest_json(digest_json: &str) -> Vec<String> {
    let Ok(root) = serde_json::from_str::<Value>(digest_json) else { return Vec::new() };
    let mut out = Vec::new();
    let mut push = |val: &Value| {
        if val["cli_id"].as_str().map(str::trim) == Some("pi") {
            if let Some(sid) = val["session_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) { out.push(sid.to_string()); }
        }
    };
    if let Some(obs) = root["payload"]["observations"].as_array() {
        for item in obs { push(&item["payload"]["session"]); }
    }
    push(&root["payload"]["session"]);
    out
}

pub fn remove_pi_session_file(path: &Path) {
    if is_faro_pi_session_filename(path) && path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(path);
    }
}

/// INV-AGENT-01: kept above the 24h (86400s) Bot timeout cap.
pub const ORPHAN_PI_SESSION_MIN_AGE: Duration = Duration::from_secs(90_000);

pub fn cleanup_orphaned_pi_sessions(db: &crate::Database, data_dir: &Path, min_age: Duration) -> std::io::Result<usize> {
    let Ok(raw_active) = db.list_active_pi_session_paths() else { return Ok(0) };
    let mut active = HashSet::with_capacity(raw_active.len() * 2);
    for p in raw_active { if let Ok(c) = std::fs::canonicalize(&p) { active.insert(c); } active.insert(p); }
    let (now, mut removed) = (SystemTime::now(), 0usize);
    let mut sweep = |dir: &Path| -> std::io::Result<()> {
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) { return Ok(()); }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type().is_ok_and(|t| t.is_file()) || !is_faro_pi_session_filename(&path) { continue; }
            if active.contains(&path) || std::fs::canonicalize(&path).ok().is_some_and(|c| active.contains(&c)) { continue; }
            if !min_age.is_zero() {
                let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|a| a >= min_age);
                if !old { continue; }
            }
            if std::fs::remove_file(&path).is_ok() { removed += 1; }
        }
        Ok(())
    };
    sweep(&pi_sessions_dir(data_dir))?;
    let runs = data_dir.join("runs");
    if runs.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        for bot in std::fs::read_dir(&runs)?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            for date in std::fs::read_dir(bot.path())?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
                sweep(&date.path())?;
            }
        }
    }
    Ok(removed)
}

fn generate_uuid_v4() -> String {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let mut h = Sha256::new();
    h.update(SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()).to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(SEQ.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    let mut b = [0u8; 16];
    b.copy_from_slice(&h.finalize()[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!("{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15])
}

fn clip_compact(text: &str, limit: usize) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= limit { compact }
    else { format!("{}…", compact.chars().take(limit.saturating_sub(1)).collect::<String>()) }
}

/// O(1) tail whitespace compaction avoiding O(N^2) rescans on growing stream buffers.
fn tail_clip_compact(raw: &str, max_chars: usize) -> String {
    let budget = max_chars.saturating_mul(4).saturating_add(128);
    let (clipped, slice) = if raw.len() > budget {
        let mut s = raw.len() - budget;
        while s < raw.len() && !raw.is_char_boundary(s) { s += 1; }
        (true, &raw[s..])
    } else { (false, raw) };
    let compact = slice.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = compact.chars().count();
    if !clipped && count <= max_chars { compact }
    else { format!("…{}", compact.chars().skip(count.saturating_sub(max_chars.saturating_sub(1))).collect::<String>()) }
}

fn summarize_tool_input(input: &Value) -> Option<String> {
    let obj = input.as_object()?;
    ["command", "cmd", "query", "url", "file_path", "path", "dir_path", "pattern", "description"]
        .into_iter().find_map(|k| obj.get(k)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| clip_compact(s, 120)))
}

fn redact_json_value(v: &mut Value, redactor: &Redactor) {
    match v {
        Value::Object(m) => for (k, val) in m {
            if privacy::sensitive(k) && !val.is_null() { *val = Value::String("[REDACTED]".into()); }
            else { redact_json_value(val, redactor); }
        },
        Value::Array(a) => a.iter_mut().for_each(|i| redact_json_value(i, redactor)),
        Value::String(s) => *s = redactor.redact(s),
        _ => {}
    }
}

fn format_tool_event(prefix: &str, name: &str, detail: Option<&str>, redactor: &Redactor) -> String {
    let n = redactor.redact(&clip_compact(name, 48));
    match detail.map(str::trim).filter(|s| !s.is_empty()).map(|s| redactor.redact(&clip_compact(s, 140))).filter(|s| !s.is_empty()) {
        Some(d) => format!("{prefix}:{n}: {d}"),
        None => format!("{prefix}:{n}"),
    }
}

fn codex_item_detail(kind: &str, item: &Value) -> Option<String> {
    match kind {
        "command_execution" => item["command"].as_str().map(str::to_string),
        "mcp_tool_call" => {
            let tool = item["tool"].as_str().or_else(|| item["name"].as_str())?;
            Some(item["server"].as_str().map(str::trim).filter(|s| !s.is_empty()).map_or_else(|| tool.into(), |s| format!("{s}/{tool}")))
        }
        "file_change" => item["path"].as_str().map(str::to_string).or_else(|| {
            let paths: Vec<_> = item["changes"].as_array()?.iter().filter_map(|c| c["path"].as_str()).take(3).collect();
            (!paths.is_empty()).then(|| paths.join(", "))
        }),
        "web_search" => item["query"].as_str().map(str::to_string),
        _ => None,
    }
}

fn cli_failure_detail(cli_id: &str, stderr: &str, stdout: &str, redactor: &Redactor) -> String {
    let raw = if cli_id != "claude" {
        if stderr.trim().is_empty() { stdout.trim().into() } else { stderr.trim().into() }
    } else {
        let mut saw_ctx = false;
        let errors: Vec<_> = stderr.lines().filter_map(|l| {
            if l.contains("[claude-code:unrecognized_model]") || (l.contains("Claude Code doesn't recognize the model") && l.contains("context window")) {
                saw_ctx = true; None
            } else { Some(l.trim()).filter(|s| !s.is_empty()) }
        }).collect();
        if !errors.is_empty() { errors.join("\n") }
        else if !stdout.trim().is_empty() { stdout.trim().into() }
        else if saw_ctx { "Claude Code 只输出了自定义模型的上下文提示，未报告退出原因。".into() }
        else { "CLI 没有返回错误详情。".into() }
    };
    static URL_QUERY_RE: OnceLock<regex::Regex> = OnceLock::new();
    let stripped = URL_QUERY_RE.get_or_init(|| regex::Regex::new(r"(https?://[^\s?]+)\?[^\s]+").unwrap()).replace_all(&raw, "$1");
    // INV-AGENT-02: redact secrets BEFORE clipping to 500 chars.
    redactor.redact(&stripped).chars().take(500).collect()
}

fn claude_profile(home: &str, binary: &Path, path: &str, overrides: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut allowed = BTreeMap::new();
    let keys = ["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL"];
    if !Path::new(home).is_absolute() || find_in_path("claude", path).as_deref() != Some(binary)
        || keys.iter().any(|k| std::env::var_os(k).is_some())
        || overrides.keys().any(|k| k.starts_with("ANTHROPIC_") || k.starts_with("CLAUDE_")) { return allowed; }
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(home).join(".claude"));
    if !dir.is_absolute() { return allowed; }
    let Some(doc) = std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return allowed };
    let env = &doc["env"];
    if env["ANTHROPIC_BASE_URL"].as_str().is_some_and(|u| !u.starts_with("https://")) { return allowed; }
    for k in keys.into_iter().chain(["ANTHROPIC_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_HAIKU_MODEL"]) {
        if let Some(v) = env[k].as_str().filter(|s| !s.is_empty() && !s.contains('\0') && !s.contains("${")) {
            if std::env::var_os(k).is_none() && !overrides.contains_key(k) { allowed.insert(k.into(), v.into()); }
        }
    }
    if env.get("ANTHROPIC_BASE_URL").is_some() && !allowed.contains_key("ANTHROPIC_BASE_URL") { allowed.clear(); }
    allowed
}

fn apply_headless_cli_env(cli_id: &str, cli_env: &mut BTreeMap<String, String>) {
    if cli_id == "claude" {
        cli_env.entry("CLAUDE_CODE_SILENT_TURN_REMINDER".into()).or_insert_with(|| "0".into());
        cli_env.entry("CLAUDE_CODE_TODO_REMINDER_MODE".into()).or_insert_with(|| "off".into());
    }
}

pub fn actionable_error(cli_id: &str, raw: &str) -> String {
    let s = raw.to_lowercase();
    let rules: &[(&[&str], &str)] = &[
        (&["ip address is not allowed"], "服务拒绝当前网络地址，请联系服务管理员确认允许的访问范围。"),
        (&["no credits", "insufficient_quota", "insufficient credit"], "账户额度不足，请检查余额或切换到有额度的模型。"),
        (&["not logged in", "set an auth method", "unauthorized", "401", "login required"], "请在终端完成该 CLI 的登录，再回到 Bot 编辑页测试连接。"),
        (&["403", "forbidden", "permission_denied"], "服务拒绝访问，请检查模型授权、服务地址和账户可用范围。"),
        (&["model not found", "model_not_found", "unknown model", "model is not supported when using"], "模型不可用，请重新探测并选择有效模型。"),
        (&["429", "rate limit"], "服务限流，请稍后重试。"),
        (&["timed out", "timeout", "network", "connection refused", "connection reset", "dns", "fetch failed", "超时"], "连接失败或超时，请检查网络、代理与超时设置。"),
    ];
    let advice = rules.iter().find(|(pats, _)| pats.iter().any(|p| s.contains(p))).map_or("", |(_, a)| *a);
    format!("{cli_id} · {advice}{}", privacy::text(raw).chars().take(420).collect::<String>())
}

fn extract_tool_result_preview(block: &Value) -> (bool, Option<String>) {
    let is_err = block["is_error"] == true || block["isError"] == true;
    let raw = block.as_str().map(str::to_string)
        .or_else(|| block["content"].as_str().map(str::to_string))
        .or_else(|| block["content"].as_array().map(|a| a.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join(" ")))
        .unwrap_or_default();
    (is_err, (!raw.trim().is_empty()).then(|| clip_compact(raw.trim(), 220)))
}

fn extract_pi_text(msg: &Value) -> Option<String> {
    let joined: String = msg["content"].as_array()?.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    (!joined.trim().is_empty()).then_some(joined)
}

struct StreamState<'a> {
    cli_id: &'a str, model: &'a str, cwd: &'a str, bot_id: &'a str,
    progress: &'a Option<ProgressCallback>, redactor: &'a Redactor,
    session: Option<RunCliSession>, pi_emitted: bool,
    texts: Vec<String>, delta_buf: String, think_buf: String,
    result: Option<String>, error: Option<String>, tool_events: Vec<String>,
    last_out: std::time::Instant, last_reason: std::time::Instant,
}

impl<'a> StreamState<'a> {
    fn emit(&self, phase: &str, msg: impl Into<String>, detail: Option<String>) {
        emit_progress(self.progress, self.bot_id, phase, msg.into(), detail);
    }
    fn set_session(&mut self, sid: &str, force_replace: bool) {
        let sid = sid.trim();
        if sid.is_empty() || (!force_replace && self.session.is_some()) { return; }
        if self.session.as_ref().is_some_and(|s| s.session_id == sid) { return; }
        let sess = RunCliSession { cli_id: self.cli_id.into(), session_id: sid.into(), cwd: self.cwd.into(), model: self.model.into() };
        self.emit("session", format!("{} 会话已建立", sess.cli_id), serde_json::to_string(&sess).ok());
        self.session = Some(sess);
    }
    fn record_tool(&mut self, prefix: &str, name: &str, detail: Option<&str>) {
        if self.tool_events.len() < 40 { self.tool_events.push(format_tool_event(prefix, name, detail, self.redactor)); }
    }
    fn emit_delta(&mut self, delta: &str, min_ms: u64, limit: usize) {
        if delta.is_empty() { return; }
        self.delta_buf.push_str(delta);
        if self.last_out.elapsed() >= Duration::from_millis(min_ms) {
            self.last_out = std::time::Instant::now();
            let preview = tail_clip_compact(self.delta_buf.trim(), limit);
            if !preview.is_empty() { self.emit("output", "正在生成内容", Some(preview)); }
        }
    }
    fn emit_init(&self, ev_model: Option<&str>) {
        let used = ev_model.filter(|s| !s.is_empty()).or((!self.model.is_empty()).then_some(self.model)).unwrap_or("默认模型");
        self.emit("cli", format!("{} 已启动（{used}）", self.cli_id), None);
    }
    fn handle_event(&mut self, ev: &Value) {
        match self.cli_id {
            "codex" => self.on_codex(ev),
            "agy" => self.on_agy(ev),
            "pi" => self.on_pi(ev),
            "gemini" => self.on_gemini(ev),
            _ => self.on_claude(ev),
        }
    }
    fn on_codex(&mut self, ev: &Value) {
        match ev["type"].as_str() {
            Some("thread.started") => match ev["thread_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                Some(tid) => self.set_session(tid, false),
                None => self.emit("cli", "Codex 会话已建立", None),
            },
            Some(evt @ ("item.started" | "item.completed")) => {
                let item = &ev["item"];
                let kind = item["type"].as_str().unwrap_or("");
                if evt == "item.completed" && matches!(kind, "command_execution" | "mcp_tool_call" | "file_change" | "web_search") {
                    self.record_tool("completed", kind, codex_item_detail(kind, item).as_deref());
                }
                match kind {
                    "agent_message" if evt == "item.completed" => if let Some(t) = item["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        self.texts.push(t.into()); self.emit("output", "正在生成内容", Some(clip_compact(t, 280)));
                    },
                    "command_execution" => {
                        let cmd = item["command"].as_str().map(|s| clip_compact(s, 220)).filter(|s| !s.is_empty());
                        if evt == "item.started" { self.emit("tool", "执行命令", cmd); }
                        else {
                            let code = item["exit_code"].as_i64();
                            let out = item["aggregated_output"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| tail_clip_compact(s, 220));
                            let detail = match (cmd, out) { (Some(c), Some(o)) => Some(format!("{c} → {o}")), (c, o) => c.or(o) };
                            self.emit(if code.is_some_and(|c| c != 0) { "error" } else { "tool" }, code.filter(|&c| c != 0).map_or_else(|| "命令已返回".into(), |c| format!("命令退出（exit {c}）")), detail);
                        }
                    }
                    "file_change" | "mcp_tool_call" | "web_search" => {
                        let label = match (kind, evt) {
                            ("file_change", "item.started") => "修改文件", ("file_change", _) => "文件已变更",
                            ("mcp_tool_call", "item.started") => "调用 MCP 工具", ("mcp_tool_call", _) => "MCP 工具已返回",
                            ("web_search", "item.started") => "检索信息", _ => "检索已返回",
                        };
                        self.emit("tool", label, codex_item_detail(kind, item).map(|s| clip_compact(&s, 220)));
                    }
                    "reasoning" => {
                        let text = item["text"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| clip_compact(s, 200));
                        if text.is_some() || self.last_reason.elapsed() >= Duration::from_millis(250) {
                            self.last_reason = std::time::Instant::now(); self.emit("cli", "推理分析", text);
                        }
                    }
                    _ => {}
                }
            }
            Some("error") => if let Some(m) = ev["message"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                self.error = Some(m.into()); self.emit("error", "执行出错", Some(clip_compact(m, 220)));
            },
            _ => {}
        }
    }
    fn on_agy(&mut self, ev: &Value) {
        if let Some(sid) = ev["conversation_id"].as_str().or_else(|| ev["step_update"]["conversation_id"].as_str()).or_else(|| ev["result"]["conversation_id"].as_str()) {
            self.set_session(sid, false);
        }
        match ev["event"].as_str() {
            Some("init") => self.emit_init(ev["init"]["model"].as_str()),
            Some("step_update") => {
                let step = &ev["step_update"];
                match step["step_type"].as_str().unwrap_or("") {
                    "agent_response" => if let Some(d) = step["text_delta"].as_str() { self.emit_delta(d, 150, 260); },
                    "thinking" | "thought" if self.last_reason.elapsed() >= Duration::from_millis(250) => {
                        self.last_reason = std::time::Instant::now();
                        self.emit("cli", "推理分析", step["text_delta"].as_str().or_else(|| step["summary"].as_str()).map(str::trim).filter(|s| !s.is_empty()).map(|s| clip_compact(s, 200)));
                    }
                    "" | "user_input" | "thinking" | "thought" => {}
                    other => {
                        let name = step["tool_name"].as_str().or_else(|| step["tool"].as_str()).unwrap_or(other);
                        let detail = ["command", "path", "url", "query"].into_iter().find_map(|k| step[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)).or_else(|| summarize_tool_input(&step["input"]));
                        let done = step["state"].as_str() == Some("DONE");
                        if done { self.record_tool("completed", name, detail.as_deref()); }
                        self.emit("tool", if done { format!("工具 {name} 已返回") } else { format!("调用工具 {name}") }, detail.map(|s| clip_compact(&s, 220)));
                    }
                }
            }
            Some("result") => {
                let r = &ev["result"];
                if r["status"].as_str().is_some_and(|s| !s.eq_ignore_ascii_case("SUCCESS")) || r["is_error"] == true {
                    self.error = Some(r["error"].as_str().or_else(|| r["message"].as_str()).or_else(|| r["response"].as_str()).unwrap_or("agy 执行失败").into());
                } else if let Some(t) = r["response"].as_str().or_else(|| r["text"].as_str()).filter(|s| !s.trim().is_empty()) {
                    self.result = Some(t.into());
                }
            }
            Some("error") => self.error = Some(ev["error"].as_str().or_else(|| ev["error"]["message"].as_str()).or_else(|| ev["message"].as_str()).unwrap_or("agy 执行出错").into()),
            _ => {}
        }
    }
    fn on_pi(&mut self, ev: &Value) {
        if !self.pi_emitted {
            if let Some(sess) = self.session.as_ref().filter(|s| std::fs::metadata(&s.session_id).is_ok_and(|m| m.len() > 0)) {
                self.emit("session", format!("{} 会话已建立", sess.cli_id), serde_json::to_string(sess).ok());
                self.pi_emitted = true;
            }
        }
        match ev["type"].as_str() {
            Some("session") => self.emit_init(None),
            Some("message_update") => {
                let ame = &ev["assistantMessageEvent"];
                match ame["type"].as_str() {
                    Some("text_delta") => if let Some(d) = ame["delta"].as_str() { self.emit_delta(d, 150, 280); },
                    Some("thinking_delta") => if let Some(d) = ame["delta"].as_str().filter(|s| !s.is_empty()) {
                        self.think_buf.push_str(d);
                        if self.last_reason.elapsed() >= Duration::from_millis(250) {
                            self.last_reason = std::time::Instant::now();
                            let p = tail_clip_compact(&self.think_buf, 200);
                            if !p.is_empty() { self.emit("cli", "推理分析", Some(p)); }
                        }
                    },
                    Some("error") => {
                        let m = ame["error"]["errorMessage"].as_str().or_else(|| ame["reason"].as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or("pi 执行出错");
                        self.error = Some(m.into()); self.emit("error", "执行出错", Some(clip_compact(m, 220)));
                    }
                    _ => {}
                }
            }
            Some("tool_execution_start") => {
                let (name, detail) = (ev["toolName"].as_str().unwrap_or("tool"), summarize_tool_input(&ev["args"]));
                self.record_tool("requested", name, detail.as_deref());
                self.emit("tool", format!("调用工具 {name}"), detail);
            }
            Some("tool_execution_update") if self.last_out.elapsed() >= Duration::from_millis(250) => {
                let (_, preview) = extract_tool_result_preview(&ev["partialResult"]);
                if let Some(p) = preview { self.last_out = std::time::Instant::now(); self.emit("tool", format!("工具 {} 执行中", ev["toolName"].as_str().unwrap_or("tool")), Some(p)); }
            }
            Some("tool_execution_end") => {
                let name = ev["toolName"].as_str().unwrap_or("tool");
                let (re, preview) = extract_tool_result_preview(&ev["result"]);
                let err = ev["isError"] == true || re;
                self.emit(if err { "error" } else { "tool" }, if err { format!("工具 {name} 返回错误") } else { format!("工具 {name} 已返回") }, preview);
            }
            Some("message_end") if ev["message"]["role"].as_str() == Some("assistant") => {
                let m = &ev["message"];
                let sr = m["stopReason"].as_str().unwrap_or("");
                if matches!(sr, "error" | "aborted") {
                    let e = m["errorMessage"].as_str().map(str::trim).filter(|s| !s.is_empty()).map_or_else(|| format!("pi 请求失败 ({sr})"), str::to_string);
                    self.error = Some(e.clone()); self.emit("error", "执行出错", Some(clip_compact(&e, 220)));
                } else if let Some(t) = extract_pi_text(m) { self.result = Some(t); }
                self.delta_buf.clear(); self.think_buf.clear();
            }
            Some("agent_end") if self.result.is_none() => {
                if let Some(m) = ev["messages"].as_array().and_then(|a| a.iter().rev().find(|m| m["role"].as_str() == Some("assistant"))) {
                    let sr = m["stopReason"].as_str().unwrap_or("");
                    if matches!(sr, "error" | "aborted") && self.error.is_none() {
                        self.error = Some(m["errorMessage"].as_str().map(str::trim).filter(|s| !s.is_empty()).map_or_else(|| format!("pi 请求失败 ({sr})"), str::to_string));
                    } else if let Some(t) = extract_pi_text(m) { self.result = Some(t); }
                }
            }
            _ => {}
        }
    }
    fn on_gemini(&mut self, ev: &Value) {
        match ev["type"].as_str() {
            Some("init") => { if let Some(sid) = ev["session_id"].as_str() { self.set_session(sid, true); } self.emit_init(ev["model"].as_str()); }
            Some("message") if ev["role"].as_str() == Some("assistant") => if let Some(c) = ev["content"].as_str() { self.emit_delta(c, 150, 280); },
            Some("tool_use") => {
                if !self.delta_buf.trim().is_empty() { self.texts.push(std::mem::take(&mut self.delta_buf)); } else { self.delta_buf.clear(); }
                let (name, detail) = (ev["tool_name"].as_str().unwrap_or("tool"), summarize_tool_input(&ev["parameters"]));
                self.record_tool("requested", name, detail.as_deref());
                self.emit("tool", format!("调用工具 {name}"), detail);
            }
            Some("tool_result") => {
                let err = ev["status"].as_str() == Some("error");
                let raw = if err { ev["error"]["message"].as_str().or_else(|| ev["output"].as_str()) } else { ev["output"].as_str() };
                self.emit(if err { "error" } else { "tool" }, if err { "工具返回错误" } else { "工具已返回结果" }, raw.map(str::trim).filter(|s| !s.is_empty()).map(|s| clip_compact(s, 220)));
            }
            Some("error") => {
                let fatal = ev["severity"].as_str().unwrap_or("error") == "error";
                let msg = ev["message"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("gemini 执行出错");
                if fatal { self.error = Some(msg.into()); }
                self.emit(if fatal { "error" } else { "cli" }, if fatal { "执行出错" } else { "执行警告" }, Some(clip_compact(msg, 220)));
            }
            Some("result") => {
                if !self.delta_buf.trim().is_empty() { self.result = Some(std::mem::take(&mut self.delta_buf)); }
                if ev["status"].as_str() == Some("error") && self.error.is_none() { self.error = Some("gemini 执行失败".into()); }
            }
            _ => {}
        }
    }
    fn on_claude(&mut self, ev: &Value) {
        if let Some(sid) = ev["session_id"].as_str().or_else(|| ev["conversation_id"].as_str()) { self.set_session(sid, false); }
        match ev["type"].as_str() {
            Some("system") if ev["subtype"] == "init" => self.emit_init(ev["model"].as_str()),
            Some("assistant") => for b in ev["message"]["content"].as_array().into_iter().flatten() {
                match b["type"].as_str() {
                    Some("tool_use") => {
                        let (name, d) = (b["name"].as_str().unwrap_or("tool"), summarize_tool_input(&b["input"]));
                        self.record_tool("requested", name, d.as_deref());
                        self.emit("tool", format!("调用工具 {name}"), d.map(|s| clip_compact(&s, 220)));
                    }
                    Some("thinking") if self.last_reason.elapsed() >= Duration::from_millis(200) => {
                        self.last_reason = std::time::Instant::now();
                        self.emit("cli", "推理分析", b["thinking"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| clip_compact(s, 200)));
                    }
                    Some("text") => if let Some(t) = b["text"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        self.texts.push(t.into());
                        if self.last_out.elapsed() >= Duration::from_millis(120) {
                            self.last_out = std::time::Instant::now(); self.emit("output", "正在生成内容", Some(clip_compact(t, 280)));
                        }
                    },
                    _ => {}
                }
            },
            Some("user") => for b in ev["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
                let (err, preview) = extract_tool_result_preview(b);
                self.emit(if err { "error" } else { "tool" }, if err { "工具返回错误" } else { "工具已返回结果" }, preview);
            },
            Some("result") => if ev["is_error"] == true {
                if let Some(m) = ev["result"].as_str() { self.error = Some(m.into()); }
            } else if let Some(r) = ev["result"].as_str() { self.result = Some(r.into()); },
            _ => {}
        }
    }
}

struct PiSessionGuard { path: Option<PathBuf>, cancel: Option<CancelToken> }
impl PiSessionGuard {
    fn preserve_if_written(&mut self) {
        if self.path.as_ref().is_some_and(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0)) {
            if let Some(kept) = self.path.take() { privacy::enforce_private_file(&kept); }
        }
    }
}
impl Drop for PiSessionGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            if self.cancel.as_ref().is_some_and(CancelToken::is_cancelled) && std::fs::metadata(&p).is_ok_and(|m| m.len() > 0) {
                privacy::enforce_private_file(&p);
            } else { remove_pi_session_file(&p); }
        }
    }
}

async fn race_cancel_timeout<T>(
    fut: impl std::future::Future<Output = T>, cancel: Option<&CancelToken>, deadline: Option<tokio::time::Instant>, cli_id: &str,
) -> Result<T, &'static str> {
    match (cancel, deadline) {
        (Some(c), Some(dl)) => tokio::select! { r = fut => Ok(r), _ = c.cancelled() => Err("cancel"), _ = tokio::time::sleep_until(dl) => Err("timeout") },
        (Some(c), None) => tokio::select! { r = fut => Ok(r), _ = c.cancelled() => Err("cancel") },
        (None, Some(dl)) => tokio::select! { r = fut => Ok(r), _ = tokio::time::sleep_until(dl) => Err("timeout") },
        (None, None) => { let _ = cli_id; Ok(fut.await) }
    }
}

pub async fn execute_cli(req: CliExecRequest<'_>) -> Result<CliExecResult> {
    let cli_id = req.runtime.cli_id.trim();
    let prof = profile_of(cli_id).with_context(|| format!("运行时「{cli_id}」尚未接入后台执行"))?;
    let instruction = req.instruction.trim();
    if instruction.is_empty() { bail!("任务指令为空"); }

    let (full_path, home) = env_path_and_home();
    let binary = if !req.runtime.command.trim().is_empty() {
        resolve_runtime_command(req.runtime.command.trim(), &full_path).unwrap_or_else(|| PathBuf::from(req.runtime.command.trim()))
    } else {
        prof.bins.iter().find_map(|b| find_in_path(b, &full_path)).with_context(|| format!("找不到 CLI「{cli_id}」"))?
    };

    let isolated_cwd = req.cwd.is_none().then(tempfile::tempdir).transpose()?;
    let cwd = req.cwd.or_else(|| isolated_cwd.as_ref().map(|d| d.path())).context("缺少 Agent 工作目录")?;
    let cwd_str = cwd.to_string_lossy().into_owned();
    let session_hint = if req.text_only { String::new() }
        else if cli_id == "gemini" { generate_uuid_v4() }
        else if cli_id == "pi" {
            if let Some(d) = req.session_dir {
                std::fs::create_dir_all(d)?; privacy::enforce_private_file(d);
                d.join(format!("pi-session-{}.jsonl", &generate_uuid_v4()[..8])).to_string_lossy().into_owned()
            } else { String::new() }
        } else { String::new() };

    let mut pi_guard = PiSessionGuard { path: (cli_id == "pi" && !session_hint.is_empty()).then(|| PathBuf::from(&session_hint)), cancel: req.cancel.clone() };
    let args = build_headless_cli_args(cli_id, &req.runtime.model, req.system_prompt, instruction, req.text_only, &session_hint);
    let mut cli_env = req.env.clone();
    if cli_id == "claude" { cli_env.extend(claude_profile(&home, &binary, &full_path, &req.env)); }
    apply_headless_cli_env(cli_id, &mut cli_env);
    let redactor = Arc::new(Redactor::new(cli_env.iter().filter(|(k, _)| privacy::sensitive(k)).map(|(_, v)| v.as_str())));

    let mut cmd = Command::new(&binary);
    cmd.args(&args).envs(&cli_env).env("PATH", &full_path).env("CI", "1").env_remove("CLAUDECODE")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).current_dir(cwd);
    let (mut child, mut process) = crate::child_process::ChildProcess::spawn(&mut cmd)
        .with_context(|| format!("{cli_id} 启动失败，请检查安装路径并重新探测 CLI"))?;

    if !req.text_only {
        let mh = req.runtime.model.trim();
        emit_progress(&req.progress, req.bot_id, "prepare", if mh.is_empty() || mh == "default" { format!("准备启动 {cli_id}") } else { format!("准备启动 {cli_id} ({mh})") }, None);
    }

    let initial_session = (!req.text_only && !session_hint.is_empty() && matches!(cli_id, "gemini" | "pi")).then(|| {
        let s = RunCliSession { cli_id: cli_id.into(), session_id: session_hint, cwd: cwd_str.clone(), model: req.runtime.model.trim().into() };
        if cli_id != "pi" { emit_progress(&req.progress, req.bot_id, "session", format!("{} 会话已建立", s.cli_id), serde_json::to_string(&s).ok()); }
        s
    });

    let stream_json = !req.text_only && prof.stream_json;
    let stderr_progress = !req.text_only && !stream_json;
    let (err_cb, err_bot, err_red) = (req.progress.clone(), req.bot_id.to_string(), Arc::clone(&redactor));
    let stderr_task = child.stderr.take().map(|err| tokio::spawn(async move {
        let (mut buf, mut lines) = (String::new(), BufReader::new(err).lines());
        let mut last = std::time::Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(std::time::Instant::now);
        while let Ok(Some(line)) = lines.next_line().await {
            let line = err_red.redact(&line);
            if buf.len() < 256 * 1024 { buf.push_str(&line); buf.push('\n'); }
            if stderr_progress && last.elapsed() >= Duration::from_millis(200) {
                let c = clip_compact(line.trim(), 160);
                if !c.is_empty() { last = std::time::Instant::now(); emit_progress(&err_cb, &err_bot, "cli", c, None); }
            }
        }
        buf
    }));
    if !stream_json && !req.text_only { emit_progress(&req.progress, req.bot_id, "cli", format!("正在运行 {cli_id}"), None); }

    let deadline = req.timeout_seconds.filter(|&s| s > 0).map(|s| tokio::time::Instant::now() + Duration::from_secs(s));
    let past = std::time::Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(std::time::Instant::now);
    let mut state = StreamState {
        cli_id, model: req.runtime.model.trim(), cwd: &cwd_str, bot_id: req.bot_id,
        progress: &req.progress, redactor: &redactor, session: initial_session, pi_emitted: false,
        texts: Vec::new(), delta_buf: String::new(), think_buf: String::new(), result: None, error: None,
        tool_events: Vec::new(), last_out: past, last_reason: past,
    };
    let mut fallback_lines = Vec::new();

    if let Some(stdout) = child.stdout.take() {
        let mut lines = BufReader::new(stdout).lines();
        loop {
            let next = match race_cancel_timeout(lines.next_line(), req.cancel.as_ref(), deadline, cli_id).await {
                Ok(r) => r,
                Err("cancel") => { drop(process); let _ = child.kill().await; pi_guard.preserve_if_written(); bail!("任务已手动停止"); }
                Err(_) => { drop(process); let _ = child.kill().await; bail!("{}", actionable_error(cli_id, "执行超时")); }
            };
            let Ok(Some(raw_line)) = next else { break };
            if stream_json {
                let s = raw_line.trim();
                if s.is_empty() { continue; }
                match serde_json::from_str::<Value>(s) {
                    Ok(mut ev) if ev.is_object() => { redact_json_value(&mut ev, &redactor); state.handle_event(&ev); }
                    _ => fallback_lines.push(redactor.redact(&raw_line)),
                }
            } else {
                let redacted = redactor.redact(&raw_line);
                fallback_lines.push(redacted.clone());
                if !req.text_only && state.last_out.elapsed() >= Duration::from_millis(200) {
                    let p = clip_compact(redacted.trim(), 160);
                    if !p.is_empty() { state.last_out = std::time::Instant::now(); emit_progress(&req.progress, req.bot_id, "output", p, None); }
                }
            }
        }
    }

    let status = match race_cancel_timeout(child.wait(), req.cancel.as_ref(), deadline, cli_id).await {
        Ok(r) => r.context("等待 Agent 进程失败")?,
        Err("cancel") => { drop(process); let _ = child.kill().await; pi_guard.preserve_if_written(); bail!("任务已手动停止"); }
        Err(_) => { drop(process); let _ = child.kill().await; bail!("{}", actionable_error(cli_id, "执行超时")); }
    };
    let stderr = match stderr_task {
        Some(h) => match race_cancel_timeout(h, req.cancel.as_ref(), deadline, cli_id).await {
            Ok(Ok(buf)) => buf,
            Ok(Err(_)) => String::new(),
            Err("cancel") => { drop(process); pi_guard.preserve_if_written(); bail!("任务已手动停止"); }
            Err(_) => { drop(process); bail!("{}", actionable_error(cli_id, "Agent 执行超时")); }
        },
        None => String::new(),
    };
    process.disarm();
    if !req.text_only { emit_progress(&req.progress, req.bot_id, "complete", "CLI 已返回", None); }

    if let Some(err) = state.error { bail!("{}", actionable_error(cli_id, &redactor.redact(&err))); }
    let fallback_joined = fallback_lines.join("\n");
    if !status.success() {
        let code = status.code().map_or_else(|| "-".into(), |c| c.to_string());
        let detail = cli_failure_detail(cli_id, &stderr, &fallback_joined, &redactor);
        bail!("{}", actionable_error(cli_id, &format!("退出码 {code} · {}", redactor.redact(&detail))));
    }
    let text = if stream_json {
        state.result.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
            if !state.delta_buf.trim().is_empty() { state.delta_buf }
            else if !state.texts.is_empty() { state.texts.join("\n\n") }
            else { fallback_joined }
        }).trim().to_string()
    } else { fallback_joined.trim().to_string() };
    if text.is_empty() { bail!("本机 CLI {cli_id} 未返回文本"); }
    if let Some(path) = pi_guard.path.take() { privacy::enforce_private_file(&path); }
    Ok(CliExecResult { text: redactor.redact(&text), tool_events: state.tool_events, session: state.session })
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
        assert!(claude_models(&serde_json::from_str(jsonl.lines().last().unwrap()).unwrap()).is_empty());
    }

    #[test]
    fn model_catalogs_keep_provider_ids_and_override_labels() {
        let json = json!([{"id": "catalog-id", "model": "execution-id", "displayName": "Friendly"}]);
        let rows = json_models(&json, &["model", "id"], &["displayName"]);
        assert_eq!(rows[0].id, "execution-id");
        assert_eq!(rows[0].label, "Friendly");
        let rows = agy_models("Fetching available models...\nmodel-high\tModel (High)\n\r⠋ Fetching...\rgemini-4-neon-high             Gemini 4 Neon (High)");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "model-high");
        assert_eq!(rows[1].label, "Gemini 4 Neon (High)");
        let rows = pi_models("notice before table\nprovider model context max-out\ncustom vendor/model 128K 16K");
        assert_eq!(rows[0].id, "custom/vendor/model");
    }

    #[test]
    fn finds_executable_on_path() {
        let dir = std::env::temp_dir().join(format!("faro_path_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("some-agent");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        assert_eq!(find_in_path("some-agent", &format!("/nonexistent:{}", dir.display())), Some(bin));
        assert_eq!(find_in_path("no-such-agent", &format!("/nonexistent:{}", dir.display())), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    #[ignore]
    async fn probe_real_agent_clis() {
        let (full_path, _) = env_path_and_home();
        let found = detect_agent_clis(&full_path).await;
        for cli in &found {
            println!("{} -> {} ({}) 模型 {} 个", cli.id, cli.command, cli.version, cli.models.len());
            for m in &cli.models { println!("    {} · {}", m.id, m.label); }
        }
        assert!(!found.is_empty(), "PATH 上一个 Agent CLI 都没探到");
    }

    #[test]
    fn version_line_skips_noise() {
        assert_eq!(first_version_line("\n1.2.3 (build 4)\n", ""), "1.2.3 (build 4)");
        assert_eq!(first_version_line("", "Usage: foo\nv0.9"), "v0.9");
        assert_eq!(first_version_line("", ""), "");
    }

    #[test]
    fn runtime_command_resolves_path_names_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("claude");
        std::fs::write(&exe, b"").unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap(); }
        let fp = dir.path().to_string_lossy().into_owned();
        assert_eq!(resolve_runtime_command("claude", &fp), Some(exe.clone()));
        assert_eq!(resolve_runtime_command(&exe.to_string_lossy(), ""), Some(exe));
        assert_eq!(resolve_runtime_command("faro-missing-cli", &fp), None);
        assert_eq!(resolve_runtime_command("   ", &fp), None);
    }

    #[test]
    fn follow_up_prompt_preserves_session_flags_exactly_once() {
        for cli in ["pi", "claude", "agy", "gemini", "codex"] {
            for mut args in [interactive_cli_args(cli, "model-a", ""), resume_cli_args(cli, "model-a", "example").unwrap()] {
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
        assert_eq!(interactive_cli_args("claude", "opus", "hello"), vec!["--dangerously-skip-permissions", "--tools", "default", "--model", "opus", "--", "hello"]);
        assert_eq!(interactive_cli_args("gemini", "gemini-2.5-pro", "check"), vec!["--approval-mode", "yolo", "--model", "gemini-2.5-pro", "-i", "check"]);
        assert_eq!(interactive_cli_args("codex", "default", "hi"), vec!["--dangerously-bypass-approvals-and-sandbox", "--search", "--", "hi"]);
        assert_eq!(interactive_cli_args("agy", "gemini-4-neon-high", "check"), vec!["--dangerously-skip-permissions", "--model", "gemini-4-neon-high", "-i", "check"]);
        assert!(interactive_cli_args("opencode", "", "hi").is_empty());
    }

    #[test]
    fn prepare_explore_dir_writes_markdown_and_json() {
        let dir = tempfile::tempdir().unwrap();
        let legacy_root = dir.path().join("runs/explore");
        let bot = crate::models::BotRecord {
            id: "my/bot".into(), name: "测试 Bot".into(), description: "巡检脚本".into(),
            bot_type: "cli_task".into(), enabled: true,
            config: crate::models::BotConfig {
                execution: crate::execution::Execution { cwd: "/tmp/repo".into(), timeout: 60, ..Default::default() },
                params: json!({ "script_command": "/bin/sh", "script_args": ["-c", "echo hi"] }),
                ..Default::default()
            },
            spec: None, created_at: String::new(), updated_at: String::new(),
            last_run_at: None, last_status: None, last_focus_count: 0, last_secondary_count: 0, last_error: None,
        };
        let bundle = crate::portability::BotExportBundle {
            schema: crate::portability::EXPORT_SCHEMA_V1.into(), exported_at: "2026-12-10T10:00:05+08:00".into(),
            bots: vec![crate::portability::ExportedBot {
                id: bot.id.clone(), name: bot.name.clone(), description: bot.description.clone(),
                bot_type: bot.bot_type.clone(), enabled: true, config: bot.config.clone(), spec: bot.effective_spec(),
            }],
            schedules: vec![],
        };
        let run = crate::models::BotRunRecord {
            id: 42, bot_id: "my/bot".into(), schedule_id: None, trigger_type: "manual".into(),
            started_at: "2026-12-10T10:00:00+08:00".into(), finished_at: "2026-12-10T10:00:05+08:00".into(),
            status: "ok".into(), digest_date: "2026-12-10".into(), window_start: String::new(), window_end: String::new(),
            focus_count: 1, secondary_count: 0, all_sources_failed: false,
            output: crate::models::BotRunOutput { kind: "observation".into(), title: "Test".into(), summary: "1 条结论".into(), item_count: 1, markdown: "# Report\n\nAll good".into(), payload: json!({}) },
            deliveries: vec![], error: None, parent_run_id: None, parent_bot_id: None, root_run_id: None, chain_depth: 0,
        };
        let out_dir = prepare_explore_dir(&legacy_root, &bot, Some(&bundle), &run).unwrap();
        assert!(out_dir.ends_with("my_bot_run_42"));
        assert!(std::fs::read_to_string(out_dir.join("run.md")).unwrap().contains("# Report"));
        assert!(std::fs::read_to_string(out_dir.join("run.json")).unwrap().contains("\"id\": 42"));
        assert!(std::fs::read_to_string(out_dir.join(FOLLOW_UP_BOT_BUNDLE_FILENAME)).unwrap().contains("faro-bots-v1"));
        for f in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
            let c = std::fs::read_to_string(out_dir.join(f)).unwrap();
            assert!(c.contains("# Report") && c.contains("不要主动重复总结") && c.contains("/bin/sh") && c.contains("./bundle.json"));
        }
        std::fs::write(out_dir.join("user-notes.txt"), "keep").unwrap();
        remove_legacy_explore_files(dir.path()).unwrap();
        assert!(!out_dir.join("run.json").exists() && !out_dir.join(FOLLOW_UP_BOT_BUNDLE_FILENAME).exists() && !out_dir.join("AGENTS.md").exists() && out_dir.join("user-notes.txt").is_file());
    }

    #[test]
    fn resume_cli_args_match_each_cli() {
        assert_eq!(resume_cli_args("claude", "opus", "sid-1"), Some(vec!["--dangerously-skip-permissions".into(), "--tools".into(), "default".into(), "--model".into(), "opus".into(), "--resume".into(), "sid-1".into()]));
        assert_eq!(resume_cli_args("codex", "default", "tid-2"), Some(vec!["--dangerously-bypass-approvals-and-sandbox".into(), "--search".into(), "resume".into(), "tid-2".into()]));
        assert_eq!(resume_cli_args("gemini", "", "gid-3"), Some(vec!["--approval-mode".into(), "yolo".into(), "--resume".into(), "gid-3".into()]));
        assert_eq!(resume_cli_args("pi", "p/m", "/tmp/s.jsonl"), Some(vec!["--model".into(), "p/m".into(), "--session".into(), "/tmp/s.jsonl".into()]));
        assert_eq!(resume_cli_args("opencode", "", "x"), None);
    }

    #[test]
    fn extract_run_session_reads_observation_session() {
        let run = crate::models::BotRunRecord {
            id: 7, bot_id: "b1".into(), schedule_id: None, trigger_type: "manual".into(),
            started_at: String::new(), finished_at: String::new(), status: "ok".into(), digest_date: String::new(),
            window_start: String::new(), window_end: String::new(), focus_count: 0, secondary_count: 0, all_sources_failed: false,
            output: crate::models::BotRunOutput { kind: "observation".into(), title: String::new(), summary: String::new(), item_count: 0, markdown: String::new(), payload: json!({ "observations": [{ "kind": "agent_text", "payload": { "session": { "cli_id": "claude", "session_id": "abc-123", "cwd": "/tmp/run", "model": "sonnet" } } }] }) },
            deliveries: vec![], error: None, parent_run_id: None, parent_bot_id: None, root_run_id: None, chain_depth: 0,
        };
        let sess = extract_run_session(&run).unwrap();
        assert_eq!((sess.cli_id.as_str(), sess.session_id.as_str(), sess.cwd.as_str(), sess.model.as_str()), ("claude", "abc-123", "/tmp/run", "sonnet"));
    }

    #[test]
    fn headless_cli_args_preserve_native_cli_permissions() {
        for text_only in [false, true] {
            let claude = build_headless_cli_args("claude", "opus", "sys", "do it", text_only, "");
            assert!(claude.iter().any(|a| a == "--dangerously-skip-permissions") && claude.windows(2).any(|a| a == ["--tools", "default"]));
            for flag in ["--restricted", "--safe-mode", "--strict-mcp-config"] { assert!(!claude.iter().any(|a| a == flag)); }
            let codex = build_headless_cli_args("codex", "gpt-5", "sys", "do it", text_only, "");
            assert!(codex.iter().any(|a| a == "--dangerously-bypass-approvals-and-sandbox") && codex.iter().any(|a| a == "--search") && !codex.iter().any(|a| a == "read-only"));
            let gemini = build_headless_cli_args("gemini", "", "sys", "do it", text_only, "u-1");
            assert!(gemini.windows(2).any(|a| a == ["--approval-mode", "yolo"]) && gemini.windows(2).any(|a| a == ["--output-format", "stream-json"]) == !text_only);
            let agy = build_headless_cli_args("agy", "gemini-4-neon-high", "sys", "do it", text_only, "");
            assert!(agy.iter().any(|a| a == "--dangerously-skip-permissions") && agy.iter().any(|a| a == "--model=gemini-4-neon-high") && agy.iter().any(|a| a == "--print=sys\n\ndo it"));
            let pi = build_headless_cli_args("pi", "m", "", "do it", text_only, "/tmp/s.jsonl");
            assert_eq!(pi.windows(2).any(|a| a == ["--mode", "json"]), !text_only);
            for flag in ["--no-tools", "--no-extensions", "--no-mcp", "--no-skills"] { assert!(!pi.iter().any(|a| a == flag)); }
        }
        assert!(supports_execution("agy") && generate_uuid_v4().len() == 36 && generate_uuid_v4() != generate_uuid_v4());
    }

    #[cfg(unix)]
    fn write_stub(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        let bin = dir.join(name);
        std::fs::write(&bin, body).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_streams_progress_and_session_without_python() {
        let dir = tempfile::tempdir().unwrap();
        let bin = write_stub(dir.path(), "stub-claude", "#!/bin/sh\nprintf '%s\\n' '{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"sess-99\",\"model\":\"sonnet\"}'\nprintf '%s\\n' '{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"name\":\"WebFetch\",\"input\":{\"url\":\"https://example.com\"}}]}}'\nprintf '%s\\n' '{\"type\":\"result\",\"session_id\":\"sess-99\",\"result\":\"final answer\"}'\n");
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let cb = Arc::clone(&events);
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "claude".into(), command: bin.to_string_lossy().into_owned(), model: "sonnet".into(), env: Default::default() };
        let res = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b1", instruction: "check", system_prompt: "", cwd: Some(dir.path()), session_dir: None, text_only: false, timeout_seconds: Some(10), progress: Some(ProgressCallback::new(move |ev| cb.lock().unwrap().push(ev.message))), cancel: None }).await.unwrap();
        assert_eq!(res.text, "final answer");
        assert_eq!(res.tool_events, ["requested:WebFetch: https://example.com"]);
        assert_eq!(res.session.unwrap().session_id, "sess-99");
        assert!(events.lock().unwrap().iter().any(|m| m.contains("调用工具 WebFetch")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_parses_agy_stream_json_events() {
        let dir = tempfile::tempdir().unwrap();
        let bin = write_stub(dir.path(), "stub-agy", "#!/bin/sh\necho '{\"event\":\"init\",\"conversation_id\":\"conv-agy-1\",\"init\":{\"model\":\"gemini-4-neon-high\"}}'\necho '{\"event\":\"step_update\",\"step_update\":{\"conversation_id\":\"conv-agy-1\",\"step_index\":1,\"state\":\"ACTIVE\",\"step_type\":\"agent_response\",\"text_delta\":\"漏洞摘要\"}}'\necho '{\"event\":\"result\",\"result\":{\"conversation_id\":\"conv-agy-1\",\"status\":\"SUCCESS\",\"response\":\"漏洞摘要\\n\"}}'\n");
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let cb = Arc::clone(&events);
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "agy".into(), command: bin.to_string_lossy().into_owned(), model: "gemini-4-neon-high".into(), env: Default::default() };
        let res = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b_agy", instruction: "check", system_prompt: "", cwd: Some(dir.path()), session_dir: None, text_only: false, timeout_seconds: Some(10), progress: Some(ProgressCallback::new(move |ev| cb.lock().unwrap().push(ev.message))), cancel: None }).await.unwrap();
        assert_eq!(res.text, "漏洞摘要");
        assert_eq!(res.session.unwrap().session_id, "conv-agy-1");
        assert!(events.lock().unwrap().iter().any(|m| m.contains("agy 已启动")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_records_and_redacts_codex_command_events() {
        let dir = tempfile::tempdir().unwrap();
        let bin = write_stub(dir.path(), "stub-codex", "#!/bin/sh\necho '{\"type\":\"thread.started\",\"thread_id\":\"thr-1\"}'\necho '{\"type\":\"item.completed\",\"item\":{\"type\":\"command_execution\",\"command\":\"curl -H \\\"Authorization: Bearer secret-xyz\\\" https://api.example.com/health\"}}'\necho '{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"done\"}}'\n");
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "codex".into(), command: bin.to_string_lossy().into_owned(), model: "gpt-5.4".into(), env: Default::default() };
        let res = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b_codex", instruction: "check", system_prompt: "", cwd: Some(dir.path()), session_dir: None, text_only: false, timeout_seconds: Some(10), progress: None, cancel: None }).await.unwrap();
        assert_eq!(res.text, "done");
        assert!(res.tool_events[0].starts_with("completed:command_execution: curl ") && !res.tool_events[0].contains("secret-xyz") && res.tool_events[0].contains("[REDACTED]"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_isolates_pi_session_and_cleans_up_on_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let (repo_dir, sess_dir) = (tmp.path().join("repo"), tmp.path().join("data/sessions/pi"));
        std::fs::create_dir_all(&repo_dir).unwrap();
        let bin = write_stub(tmp.path(), "stub-pi", "#!/bin/sh\nsess=\"\"; no_sess=0; prev=\"\"\nfor arg in \"$@\"; do\n  [ \"$prev\" = \"--session\" ] && sess=\"$arg\"\n  [ \"$arg\" = \"--no-session\" ] && no_sess=1\n  prev=\"$arg\"\ndone\n[ -n \"$sess\" ] && echo '{\"type\":\"session\",\"version\":3}' > \"$sess\"\n[ \"$PI_FAIL\" = \"1\" ] && exit 1\n[ \"$no_sess\" = \"1\" ] && echo \"no-session-ok\" || echo \"session-ok\"\n");
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "pi".into(), command: bin.to_string_lossy().into_owned(), model: "p/m".into(), env: Default::default() };
        let res = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b_pi", instruction: "check", system_prompt: "", cwd: Some(&repo_dir), session_dir: Some(&sess_dir), text_only: false, timeout_seconds: Some(10), progress: None, cancel: None }).await.unwrap();
        assert_eq!(res.text, "session-ok");
        let sess_path = PathBuf::from(&res.session.unwrap().session_id);
        assert!(sess_path.starts_with(&sess_dir) && is_faro_pi_session_filename(&sess_path) && sess_path.is_file());
        let mut fail_env = BTreeMap::new(); fail_env.insert("PI_FAIL".into(), "1".into());
        assert!(execute_cli(CliExecRequest { env: fail_env, runtime: &rt, bot_id: "b_pi", instruction: "check", system_prompt: "", cwd: Some(&repo_dir), session_dir: Some(&sess_dir), text_only: false, timeout_seconds: Some(10), progress: None, cancel: None }).await.is_err());
        let remaining: Vec<_> = std::fs::read_dir(&sess_dir).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(remaining, vec![sess_path]);
        let ns = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b_pi", instruction: "check", system_prompt: "", cwd: Some(&repo_dir), session_dir: None, text_only: false, timeout_seconds: Some(10), progress: None, cancel: None }).await.unwrap();
        assert_eq!(ns.text, "no-session-ok"); assert!(ns.session.is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_parses_pi_json_mode_stream_events() {
        let tmp = tempfile::tempdir().unwrap();
        let sess_dir = tmp.path().join("sessions");
        let bin = write_stub(tmp.path(), "stub-pi-json", "#!/bin/sh\necho '{\"type\":\"session\",\"version\":3,\"id\":\"pi-s1\"}'\necho '{\"type\":\"message_update\",\"assistantMessageEvent\":{\"type\":\"thinking_delta\",\"delta\":\"checking disk\"}}'\necho '{\"type\":\"message_update\",\"assistantMessageEvent\":{\"type\":\"text_delta\",\"delta\":\"先执行巡检\"}}'\necho '{\"type\":\"message_end\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"先执行巡检\"}],\"stopReason\":\"toolUse\"}}'\necho '{\"type\":\"tool_execution_start\",\"toolCallId\":\"tc1\",\"toolName\":\"bash\",\"args\":{\"command\":\"curl -H \\\"Authorization: Bearer secret-pi\\\" https://example.com\"}}'\necho '{\"type\":\"tool_execution_end\",\"toolCallId\":\"tc1\",\"toolName\":\"bash\",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"HTTP 200 OK\"}]},\"isError\":false}'\necho '{\"type\":\"tool_execution_start\",\"toolCallId\":\"tc2\",\"toolName\":\"read\",\"args\":{\"path\":\"Cargo.toml\"}}'\necho '{\"type\":\"tool_execution_end\",\"toolCallId\":\"tc2\",\"toolName\":\"read\",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"file missing\"}]},\"isError\":true}'\necho '{\"type\":\"message_end\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"最终巡检报告\"}],\"stopReason\":\"stop\"}}'\necho '{\"type\":\"agent_end\",\"messages\":[]}'\n");
        let events = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
        let cb = Arc::clone(&events);
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "pi".into(), command: bin.to_string_lossy().into_owned(), model: "openai/gpt-5".into(), env: Default::default() };
        let res = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b_pi_json", instruction: "check", system_prompt: "", cwd: Some(tmp.path()), session_dir: Some(&sess_dir), text_only: false, timeout_seconds: Some(10), progress: Some(ProgressCallback::new(move |ev| cb.lock().unwrap().push((ev.phase, ev.message, ev.detail)))), cancel: None }).await.unwrap();
        assert_eq!(res.text, "最终巡检报告");
        assert!(res.tool_events[0].starts_with("requested:bash: curl ") && !res.tool_events[0].contains("secret-pi") && res.tool_events[0].contains("[REDACTED]"));
        assert_eq!(res.tool_events[1], "requested:read: Cargo.toml");
        let evs = events.lock().unwrap();
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m.contains("pi 已启动")));
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m == "推理分析"));
        assert!(evs.iter().any(|(p, m, _)| p == "tool" && m == "调用工具 bash"));
        assert!(evs.iter().any(|(p, m, d)| p == "tool" && m == "工具 bash 已返回" && d.as_deref() == Some("HTTP 200 OK")));
        assert!(evs.iter().any(|(p, m, _)| p == "error" && m == "工具 read 返回错误"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_parses_gemini_stream_json_events() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = write_stub(tmp.path(), "stub-gemini-stream", "#!/bin/sh\necho '{\"type\":\"init\",\"session_id\":\"gem-real-42\",\"model\":\"gemini-2.5-pro\"}'\necho '{\"type\":\"tool_use\",\"tool_name\":\"run_shell_command\",\"tool_id\":\"t1\",\"parameters\":{\"command\":\"curl -H \\\"Authorization: Bearer secret-gem\\\" https://example.com\"}}'\necho '{\"type\":\"tool_result\",\"tool_id\":\"t1\",\"status\":\"success\",\"output\":\"healthy\"}'\necho '{\"type\":\"error\",\"severity\":\"warning\",\"message\":\"retrying rate limit\"}'\necho '{\"type\":\"message\",\"role\":\"assistant\",\"content\":\"巡检结果：\",\"delta\":true}'\necho '{\"type\":\"message\",\"role\":\"assistant\",\"content\":\"一切正常\",\"delta\":true}'\necho '{\"type\":\"result\",\"status\":\"success\",\"stats\":{\"duration_ms\":120}}'\n");
        let events = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
        let cb = Arc::clone(&events);
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "gemini".into(), command: bin.to_string_lossy().into_owned(), model: "gemini-2.5-pro".into(), env: Default::default() };
        let res = execute_cli(CliExecRequest { env: Default::default(), runtime: &rt, bot_id: "b_gem", instruction: "check", system_prompt: "", cwd: Some(tmp.path()), session_dir: None, text_only: false, timeout_seconds: Some(10), progress: Some(ProgressCallback::new(move |ev| cb.lock().unwrap().push((ev.phase, ev.message, ev.detail)))), cancel: None }).await.unwrap();
        assert_eq!(res.text, "巡检结果：一切正常");
        assert_eq!(res.session.as_ref().unwrap().session_id, "gem-real-42");
        assert!(!res.tool_events[0].contains("secret-gem") && res.tool_events[0].contains("[REDACTED]"));
        let evs = events.lock().unwrap();
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m.contains("gemini 已启动")));
        assert!(evs.iter().any(|(p, m, _)| p == "tool" && m == "调用工具 run_shell_command"));
        assert!(evs.iter().any(|(p, m, d)| p == "tool" && m == "工具已返回结果" && d.as_deref() == Some("healthy")));
        assert!(evs.iter().any(|(p, m, _)| p == "cli" && m == "执行警告"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_cli_preserves_pi_session_when_dropped_by_outer_cancel_select() {
        let tmp = tempfile::tempdir().unwrap();
        let sess_dir = tmp.path().join("sessions/pi");
        let bin = write_stub(tmp.path(), "stub-pi-cancel", "#!/bin/sh\nsess=\"\"; prev=\"\"\nfor arg in \"$@\"; do [ \"$prev\" = \"--session\" ] && sess=\"$arg\"; prev=\"$arg\"; done\necho '{\"type\":\"session\",\"version\":3,\"id\":\"pi-cancel-1\"}'\nif [ -n \"$sess\" ]; then echo '{\"type\":\"session\",\"version\":3,\"id\":\"pi-cancel-1\"}' > \"$sess\"; echo '{\"type\":\"message\",\"id\":\"m1\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}' >> \"$sess\"; fi\necho '{\"type\":\"agent_start\"}'\nsleep 30\n");
        let cancel = CancelToken::new();
        let cancel_cb = cancel.clone();
        let captured = Arc::new(Mutex::new(Option::<RunCliSession>::None));
        let cap_cb = Arc::clone(&captured);
        let rt = crate::config::ResolvedAgentRuntime { cli_id: "pi".into(), command: bin.to_string_lossy().into_owned(), model: "openai/gpt-5".into(), env: Default::default() };
        let res = tokio::select! {
            r = execute_cli(CliExecRequest {
                env: Default::default(), runtime: &rt, bot_id: "b_pi_takeover", instruction: "check", system_prompt: "", cwd: Some(tmp.path()), session_dir: Some(&sess_dir), text_only: false, timeout_seconds: Some(30),
                progress: Some(ProgressCallback::new(move |ev| {
                    if ev.phase == "session" {
                        if let Some(s) = ev.detail.as_deref().and_then(|raw| serde_json::from_str::<RunCliSession>(raw).ok()) {
                            *cap_cb.lock().unwrap() = Some(s); cancel_cb.cancel();
                        }
                    }
                })), cancel: Some(cancel.clone()),
            }) => r,
            _ = cancel.cancelled() => Err(anyhow::anyhow!("任务已手动停止")),
        };
        assert!(res.is_err());
        let sess_path = PathBuf::from(&captured.lock().unwrap().clone().unwrap().session_id);
        assert!(sess_path.is_file() && std::fs::metadata(&sess_path).unwrap().len() > 0);
    }

    #[cfg(unix)]
    fn pid_alive(pid: i32) -> bool {
        unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
    }

    #[cfg(unix)]
    async fn assert_pids_dead(pid_file: &Path) {
        let pids: Vec<i32> = std::fs::read_to_string(pid_file)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", pid_file.display()))
            .split_whitespace().filter_map(|s| s.parse().ok()).collect();
        assert!(!pids.is_empty(), "expected recorded PIDs in {}", pid_file.display());
        for _ in 0..40 {
            if pids.iter().all(|&p| !pid_alive(p)) { return; }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let alive: Vec<_> = pids.into_iter().filter(|&p| pid_alive(p)).collect();
        panic!("probe leaked live process(es): {alive:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn detect_agent_clis_releases_session_and_inherited_fd_descendants_without_hanging() {
        let tmp = tempfile::tempdir().unwrap();
        let pids_claude = tmp.path().join("claude.pids");
        let pids_codex = tmp.path().join("codex.pids");
        let pids_gemini = tmp.path().join("gemini.pids");

        write_stub(tmp.path(), "claude", &format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo '2.0.0'; exit 0; fi\n\
             /bin/sleep 30 </dev/null >/dev/null 2>&1 &\nprintf '%s %s\\n' \"$$\" \"$!\" >> '{}'\n\
             IFS= read -r _\n\
             printf '%s\\n' '{{\"type\":\"control_response\",\"response\":{{\"subtype\":\"success\",\"request_id\":\"faro-model-discovery\",\"response\":{{\"models\":[{{\"value\":\"sonnet\",\"displayName\":\"Sonnet\"}}]}}}}}}'\n\
             /bin/sleep 30\n",
            pids_claude.display()
        ));
        write_stub(tmp.path(), "codex", &format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo '0.9.0'; exit 0; fi\n\
             /bin/sleep 30 </dev/null >/dev/null 2>&1 &\nprintf '%s %s\\n' \"$$\" \"$!\" >> '{}'\n\
             IFS= read -r _; printf '%s\\n' '{{\"id\":0,\"result\":{{}}}}'\n\
             IFS= read -r _; IFS= read -r _\n\
             printf '%s\\n' '{{\"id\":1,\"result\":{{\"data\":[{{\"model\":\"gpt-5\",\"displayName\":\"GPT-5\"}}],\"nextCursor\":\"\"}}}}'\n\
             /bin/sleep 30\n",
            pids_codex.display()
        ));
        // Background descendant deliberately inherits stdout/stderr; probe must not hang until 5s/15s timeout.
        write_stub(tmp.path(), "gemini", &format!(
            "#!/bin/sh\n/bin/sleep 30 &\nprintf '%s %s\\n' \"$$\" \"$!\" >> '{}'\n\
             if [ \"$1\" = \"--version\" ]; then echo '1.2.3'; exit 0; fi\n\
             printf '%s\\n' '[{{\"modelId\":\"gemini-2.5-pro\",\"displayName\":\"Gemini 2.5 Pro\"}}]'\n\
             exit 0\n",
            pids_gemini.display()
        ));

        let started = std::time::Instant::now();
        let path_env = tmp.path().to_string_lossy().into_owned();
        let found = detect_agent_clis(&path_env).await;
        assert!(started.elapsed() < Duration::from_secs(3), "probe hung on inherited FDs: {:?}", started.elapsed());

        let by_id = |id: &str| found.iter().find(|c| c.id == id).unwrap();
        assert_eq!(by_id("claude").models[0].id, "sonnet");
        assert_eq!(by_id("codex").models[0].id, "gpt-5");
        assert_eq!(by_id("gemini").version, "1.2.3");
        assert_eq!(by_id("gemini").models[0].id, "gemini-2.5-pro");

        for pf in [&pids_claude, &pids_codex, &pids_gemini] { assert_pids_dead(pf).await; }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn probes_kill_process_group_on_timeout() {
        let tmp = tempfile::tempdir().unwrap();
        let pid_out = tmp.path().join("hang-out.pids");
        let pid_sess = tmp.path().join("hang-sess.pids");
        let bin_out = write_stub(tmp.path(), "hang-out", &format!(
            "#!/bin/sh\n/bin/sleep 30 &\nprintf '%s %s\\n' \"$$\" \"$!\" > '{}'\n/bin/sleep 30\n",
            pid_out.display()
        ));
        let bin_sess = write_stub(tmp.path(), "hang-sess", &format!(
            "#!/bin/sh\n/bin/sleep 30 </dev/null >/dev/null 2>&1 &\nprintf '%s %s\\n' \"$$\" \"$!\" > '{}'\n/bin/sleep 30\n",
            pid_sess.display()
        ));
        let _ = std::process::Command::new("/bin/sh").args(["-c", "/bin/sleep 0"]).status();
        let path_env = tmp.path().to_string_lossy().into_owned();
        let (r1, r2) = tokio::join!(
            run_probe_output(&bin_out, &path_env, &["--version"], Duration::from_millis(2000)),
            run_probe_session(&bin_sess, &path_env, &["app-server"], Duration::from_millis(2000), |_, mut lines| async move {
                lines.next_line().await.ok().flatten()
            }),
        );
        assert!(r1.is_none() && r2.is_none());
        assert_pids_dead(&pid_out).await;
        assert_pids_dead(&pid_sess).await;
    }

    #[test]
    fn apply_headless_cli_env_injects_claude_defaults_and_preserves_overrides() {
        let mut claude_env = BTreeMap::new();
        apply_headless_cli_env("claude", &mut claude_env);
        assert_eq!(claude_env.get("CLAUDE_CODE_SILENT_TURN_REMINDER").map(String::as_str), Some("0"));
        assert_eq!(claude_env.get("CLAUDE_CODE_TODO_REMINDER_MODE").map(String::as_str), Some("off"));

        let mut overridden = BTreeMap::new();
        overridden.insert("CLAUDE_CODE_SILENT_TURN_REMINDER".into(), "1".into());
        overridden.insert("CLAUDE_CODE_TODO_REMINDER_MODE".into(), "on".into());
        apply_headless_cli_env("claude", &mut overridden);
        assert_eq!(overridden.get("CLAUDE_CODE_SILENT_TURN_REMINDER").map(String::as_str), Some("1"));
        assert_eq!(overridden.get("CLAUDE_CODE_TODO_REMINDER_MODE").map(String::as_str), Some("on"));

        for other in ["codex", "gemini", "pi"] {
            let mut env = BTreeMap::new();
            apply_headless_cli_env(other, &mut env);
            assert!(env.is_empty(), "{other} should not get Claude-specific env vars");
        }
    }
}
