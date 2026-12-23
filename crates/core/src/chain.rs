//! Multi-Bot chained orchestration engine.
//!
//! Downstream Bots declare `config.chain_trigger = { enabled, upstream_bot_id, when }`.
//! Upstream Bots remain unaware of listeners, guaranteeing an acyclic tree/cascade DAG
//! validated on save and bounded by `MAX_CHAIN_DEPTH`.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use anyhow::Result;
use serde::Serialize;

use crate::config::{local_now, RuntimePaths};
use crate::db::Database;
use crate::memory::{truncate_chars, ChainTriggerContext};
use crate::models::{BotRecord, BotRunRecord, ChainTrigger};
use crate::pipeline::{emit_progress, run_bot, BotRunOptions, ProgressCallback};
use crate::scheduler::SchedulerController;

pub const MAX_CHAIN_DEPTH: u8 = 5;
const DELTA_MAX_CHARS: usize = 3000;

#[derive(Debug, Clone, Serialize)]
pub struct ChainEvent {
    /// "handoff_start" | "handoff_skipped" | "bot_started" | "bot_finished" | "chain_completed"
    pub kind: String,
    pub root_run_id: i64,
    pub from_bot_id: String,
    pub from_bot_name: String,
    pub to_bot_id: String,
    pub to_bot_name: String,
    pub from_run_id: i64,
    pub to_run_id: Option<i64>,
    pub reason: String,
    pub status: Option<String>,
    pub delta: Option<String>,
    pub item_count: usize,
    pub depth: u8,
    pub ts: String,
}

#[derive(Clone)]
pub struct ChainCallback(Arc<dyn Fn(ChainEvent) + Send + Sync>);

impl std::fmt::Debug for ChainCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChainCallback(..)")
    }
}

