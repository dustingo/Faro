//! `cli` — runs a local script or command via `tools::run_command` with upstream handoff.

use std::{collections::BTreeMap, path::{Path, PathBuf}};
use anyhow::Result;
use serde_json::{json, Value};

use super::{Adapter, AdapterCtx, BoxFuture};
use crate::{memory::ChainTriggerContext, models::{CliTaskParams, RawObservation, SourceSpec}, pipeline::emit_progress};
use crate::tools::{run_command, CommandSpec, ToolInvocation};

struct UpstreamFilesGuard(Vec<PathBuf>);
impl Drop for UpstreamFilesGuard {
    fn drop(&mut self) { for p in &self.0 { let _ = std::fs::remove_file(p); } }
}

fn prepare_upstream_handoff(run_dir: &Path, ctx: &ChainTriggerContext) -> Result<(Vec<(String, String)>, UpstreamFilesGuard)> {
    std::fs::create_dir_all(run_dir)?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let suffix = format!("{}-{}", ctx.upstream_run_id, nanos & 0xffff_ffff);
    let json_path = run_dir.join(format!("upstream_context_{suffix}.json"));
    let md_path = run_dir.join(format!("upstream_delta_{suffix}.md"));
    std::fs::write(&json_path, serde_json::to_vec_pretty(ctx)?)?;
    crate::privacy::enforce_private_file(&json_path);
    let md_body = format!(
        "# 上游触发：{} (`{}`)\n\n- Run: #{} (root #{}, depth {})\n- 状态: {}\n- 原因: {}\n- 摘要: {}\n\n{}\n",
        ctx.upstream_bot_name, ctx.upstream_bot_id, ctx.upstream_run_id, ctx.root_run_id,
        ctx.depth, ctx.upstream_status, ctx.trigger_reason, ctx.upstream_summary, ctx.delta_markdown.trim()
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
    Ok((env, UpstreamFilesGuard(vec![json_path, md_path])))
}

fn output_preview(inv: &ToolInvocation) -> Option<String> {
    let Some(text) = [inv.stdout.trim(), inv.stderr.trim()].into_iter().find(|s| !s.is_empty()) else {
        return inv.error.clone();
    };
    text.lines().next().map(str::trim).filter(|l| !l.is_empty()).map(|l| l.chars().take(120).collect())
}

pub struct CliAdapter;

impl Adapter for CliAdapter {
    fn id(&self) -> &'static str { "cli" }
    fn describe(&self) -> &'static str { "执行本机脚本或命令" }

    fn fetch<'a>(&'a self, ctx: &'a AdapterCtx<'a>, source: &'a SourceSpec) -> BoxFuture<'a, Result<Vec<RawObservation>>> {
        Box::pin(async move {
            let cp: CliTaskParams = serde_json::from_value(source.params.clone()).unwrap_or_default();
            let command = source.params["script_command"].as_str().map(str::trim).filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("脚本任务未配置可执行命令（script_command）"))?;
            let args: Vec<String> = source.params.get("script_args").cloned().map(serde_json::from_value).transpose()?.unwrap_or_default();
            let path = std::env::var("PATH").unwrap_or_default();
            let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
            let resolved_env = ctx.execution.resolve_environment().await?;

            let mut env_pairs = vec![("PATH".into(), crate::agent_cli::augmented_path(&path, &home))];
            env_pairs.extend(resolved_env.values);
            let _upstream_guard = match ctx.chain_context {
                Some(chain_ctx) => { let (uenv, guard) = prepare_upstream_handoff(ctx.run_dir, chain_ctx)?; env_pairs.extend(uenv); Some(guard) }
                None => None,
            };

            let spec = CommandSpec {
                id: source.id.clone(), name: command.to_owned(), command: command.to_owned(),
                args: args.clone(), working_dir: ctx.execution.cwd.clone(), env: env_pairs,
                timeout_seconds: ctx.execution.timeout, no_timeout: ctx.execution.no_timeout,
            };
            let script_label = derive_script_label(command, &args);
            let start_msg = script_label.as_ref().map_or_else(|| "执行 Shell 脚本".into(), |l| format!("执行脚本 {l}"));
            emit_progress(&ctx.progress, ctx.bot_id, "tool", start_msg, None);

            let secret_refs: Vec<&str> = resolved_env.secret_values.iter().map(String::as_str).collect();
            let timeout = (!ctx.execution.no_timeout && ctx.execution.timeout > 0).then_some(ctx.execution.timeout);
            let inv = run_command(
                &spec, ctx.run_dir, timeout, false, cp.max_output_chars,
                ctx.progress.as_ref(), Some(ctx.bot_id), &secret_refs, ctx.cancel.as_ref(),
            ).await;
            if inv.status == "cancelled" || ctx.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
                anyhow::bail!("任务已手动停止");
            }
            emit_progress(&ctx.progress, ctx.bot_id, "tool", format!("脚本已返回（{} · {} ms）", inv.status, inv.duration_ms), output_preview(&inv));
            Ok(vec![cli_observation(inv, 0, script_label)])
        })
    }
}

