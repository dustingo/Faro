//! Hardened subprocess runner for script/CLI Bots: validation, allowlisted env,
//! timeouts, cancellation, concurrent pipe draining, redact-before-truncate caps,
//! live streaming, and `FARO_METRIC key=value` extraction.

use std::collections::{BTreeMap, HashMap};
use std::future::pending;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::child_process::ChildProcess;
use crate::pipeline::{ProgressCallback, RunProgressEvent};
use crate::privacy::Redactor;
use crate::scheduler::CancelToken;

pub const MAX_TOOL_TIMEOUT_SECONDS: u64 = crate::execution::MAX_EXECUTION_TIMEOUT_SECONDS;
pub const MAX_TOOL_OUTPUT_CHARS: usize = 200_000;

#[derive(Debug, Clone, Default)]
pub struct CommandSpec {
    pub id: String, pub name: String, pub command: String, pub args: Vec<String>,
    pub working_dir: String, pub env: Vec<(String, String)>,
    pub timeout_seconds: u64, pub no_timeout: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolInvocation {
    pub tool_id: String, pub tool_name: String, pub kind: String,
    pub status: String, // "ok" | "failed" | "timeout" | "blocked" | "cancelled"
    pub exit_code: Option<i32>, pub duration_ms: i64, pub stdout: String, pub stderr: String,
    pub truncated: bool, pub error: Option<String>, pub parsed_json: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_metrics: Vec<(String, f64)>,
}

impl ToolInvocation {
    fn failed(spec: &CommandSpec, status: &str, err: String, duration_ms: i64) -> Self {
        Self {
            tool_id: spec.id.clone(), tool_name: spec.name.clone(), kind: "cli".into(),
            status: status.into(), exit_code: None, duration_ms, stdout: String::new(),
            stderr: String::new(), truncated: false, error: Some(err), parsed_json: None,
            custom_metrics: Vec::new(),
        }
    }
    pub fn ok(&self) -> bool { self.status == "ok" }
}

pub fn validate_command(spec: &CommandSpec) -> Result<()> {
    if spec.command.trim().is_empty() { return Err(anyhow!("未配置可执行命令")); }
    if spec.command.chars().any(char::is_control) { return Err(anyhow!("命令包含非法控制字符")); }
    Ok(())
}

const ENV_ALLOWLIST: &[&str] = &[
    "PATH", "HOME", "LANG", "LC_ALL", "TMPDIR", "USER", "SHELL", "TERM",
    "SYSTEMROOT", "APPDATA", "LOCALAPPDATA",
];

fn build_env(spec: &CommandSpec) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = ENV_ALLOWLIST
        .iter().filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v))).collect();
    for (k, v) in &spec.env {
        let key = k.trim();
        if !key.is_empty() && !key.contains('=') { env.insert(key.to_string(), v.clone()); }
    }
    env
}

/// Kani-safe UTF-8 floor boundary: largest `i <= max_bytes.min(s.len())` on a char boundary.
fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    let mut i = max_bytes.min(s.len());
    while i > 0 && !s.is_char_boundary(i) { i -= 1; }
    i
}

fn utf8_prefix_len(bytes: &[u8]) -> usize {
    match std::str::from_utf8(bytes) {
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        _ => bytes.len(),
    }
}

fn clip_snippet(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    match trimmed.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}…", trimmed[..floor_char_boundary(trimmed, idx)].trim_end()),
        None => trimmed.to_string(),
    }
}

fn push_capped(out: &mut String, out_chars: &mut usize, text: &str, cap: usize) -> bool {
    if text.is_empty() { return false; }
    let rem = cap.saturating_sub(*out_chars);
    if rem == 0 { return true; }
    match text.char_indices().nth(rem) {
        Some((idx, _)) => { out.push_str(&text[..floor_char_boundary(text, idx)]); *out_chars = cap; true }
        None => { out.push_str(text); *out_chars += text.chars().count(); false }
    }
}

struct LiveStreamEmitter<'a> {
    progress: Option<&'a ProgressCallback>, bot_id: &'a str, is_stderr: bool,
    redactor: Redactor, last_emit: Option<Instant>, pending: Option<String>,
}

impl<'a> LiveStreamEmitter<'a> {
    const MIN_EMIT_INTERVAL: Duration = Duration::from_millis(80);
    const MAX_LINE_CHARS: usize = 240;