impl ChainCallback {
    pub fn new(f: impl Fn(ChainEvent) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn emit(&self, ev: ChainEvent) {
        (self.0)(ev);
    }
}

fn emit_chain(cb: &Option<ChainCallback>, ev: ChainEvent) {
    if let Some(cb) = cb {
        cb.emit(ev);
    }
}

fn now_hms() -> String {
    local_now().format("%H:%M:%S").to_string()
}

/// Validate a Bot's `chain_trigger` configuration against an in-memory map of
/// `bot_id -> chain_trigger`: no self-link, upstream exists, no cycle, and
/// depth <= MAX_CHAIN_DEPTH.
pub fn validate_chain_trigger_in_map(
    bot_triggers: &std::collections::HashMap<String, Option<ChainTrigger>>,
    bot_id: &str,
    trigger: &ChainTrigger,
) -> Result<()> {
    if !trigger.enabled {
        return Ok(());
    }
    let upstream_id = trigger.upstream_bot_id.trim();
    if upstream_id.is_empty() {
        anyhow::bail!("开启协作触发时必须选择一个上游 Bot");
    }
    if upstream_id == bot_id {
        anyhow::bail!("Bot 不能把自身配置为上游触发源");
    }

    if !bot_triggers.contains_key(upstream_id) {
        anyhow::bail!("指定的上游 Bot '{upstream_id}' 不存在");
    }

    let mut visited = HashSet::new();
    visited.insert(bot_id.to_string());
    let mut cursor = Some(upstream_id.to_string());
    let mut depth: u8 = 1;

    while let Some(cur_id) = cursor {
        if !visited.insert(cur_id.clone()) {
            anyhow::bail!("检测到链路成环：无法将 '{upstream_id}' 设为上游触发源");
        }
        if depth > MAX_CHAIN_DEPTH {
            anyhow::bail!("协作链路深度不能超过 {MAX_CHAIN_DEPTH} 层");
        }
        cursor = bot_triggers
            .get(&cur_id)
            .and_then(|t| t.as_ref())
            .filter(|t| t.enabled && !t.upstream_bot_id.trim().is_empty())
            .map(|t| t.upstream_bot_id.trim().to_string());
        depth = depth.saturating_add(1);
    }

    Ok(())
}

/// Validate a Bot's `chain_trigger` configuration: no self-link, upstream exists,
/// no cycle, and depth <= MAX_CHAIN_DEPTH.
pub fn validate_chain_trigger(db: &Database, bot_id: &str, trigger: &ChainTrigger) -> Result<()> {
    if !trigger.enabled {
        return Ok(());
    }
    let bots = db.list_bots()?;
    let bot_triggers: std::collections::HashMap<String, Option<ChainTrigger>> = bots
        .into_iter()
        .map(|b| (b.id, b.config.chain_trigger))
        .collect();
    validate_chain_trigger_in_map(&bot_triggers, bot_id, trigger)
}

/// Evaluate whether an upstream run satisfies a downstream trigger condition.
pub fn should_trigger_downstream(when: &str, upstream_run: &BotRunRecord) -> (bool, String) {
    let delta = upstream_run
        .output
        .payload
        .get("delta")
        .and_then(|v| v.as_str());
    let is_failure = upstream_run.status == "failed"
        || upstream_run.status == "partial"
        || upstream_run.all_sources_failed;
    let is_clean_success = upstream_run.status == "ok"
        && !upstream_run.all_sources_failed
        && upstream_run
            .error
            .as_deref()
            .is_none_or(|err| err.trim().is_empty());
    let has_findings = upstream_run.focus_count + upstream_run.secondary_count > 0;
    let agent_changed = upstream_run.status == "ok" && delta == Some("changed");

    match when.trim() {
        "always" => (true, "上游执行完成".to_string()),
        "on_success" => {
            if is_clean_success {
                (true, "上游执行成功且无报错".to_string())
            } else {
                (false, "上游未成功完成（仅成功时触发）".to_string())
            }
        }
        "on_failure" => {
            if is_failure {
                (true, "上游出现失败/部分异常".to_string())
            } else {
                (false, "上游执行正常（仅失败时触发）".to_string())
            }
        }
        "on_findings" => {
            if has_findings || agent_changed {
                (
                    true,
                    format!(
                        "上游产出 {} 条结论",
                        upstream_run.focus_count + upstream_run.secondary_count
                    ),
                )
            } else {
                (false, "上游无新增发现".to_string())
            }
        }
        // "on_attention" and fallback
        _ => {
            if upstream_run.focus_count > 0 {
                (
                    true,
                    format!("上游发现 {} 项高关注信号", upstream_run.focus_count),
                )
            } else if is_failure {
                (true, "上游异常需要协同排查".to_string())
            } else if agent_changed {
                (true, "上游检测存在新增变化".to_string())
            } else {
                (false, "上游正常且无高关注变化，保持静默".to_string())
            }
        }
    }
}

/// Build the incremental trigger context passed into a downstream Bot.
pub fn build_chain_context(
    upstream_bot: &BotRecord,
    upstream_run: &BotRunRecord,
    root_run_id: i64,
    depth: u8,
    reason: &str,
) -> ChainTriggerContext {
    let mut parts: Vec<String> = Vec::new();
    let mut item_count = upstream_run.focus_count;

    if let Some(err) = upstream_run
        .error
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        parts.push(format!("### 异常信息\n{err}"));
    }

    let mut upstream_findings = Vec::new();
    if let Some(findings) = upstream_run
        .output
        .payload
        .get("findings")
        .and_then(|v| v.as_array())
    {
        if !findings.is_empty() {
            item_count = findings.len();
            let mut lines = Vec::new();
            for f in findings.iter().take(25) {
                let sev = f.get("severity").and_then(|v| v.as_str()).unwrap_or("info");
                let subj = f.get("subject").and_then(|v| v.as_str()).unwrap_or("");
                let title = f.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let summary = f.get("summary").and_then(|v| v.as_str()).unwrap_or("");
                lines.push(format!("- **[{sev}]** `{subj}` {title} — {summary}"));
                let mut cloned = f.clone();
                crate::privacy::redact(&mut cloned);
                upstream_findings.push(cloned);
            }
            parts.push(format!(
                "### 本次新增/高危结论 ({})\n{}",
                findings.len(),
                lines.join("\n")
            ));
        }
    }

