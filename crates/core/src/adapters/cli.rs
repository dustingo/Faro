//! `cli` — runs Tools registered in the Tool registry.
//!
//! This is the adapter that answers "I already have a CLI". It goes through
//! `tools::invoke_tool`, so `allow_exec`, the environment allowlist, timeouts
//! and output caps apply exactly as they do everywhere else.

use anyhow::Result;
use serde_json::json;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{CliTaskParams, RawObservation, SourceSpec, ToolRecord};
use crate::pipeline::emit_progress;
use crate::tools::{invoke_tool, ToolInvocation};

fn output_preview(inv: &ToolInvocation) -> Option<String> {
    let raw = if !inv.stdout.trim().is_empty() {
        inv.stdout.trim()
    } else if !inv.stderr.trim().is_empty() {
        inv.stderr.trim()
    } else {
        return inv.error.clone();
    };
    let line = raw.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return None;
    }
    let clipped: String = line.chars().take(120).collect();
    Some(clipped)
}

pub struct CliAdapter;

impl Adapter for CliAdapter {
    fn id(&self) -> &'static str {
        "cli"
    }

    fn describe(&self) -> &'static str {
        "执行已注册的 CLI 工具"
    }

    fn fetch<'a>(
        &'a self,
        ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            let cp: CliTaskParams =
                serde_json::from_value(source.params.clone()).unwrap_or_default();
            if let Some(command) = source.params["script_command"].as_str() {
                let args: Vec<String> = source
                    .params
                    .get("script_args")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()?
                    .unwrap_or_default();
                let path = std::env::var("PATH").unwrap_or_default();
                let home = std::env::var("HOME")
                    .or_else(|_| std::env::var("USERPROFILE"))
                    .unwrap_or_default();
                let tool = ToolRecord {
                    id: source.id.clone(),
                    env: vec![(
                        "PATH".into(),
                        crate::agent_cli::augmented_path(&path, &home),
                    )],
                    name: command.to_owned(),
                    kind: "cli".into(),
                    command: command.to_owned(),
                    enabled: true,
                    allow_exec: true,
                    ..ToolRecord::default()
                };
                emit_progress(
                    &ctx.progress,
                    ctx.bot_id,
                    "tool",
                    format!("执行脚本 {command}"),
                    None,
                );
                let invocation =
                    invoke_tool(&tool, &args, ctx.run_dir, None, false, cp.max_output_chars).await;
                emit_progress(
                    &ctx.progress,
                    ctx.bot_id,
                    "tool",
                    format!(
                        "脚本已返回（{} · {} ms）",
                        invocation.status, invocation.duration_ms
                    ),
                    output_preview(&invocation),
                );
                return Ok(vec![cli_observation(invocation, 0)]);
            }
            let mut out = Vec::new();

            for (idx, step) in cp.steps.iter().enumerate() {
                if ctx.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
                    anyhow::bail!("任务已手动停止");
                }
                let tool_id = step.tool_id.trim();
                let registered = ctx.db.get_tool(tool_id)?;
                let tool = match registered {
                    Some(tool)
                        if tool.exclusive && !ctx.tool_ids.iter().any(|id| id == tool_id) =>
                    {
                        Err("独占工具未绑定到此 Bot")
                    }
                    Some(tool) => Ok(tool),
                    None if tool_id.is_empty() => Err("该步骤未选择工具"),
                    None => Err("工具不存在或已删除"),
                };
                let tool = match tool {
                    Ok(tool) => tool,
                    Err(error) => {
                        out.push(RawObservation::new(
                            format!("step_{idx}"),
                            "cli",
                            json!({
                                "step": idx,
                                "tool_id": tool_id,
                                "status": "failed",
                                "error": error,
                                // Same convention as every other adapter, so the
                                // default rule catches it without extra config.
                                "failed": 1.0,
                            }),
                        ));
                        if cp.stop_on_failure {
                            break;
                        }
                        continue;
                    }
                };

                emit_progress(
                    &ctx.progress,
                    ctx.bot_id,
                    "tool",
                    format!("执行第 {} 步：{}", idx + 1, tool.name),
                    None,
                );
                let inv = invoke_tool(
                    &tool,
                    &step.args,
                    ctx.run_dir,
                    step.timeout_seconds,
                    step.accept_nonzero,
                    cp.max_output_chars,
                )
                .await;
                emit_progress(
                    &ctx.progress,
                    ctx.bot_id,
                    "tool",
                    format!(
                        "完成第 {} 步：{}（{} · {} ms）",
                        idx + 1,
                        inv.tool_name,
                        inv.status,
                        inv.duration_ms
                    ),
                    output_preview(&inv),
                );

                let failed = !inv.ok();
                out.push(cli_observation(inv, idx));
                if failed && cp.stop_on_failure {
                    break;
                }
            }

            if out.is_empty() {
                anyhow::bail!("cli adapter 未配置任何执行步骤");
            }
            Ok(out)
        })
    }
}

fn cli_observation(inv: ToolInvocation, step: usize) -> RawObservation {
    let failed = if inv.ok() { 0.0 } else { 1.0 };
    RawObservation::new(
        format!("{}#{step}", inv.tool_id),
        "cli",
        json!({
            "step": step,
            "tool_id": inv.tool_id,
            "tool_name": inv.tool_name,
            "status": inv.status,
            "exit_code": inv.exit_code,
            "duration_ms": inv.duration_ms,
            "stdout": inv.stdout,
            "stderr": inv.stderr,
            "truncated": inv.truncated,
            "error": inv.error,
            "failed": failed,
        }),
    )
}
