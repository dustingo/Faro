//! Execution layer for registered Tools (CLI / MCP / Skill).
//!
//! Every Bot type that needs external capabilities goes through here so that the
//! safety valves (allow_exec, timeout, output cap, env whitelist) are enforced in
//! exactly one place.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

use crate::{child_process::ChildProcess, models::ToolRecord};

/// Hard ceiling on how long any single Tool invocation may run.
pub const MAX_TOOL_TIMEOUT_SECONDS: u64 = 1800;
/// Hard ceiling on captured stdout/stderr per invocation.
pub const MAX_TOOL_OUTPUT_CHARS: usize = 200_000;

/// Result of a single Tool invocation.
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
    /// Present when the Tool's stdout parsed as JSON.
    pub parsed_json: Option<Value>,
    /// Parsed `FARO_METRIC key=value` pairs extracted before stdout truncation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_metrics: Vec<(String, f64)>,
}

impl ToolInvocation {
    fn failed(tool: &ToolRecord, status: &str, err: String, duration_ms: i64) -> Self {
        Self {
            tool_id: tool.id.clone(),
            tool_name: tool.name.clone(),
            kind: tool.kind.clone(),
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

/// Reject Tool kinds this build understands, and reject a `command` that could
/// only have come from an untrusted string (control characters).
pub fn validate_tool(tool: &ToolRecord) -> Result<()> {
    let kind = tool.kind.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "cli" | "mcp" | "skill") {
        return Err(anyhow!(
            "未知的 Tool 类型 '{}'（支持 cli / mcp / skill）",
            tool.kind
        ));
    }
    if tool.command.trim().is_empty() {
        return Err(anyhow!("Tool '{}' 未配置可执行命令", tool.name));
    }
    if tool.command.chars().any(|c| c.is_control()) {
        return Err(anyhow!("Tool '{}' 的命令包含非法控制字符", tool.name));
    }
    if kind == "skill" && !Path::new(tool.command.trim()).is_dir() {
        return Err(anyhow!(
            "Skill Tool '{}' 的路径不是目录：{}",
            tool.name,
            tool.command
        ));
    }
    Ok(())
}

/// Environment variables a child Tool process is always allowed to see.
/// Anything else must be declared explicitly on the Tool record, so that
/// secrets like `LLM_API_KEY` are not leaked to arbitrary CLI commands.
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

fn build_env(tool: &ToolRecord) -> HashMap<String, String> {
    let mut env: HashMap<String, String> = ENV_ALLOWLIST
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect();
    for (k, v) in &tool.env {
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
        let clean = crate::privacy::output(&snippet, self.secrets.iter().copied());
        let clean_trimmed = clean.trim();
        if clean_trimmed.is_empty() {
            return;
        }
        cb.emit(crate::pipeline::RunProgressEvent {
            bot_id: self.bot_id.to_string(),
            phase: "output".to_string(),
            message: clean_trimmed.to_string(),
            detail: self.is_stderr.then(|| "stderr".to_string()),
            ts: crate::config::beijing_now().format("%H:%M:%S").to_string(),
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
        let snippet = clip_snippet(trimmed, Self::MAX_LINE_CHARS);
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

/// Run one Tool with extra args appended to its `args_template`.
///
/// `run_dir` is used as the working directory when the Tool does not declare one.
pub async fn invoke_tool(
    tool: &ToolRecord,
    extra_args: &[String],
    run_dir: &Path,
    timeout_override: Option<u64>,
    accept_nonzero: bool,
    max_output_chars: usize,
) -> ToolInvocation {
    invoke_tool_with_progress(
        tool,
        extra_args,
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

/// Run one Tool while streaming throttled, redacted stdout/stderr lines to `progress`.
#[allow(clippy::too_many_arguments)]
pub async fn invoke_tool_with_progress(
    tool: &ToolRecord,
    extra_args: &[String],
    run_dir: &Path,
    timeout_override: Option<u64>,
    accept_nonzero: bool,
    max_output_chars: usize,
    progress: Option<&crate::pipeline::ProgressCallback>,
    bot_id: Option<&str>,
    extra_secrets: &[&str],
) -> ToolInvocation {
    let started = Instant::now();

    if !tool.enabled {
        return ToolInvocation::failed(tool, "blocked", "Tool 已被停用".to_string(), 0);
    }
    // Safety valve: an explicitly registered Tool still needs `allow_exec` to run.
    if !tool.allow_exec {
        return ToolInvocation::failed(
            tool,
            "blocked",
            "Tool 未开启执行许可（allow_exec），请在工具设置中显式授权".to_string(),
            0,
        );
    }
    if let Err(e) = validate_tool(tool) {
        return ToolInvocation::failed(tool, "blocked", e.to_string(), 0);
    }

    let timeout_secs = timeout_override
        .unwrap_or(tool.timeout_seconds)
        .clamp(1, MAX_TOOL_TIMEOUT_SECONDS);
    let cap = max_output_chars.clamp(1, MAX_TOOL_OUTPUT_CHARS);

    let work_dir: PathBuf = if tool.working_dir.trim().is_empty() {
        run_dir.to_path_buf()
    } else {
        PathBuf::from(tool.working_dir.trim())
    };
    if let Err(e) = std::fs::create_dir_all(&work_dir) {
        return ToolInvocation::failed(
            tool,
            "failed",
            format!("无法创建工作目录 {}: {e}", work_dir.display()),
            started.elapsed().as_millis() as i64,
        );
    }

    let mut cmd = Command::new(tool.command.trim());
    cmd.args(&tool.args_template);
    cmd.args(extra_args);
    cmd.current_dir(&work_dir);
    cmd.env_clear();
    cmd.envs(build_env(tool));
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let (mut child, mut process) = match ChildProcess::spawn(&mut cmd) {
        Ok(c) => c,
        Err(e) => {
            return ToolInvocation::failed(
                tool,
                "failed",
                format!("无法启动 '{}': {e}", tool.command.trim()),
                started.elapsed().as_millis() as i64,
            )
        }
    };

    let mut out = Capture::default();
    let mut err = Capture::default();
    let stdout_pipe = child.stdout.take().expect("piped stdout");
    let stderr_pipe = child.stderr.take().expect("piped stderr");
    let mut combined_secrets: Vec<&str> = tool
        .env
        .iter()
        .filter(|(k, _)| crate::privacy::sensitive(k))
        .map(|(_, v)| v.as_str())
        .collect();
    combined_secrets.extend_from_slice(extra_secrets);
    let stream_bot_id = bot_id.unwrap_or("");
    let out_live = progress.map(|_| LiveStreamEmitter::new(progress, stream_bot_id, false, &combined_secrets));
    let err_live = progress.map(|_| LiveStreamEmitter::new(progress, stream_bot_id, true, &combined_secrets));
    let wait = async {
        let (status, _, _) = tokio::try_join!(
            child.wait(),
            out.drain(stdout_pipe, cap, true, out_live),
            err.drain(stderr_pipe, cap, false, err_live)
        )?;
        Ok::<_, std::io::Error>(status)
    };
    let status = match tokio::time::timeout(Duration::from_secs(timeout_secs), wait).await {
        Ok(Ok(status)) => {
            process.disarm();
            Some(status)
        }
        Ok(Err(e)) => {
            return ToolInvocation::failed(
                tool,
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
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    let clean = |s: &[u8]| {
        crate::privacy::output(
            &String::from_utf8_lossy(s),
            tool.env
                .iter()
                .filter(|(k, _)| crate::privacy::sensitive(k))
                .map(|(_, v)| v.as_str()),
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
        tool_id: tool.id.clone(),
        tool_name: tool.name.clone(),
        kind: tool.kind.clone(),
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
            Some(format!("执行超过 {timeout_secs} 秒被终止"))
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

/// Describe a Skill directory so an agent can be told what it contains without
/// loading every file into context.
pub fn read_skill_manifest(dir: &Path) -> Result<(String, String)> {
    let manifest = dir.join("SKILL.md");
    let raw = std::fs::read_to_string(&manifest)
        .with_context(|| format!("无法读取 {}", manifest.display()))?;
    // Front-matter `name:` / `description:` are the parts worth surfacing.
    let mut name = String::new();
    let mut description = String::new();
    let mut in_front = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            if !in_front && name.is_empty() && description.is_empty() {
                in_front = true;
                continue;
            }
            break;
        }
        if !in_front {
            continue;
        }
        if let Some(v) = trimmed.strip_prefix("name:") {
            name = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = trimmed.strip_prefix("description:") {
            description = v.trim().trim_matches('"').to_string();
        }
    }
    if name.is_empty() {
        name = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "skill".to_string());
    }
    Ok((name, description))
}

/// Render an invocation as a Markdown section for the Bot's report.
pub fn render_invocation_md(inv: &ToolInvocation) -> String {
    let mut out = format!("### {} ({})\n\n", inv.tool_name, inv.kind);
    out.push_str(&format!(
        "- 状态：{} · 退出码：{} · 耗时：{}ms\n\n",
        inv.status,
        inv.exit_code
            .map(|c| c.to_string())
            .unwrap_or_else(|| "-".to_string()),
        inv.duration_ms
    ));
    if let Some(err) = &inv.error {
        out.push_str(&format!("> {err}\n\n"));
    }
    if !inv.stdout.trim().is_empty() {
        out.push_str("```\n");
        out.push_str(inv.stdout.trim_end());
        out.push_str("\n```\n\n");
    }
    if !inv.stderr.trim().is_empty() {
        out.push_str("**stderr**\n\n```\n");
        out.push_str(inv.stderr.trim_end());
        out.push_str("\n```\n\n");
    }
    if inv.truncated {
        out.push_str("_输出已截断_\n\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[cfg(unix)]
    #[tokio::test]
    async fn invoke_tool_with_progress_streams_throttled_redacted_output() {
        let dir = tempfile::tempdir().unwrap();
        let events = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
        let events_cb = events.clone();
        let cb = crate::pipeline::ProgressCallback::new(move |ev| {
            events_cb
                .lock()
                .unwrap()
                .push((ev.phase, ev.message, ev.detail));
        });

        let tool = ToolRecord {
            id: "stream_test".to_string(),
            name: "stream_test".to_string(),
            kind: "cli".to_string(),
            command: "/bin/sh".to_string(),
            env: vec![("API_TOKEN".to_string(), "super-secret-token-123".to_string())],
            enabled: true,
            allow_exec: true,
            ..ToolRecord::default()
        };
        let args = vec![
            "-c".to_string(),
            "i=1; while [ $i -le 200 ]; do echo \"line $i super-secret-token-123\"; i=$((i+1)); done; echo \"err line\" >&2".to_string(),
        ];

        let inv = invoke_tool_with_progress(
            &tool,
            &args,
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
        assert!(captured.len() < 50, "expected throttling, got {} events", captured.len());
        assert!(captured.iter().any(|(phase, _, _)| phase == "output"));
        assert!(captured
            .iter()
            .all(|(_, msg, _)| !msg.contains("super-secret-token-123")));
        assert!(captured
            .iter()
            .any(|(_, msg, detail)| detail.as_deref() == Some("stderr") && msg == "err line"));
    }
}