    let first_payload = upstream_run
        .output
        .payload
        .get("observations")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|obs| obs.get("payload"));

    let mut upstream_metrics = std::collections::BTreeMap::new();
    if let Some(obs_list) = upstream_run
        .output
        .payload
        .get("observations")
        .and_then(|v| v.as_array())
    {
        for obs in obs_list {
            if let Some(p) = obs.get("payload") {
                if let Some(keys) = p.get("custom_metrics").and_then(|v| v.as_array()) {
                    for key in keys.iter().filter_map(|k| k.as_str()) {
                        if let Some(val) = p.get(key).and_then(|v| v.as_f64()) {
                            if val.is_finite() {
                                upstream_metrics.insert(key.to_string(), val);
                            }
                        }
                    }
                }
            }
        }
    }

    let upstream_text = first_payload
        .and_then(|p| p.get("text"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&crate::privacy::text(s), 8000))
        .unwrap_or_default();
    let upstream_stdout = first_payload
        .and_then(|p| p.get("stdout"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&crate::privacy::text(s), 8000))
        .unwrap_or_default();
    let upstream_stderr = first_payload
        .and_then(|p| p.get("stderr"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&crate::privacy::text(s), 4000))
        .unwrap_or_default();

    // If no structured findings were attached (e.g. agent_task or cli_task),
    // extract concise agent text, script stdout/stderr, or output markdown.
    if parts.is_empty() {
        let agent_text = (!upstream_text.is_empty()).then(|| upstream_text.clone());
        let script_output = match (upstream_stdout.is_empty(), upstream_stderr.is_empty()) {
            (true, true) => None,
            (false, true) => Some(format!("### 脚本标准输出\n```\n{upstream_stdout}\n```")),
            (true, false) => Some(format!("### 脚本错误输出\n```\n{upstream_stderr}\n```")),
            (false, false) => Some(format!(
                "### 脚本标准输出\n```\n{upstream_stdout}\n```\n\n### 脚本错误输出\n```\n{upstream_stderr}\n```"
            )),
        };

        let fallback = agent_text
            .or(script_output)
            .unwrap_or_else(|| crate::privacy::text(&upstream_run.output.markdown));
        if !fallback.trim().is_empty() {
            parts.push(truncate_chars(&fallback, DELTA_MAX_CHARS));
        }
    }

    let delta_markdown = truncate_chars(&crate::privacy::text(&parts.join("\n\n")), DELTA_MAX_CHARS);

    ChainTriggerContext {
        upstream_bot_id: upstream_bot.id.clone(),
        upstream_bot_name: upstream_bot.name.clone(),
        upstream_run_id: upstream_run.id,
        root_run_id,
        depth,
        trigger_reason: reason.to_string(),
        upstream_status: upstream_run.status.clone(),
        upstream_summary: crate::privacy::text(&upstream_run.output.summary),
        delta_markdown,
        item_count: item_count.max(1),
        upstream_findings,
        upstream_metrics,
        upstream_stdout,
        upstream_stderr,
        upstream_text,
    }
}

