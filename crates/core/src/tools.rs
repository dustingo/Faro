//! Hardened subprocess runner for script/CLI Bots.
//!
//! Enforces command validation, environment allowlist, timeouts, concurrent
//! stdout/stderr draining, output caps, secret redaction, live throttled
//! streaming, and `FARO_METRIC key=value` extraction in one place.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

use crate::child_process::ChildProcess;

/// Hard ceiling on an explicit numeric script timeout (24 hours).
/// Set `CommandSpec::no_timeout = true` to run without a timeout ceiling.
pub const MAX_TOOL_TIMEOUT_SECONDS: u64 = crate::execution::MAX_EXECUTION_TIMEOUT_SECONDS;
/// Hard ceiling on captured stdout/stderr per invocation.
pub const MAX_TOOL_OUTPUT_CHARS: usize = 200_000;

/// Spec for a single local command invocation.
#[derive(Debug, Clone, Default)]
pub struct CommandSpec {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub working_dir: String,
    pub env: Vec<(String, String)>,
    pub timeout_seconds: u64,
    pub no_timeout: bool,
}

/// Result of a single command invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolInvocation {
    pub tool_id: String,
    pub tool_name: String,
    pub kind: String,
    pub status: String, // "ok" | "failed" | "timeout" | "blocked"
    pub exit_code: Option<i32>,
    pub duration_ms: i64,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub error: Option<String>,
    /// Present when stdout parsed as JSON.
    pub parsed_json: Option<Value>,
    /// Parsed `FARO_METRIC key=value` pairs extracted before stdout truncation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_metrics: Vec<(String, f64)>,
}

impl ToolInvocation {
    fn failed(spec: &CommandSpec, status: &str, err: String, duration_ms: i64) -> Self {
        Self {
            tool_id: spec.id.clone(),
            tool_name: spec.name.clone(),
            kind: "cli".to_string(),
            status: status.to_string(),
            exit_code: None,
            duration_ms,
            stdout: String::new(),
            stderr: String::new(),
            truncated: false,
            error: Some(err),
            parsed_json: None,
            custom_metrics: Vec::new(),
        }
    }

    pub fn ok(&self) -> bool {
        self.status == "ok"
    }
}

pub fn validate_command(spec: &CommandSpec) -> Result<()> {
    if spec.command.trim().is_empty() {
        return Err(anyhow!("未配置可执行命令"));
    }
    if spec.command.chars().any(|c| c.is_control()) {
        return Err(anyhow!("命令包含非法控制字符"));
    }
    Ok(())
}

/// Environment variables a child script process is always allowed to see.
const ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "LC_ALL",
    "TMPDIR",
    "USER",
    "SHELL",
    "TERM",
    "SYSTEMROOT",
    "APPDATA",
    "LOCALAPPDATA",
];

fn build_env(spec: &CommandSpec) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = ENV_ALLOWLIST
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect();
    for (k, v) in &spec.env {
        let key = k.trim();
        if key.is_empty() || key.contains('=') {
            continue;
        }
        env.insert(key.to_string(), v.clone());
    }
    env
}

fn truncate_chars(raw: &str, max_chars: usize) -> (String, bool) {
    if raw.chars().count() <= max_chars {
        return (raw.to_string(), false);
    }
    let out: String = raw.chars().take(max_chars).collect();
    (out, true)
}

fn clip_snippet(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    match trimmed.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}…", trimmed[..idx].trim_end()),
        None => trimmed.to_string(),
    }
}

struct LiveStreamEmitter<'a> {
    progress: Option<&'a crate::pipeline::ProgressCallback>,
    bot_id: &'a str,
    is_stderr: bool,
    secrets: &'a [&'a str],
    last_emit: Option<Instant>,
    pending: Option<String>,
}

impl<'a> LiveStreamEmitter<'a> {
    const MIN_EMIT_INTERVAL: Duration = Duration::from_millis(80);
    const MAX_LINE_CHARS: usize = 240;

