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
use crate::tools::{invoke_tool_with_progress, ToolInvocation};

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
                let resolved_env = ctx.execution.resolve_environment().await?;
                let tool = ToolRecord {
                    id: source.id.clone(),
                    env: std::iter::once((
                        "PATH".into(),
                        crate::agent_cli::augmented_path(&path, &home),
                    ))
                    .chain(resolved_env.values)
                    .collect(),
                    working_dir: ctx.execution.cwd.clone(),
                    name: command.to_owned(),
                    kind: "cli".into(),
                    command: command.to_owned(),
                    enabled: true,
                    allow_exec: true,
                    ..ToolRecord::default()
                };
                let script_label = derive_script_label(command, &args);
                emit_progress(
                    &ctx.progress,
                    ctx.bot_id,
                    "tool",
                    match &script_label {
                        Some(label) => format!("执行脚本 {label}"),
                        None => "执行 Shell 脚本".to_string(),
                    },
                    None,
                );
                let secret_refs: Vec<&str> = resolved_env
                    .secret_values
                    .iter()
                    .map(String::as_str)
                    .collect();
                let mut invocation = invoke_tool_with_progress(
                    &tool,
                    &args,
                    ctx.run_dir,
                    (ctx.execution.timeout > 0).then_some(ctx.execution.timeout),
                    false,
                    cp.max_output_chars,
                    ctx.progress.as_ref(),
                    Some(ctx.bot_id),
                    &secret_refs,
                )
                .await;
                if !secret_refs.is_empty() {
                    invocation.stdout =
                        crate::privacy::output(&invocation.stdout, secret_refs.iter().copied());
                    invocation.stderr =
                        crate::privacy::output(&invocation.stderr, secret_refs.iter().copied());
                    if let Some(err) = invocation.error.as_deref() {
                        invocation.error =
                            Some(crate::privacy::output(err, secret_refs.iter().copied()));
                    }
                }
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
                return Ok(vec![cli_observation(invocation, 0, script_label)]);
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
                let inv = invoke_tool_with_progress(
                    &tool,
                    &step.args,
                    ctx.run_dir,
                    step.timeout_seconds,
                    step.accept_nonzero,
                    cp.max_output_chars,
                    ctx.progress.as_ref(),
                    Some(ctx.bot_id),
                    &[],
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
                out.push(cli_observation(inv, idx, None));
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

const RESERVED_METRIC_KEYS: &[&str] = &[
    "step",
    "tool_id",
    "tool_name",
    "status",
    "exit_code",
    "duration_ms",
    "stdout",
    "stderr",
    "truncated",
    "error",
    "failed",
    "custom_metrics",
    "script_label",
];

fn valid_metric_key(key: &str) -> bool {
    if key.is_empty() || key.len() > 64 || RESERVED_METRIC_KEYS.contains(&key) {
        return false;
    }
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Parse structured metrics reported by CLI scripts via `FARO_METRIC key=value` lines on stdout.
pub fn parse_faro_metrics(stdout: &str) -> Vec<(String, f64)> {
    let mut map = std::collections::BTreeMap::new();
    for line in stdout.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("FARO_METRIC ") else {
            continue;
        };
        for token in rest.split_whitespace() {
            let Some((raw_key, raw_val)) = token.split_once('=') else {
                continue;
            };
            let key = raw_key.trim();
            if !valid_metric_key(key) {
                continue;
            }
            if let Ok(num) = raw_val.trim().parse::<f64>() {
                if num.is_finite() {
                    map.insert(key.to_string(), num);
                }
            }
        }
    }
    map.into_iter().collect()
}

fn path_basename(raw: &str) -> Option<String> {
    std::path::Path::new(raw.trim())
        .file_name()
        .map(|s| s.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
}

fn derive_script_label(command: &str, args: &[String]) -> Option<String> {
    let base = path_basename(command)?;
    let lower = base.to_ascii_lowercase();
    if matches!(lower.as_str(), "sh" | "bash" | "zsh" | "dash" | "ksh") {
        let first_flag = args.first().map(|a| a.trim()).unwrap_or("");
        if first_flag.starts_with('-') && first_flag.ends_with('c') {
            return None;
        }
        return args
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .find(|a| !a.is_empty() && !a.starts_with('-'))
            .and_then(path_basename);
    }
    if matches!(
        lower.as_str(),
        "python" | "python3" | "node" | "ruby" | "perl"
    ) {
        if let Some(script_arg) = args
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .find(|a| !a.is_empty() && !a.starts_with('-'))
        {
            if let Some(name) = path_basename(script_arg) {
                return Some(name);
            }
        }
    }
    Some(base)
}

fn cli_observation(
    inv: ToolInvocation,
    step: usize,
    script_label: Option<String>,
) -> RawObservation {
    let failed = if inv.ok() { 0.0 } else { 1.0 };
    let custom = if inv.custom_metrics.is_empty() {
        parse_faro_metrics(&inv.stdout)
    } else {
        inv.custom_metrics.clone()
    };
    let mut payload = match json!({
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
    }) {
        serde_json::Value::Object(m) => m,
        _ => unreachable!(),
    };
    if let Some(label) = script_label {
        payload.insert("script_label".to_string(), json!(label));
    }
    if !custom.is_empty() {
        let keys: Vec<serde_json::Value> = custom
            .iter()
            .map(|(k, _)| serde_json::Value::String(k.clone()))
            .collect();
        for (k, v) in custom {
            payload.insert(k, json!(v));
        }
        payload.insert("custom_metrics".to_string(), serde_json::Value::Array(keys));
    }
    RawObservation::new(
        format!("{}#{step}", payload["tool_id"].as_str().unwrap_or("")),
        "cli",
        serde_json::Value::Object(payload),
    )
}

#[cfg(test)]
mod tests {
    use super::parse_faro_metrics;

    #[test]
    fn parse_faro_metrics_extracts_valid_tokens_and_ignores_invalid() {
        let stdout = "\
normal log line
FARO_METRIC disk_pct=86.5 queue_len=12
  FARO_METRIC disk_pct=91 failed=99 1bad=5 ok_bad=NaN inf_v=inf api.p99=123.4
FARO_METRIC only_key
";
        let got = parse_faro_metrics(stdout);
        assert_eq!(
            got,
            vec![
                ("api.p99".to_string(), 123.4),
                ("disk_pct".to_string(), 91.0),
                ("queue_len".to_string(), 12.0),
            ]
        );
    }
}
