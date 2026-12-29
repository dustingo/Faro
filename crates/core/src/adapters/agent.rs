//! `agent` — hands the question to an agent runtime and records its Observation.

use std::{future::pending, path::{Path, PathBuf}, process::Stdio, time::Duration};
use anyhow::Result;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::{models::{AgentTaskParams, RawObservation, SourceSpec}, pipeline::emit_progress};

const DEFAULT_AGENT_TIMEOUT_SECONDS: u64 = 300;

fn agent_timeout(seconds: u64, no_timeout: bool) -> Option<u64> {
    if no_timeout { None }
    else if seconds == 0 { Some(DEFAULT_AGENT_TIMEOUT_SECONDS) }
    else { Some(seconds.min(crate::execution::MAX_EXECUTION_TIMEOUT_SECONDS)) }
}

fn runtime_paths(ctx: &AdapterCtx<'_>) -> crate::config::RuntimePaths {
    let dir = ctx.run_dir.parent().and_then(Path::parent).and_then(Path::parent).unwrap_or_else(|| Path::new("."));
    crate::config::RuntimePaths::from_data_dir(dir)
}

async fn wait_cancel(cancel: Option<&crate::scheduler::CancelToken>) {
    match cancel { Some(c) => c.cancelled().await, None => pending::<()>().await }
}

pub fn should_failover_error(error_text: &str) -> bool {
    let s = error_text.to_lowercase();
    [
        "401", "403", "429", "502", "503", "529",
        "not logged in", "unauthorized", "login required", "set an auth method",
        "no credits", "insufficient_quota", "insufficient credit",
        "rate limit", "overloaded",
        "model not found", "model_not_found", "unknown model", "model is not supported",
        "找不到 cli", "找不到本机 cli",
        "timed out", "timeout", "connection refused", "connection reset", "限流", "超时",
    ].iter().any(|p| s.contains(p))
}

fn runtime_display_label(rt: &crate::config::ResolvedAgentRuntime) -> String {
    let m = rt.model.trim();
    if m.is_empty() || m == "default" { format!("{} / default", rt.cli_id.trim()) }
    else { format!("{} / {m}", rt.cli_id.trim()) }
}

pub struct AgentAdapter;

impl Adapter for AgentAdapter {
    fn id(&self) -> &'static str { "agent" }
    fn describe(&self) -> &'static str { "交由 Agent 运行时调研" }

    fn fetch<'a>(&'a self, ctx: &'a AdapterCtx<'a>, source: &'a SourceSpec) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            let mut ap: AgentTaskParams = serde_json::from_value(source.params.clone()).unwrap_or_default();
            if ctx.execution.timeout > 0 { ap.timeout_seconds = ctx.execution.timeout; }
            let cwd = ctx.execution.directory(ctx.run_dir);
            let instruction = ap.instruction.trim().to_string();
            if instruction.is_empty() { anyhow::bail!("agent adapter 未配置任务指令"); }
            let runtime = ctx.settings.agent_runtime.clone();
            let paths = runtime_paths(ctx);
            let system_prompt = crate::config::load_agent_system_prompt(paths.prompts_dir.as_deref());
            let (memory_enabled, alert_enabled, fallback_runtimes) = ctx.db.get_bot(ctx.bot_id).ok().flatten()
                .map(|b| (b.config.memory_enabled, b.config.alert_enabled, b.config.fallback_runtimes)).unwrap_or((true, false, Vec::new()));
            let timeout = agent_timeout(ap.timeout_seconds, ctx.execution.no_timeout);