    fn new(
        progress: Option<&'a crate::pipeline::ProgressCallback>,
        bot_id: &'a str,
        is_stderr: bool,
        secrets: &'a [&'a str],
    ) -> Self {
        Self {
            progress,
            bot_id,
            is_stderr,
            secrets,
            last_emit: None,
            pending: None,
        }
    }

    fn emit_raw(&mut self, snippet: String) {
        let Some(cb) = self.progress else {
            return;
        };
        let clean_trimmed = snippet.trim();
        if clean_trimmed.is_empty() {
            return;
        }
        cb.emit(crate::pipeline::RunProgressEvent {
            bot_id: self.bot_id.to_string(),
            phase: "output".to_string(),
            message: clean_trimmed.to_string(),
            detail: self.is_stderr.then(|| "stderr".to_string()),
            ts: crate::config::local_now().format("%H:%M:%S").to_string(),
        });
        self.last_emit = Some(Instant::now());
        self.pending = None;
    }

    fn push_line(&mut self, raw_line: &[u8]) {
        if self.progress.is_none() {
            return;
        }
        let lossy = String::from_utf8_lossy(raw_line);
        let trimmed = lossy.trim();
        if trimmed.is_empty() || trimmed.starts_with("FARO_METRIC ") {
            return;
        }
        let redacted = crate::privacy::output(trimmed, self.secrets.iter().copied());
        let snippet = clip_snippet(redacted.trim(), Self::MAX_LINE_CHARS);
        let due = self
            .last_emit
            .is_none_or(|t| t.elapsed() >= Self::MIN_EMIT_INTERVAL);
        if due {
            self.emit_raw(snippet);
        } else {
            self.pending = Some(snippet);
        }
    }

    fn flush(&mut self) {
        if let Some(snippet) = self.pending.take() {
            self.emit_raw(snippet);
        }
    }
}

// Drain both pipes concurrently, keeping at most four UTF-8 bytes per
// requested character plus bounded scratch space for a metric line.
#[derive(Default)]
struct Capture {
    data: Vec<u8>,
    overflow: bool,
    metrics: std::collections::BTreeMap<String, f64>,
}
impl Capture {
    async fn drain(
        &mut self,
        mut pipe: impl tokio::io::AsyncRead + Unpin,
        cap: usize,
        metrics: bool,
        mut live: Option<LiveStreamEmitter<'_>>,
    ) -> std::io::Result<()> {
        use tokio::io::AsyncReadExt;
        let mut buf = [0; 8192];
        let mut line = Vec::new();
        let track_lines = metrics || live.as_ref().is_some_and(|l| l.progress.is_some());
        loop {
            let n = pipe.read(&mut buf).await?;
            let take = (4 * cap).saturating_sub(self.data.len()).min(n);
            self.data.extend_from_slice(&buf[..take]);
            self.overflow |= take < n;
            if track_lines {
                for segment in buf[..n].split_inclusive(|&b| b == b'\n') {
                    if line.len() <= 65536 {
                        line.extend_from_slice(segment);
                    }
                    if segment.ends_with(b"\n") {
                        if metrics {
                            self.add_metrics(&line);
                        }
                        if let Some(emitter) = live.as_mut() {
                            emitter.push_line(&line);
                        }
                        line.clear();
                    }
                }
            }
            if n == 0 {
                if !line.is_empty() {
                    if metrics {
                        self.add_metrics(&line);
                    }
                    if let Some(emitter) = live.as_mut() {
                        emitter.push_line(&line);
                    }
                }
                if let Some(emitter) = live.as_mut() {
                    emitter.flush();
                }
                break;
            }
        }
        Ok(())
    }
    fn add_metrics(&mut self, line: &[u8]) {
        if line.len() > 65536 {
            return;
        }
        for (key, value) in crate::adapters::cli::parse_faro_metrics(&String::from_utf8_lossy(line))
        {
            if self.metrics.len() < 512 || self.metrics.contains_key(&key) {
                self.metrics.insert(key, value);
            }
        }
    }
}

/// Run a local command without progress streaming.
pub async fn invoke_command(
    spec: &CommandSpec,
    run_dir: &Path,
    timeout_override: Option<u64>,
    accept_nonzero: bool,
    max_output_chars: usize,
) -> ToolInvocation {
    invoke_command_with_progress(
        spec,
        run_dir,
        timeout_override,
        accept_nonzero,
        max_output_chars,
        None,
        None,
        &[],
    )
    .await
}

