//! `cli` — runs a local script or executable command.
//!
//! Goes through `tools::invoke_command_with_progress`, enforcing the environment
//! allowlist, timeouts, output caps, secret redaction, and `FARO_METRIC` parsing.
//! When triggered as a downstream Bot in a chain, injects `FARO_UPSTREAM_*`
//! environment variables plus `0600` temp files (`upstream_context.json` and
//! `upstream_delta.md`) cleaned up automatically after exit.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::json;

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::memory::ChainTriggerContext;
use crate::models::{CliTaskParams, RawObservation, SourceSpec};
use crate::pipeline::emit_progress;
use crate::tools::{invoke_command_with_progress, CommandSpec, ToolInvocation};

struct UpstreamFilesGuard {
    paths: Vec<PathBuf>,
}

impl Drop for UpstreamFilesGuard {
    fn drop(&mut self) {
        for p in &self.paths {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn prepare_upstream_handoff(
    run_dir: &Path,
    ctx: &ChainTriggerContext,
) -> Result<(Vec<(String, String)>, UpstreamFilesGuard)> {
    std::fs::create_dir_all(run_dir)?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let suffix = format!("{}-{}", ctx.upstream_run_id, nanos & 0xffff_ffff);
    let json_path = run_dir.join(format!("upstream_context_{suffix}.json"));
    let md_path = run_dir.join(format!("upstream_delta_{suffix}.md"));

    let json_bytes = serde_json::to_vec_pretty(ctx)?;
    std::fs::write(&json_path, json_bytes)?;
    crate::privacy::enforce_private_file(&json_path);

    let md_body = format!(
        "# 上游触发：{} (`{}`)\n\n- Run: #{} (root #{}, depth {})\n- 状态: {}\n- 原因: {}\n- 摘要: {}\n\n{}\n",
        ctx.upstream_bot_name,
        ctx.upstream_bot_id,
        ctx.upstream_run_id,
        ctx.root_run_id,
        ctx.depth,
        ctx.upstream_status,
        ctx.trigger_reason,
        ctx.upstream_summary,
        ctx.delta_markdown.trim()
    );
    std::fs::write(&md_path, md_body)?;
    crate::privacy::enforce_private_file(&md_path);

    let env = vec![
        ("FARO_UPSTREAM_BOT_ID".into(), ctx.upstream_bot_id.clone()),
        ("FARO_UPSTREAM_BOT_NAME".into(), ctx.upstream_bot_name.clone()),
        ("FARO_UPSTREAM_RUN_ID".into(), ctx.upstream_run_id.to_string()),
        ("FARO_UPSTREAM_ROOT_RUN_ID".into(), ctx.root_run_id.to_string()),
        ("FARO_UPSTREAM_STATUS".into(), ctx.upstream_status.clone()),
        ("FARO_UPSTREAM_REASON".into(), ctx.trigger_reason.clone()),
        ("FARO_UPSTREAM_SUMMARY".into(), ctx.upstream_summary.clone()),
        ("FARO_UPSTREAM_FILE".into(), json_path.display().to_string()),
        ("FARO_UPSTREAM_MD_FILE".into(), md_path.display().to_string()),
    ];
    Ok((
        env,
        UpstreamFilesGuard {
            paths: vec![json_path, md_path],
        },
    ))
}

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
        "执行本机脚本或命令"
    }

    fn fetch<'a>(
        &'a self,
        ctx: &'a AdapterCtx<'a>,
        source: &'a SourceSpec,
    ) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            let cp: CliTaskParams =
                serde_json::from_value(source.params.clone()).unwrap_or_default();
            let command = source.params["script_command"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("脚本任务未配置可执行命令（script_command）"))?;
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

            let mut env_pairs: Vec<(String, String)> = Vec::new();
            env_pairs.push(("PATH".into(), crate::agent_cli::augmented_path(&path, &home)));
            env_pairs.extend(resolved_env.values);

            let _upstream_guard = if let Some(chain_ctx) = ctx.chain_context {
                let (upstream_env, guard) = prepare_upstream_handoff(ctx.run_dir, chain_ctx)?;
                env_pairs.extend(upstream_env);
                Some(guard)
            } else {
                None
            };

            let spec = CommandSpec {
                id: source.id.clone(),
                name: command.to_owned(),
                command: command.to_owned(),
                args: args.clone(),
                working_dir: ctx.execution.cwd.clone(),
                env: env_pairs,
                timeout_seconds: ctx.execution.timeout,
                no_timeout: ctx.execution.no_timeout,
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
            let mut invocation = invoke_command_with_progress(
                &spec,
                ctx.run_dir,
                (!ctx.execution.no_timeout && ctx.execution.timeout > 0)
                    .then_some(ctx.execution.timeout),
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
            Ok(vec![cli_observation(invocation, 0, script_label)])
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