    fn new(progress: Option<&'a ProgressCallback>, bot_id: &'a str, is_stderr: bool, secrets: &[&str]) -> Self {
        Self { progress, bot_id, is_stderr, redactor: Redactor::new(secrets.iter().copied()), last_emit: None, pending: None }
    }
    fn emit_raw(&mut self, snippet: String) {
        let Some(cb) = self.progress else { return };
        let clean = snippet.trim();
        if clean.is_empty() { return; }
        cb.emit(RunProgressEvent {
            bot_id: self.bot_id.into(), phase: "output".into(), message: clean.into(),
            detail: self.is_stderr.then(|| "stderr".into()),
            ts: crate::config::local_now().format("%H:%M:%S").to_string(),
        });
        self.last_emit = Some(Instant::now());
        self.pending = None;
    }
    fn push_redacted(&mut self, redacted_trimmed: &str) {
        if self.progress.is_none() || redacted_trimmed.is_empty() { return; }
        let snippet = clip_snippet(redacted_trimmed, Self::MAX_LINE_CHARS);
        if self.last_emit.is_none_or(|t| t.elapsed() >= Self::MIN_EMIT_INTERVAL) { self.emit_raw(snippet); }
        else { self.pending = Some(snippet); }
    }
    #[cfg_attr(not(test), allow(dead_code))]
    fn push_line(&mut self, raw_line: &[u8]) {
        if self.progress.is_none() { return; }
        let lossy = String::from_utf8_lossy(raw_line);
        let trimmed = lossy.trim();
        if !trimmed.is_empty() && !trimmed.starts_with("FARO_METRIC ") {
            let redacted = self.redactor.redact_cow(trimmed);
            self.push_redacted(redacted.trim());
        }
    }
    fn flush(&mut self) { if let Some(s) = self.pending.take() { self.emit_raw(s); } }
}

#[derive(Default)]
struct Capture {
    out: String, out_chars: usize, overflow: bool, pending: Vec<u8>,
    skip_line: bool, metrics: BTreeMap<String, f64>,
}

impl Capture {
    async fn drain(
        &mut self, mut pipe: impl tokio::io::AsyncRead + Unpin, cap: usize, metrics: bool,
        redactor: &Redactor, overlap: usize, mut live: Option<LiveStreamEmitter<'_>>,
    ) -> std::io::Result<()> {
        let (mut buf, window) = ([0u8; 8192], cap.saturating_mul(4).saturating_add(overlap));
        let hard_cap = window.saturating_add(256 * 1024);
        loop {
            let n = pipe.read(&mut buf).await?;
            if n == 0 {
                if !self.skip_line { self.flush_pending(cap, metrics, redactor, live.as_mut(), false); }
                if let Some(l) = live.as_mut() { l.flush(); }
                return Ok(());
            }
            for seg in buf[..n].split_inclusive(|&b| b == b'\n') {
                let nl = seg.ends_with(b"\n");
                if self.skip_line {
                    self.overflow = true;
                    if nl { self.skip_line = false; self.pending.clear(); }
                    continue;
                }
                let limit = if self.out_chars < cap { hard_cap } else { 65536 };
                if (self.out_chars < cap || metrics || live.is_some()) && self.pending.len() <= limit {
                    self.pending.extend_from_slice(seg);
                } else {
                    self.overflow = true;
                }
                if nl {
                    self.flush_pending(cap, metrics, redactor, live.as_mut(), false);
                } else if self.out_chars < cap && self.pending.len() >= window {
                    let text = String::from_utf8_lossy(&self.pending[..utf8_prefix_len(&self.pending)]);
                    let redacted = redactor.redact_cow(&text);
                    if redacted.chars().count() >= cap.saturating_sub(self.out_chars) || self.pending.len() >= hard_cap {
                        if let Some(l) = live.as_mut() { if !text.trim_start().starts_with("FARO_METRIC ") { l.push_redacted(redacted.trim()); } }
                        let _ = push_capped(&mut self.out, &mut self.out_chars, &redacted, cap);
                        self.overflow = true; self.skip_line = true; self.pending.clear();
                    }
                }
            }
        }
    }

    fn flush_pending(&mut self, cap: usize, metrics: bool, redactor: &Redactor, live: Option<&mut LiveStreamEmitter<'_>>, partial: bool) {
        if self.pending.is_empty() { return; }
        if metrics && !partial && self.pending.len() <= 65536 {
            for (k, v) in crate::adapters::cli::parse_faro_metrics(&String::from_utf8_lossy(&self.pending)) {
                if self.metrics.len() < 512 || self.metrics.contains_key(&k) { self.metrics.insert(k, v); }
            }
        }
        let need_out = self.out_chars < cap;
        if need_out || live.is_some() {
            let text = String::from_utf8_lossy(&self.pending);
            let redacted = redactor.redact_cow(&text);
            if let Some(l) = live { if !text.trim_start().starts_with("FARO_METRIC ") { l.push_redacted(redacted.trim()); } }
            if need_out { self.overflow |= push_capped(&mut self.out, &mut self.out_chars, &redacted, cap); } else { self.overflow = true; }
        } else {
            self.overflow = true;
        }
        self.pending.clear();
    }
}