/// Run a local command while streaming throttled, redacted stdout/stderr lines to `progress`.
#[allow(clippy::too_many_arguments)]
pub async fn invoke_command_with_progress(
    spec: &CommandSpec,
    run_dir: &Path,
    timeout_override: Option<u64>,
    accept_nonzero: bool,
    max_output_chars: usize,
    progress: Option<&crate::pipeline::ProgressCallback>,
    bot_id: Option<&str>,
    extra_secrets: &[&str],
) -> ToolInvocation {
    let started = Instant::now();

    if let Err(e) = validate_command(spec) {
        return ToolInvocation::failed(spec, "blocked", e.to_string(), 0);
    }

    let timeout_secs: Option<u64> = if spec.no_timeout && timeout_override.is_none() {
        None
    } else {
        Some(
            timeout_override
                .unwrap_or(if spec.timeout_seconds == 0 {
                    120
                } else {
                    spec.timeout_seconds
                })
                .clamp(1, MAX_TOOL_TIMEOUT_SECONDS),
        )
    };
    let cap = max_output_chars.clamp(1, MAX_TOOL_OUTPUT_CHARS);

    let work_dir: PathBuf = if spec.working_dir.trim().is_empty() {
        run_dir.to_path_buf()
    } else {
        PathBuf::from(spec.working_dir.trim())
    };
    if let Err(e) = std::fs::create_dir_all(&work_dir) {
        return ToolInvocation::failed(
            spec,
            "failed",
            format!("无法创建工作目录 {}: {e}", work_dir.display()),
            started.elapsed().as_millis() as i64,
        );
    }

    let mut cmd = Command::new(spec.command.trim());
    cmd.args(&spec.args);
    cmd.current_dir(&work_dir);
    cmd.env_clear();
    cmd.envs(build_env(spec));
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let (mut child, mut process) = match ChildProcess::spawn(&mut cmd) {
        Ok(c) => c,
        Err(e) => {
            return ToolInvocation::failed(
                spec,
                "failed",
                format!("无法启动 '{}': {e}", spec.command.trim()),
                started.elapsed().as_millis() as i64,
            )
        }
    };

    let mut out = Capture::default();
    let mut err = Capture::default();
    let stdout_pipe = child.stdout.take().expect("piped stdout");
    let stderr_pipe = child.stderr.take().expect("piped stderr");
    let mut combined_secrets: Vec<&str> = spec
        .env
        .iter()
        .filter(|(k, _)| crate::privacy::sensitive(k))
        .map(|(_, v)| v.as_str())
        .collect();
    combined_secrets.extend_from_slice(extra_secrets);
    let stream_bot_id = bot_id.unwrap_or("");
    let out_live =
        progress.map(|_| LiveStreamEmitter::new(progress, stream_bot_id, false, &combined_secrets));
    let err_live =
        progress.map(|_| LiveStreamEmitter::new(progress, stream_bot_id, true, &combined_secrets));
    let wait = async {
        let (status, _, _) = tokio::try_join!(
            child.wait(),
            out.drain(stdout_pipe, cap, true, out_live),
            err.drain(stderr_pipe, cap, false, err_live)
        )?;
        Ok::<_, std::io::Error>(status)
    };
    let status = match timeout_secs {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), wait).await {
            Ok(Ok(status)) => {
                process.disarm();
                Some(status)
            }
            Ok(Err(e)) => {
                return ToolInvocation::failed(
                    spec,
                    "failed",
                    format!("读取进程输出失败: {e}"),
                    started.elapsed().as_millis() as i64,
                )
            }
            Err(_) => {
                drop(process);
                let _ = child.kill().await;
                None
            }
        },
        None => match wait.await {
            Ok(status) => {
                process.disarm();
                Some(status)
            }
            Err(e) => {
                return ToolInvocation::failed(
                    spec,
                    "failed",
                    format!("读取进程输出失败: {e}"),
                    started.elapsed().as_millis() as i64,
                )
            }
        },
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    let clean = |s: &[u8]| {
        crate::privacy::output(
            &String::from_utf8_lossy(s),
            combined_secrets.iter().copied(),
        )
    };
    let raw_stdout = clean(&out.data);
    let custom_metrics = out.metrics.into_iter().collect();
    let (stdout, t1) = truncate_chars(&raw_stdout, cap);
    let (stderr, t2) = truncate_chars(&clean(&err.data), cap);
    let exit_code = status.and_then(|s| s.code());

    let success = status.is_some_and(|s| s.success()) || (accept_nonzero && exit_code.is_some());
    let parsed_json = serde_json::from_str::<Value>(stdout.trim()).ok();

    ToolInvocation {
        tool_id: spec.id.clone(),
        tool_name: spec.name.clone(),
        kind: "cli".to_string(),
        status: if status.is_none() {
            "timeout"
        } else if success {
            "ok"
        } else {
            "failed"
        }
        .to_string(),
        exit_code,
        duration_ms,
        stdout,
        stderr,
        truncated: t1 || t2 || out.overflow || err.overflow,
        error: if status.is_none() {
            Some(format!(
                "执行超过 {} 秒被终止",
                timeout_secs.unwrap_or(0)
            ))
        } else if success {
            None
        } else {
            Some(match exit_code {
                Some(c) => format!("退出码 {c}"),
                None => "进程被信号终止".to_string(),
            })
        },
        parsed_json,
        custom_metrics,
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
