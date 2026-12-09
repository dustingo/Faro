//! `agent` — hands the question to an agent runtime.
//!
//! Two things make this adapter safe to reason about:
//!
//! 1. Its output is still an **Observation**, so it lands in the same table and
//!    is judged by the same rules. An agent cannot bypass the pipeline.
//! 2. The agent is told exactly which Tools it may call. It cannot invent
//!    capabilities it was not granted.

use anyhow::Result;
use serde_json::json;
use std::process::Stdio;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{AgentTaskParams, RawObservation, SourceSpec, ToolRecord};

pub struct AgentAdapter;

/// Reuse the same bundled bridge as the legacy agent_task bot so both paths
/// behave identically.
fn bridge_script(custom: &str, ctx: &AdapterCtx<'_>) -> std::path::PathBuf {
    let paths = crate::config::RuntimePaths::from_data_dir(
        ctx.run_dir
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .unwrap_or_else(|| std::path::Path::new(".")),
    );
    crate::bots::agent_task::resolve_bridge_script(custom, &paths)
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
            let ap: AgentTaskParams =
                serde_json::from_value(source.params.clone()).unwrap_or_default();

            let instruction = ap.instruction.trim().to_string();
            if instruction.is_empty() {
                anyhow::bail!("agent adapter 未配置任务指令");
            }

            // Only Tools the Bot is bound to *and* the source explicitly allows.
            let bound: Vec<ToolRecord> = ctx.db.resolve_bot_tools(&ctx_source_tools(ctx, source))?;
            let manifest: Vec<serde_json::Value> = bound
                .iter()
                .filter(|t| t.enabled && t.allow_exec)
                .map(|t| {
                    json!({
                        "id": t.id, "name": t.name, "kind": t.kind,
                        "command": t.command, "args": t.args_template,
                        "description": t.description,
                    })
                })
                .collect();

            let script = bridge_script(&ap.bridge_script, ctx);
            let interp = if ap.bridge_command.trim().is_empty() {
                "python3"
            } else {
                ap.bridge_command.trim()
            };

            let request = json!({
                "instruction": instruction,
                "tools": manifest,
                "cwd": ctx.run_dir.display().to_string(),
                "max_turns": ap.max_turns,
                "allowed_tool_ids": ap.allowed_tool_ids,
                "timeout_seconds": ap.timeout_seconds,
            });

            let mut cmd = tokio::process::Command::new(interp);
            cmd.arg(&script)
                .current_dir(ctx.run_dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let mut child = cmd
                .spawn()
                .map_err(|e| anyhow::anyhow!("无法启动 agent 桥接进程（{interp}）: {e}"))?;

            if let Some(mut stdin) = child.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let payload = request.to_string();
                let _ = stdin.write_all(payload.as_bytes()).await;
                let _ = stdin.shutdown().await;
            }

            let timeout = std::time::Duration::from_secs(ap.timeout_seconds.clamp(10, 1800));
            let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
                Ok(Ok(o)) => o,
                Ok(Err(e)) => anyhow::bail!("等待 agent 进程失败: {e}"),
                Err(_) => anyhow::bail!("agent 执行超时"),
            };

            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();

            let mut text = String::new();
            let mut agent_error: Option<String> = None;
            for line in stdout.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                match serde_json::from_str::<serde_json::Value>(line) {
                    Ok(v) => match v.get("type").and_then(|t| t.as_str()) {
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

            if !output.status.success() && agent_error.is_none() {
                agent_error = Some(format!(
                    "agent 退出码 {:?}: {}",
                    output.status.code(),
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
                    // Agent output is inherently low confidence — a rule layer
                    // downstream should treat it as such.
                    "failed": if agent_error.is_some() { 1.0 } else { 0.0 },
                }),
            )])
        })
    }
}

fn ctx_source_tools(_ctx: &AdapterCtx<'_>, source: &SourceSpec) -> Vec<String> {
    source
        .params
        .get("tool_ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|t| t.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}