/// Cascade downstream Bots triggered by `upstream_run`, opening a fresh SQLite connection
/// so callers can fire-and-forget in background tasks cleanly.
#[allow(clippy::too_many_arguments)]
pub async fn trigger_downstream_chains(
    paths: &RuntimePaths,
    controller: &SchedulerController,
    upstream_bot: BotRecord,
    upstream_run: BotRunRecord,
    root_run_id: i64,
    start_depth: u8,
    progress: Option<ProgressCallback>,
    on_chain: Option<ChainCallback>,
) -> Vec<BotRunRecord> {
    let Ok(db) = Database::open(&paths.db_path) else {
        return Vec::new();
    };
    let mut produced = Vec::new();
    let mut visited_bots = HashSet::new();
    visited_bots.insert(upstream_bot.id.clone());

    let mut queue = VecDeque::new();
    queue.push_back((upstream_bot, upstream_run, start_depth));
    let mut evaluated_any = false;

    while let Some((parent_bot, parent_run, parent_depth)) = queue.pop_front() {
        let next_depth = parent_depth.saturating_add(1);
        if next_depth > MAX_CHAIN_DEPTH {
            continue;
        }
        let Ok(all_bots) = db.list_bots() else {
            continue;
        };
        let children: Vec<BotRecord> = all_bots
            .into_iter()
            .filter(|b| b.enabled)
            .filter(|b| {
                b.config
                    .chain_trigger
                    .as_ref()
                    .is_some_and(|t| t.enabled && t.upstream_bot_id.trim() == parent_bot.id)
            })
            .collect();

        for child in children {
            if !visited_bots.insert(child.id.clone()) {
                continue;
            }
            evaluated_any = true;
            let when = child
                .config
                .chain_trigger
                .as_ref()
                .map(|t| t.when.as_str())
                .unwrap_or("on_attention");
            let (should_run, reason) = should_trigger_downstream(when, &parent_run);

            if !should_run {
                emit_chain(
                    &on_chain,
                    ChainEvent {
                        kind: "handoff_skipped".to_string(),
                        root_run_id,
                        from_bot_id: parent_bot.id.clone(),
                        from_bot_name: parent_bot.name.clone(),
                        to_bot_id: child.id.clone(),
                        to_bot_name: child.name.clone(),
                        from_run_id: parent_run.id,
                        to_run_id: None,
                        reason,
                        status: None,
                        delta: None,
                        item_count: 0,
                        depth: next_depth,
                        ts: now_hms(),
                    },
                );
                continue;
            }

            let Some(cancel) = controller.acquire_bot_with_cancel(&child.id) else {
                emit_chain(
                    &on_chain,
                    ChainEvent {
                        kind: "handoff_skipped".to_string(),
                        root_run_id,
                        from_bot_id: parent_bot.id.clone(),
                        from_bot_name: parent_bot.name.clone(),
                        to_bot_id: child.id.clone(),
                        to_bot_name: child.name.clone(),
                        from_run_id: parent_run.id,
                        to_run_id: None,
                        reason: "下游 Bot 正在执行中，本次协同跳过".to_string(),
                        status: None,
                        delta: None,
                        item_count: 0,
                        depth: next_depth,
                        ts: now_hms(),
                    },
                );
                continue;
            };

            let ctx =
                build_chain_context(&parent_bot, &parent_run, root_run_id, next_depth, &reason);
            emit_chain(
                &on_chain,
                ChainEvent {
                    kind: "handoff_start".to_string(),
                    root_run_id,
                    from_bot_id: parent_bot.id.clone(),
                    from_bot_name: parent_bot.name.clone(),
                    to_bot_id: child.id.clone(),
                    to_bot_name: child.name.clone(),
                    from_run_id: parent_run.id,
                    to_run_id: None,
                    reason: reason.clone(),
                    status: None,
                    delta: None,
                    item_count: ctx.item_count,
                    depth: next_depth,
                    ts: now_hms(),
                },
            );

            emit_chain(
                &on_chain,
                ChainEvent {
                    kind: "bot_started".to_string(),
                    root_run_id,
                    from_bot_id: parent_bot.id.clone(),
                    from_bot_name: parent_bot.name.clone(),
                    to_bot_id: child.id.clone(),
                    to_bot_name: child.name.clone(),
                    from_run_id: parent_run.id,
                    to_run_id: None,
                    reason: reason.clone(),
                    status: None,
                    delta: None,
                    item_count: ctx.item_count,
                    depth: next_depth,
                    ts: now_hms(),
                },
            );
            emit_progress(
                &progress,
                &child.id,
                "prepare",
                format!("由「{}」协同触发：{}", parent_bot.name, reason),
                None,
            );

            let opts = BotRunOptions {
                dry_run: false,
                deliver: true,
                trigger_type: "chain".to_string(),
                progress: progress.clone(),
                cancel: Some(cancel.clone()),
                chain_context: Some(ctx),
                ..BotRunOptions::default()
            };

            let res = tokio::select! {
                r = run_bot(&db, paths, &child.id, &opts) => r,
                _ = cancel.cancelled() => Err(anyhow::anyhow!("协同任务已手动停止")),
            };
            controller.release_bot(&child.id);

            match res {
                Ok(mut child_run) => {
                    if child_run.id > 0 {
                        let _ = db.update_bot_run_chain_meta(
                            child_run.id,
                            Some(parent_run.id),
                            Some(&parent_bot.id),
                            Some(root_run_id),
                            next_depth,
                        );
                        child_run.parent_run_id = Some(parent_run.id);
                        child_run.parent_bot_id = Some(parent_bot.id.clone());
                        child_run.root_run_id = Some(root_run_id);
                        child_run.chain_depth = next_depth;
                    }
                    let child_delta = child_run
                        .output
                        .payload
                        .get("delta")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    emit_chain(
                        &on_chain,
                        ChainEvent {
                            kind: "bot_finished".to_string(),
                            root_run_id,
                            from_bot_id: parent_bot.id.clone(),
                            from_bot_name: parent_bot.name.clone(),
                            to_bot_id: child.id.clone(),
                            to_bot_name: child.name.clone(),
                            from_run_id: parent_run.id,
                            to_run_id: Some(child_run.id),
                            reason: child_run.output.summary.clone(),
                            status: Some(child_run.status.clone()),
                            delta: child_delta,
                            item_count: child_run.focus_count,
                            depth: next_depth,
                            ts: now_hms(),
                        },
                    );
                    produced.push(child_run.clone());
                    queue.push_back((child, child_run, next_depth));
                }
                Err(err) => {
                    emit_chain(
                        &on_chain,
                        ChainEvent {
                            kind: "bot_finished".to_string(),
                            root_run_id,
                            from_bot_id: parent_bot.id.clone(),
                            from_bot_name: parent_bot.name.clone(),
                            to_bot_id: child.id.clone(),
                            to_bot_name: child.name.clone(),
                            from_run_id: parent_run.id,
                            to_run_id: None,
                            reason: err.to_string(),
                            status: Some("failed".to_string()),
                            delta: None,
                            item_count: 0,
                            depth: next_depth,
                            ts: now_hms(),
                        },
                    );
                }
            }
        }
    }

    if evaluated_any {
        emit_chain(
            &on_chain,
            ChainEvent {
                kind: "chain_completed".to_string(),
                root_run_id,
                from_bot_id: String::new(),
                from_bot_name: String::new(),
                to_bot_id: String::new(),
                to_bot_name: String::new(),
                from_run_id: root_run_id,
                to_run_id: None,
                reason: format!("协作链路流转完成（协同执行 {} 次）", produced.len()),
                status: None,
                delta: None,
                item_count: produced.len(),
                depth: start_depth,
                ts: now_hms(),
            },
        );
    }

    produced
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BotConfig, BotRunOutput};
    use serde_json::json;

    #[test]
    fn build_chain_context_forwards_cli_stdout_and_stderr() {
        let bot = BotRecord {
            id: "sentinel".into(),
            name: "系统哨兵".into(),
            description: String::new(),
            bot_type: "cli_task".into(),
            enabled: true,
            config: BotConfig::default(),
            spec: None,
            created_at: String::new(),
            updated_at: String::new(),
            last_run_at: None,
            last_status: None,
            last_focus_count: 0,
            last_secondary_count: 0,
            last_error: None,
        };
        let run = BotRunRecord {
            id: 88,
            bot_id: "sentinel".into(),
            schedule_id: None,
            trigger_type: "manual".into(),
            started_at: String::new(),
            finished_at: String::new(),
            status: "ok".into(),
            digest_date: "2026-12-11".into(),
            window_start: String::new(),
            window_end: String::new(),
            focus_count: 0,
            secondary_count: 0,
            all_sources_failed: false,
            output: BotRunOutput {
                kind: "observation".into(),
                title: "系统哨兵".into(),
                summary: "1 条观察 · 0 条结论".into(),
                item_count: 0,
                markdown: "# 系统哨兵\n\n运行 1 个数据源，产出 0 条结论。".into(),
                payload: json!({
                    "observations": [{
                        "kind": "cli",
                        "subject": "cli",
                        "payload": {
                            "stdout": "disk usage 72%\nload avg 1.45",
                            "stderr": "",
                            "exit_code": 0
                        }
                    }]
                }),
            },
            deliveries: vec![],
            error: None,
            parent_run_id: None,
            parent_bot_id: None,
            root_run_id: Some(88),
            chain_depth: 0,
        };

        let ctx = build_chain_context(&bot, &run, 88, 1, "上游执行完成");
        assert!(ctx.delta_markdown.contains("disk usage 72%"));
        assert!(ctx.delta_markdown.contains("load avg 1.45"));
    }

    fn run_with(status: &str) -> BotRunRecord {
        BotRunRecord {
            id: 1,
            bot_id: "upstream".into(),
            schedule_id: None,
            trigger_type: "schedule".into(),
            started_at: String::new(),
            finished_at: String::new(),
            status: status.into(),
            digest_date: String::new(),
            window_start: String::new(),
            window_end: String::new(),
            focus_count: 0,
            secondary_count: 0,
            all_sources_failed: false,
            output: BotRunOutput {
                kind: "observation".into(),
                title: String::new(),
                summary: String::new(),
                item_count: 0,
                markdown: String::new(),
                payload: json!({}),
            },
            deliveries: vec![],
            error: None,
            parent_run_id: None,
            parent_bot_id: None,
            root_run_id: None,
            chain_depth: 0,
        }
    }

    #[test]
    fn on_success_triggers_only_for_clean_successful_runs() {
        let ok = run_with("ok");
        let (should, reason) = should_trigger_downstream("on_success", &ok);
        assert!(should);
        assert!(reason.contains("成功"));

        // Findings on a successful run do not block a success-only handoff.
        let mut ok_with_findings = run_with("ok");
        ok_with_findings.focus_count = 2;
        ok_with_findings.secondary_count = 1;
        assert!(should_trigger_downstream("on_success", &ok_with_findings).0);

        // Any error status, failed sources, or recorded error skips the downstream.
        for status in ["failed", "partial", "skipped"] {
            let run = run_with(status);
            assert!(
                !should_trigger_downstream("on_success", &run).0,
                "status={status} must not trigger on_success"
            );
        }
        let mut all_failed = run_with("ok");
        all_failed.all_sources_failed = true;
        assert!(!should_trigger_downstream("on_success", &all_failed).0);
        let mut with_error = run_with("ok");
        with_error.error = Some("build failed".into());
        assert!(!should_trigger_downstream("on_success", &with_error).0);
    }

    #[test]
    fn on_success_contrasts_with_other_trigger_conditions() {
        let ok = run_with("ok");
        assert!(should_trigger_downstream("always", &ok).0);
        assert!(should_trigger_downstream("on_success", &ok).0);
        assert!(!should_trigger_downstream("on_attention", &ok).0);
        assert!(!should_trigger_downstream("on_findings", &ok).0);
        assert!(!should_trigger_downstream("on_failure", &ok).0);

        let failed = run_with("failed");
        assert!(should_trigger_downstream("always", &failed).0);
        assert!(should_trigger_downstream("on_failure", &failed).0);
        assert!(should_trigger_downstream("on_attention", &failed).0);
        assert!(!should_trigger_downstream("on_success", &failed).0);
        assert!(!should_trigger_downstream("on_findings", &failed).0);
    }
}