            if ap.bridge_script.trim().is_empty() {
                let Some(rt) = runtime.as_ref() else {
                    anyhow::bail!("未选择本机 CLI，请在 Bot 的「本机模型」中选择可用的原生 CLI");
                };
                if !crate::agent_cli::supports_execution(&rt.cli_id) {
                    anyhow::bail!("运行时「{}」尚未接入后台执行", rt.cli_id);
                }
                fn norm_m(m: &str) -> &str { let t = m.trim(); if t == "default" { "" } else { t } }
                let mut candidates = vec![rt.clone()];
                for fb in fallback_runtimes {
                    let cli = fb.cli_id.trim();
                    if cli.is_empty() || !crate::agent_cli::supports_execution(cli) { continue; }
                    if candidates.iter().any(|c| c.cli_id.trim() == cli && norm_m(&c.model) == norm_m(&fb.model)) { continue; }
                    candidates.push(fb);
                }
                let primary_label = runtime_display_label(rt);
                let prev_mem = memory_enabled.then(|| ctx.db.get_bot_memory(ctx.bot_id).ok().flatten()).flatten();
                let eff_inst = crate::memory::build_agent_instruction(&instruction, prev_mem.as_ref(), ctx.chain_context, memory_enabled, alert_enabled);
                let session_dir = crate::agent_cli::pi_sessions_dir(&paths.data_dir);
                let mut last_err = String::new();
                for (idx, cand) in candidates.iter().enumerate() {
                    let cand_label = runtime_display_label(cand);
                    if idx > 0 {
                        emit_progress(&ctx.progress, ctx.bot_id, "cli",
                            format!("主模型受限，自动切换备用模型 {cand_label}"),
                            Some(last_err.clone()));
                    }
                    let resolved_env = ctx.execution.resolve_environment_with(&cand.env).await?;
                    let res = crate::agent_cli::execute_cli(crate::agent_cli::CliExecRequest {
                        runtime: cand, bot_id: ctx.bot_id, instruction: &eff_inst, system_prompt: &system_prompt,
                        cwd: Some(cwd), session_dir: Some(&session_dir), env: resolved_env.values,
                        text_only: false, timeout_seconds: timeout, progress: ctx.progress.clone(), cancel: ctx.cancel.clone(),
                    }).await;
                    let redactor = crate::privacy::Redactor::new(resolved_env.secret_values.iter().map(String::as_str));
                    match res {
                        Ok(out) => {
                            let mut p = crate::memory::parse_agent_memory_output(&redactor.redact(&out.text));
                            if idx > 0 {
                                p.clean_markdown = format!(
                                    "> ℹ️ 主模型（{primary_label}）暂不可用，本次已自动由备用模型（{cand_label}）兜底完成。\n\n{}",
                                    p.clean_markdown
                                );
                            }
                            return Ok(vec![RawObservation::new("agent_report", "agent_text", json!({
                                "text": p.clean_markdown,
                                "delta": if memory_enabled { p.delta } else { "changed".into() },
                                "next_memory": if memory_enabled { p.next_memory } else { String::new() },
                                "alert_severity": p.alert_severity.map(|s| s.as_str()), "alert_title": p.alert_title,
                                "pause_self": p.pause_self,
                                "fallback_used": idx > 0, "runtime_used": cand_label,
                                "error": Value::Null, "tools_available": 0, "session": out.session,
                                "tool_events": out.tool_events, "failed": 0.0,
                            }))]);
                        }
                        Err(e) => {
                            if ctx.cancel.as_ref().is_some_and(|c| c.is_cancelled()) { return Err(e); }
                            last_err = redactor.redact(&e.to_string());
                            if idx + 1 < candidates.len() && should_failover_error(&last_err) {
                                continue;
                            }
                            return Ok(vec![RawObservation::new("agent_report", "agent_text", json!({
                                "text": "", "error": last_err,
                                "fallback_used": idx > 0, "runtime_used": cand_label,
                                "tools_available": 0, "session": Value::Null, "failed": 1.0,
                            }))]);
                        }
                    }
                }
                return Ok(vec![RawObservation::new("agent_report", "agent_text", json!({
                    "text": "", "error": last_err,
                    "tools_available": 0, "session": Value::Null, "failed": 1.0,
                }))]);
            }

