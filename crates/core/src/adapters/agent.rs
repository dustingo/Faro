//! `agent` — hands the question to an agent runtime.
//!
//! Two things make this adapter safe to reason about:
//!
//! 1. Its output is still an **Observation**, so it lands in the same table and
//!    is judged by the same rules. An agent cannot bypass the pipeline.
//! 2. Native CLI invocations are delegated to the selected CLI with its full
//!    native permissions; Faro does not add a second tool sandbox.

use anyhow::Result;
use serde_json::json;
use std::process::Stdio;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::bots::agent_task::build_tool_manifest;
use crate::models::{AgentTaskParams, RawObservation, SourceSpec};
use crate::pipeline::emit_progress;

const DEFAULT_AGENT_TIMEOUT_SECONDS: u64 = 300;

fn agent_timeout(seconds: u64) -> u64 {
    if seconds == 0 {
        DEFAULT_AGENT_TIMEOUT_SECONDS
    } else {
        seconds.min(1800)
    }
}

pub struct AgentAdapter;

fn runtime_paths(ctx: &AdapterCtx<'_>) -> crate::config::RuntimePaths {
    crate::config::RuntimePaths::from_data_dir(
        ctx.run_dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .unwrap_or_else(|| std::path::Path::new(".")),
    )
}

impl Adapter for AgentAdapter {
    fn id(&self) -> &'static str {
        "agent"
    }

    fn describe(&self) -> &'static str {
        "交由 Agent 运行时调研"
    }

    fn fetch<'a>(
        &'a self,
        ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            let mut ap: AgentTaskParams =
                serde_json::from_value(source.params.clone()).unwrap_or_default();

            if ctx.execution.timeout > 0 {
                ap.timeout_seconds = ctx.execution.timeout;
            }
            let cwd = ctx.execution.directory(ctx.run_dir);
            let instruction = ap.instruction.trim().to_string();
            if instruction.is_empty() {
                anyhow::bail!("agent adapter 未配置任务指令");
            }

            // 选了运行时，就按运行时走；没选才回落到模型连接（旧的 API 路径）。
            // 两条路的凭据要求完全不同，所以分开判断，不要混成一个 provider 检查。
            let runtime = ctx.settings.agent_runtime.clone();
            match &runtime {
                Some(rt)
                    if ap.bridge_script.trim().is_empty()
                        && !crate::agent_cli::supports_execution(&rt.cli_id) =>
                {
                    anyhow::bail!("运行时「{}」尚未接入后台执行", rt.cli_id);
                }
                Some(_) => {}
                None => {
                    let provider = ctx.settings.model_provider.trim().to_ascii_lowercase();
                    if !provider.is_empty() && provider != "anthropic" {
                        anyhow::bail!(
                            "当前模型连接的 provider 是 `{provider}`，Agent 运行时只认 Anthropic 凭据；请在该 Bot 的「本机模型」选择 CLI，或使用 Anthropic 模型连接"
                        );
                    }
                }
            }

            // Only Tools the Bot is bound to *and* the source explicitly allows.
            let mut bound = ctx.db.resolve_bot_tools(ctx.tool_ids)?;
            if let Some(ids) = source.params.get("tool_ids").and_then(|v| v.as_array()) {
                bound.retain(|tool| ids.iter().any(|id| id.as_str() == Some(&tool.id)));
            }
            let manifest = build_tool_manifest(&bound);
            let paths = runtime_paths(ctx);
            let system_prompt =
                crate::config::load_agent_system_prompt(paths.prompts_dir.as_deref());

            if ap.bridge_script.trim().is_empty() {
                let Some(rt) = runtime.as_ref() else {
                    anyhow::bail!("未选择本机 CLI，请在 Bot 的「本机模型」中选择可用的原生 CLI");
                };
                let memory_enabled = ctx
                    .db
                    .get_bot(ctx.bot_id)
                    .ok()
                    .flatten()
                    .map(|b| b.config.memory_enabled)
                    .unwrap_or(true);
                let prev_memory = if memory_enabled {
                    ctx.db.get_bot_memory(ctx.bot_id).ok().flatten()
                } else {
                    None
                };
                let effective_instruction = crate::memory::build_agent_memory_instruction(
                    &instruction,
                    prev_memory.as_ref(),
                    ctx.chain_context,
                    memory_enabled,
                );
                let resolved_env = ctx.execution.resolve_environment_with(&rt.env).await?;
                let session_dir = crate::agent_cli::pi_sessions_dir(&paths.data_dir);
                let res = crate::agent_cli::execute_cli(crate::agent_cli::CliExecRequest {
                    runtime: rt,
                    bot_id: ctx.bot_id,
                    instruction: &effective_instruction,
                    system_prompt: &system_prompt,
                    cwd: Some(cwd),
                    session_dir: Some(&session_dir),
                    env: resolved_env.values,
                    text_only: false,
                    timeout_seconds: Some(agent_timeout(ap.timeout_seconds)),
                    progress: ctx.progress.clone(),
                    cancel: ctx.cancel.clone(),
                })
                .await;
                let secret_refs: Vec<&str> = resolved_env
                    .secret_values
                    .iter()
                    .map(String::as_str)
                    .collect();
                return match res {
                    Ok(out) => {
                        let clean_raw = crate::privacy::output(&out.text, secret_refs.iter().copied());
                        let parsed = if memory_enabled {
                            crate::memory::parse_agent_memory_output(&clean_raw)
                        } else {
                            crate::memory::ParsedAgentMemory {
                                clean_markdown: clean_raw,
                                delta: "changed".to_string(),
                                next_memory: String::new(),
                            }
                        };
                        Ok(vec![RawObservation::new(
                            "agent_report",
                            "agent_text",
                            json!({
                                "text": parsed.clean_markdown,
                                "delta": parsed.delta,
                                "next_memory": parsed.next_memory,
                                "error": serde_json::Value::Null,
                                "tools_available": 0,
                                "session": out.session,
                                "tool_events": out.tool_events,
                                "failed": 0.0,
                            }),
                        )])
                    }
                    Err(e) => {
                        if ctx.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
                            return Err(e);
                        }
                        let clean_err =
                            crate::privacy::output(&e.to_string(), secret_refs.iter().copied());
                        Ok(vec![RawObservation::new(
                            "agent_report",
                            "agent_text",
                            json!({
                                "text": "",
                                "error": clean_err,
                                "tools_available": 0,
                                "session": serde_json::Value::Null,
                                "failed": 1.0,
                            }),
                        )])
                    }
                };
            }

            let script = std::path::PathBuf::from(ap.bridge_script.trim());
            let interp = ap.bridge_command.trim();
            if interp.is_empty() {
                anyhow::bail!("自定义 bridge_script 需要同时指定 bridge_command");
            }

            let runtime_model = runtime
                .as_ref()
                .map(|r| r.model.clone())
                .unwrap_or_default();
            let request = json!({
                "instruction": instruction,
                "system_prompt": system_prompt,
                "agent_runtime": runtime,
                "tools": manifest,
                "cwd": cwd.display().to_string(),
                "max_turns": 0,
                "timeout_seconds": agent_timeout(ap.timeout_seconds),
            });

            let bridge = async {
                let mut cmd = tokio::process::Command::new(interp);
                cmd.arg(&script)
                    .current_dir(cwd)
                    .envs(ctx.execution.environment())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());

                // API 兜底路径才需要 key；选本机 CLI 时用的是这个 CLI 自己的登录态，
                // 硬塞一个 ANTHROPIC_API_KEY 反而可能盖掉它。
                let using_cli = runtime.as_ref().is_some_and(|r| !r.cli_id.is_empty());
                if using_cli {
                    let path = std::env::var("PATH").unwrap_or_default();
                    let home = std::env::var("HOME").unwrap_or_default();
                    cmd.env("PATH", crate::agent_cli::augmented_path(&path, &home));
                }
                if !using_cli && !ctx.settings.llm_api_key.trim().is_empty() {
                    cmd.env("ANTHROPIC_API_KEY", ctx.settings.llm_api_key.trim());
                }
                let provider = ctx.settings.model_provider.trim().to_ascii_lowercase();
                if !using_cli
                    && provider == "anthropic"
                    && !ctx.settings.llm_base_url.trim().is_empty()
                {
                    cmd.env(
                        "ANTHROPIC_BASE_URL",
                        ctx.settings.llm_base_url.trim().trim_end_matches('/'),
                    );
                }

                let (mut child, mut process) = crate::child_process::ChildProcess::spawn(&mut cmd)
                    .map_err(|e| anyhow::anyhow!("无法启动 agent 桥接进程（{interp}）: {e}"))?;

                if let Some(mut stdin) = child.stdin.take() {
                    use tokio::io::AsyncWriteExt;
                    let payload = request.to_string();
                    let _ = stdin.write_all(payload.as_bytes()).await;
                    let _ = stdin.shutdown().await;
                }

                let stderr_task = child.stderr.take().map(|err| {
                    tokio::spawn(async move {
                        use tokio::io::AsyncReadExt;
                        let mut buf = String::new();
                        let _ = err.take(256 * 1024).read_to_string(&mut buf).await;
                        buf
                    })
                });

                let mut text = String::new();
                let mut agent_error: Option<String> = None;
                let mut session_info: Option<serde_json::Value> = None;
                if let Some(stdout) = child.stdout.take() {
                    use tokio::io::{AsyncBufReadExt, BufReader};
                    let mut lines = BufReader::new(stdout).lines();
                    loop {
                        let next_line = match &ctx.cancel {
                            Some(cancel) => tokio::select! {
                                res = lines.next_line() => res,
                                _ = cancel.cancelled() => {
                                    drop(process);
                                    let _ = child.kill().await;
                                    anyhow::bail!("任务已手动停止");
                                }
                            },
                            None => lines.next_line().await,
                        };
                        let Ok(Some(raw)) = next_line else {
                            break;
                        };
                        let line = raw.trim();
                        if line.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<serde_json::Value>(line) {
                            Ok(v) => match v.get("type").and_then(|t| t.as_str()) {
                                Some("progress") => {
                                    let phase =
                                        v.get("phase").and_then(|x| x.as_str()).unwrap_or("cli");
                                    let msg =
                                        v.get("message").and_then(|x| x.as_str()).unwrap_or("");
                                    let detail = v
                                        .get("detail")
                                        .and_then(|x| x.as_str())
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .map(String::from);
                                    if !msg.is_empty() {
                                        emit_progress(
                                            &ctx.progress,
                                            ctx.bot_id,
                                            phase,
                                            msg,
                                            detail,
                                        );
                                    }
                                }
                                Some("session") => {
                                    let cli_id = v
                                        .get("cli_id")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .trim();
                                    let session_id = v
                                        .get("session_id")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .trim();
                                    let cwd =
                                        v.get("cwd").and_then(|x| x.as_str()).unwrap_or("").trim();
                                    if !cli_id.is_empty() && !session_id.is_empty() {
                                        session_info = Some(json!({
                                            "cli_id": cli_id,
                                            "session_id": session_id,
                                            "cwd": cwd,
                                            "model": runtime_model,
                                        }));
                                    }
                                }
                                Some("text") => {
                                    if let Some(t) = v.get("text").and_then(|x| x.as_str()) {
                                        text.push_str(t);
                                        text.push('\n');
                                    }
                                }
                                Some("error") => {
                                    agent_error =
                                        v.get("message").and_then(|x| x.as_str()).map(String::from);
                                }
                                _ => {}
                            },
                            Err(_) => {
                                text.push_str(line);
                                text.push('\n');
                            }
                        }
                    }
                }

                let status = match &ctx.cancel {
                    Some(cancel) => tokio::select! {
                        res = child.wait() => res.map_err(|e| anyhow::anyhow!("等待 agent 进程失败: {e}"))?,
                        _ = cancel.cancelled() => {
                            drop(process);
                            let _ = child.kill().await;
                            anyhow::bail!("任务已手动停止");
                        }
                    },
                    None => child
                        .wait()
                        .await
                        .map_err(|e| anyhow::anyhow!("等待 agent 进程失败: {e}"))?,
                };
                let stderr = match stderr_task {
                    Some(handle) => handle.await.unwrap_or_default(),
                    None => String::new(),
                };
                process.disarm();

                if !status.success() && agent_error.is_none() {
                    agent_error = Some(format!(
                        "agent 退出码 {:?}: {}",
                        status.code(),
                        stderr.chars().take(300).collect::<String>().trim()
                    ));
                }

                Ok(vec![RawObservation::new(
                    "agent_report",
                    "agent_text",
                    json!({
                        "text": text.trim(),
                        "error": agent_error,
                        "tools_available": manifest.len(),
                        "session": session_info,
                        // Agent output is inherently low confidence — a rule layer
                        // downstream should treat it as such.
                        "failed": if agent_error.is_some() { 1.0 } else { 0.0 },
                    }),
                )])
            };
            tokio::time::timeout(
                std::time::Duration::from_secs(agent_timeout(ap.timeout_seconds)),
                bridge,
            )
            .await
            .map_err(|_| anyhow::anyhow!("Agent 执行超时"))?
        })
    }
}
