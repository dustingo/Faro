//! `cli` — runs Tools registered in the Tool registry.
//!
//! This is the adapter that answers "I already have a CLI". It goes through
//! `tools::invoke_tool`, so `allow_exec`, the environment allowlist, timeouts
//! and output caps apply exactly as they do everywhere else.

use anyhow::Result;
use serde_json::json;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::models::{CliTaskParams, RawObservation, SourceSpec};
use crate::tools::invoke_tool;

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
            let mut out = Vec::new();

            for (idx, step) in cp.steps.iter().enumerate() {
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

                let inv = invoke_tool(
                    &tool,
                    &step.args,
                    ctx.run_dir,
                    step.timeout_seconds,
                    step.accept_nonzero,
                    cp.max_output_chars,
                )
                .await;

                let failed = !inv.ok();
                out.push(RawObservation::new(
                    format!("{}#{}", tool_id, idx),
                    "cli",
                    json!({
                        "step": idx,
                        "tool_id": tool_id,
                        "tool_name": inv.tool_name,
                        "status": inv.status,
                        "exit_code": inv.exit_code,
                        "duration_ms": inv.duration_ms,
                        "stdout": inv.stdout,
                        "stderr": inv.stderr,
                        "truncated": inv.truncated,
                        "error": inv.error,
                        // Numeric view so predicates can threshold on it.
                        "failed": if failed { 1.0 } else { 0.0 },
                    }),
                ));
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
