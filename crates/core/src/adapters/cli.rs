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
            let cp: CliTaskParams = serde_json::from_value(source.params.clone()).unwrap_or_default();
            let mut out = Vec::new();

            for (idx, step) in cp.steps.iter().enumerate() {
                let tool_id = step.tool_id.trim();
                if tool_id.is_empty() {
                    continue;
                }
                let Some(tool) = ctx.db.get_tool(tool_id)? else {
                    out.push(RawObservation::new(
                        format!("step_{idx}"),
                        "cli",
                        json!({
                            "step": idx,
                            "tool_id": tool_id,
                            "status": "failed",
                            "error": "工具不存在或已删除",
                            // Same convention as every other adapter, so the
                            // default rule catches it without extra config.
                            "failed": 1.0,
                        }),
                    ));
                    continue;
                };

                let inv = invoke_tool(
                    &tool,
                    &step.args,
                    ctx.run_dir,
                    step.timeout_seconds,
                    step.accept_nonzero,
                    cp.max_output_chars.max(500),
                )
                .await;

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
                        "failed": if inv.ok() { 0.0 } else { 1.0 },
                    }),
                ));
            }

            if out.is_empty() {
                anyhow::bail!("cli adapter 未配置任何执行步骤");
            }
            Ok(out)
        })
    }
}