const RESERVED_METRIC_KEYS: &[&str] = &[
    "step", "tool_id", "tool_name", "status", "exit_code", "duration_ms",
    "stdout", "stderr", "truncated", "error", "failed", "custom_metrics", "script_label",
];

fn valid_metric_key(key: &str) -> bool {
    let mut chars = key.chars();
    !key.is_empty() && key.len() <= 64 && !RESERVED_METRIC_KEYS.contains(&key)
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Parse structured metrics reported by CLI scripts via `FARO_METRIC key=value` lines on stdout.
pub fn parse_faro_metrics(stdout: &str) -> Vec<(String, f64)> {
    let mut map = BTreeMap::new();
    for rest in stdout.lines().filter_map(|l| l.trim_start().strip_prefix("FARO_METRIC ")) {
        for (raw_k, raw_v) in rest.split_whitespace().filter_map(|t| t.split_once('=')) {
            let key = raw_k.trim();
            if valid_metric_key(key) {
                if let Ok(n) = raw_v.trim().parse::<f64>() { if n.is_finite() { map.insert(key.to_string(), n); } }
            }
        }
    }
    map.into_iter().collect()
}

fn path_basename(raw: &str) -> Option<String> {
    Path::new(raw.trim()).file_name().map(|s| s.to_string_lossy().trim().to_string()).filter(|s| !s.is_empty())
}

fn derive_script_label(command: &str, args: &[String]) -> Option<String> {
    let base = path_basename(command)?;
    let lower = base.to_ascii_lowercase();
    let first_non_flag = || args.iter().map(|a| a.trim()).find(|a| !a.is_empty() && !a.starts_with('-'));
    if matches!(lower.as_str(), "sh" | "bash" | "zsh" | "dash" | "ksh") {
        let first = args.first().map(|a| a.trim()).unwrap_or("");
        return (!(first.starts_with('-') && first.ends_with('c'))).then(first_non_flag).flatten().and_then(path_basename);
    }
    if matches!(lower.as_str(), "python" | "python3" | "node" | "ruby" | "perl") {
        if let Some(name) = first_non_flag().and_then(path_basename) { return Some(name); }
    }
    Some(base)
}

fn cli_observation(inv: ToolInvocation, step: usize, script_label: Option<String>) -> RawObservation {
    let failed = if inv.ok() { 0.0 } else { 1.0 };
    let custom = if inv.custom_metrics.is_empty() { parse_faro_metrics(&inv.stdout) } else { inv.custom_metrics };
    let subject = format!("{}#{step}", inv.tool_id);
    let Value::Object(mut payload) = json!({
        "step": step, "tool_id": inv.tool_id, "tool_name": inv.tool_name,
        "status": inv.status, "exit_code": inv.exit_code, "duration_ms": inv.duration_ms,
        "stdout": inv.stdout, "stderr": inv.stderr, "truncated": inv.truncated,
        "error": inv.error, "failed": failed,
    }) else { unreachable!() };
    if let Some(label) = script_label { payload.insert("script_label".into(), json!(label)); }
    if !custom.is_empty() {
        let keys: Vec<Value> = custom.iter().map(|(k, _)| Value::String(k.clone())).collect();
        for (k, v) in custom { payload.insert(k, json!(v)); }
        payload.insert("custom_metrics".into(), Value::Array(keys));
    }
    RawObservation::new(subject, "cli", Value::Object(payload))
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