            let bridge = run_bridge(ctx, &ap, runtime.as_ref(), &instruction, &system_prompt, cwd, memory_enabled, timeout);
            match timeout {
                Some(secs) => tokio::time::timeout(Duration::from_secs(secs), bridge).await.map_err(|_| anyhow::anyhow!("Agent 执行超时"))?,
                None => bridge.await,
            }
        })
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_bridge(
    ctx: &AdapterCtx<'_>, ap: &AgentTaskParams, runtime: Option<&crate::config::ResolvedAgentRuntime>,
    instruction: &str, system_prompt: &str, cwd: &Path, memory_enabled: bool, timeout: Option<u64>,
) -> Result<Vec<RawObservation>> {
    let interp = ap.bridge_command.trim();
    if interp.is_empty() { anyhow::bail!("自定义 bridge_script 需要同时指定 bridge_command"); }
    let runtime_model = runtime.map(|r| r.model.clone()).unwrap_or_default();
    let request = json!({
        "instruction": instruction, "system_prompt": system_prompt, "agent_runtime": runtime,
        "cwd": cwd.display().to_string(), "max_turns": 0, "timeout_seconds": timeout.unwrap_or(0),
    });

    let mut cmd = tokio::process::Command::new(interp);
    cmd.arg(PathBuf::from(ap.bridge_script.trim())).current_dir(cwd).envs(ctx.execution.environment())
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if runtime.is_some_and(|r| !r.cli_id.is_empty()) {
        let (path, home) = (std::env::var("PATH").unwrap_or_default(), std::env::var("HOME").unwrap_or_default());
        cmd.env("PATH", crate::agent_cli::augmented_path(&path, &home));
    }

    let (mut child, mut process) = crate::child_process::ChildProcess::spawn(&mut cmd)
        .map_err(|e| anyhow::anyhow!("无法启动 agent 桥接进程（{interp}）: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(request.to_string().as_bytes()).await;
        let _ = stdin.shutdown().await;
    }
    let mut stderr_task = child.stderr.take().map(|err| tokio::spawn(async move {
        let mut buf = String::new();
        let _ = err.take(256 * 1024).read_to_string(&mut buf).await;
        buf
    }));

    let (mut text, mut agent_error, mut session_info) = (String::new(), None, None);
    let cancel = ctx.cancel.as_ref();
    let drain_and_wait = async {
        if let Some(stdout) = child.stdout.take() {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(raw)) = lines.next_line().await {
                let line = raw.trim();
                if line.is_empty() { continue; }
                match serde_json::from_str::<Value>(line) {
                    Ok(v) => match v["type"].as_str() {
                        Some("progress") => {
                            let msg = v["message"].as_str().unwrap_or("");
                            if !msg.is_empty() {
                                let detail = v["detail"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
                                emit_progress(&ctx.progress, ctx.bot_id, v["phase"].as_str().unwrap_or("cli"), msg, detail);
                            }
                        }
                        Some("session") => {
                            let (cid, sid) = (v["cli_id"].as_str().unwrap_or("").trim(), v["session_id"].as_str().unwrap_or("").trim());
                            if !cid.is_empty() && !sid.is_empty() {
                                session_info = Some(json!({ "cli_id": cid, "session_id": sid, "cwd": v["cwd"].as_str().unwrap_or("").trim(), "model": runtime_model }));
                            }
                        }
                        Some("text") => if let Some(t) = v["text"].as_str() { text.push_str(t); text.push('\n'); },
                        Some("error") => agent_error = v["message"].as_str().map(String::from),
                        _ => {}
                    },
                    Err(_) => { text.push_str(line); text.push('\n'); }
                }
            }
        }
        let status = child.wait().await.map_err(|e| anyhow::anyhow!("等待 agent 进程失败: {e}"))?;
        let stderr = match stderr_task.take() { Some(h) => h.await.unwrap_or_default(), None => String::new() };
        Ok::<_, anyhow::Error>((status, stderr))
    };

    let (status, stderr) = tokio::select! {
        biased;
        _ = wait_cancel(cancel) => {
            drop(process); let _ = child.kill().await;
            if let Some(h) = stderr_task.take() { h.abort(); }
            anyhow::bail!("任务已手动停止");
        }
        res = drain_and_wait => res?,
    };
    process.disarm();

    if !status.success() && agent_error.is_none() {
        let clean: String = crate::privacy::text(&stderr).chars().take(300).collect();
        agent_error = Some(format!("agent 退出码 {:?}: {}", status.code(), clean.trim()));
    }
    let parsed = crate::memory::parse_agent_memory_output(text.trim());
    Ok(vec![RawObservation::new("agent_report", "agent_text", json!({
        "text": parsed.clean_markdown, "delta": parsed.delta,
        "next_memory": if memory_enabled { parsed.next_memory } else { String::new() },
        "alert_severity": parsed.alert_severity.map(|s| s.as_str()), "alert_title": parsed.alert_title,
        "pause_self": parsed.pause_self,
        "error": agent_error, "tools_available": 0, "session": session_info,
        "failed": if agent_error.is_some() { 1.0 } else { 0.0 },
    }))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_timeout_supports_default_ceiling_and_unlimited() {
        assert_eq!(agent_timeout(0, false), Some(DEFAULT_AGENT_TIMEOUT_SECONDS));
        assert_eq!(agent_timeout(600, false), Some(600));
        assert_eq!(
            agent_timeout(999_999, false),
            Some(crate::execution::MAX_EXECUTION_TIMEOUT_SECONDS)
        );
        assert_eq!(agent_timeout(0, true), None);
        assert_eq!(agent_timeout(300, true), None);
    }

    #[test]
    fn should_failover_error_matches_recoverable_runtime_errors_only() {
        assert!(should_failover_error("429 rate limit exceeded"));
        assert!(should_failover_error("claude · 401 not logged in"));
        assert!(should_failover_error("insufficient_quota: no credits"));
        assert!(should_failover_error("model_not_found: bad-model"));
        assert!(should_failover_error("找不到本机 CLI「claude」"));
        assert!(should_failover_error("request timed out"));
        assert!(!should_failover_error("syntax error in user script"));
        assert!(!should_failover_error("invalid json output"));
    }
}