pub async fn invoke_command(spec: &CommandSpec, run_dir: &Path, timeout_override: Option<u64>, accept_nonzero: bool, max_output_chars: usize) -> ToolInvocation {
    run_command(spec, run_dir, timeout_override, accept_nonzero, max_output_chars, None, None, &[], None).await
}

#[allow(clippy::too_many_arguments)]
pub async fn invoke_command_with_progress(
    spec: &CommandSpec, run_dir: &Path, timeout_override: Option<u64>, accept_nonzero: bool,
    max_output_chars: usize, progress: Option<&ProgressCallback>, bot_id: Option<&str>, extra_secrets: &[&str],
) -> ToolInvocation {
    run_command(spec, run_dir, timeout_override, accept_nonzero, max_output_chars, progress, bot_id, extra_secrets, None).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_command(
    spec: &CommandSpec, run_dir: &Path, timeout_override: Option<u64>, accept_nonzero: bool,
    max_output_chars: usize, progress: Option<&ProgressCallback>, bot_id: Option<&str>,
    extra_secrets: &[&str], cancel: Option<&CancelToken>,
) -> ToolInvocation {
    let started = Instant::now();
    let fail = |st, err| ToolInvocation::failed(spec, st, err, started.elapsed().as_millis() as i64);
    if cancel.is_some_and(CancelToken::is_cancelled) { return fail("cancelled", "任务已手动停止".into()); }
    if let Err(e) = validate_command(spec) { return ToolInvocation::failed(spec, "blocked", e.to_string(), 0); }

    let timeout_secs = (!(spec.no_timeout && timeout_override.is_none())).then(|| {
        timeout_override.unwrap_or(if spec.timeout_seconds == 0 { 120 } else { spec.timeout_seconds }).clamp(1, MAX_TOOL_TIMEOUT_SECONDS)
    });
    let cap = max_output_chars.clamp(1, MAX_TOOL_OUTPUT_CHARS);
    let work_dir = if spec.working_dir.trim().is_empty() { run_dir.to_path_buf() } else { PathBuf::from(spec.working_dir.trim()) };
    if let Err(e) = std::fs::create_dir_all(&work_dir) { return fail("failed", format!("无法创建工作目录 {}: {e}", work_dir.display())); }

    let mut cmd = Command::new(spec.command.trim());
    cmd.args(&spec.args).current_dir(&work_dir).env_clear().envs(build_env(spec))
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child, mut process) = match ChildProcess::spawn(&mut cmd) {
        Ok(c) => c,
        Err(e) => return fail("failed", format!("无法启动 '{}': {e}", spec.command.trim())),
    };

    let mut secrets: Vec<&str> = spec.env.iter().filter(|(k, _)| crate::privacy::sensitive(k)).map(|(_, v)| v.as_str()).collect();
    secrets.extend_from_slice(extra_secrets);
    let overlap = secrets.iter().map(|s| s.len()).max().unwrap_or(0).saturating_add(128).clamp(512, 16384);
    let redactor = Redactor::new(secrets.iter().copied());
    let (mut out, mut err) = (Capture::default(), Capture::default());
    let (stdout_pipe, stderr_pipe) = (child.stdout.take().expect("piped stdout"), child.stderr.take().expect("piped stderr"));
    let bid = bot_id.unwrap_or("");
    let out_live = progress.map(|_| LiveStreamEmitter::new(progress, bid, false, &secrets));
    let err_live = progress.map(|_| LiveStreamEmitter::new(progress, bid, true, &secrets));

    enum Outcome { Done(std::io::Result<std::process::ExitStatus>), Timeout, Cancelled }
    let outcome = tokio::select! {
        biased;
        _ = async { match cancel { Some(c) => c.cancelled().await, None => pending::<()>().await } } => Outcome::Cancelled,
        _ = async { match timeout_secs { Some(s) => tokio::time::sleep(Duration::from_secs(s)).await, None => pending::<()>().await } } => Outcome::Timeout,
        res = async {
            let (st, _, _) = tokio::try_join!(
                child.wait(),
                out.drain(stdout_pipe, cap, true, &redactor, overlap, out_live),
                err.drain(stderr_pipe, cap, false, &redactor, overlap, err_live),
            )?;
            Ok::<_, std::io::Error>(st)
        } => Outcome::Done(res),
    };
    let status = match outcome {
        Outcome::Done(Ok(st)) => { process.disarm(); Some(st) }
        Outcome::Done(Err(e)) => return fail("failed", redactor.redact(&format!("读取进程输出失败: {e}"))),
        Outcome::Timeout => { drop(process); let _ = child.kill().await; None }
        Outcome::Cancelled => { drop(process); let _ = child.kill().await; return fail("cancelled", "任务已手动停止".into()); }
    };
    if !out.skip_line { out.flush_pending(cap, false, &redactor, None, true); }
    if !err.skip_line { err.flush_pending(cap, false, &redactor, None, true); }
    let exit_code = status.and_then(|s| s.code());
    let success = status.is_some_and(|s| s.success()) || (accept_nonzero && exit_code.is_some());
    let parsed_json = serde_json::from_str::<Value>(out.out.trim()).ok();
    ToolInvocation {
        tool_id: spec.id.clone(), tool_name: spec.name.clone(), kind: "cli".into(),
        status: if status.is_none() { "timeout" } else if success { "ok" } else { "failed" }.into(),
        exit_code, duration_ms: started.elapsed().as_millis() as i64,
        stdout: out.out, stderr: err.out, truncated: out.overflow || err.overflow,
        error: if status.is_none() { Some(format!("执行超过 {} 秒被终止", timeout_secs.unwrap_or(0))) }
            else if success { None }
            else { Some(exit_code.map_or_else(|| "进程被信号终止".into(), |c| format!("退出码 {c}"))) },
        parsed_json, custom_metrics: out.metrics.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[cfg(unix)]
    #[tokio::test]
    async fn invoke_command_with_progress_streams_throttled_redacted_output() {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
        let events_cb = events.clone();
        let cb = crate::pipeline::ProgressCallback::new(move |ev| {
            events_cb
                .lock()
                .unwrap()
                .push((ev.phase, ev.message, ev.detail));
        });

        let spec = CommandSpec {
            id: "stream_test".to_string(),
            name: "stream_test".to_string(),
            command: "/bin/sh".to_string(),
            args: vec![
                "-c".to_string(),
                "i=1; while [ $i -le 200 ]; do echo \"line $i super-secret-token-123\"; i=$((i+1)); done; echo \"err line\" >&2".to_string(),
            ],
            env: vec![("API_TOKEN".to_string(), "super-secret-token-123".to_string())],
            ..CommandSpec::default()
        };

        let inv = invoke_command_with_progress(
            &spec,
            dir.path(),
            Some(10),
            false,
            20_000,
            Some(&cb),
            Some("bot_stream"),
            &["extra-secret-xyz"],
        )
        .await;

        assert_eq!(inv.status, "ok");
        let captured = events.lock().unwrap();
        assert!(!captured.is_empty());
        assert!(
            captured.len() < 50,
            "expected throttling, got {} events",
            captured.len()
        );
        assert!(captured.iter().any(|(phase, _, _)| phase == "output"));
        assert!(captured
            .iter()
            .all(|(_, msg, _)| !msg.contains("super-secret-token-123")));
        assert!(captured
            .iter()
            .any(|(_, msg, detail)| detail.as_deref() == Some("stderr") && msg == "err line"));
    }

    #[test]
    fn live_stream_emitter_redacts_secret_crossing_truncation_boundary() {
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = events.clone();
        let cb = crate::pipeline::ProgressCallback::new(move |ev| {
            sink.lock().unwrap().push(ev.message);
        });
        let secret = "SECRET_BOUNDARY_TOKEN_1234567890_ABCDEFGHIJ";
        let line = format!("{} {}", "a".repeat(225), secret);
        let secrets = [secret];
        let mut emitter = LiveStreamEmitter::new(Some(&cb), "bot", false, &secrets);
        emitter.push_line(line.as_bytes());
        let captured = events.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert!(!captured[0].contains("SECRET_BOUNDARY_TOKEN"));
        assert!(captured[0].contains("[REDACTED]"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn invoke_command_respects_no_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let spec = CommandSpec {
            id: "unlimited".into(),
            name: "Unlimited".into(),
            command: "/bin/sh".into(),
            args: vec!["-c".into(), "echo done-unlimited".into()],
            timeout_seconds: 1,
            no_timeout: true,
            ..CommandSpec::default()
        };
        let inv = invoke_command(&spec, dir.path(), None, false, 4096).await;
        assert_eq!(inv.status, "ok");
        assert!(inv.stdout.contains("done-unlimited"));
    }
}
