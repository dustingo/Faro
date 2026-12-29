//! Multi-Bot chained orchestration engine (acyclic DAG bounded by `MAX_CHAIN_DEPTH`).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use anyhow::{bail, Result};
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
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("ChainCallback(..)") }
}

impl ChainCallback {
    pub fn new(f: impl Fn(ChainEvent) + Send + Sync + 'static) -> Self { Self(Arc::new(f)) }
    pub fn emit(&self, ev: ChainEvent) { (self.0)(ev); }
}

fn emit_chain(cb: &Option<ChainCallback>, ev: ChainEvent) { if let Some(cb) = cb { cb.emit(ev); } }
fn now_hms() -> String { local_now().format("%H:%M:%S").to_string() }

impl ChainEvent {
    #[allow(clippy::too_many_arguments)]
    fn handoff(
        kind: &str, root_run_id: i64, parent: &BotRecord, child: &BotRecord,
        from_run_id: i64, to_run_id: Option<i64>, reason: String,
        status: Option<String>, delta: Option<String>, item_count: usize, depth: u8,
    ) -> Self {
        Self {
            kind: kind.into(), root_run_id, from_bot_id: parent.id.clone(), from_bot_name: parent.name.clone(),
            to_bot_id: child.id.clone(), to_bot_name: child.name.clone(), from_run_id, to_run_id,
            reason, status, delta, item_count, depth, ts: now_hms(),
        }
    }
}

/// Validate `chain_trigger`: no self-link, upstream exists, acyclic, total depth <= `MAX_CHAIN_DEPTH` (INV-CHAIN-01).
pub fn validate_chain_trigger_in_map(
    bot_triggers: &HashMap<String, Option<ChainTrigger>>,
    bot_id: &str,
    trigger: &ChainTrigger,
) -> Result<()> {
    if !trigger.enabled { return Ok(()); }
    let upstream_id = trigger.upstream_bot_id.trim();
    if upstream_id.is_empty() { bail!("开启协作触发时必须选择一个上游 Bot"); }
    if upstream_id == bot_id { bail!("Bot 不能把自身配置为上游触发源"); }
    if !bot_triggers.contains_key(upstream_id) { bail!("指定的上游 Bot '{upstream_id}' 不存在"); }

    let upstream_of = |id: &str| -> Option<&str> {
        bot_triggers.get(id)?.as_ref()
            .filter(|t| t.enabled && !t.upstream_bot_id.trim().is_empty())
            .map(|t| t.upstream_bot_id.trim())
    };
    let mut visited = HashSet::from([bot_id]);
    let (mut cursor, mut up_depth) = (Some(upstream_id), 0u8);
    while let Some(cur) = cursor {
        if !visited.insert(cur) { bail!("检测到链路成环：无法将 '{upstream_id}' 设为上游触发源"); }
        up_depth = up_depth.saturating_add(1);
        if up_depth > MAX_CHAIN_DEPTH { bail!("协作链路深度不能超过 {MAX_CHAIN_DEPTH} 层"); }
        cursor = upstream_of(cur);
    }

    // Max downstream subtree depth rooted at `bot_id` (Kani-verified proof_inv_chain_01).
    let (mut max_down, max_hops) = (0u8, bot_triggers.len().max(1));
    for id in bot_triggers.keys().filter(|id| id.as_str() != bot_id) {
        let (mut p, mut dist) = (upstream_of(id), 0u8);
        for _ in 0..max_hops {
            let Some(u) = p else { break };
            dist = dist.saturating_add(1);
            if u == bot_id { max_down = max_down.max(dist); break; }
            p = upstream_of(u);
        }
    }
    if up_depth.saturating_add(max_down) > MAX_CHAIN_DEPTH {
        bail!("协作链路总深度（上游 {up_depth} 层 + 下游 {max_down} 层）不能超过 {MAX_CHAIN_DEPTH} 层");
    }
    if !trigger.metric_expr.trim().is_empty() {
        validate_metric_expr(&trigger.metric_expr)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
enum ExprTok { Ident(String), Num(f64), Op(&'static str), And, Or, Exists, Missing }

fn tokenize_metric_expr(raw: &str) -> Result<Vec<ExprTok>> {
    let mut toks = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() { i += 1; continue; }
        if let Some(op) = match raw.get(i..i + 2) {
            Some(">=") => Some(">="), Some("<=") => Some("<="),
            Some("!=") => Some("!="), Some("==") => Some("=="),
            _ => None,
        } {
            toks.push(ExprTok::Op(op)); i += 2; continue;
        }
        match ch {
            '>' => { toks.push(ExprTok::Op(">")); i += 1; continue; }
            '<' => { toks.push(ExprTok::Op("<")); i += 1; continue; }
            '=' => { toks.push(ExprTok::Op("=")); i += 1; continue; }
            _ => {}
        }
        if ch.is_ascii_digit() || (ch == '-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            i += 1;
            while i < bytes.len() && ((bytes[i] as char).is_ascii_digit() || bytes[i] == b'.') { i += 1; }
            let num: f64 = raw[start..i].parse().map_err(|_| anyhow::anyhow!("无法解析数字 '{}'", &raw[start..i]))?;
            if !num.is_finite() { bail!("指标条件数字必须为有限值"); }
            toks.push(ExprTok::Num(num));
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < bytes.len() && ((bytes[i] as char).is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'.' | b'-')) { i += 1; }
            let word = &raw[start..i];
            match word.to_ascii_lowercase().as_str() {
                "and" => toks.push(ExprTok::And),
                "or" => toks.push(ExprTok::Or),
                "exists" => toks.push(ExprTok::Exists),
                "missing" => toks.push(ExprTok::Missing),
                _ => toks.push(ExprTok::Ident(word.to_string())),
            }
            continue;
        }
        bail!("指标条件包含不支持的字符 '{ch}'");
    }
    Ok(toks)
}

fn parse_eval_atom(toks: &[ExprTok], pos: &mut usize, metrics: Option<&BTreeMap<String, f64>>) -> Result<bool> {
    let Some(tok) = toks.get(*pos) else { bail!("指标条件不完整"); };
    match tok {
        ExprTok::Exists | ExprTok::Missing => {
            let want_exists = matches!(tok, ExprTok::Exists);
            *pos += 1;
            let Some(ExprTok::Ident(name)) = toks.get(*pos) else { bail!("exists/missing 后需要指标名"); };
            *pos += 1;
            Ok(metrics.is_some_and(|m| m.contains_key(name) == want_exists))
        }
        ExprTok::Ident(name) => {
            *pos += 1;
            let Some(ExprTok::Op(op)) = toks.get(*pos) else { bail!("指标 '{name}' 后缺少比较运算符"); };
            *pos += 1;
            let Some(ExprTok::Num(rhs)) = toks.get(*pos) else { bail!("运算符 '{op}' 后需要数字"); };
            *pos += 1;
            let Some(lhs) = metrics.and_then(|m| m.get(name).copied()) else { return Ok(false); };
            Ok(match *op {
                ">" => lhs > *rhs, ">=" => lhs >= *rhs, "<" => lhs < *rhs, "<=" => lhs <= *rhs,
                "==" | "=" => (lhs - *rhs).abs() < 1e-9, "!=" => (lhs - *rhs).abs() >= 1e-9,
                _ => false,
            })
        }
        _ => bail!("指标条件语法错误"),
    }
}

fn parse_eval_and(toks: &[ExprTok], pos: &mut usize, metrics: Option<&BTreeMap<String, f64>>) -> Result<bool> {
    let mut acc = parse_eval_atom(toks, pos, metrics)?;
    while matches!(toks.get(*pos), Some(ExprTok::And)) {
        *pos += 1;
        let rhs = parse_eval_atom(toks, pos, metrics)?;
        acc = acc && rhs;
    }
    Ok(acc)
}

fn parse_eval_or(toks: &[ExprTok], pos: &mut usize, metrics: Option<&BTreeMap<String, f64>>) -> Result<bool> {
    let mut acc = parse_eval_and(toks, pos, metrics)?;
    while matches!(toks.get(*pos), Some(ExprTok::Or)) {
        *pos += 1;
        let rhs = parse_eval_and(toks, pos, metrics)?;
        acc = acc || rhs;
    }
    Ok(acc)
}

pub fn validate_metric_expr(expr: &str) -> Result<()> {
    let t = expr.trim();
    if t.is_empty() { return Ok(()); }
    let toks = tokenize_metric_expr(t)?;
    if toks.is_empty() { return Ok(()); }
    let mut pos = 0;
    let _ = parse_eval_or(&toks, &mut pos, None)?;
    if pos != toks.len() { bail!("指标条件存在多余内容"); }
    Ok(())
}

pub fn evaluate_metric_expr(expr: &str, metrics: &BTreeMap<String, f64>) -> Result<bool> {
    let t = expr.trim();
    if t.is_empty() { return Ok(true); }
    let toks = tokenize_metric_expr(t)?;
    let mut pos = 0;
    let val = parse_eval_or(&toks, &mut pos, Some(metrics))?;
    if pos != toks.len() { bail!("指标条件存在多余内容"); }
    Ok(val)
}

pub fn extract_run_metrics(run: &BotRunRecord) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    if let Some(obs_list) = run.output.payload.get("observations").and_then(|v| v.as_array()) {
        for p in obs_list.iter().filter_map(|o| o.get("payload")).filter_map(|p| p.as_object()) {
            if let Some(keys) = p.get("custom_metrics").and_then(|v| v.as_array()) {
                for key in keys.iter().filter_map(|k| k.as_str()) {
                    if let Some(val) = p.get(key).and_then(|v| v.as_f64()).filter(|v| v.is_finite()) {
                        out.insert(key.to_string(), val);
                    }
                }
            }
            for (k, v) in p {
                if let Some(num) = v.as_f64().filter(|n| n.is_finite()) {
                    out.entry(k.clone()).or_insert(num);
                }
            }
        }
    }
    out
}

pub fn should_trigger_downstream_for(trigger: &ChainTrigger, upstream_run: &BotRunRecord) -> (bool, String) {
    let (base_ok, base_reason) = should_trigger_downstream(&trigger.when, upstream_run);
    if !base_ok { return (false, base_reason); }
    let expr = trigger.metric_expr.trim();
    if expr.is_empty() { return (true, base_reason); }
    let metrics = extract_run_metrics(upstream_run);
    match evaluate_metric_expr(expr, &metrics) {
        Ok(true) => (true, format!("{base_reason} · 命中 {expr}")),
        Ok(false) => (false, format!("指标条件未命中：{expr}")),
        Err(e) => (false, format!("指标条件无效：{e}")),
    }
}

pub fn validate_chain_trigger(db: &Database, bot_id: &str, trigger: &ChainTrigger) -> Result<()> {
    if !trigger.enabled { return Ok(()); }
    let map: HashMap<_, _> = db.list_bots()?.into_iter().map(|b| (b.id, b.config.chain_trigger)).collect();
    validate_chain_trigger_in_map(&map, bot_id, trigger)
}

pub fn should_trigger_downstream(when: &str, upstream_run: &BotRunRecord) -> (bool, String) {
    let delta = upstream_run.output.payload.get("delta").and_then(|v| v.as_str());
    let is_failure = matches!(upstream_run.status.as_str(), "failed" | "partial") || upstream_run.all_sources_failed;
    let is_clean_success = upstream_run.status == "ok"
        && !upstream_run.all_sources_failed
        && upstream_run.error.as_deref().is_none_or(|e| e.trim().is_empty());
    let total_findings = upstream_run.focus_count + upstream_run.secondary_count;
    let agent_changed = upstream_run.status == "ok" && delta == Some("changed");

    match when.trim() {
        "always" => (true, "上游执行完成".into()),
        "on_success" if is_clean_success => (true, "上游执行成功且无报错".into()),
        "on_success" => (false, "上游未成功完成（仅成功时触发）".into()),
        "on_failure" if is_failure => (true, "上游出现失败/部分异常".into()),
        "on_failure" => (false, "上游执行正常（仅失败时触发）".into()),
        "on_findings" if total_findings > 0 || agent_changed => (true, format!("上游产出 {total_findings} 条结论")),
        "on_findings" => (false, "上游无新增发现".into()),
        _ if upstream_run.focus_count > 0 => (true, format!("上游发现 {} 项高关注信号", upstream_run.focus_count)),
        _ if is_failure => (true, "上游异常需要协同排查".into()),
        _ if agent_changed => (true, "上游检测存在新增变化".into()),
        _ => (false, "上游正常且无高关注变化，保持静默".into()),
    }
}

pub fn build_chain_context(
    upstream_bot: &BotRecord,
    upstream_run: &BotRunRecord,
    root_run_id: i64,
    depth: u8,
    reason: &str,
) -> ChainTriggerContext {
    let mut parts = Vec::new();
    let mut item_count = upstream_run.focus_count;
    if let Some(err) = upstream_run.error.as_deref().filter(|s| !s.trim().is_empty()) {
        parts.push(format!("### 异常信息\n{err}"));
    }

    let mut upstream_findings = Vec::new();
    if let Some(findings) = upstream_run.output.payload.get("findings").and_then(|v| v.as_array()).filter(|f| !f.is_empty()) {
        item_count = findings.len();
        let mut lines = Vec::new();
        for f in findings.iter().take(25) {
            let s = |k, d| f.get(k).and_then(|v| v.as_str()).unwrap_or(d);
            lines.push(format!("- **[{}]** `{}` {} — {}", s("severity", "info"), s("subject", ""), s("title", ""), s("summary", "")));
            let mut cloned = f.clone();
            crate::privacy::redact(&mut cloned);
            upstream_findings.push(cloned);
        }
        parts.push(format!("### 本次新增/高危结论 ({})\n{}", findings.len(), lines.join("\n")));
    }

    // INV-CHAIN-02: aggregate all observations' text/stdout/stderr and custom_metrics.
    let mut upstream_metrics = BTreeMap::new();
    let (mut texts, mut stdouts, mut stderrs) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(obs_list) = upstream_run.output.payload.get("observations").and_then(|v| v.as_array()) {
        for p in obs_list.iter().filter_map(|o| o.get("payload")) {
            if let Some(keys) = p.get("custom_metrics").and_then(|v| v.as_array()) {
                for key in keys.iter().filter_map(|k| k.as_str()) {
                    if let Some(val) = p.get(key).and_then(|v| v.as_f64()).filter(|v| v.is_finite()) {
                        upstream_metrics.insert(key.to_string(), val);
                    }
                }
            }
            for (field, dst) in [("text", &mut texts), ("stdout", &mut stdouts), ("stderr", &mut stderrs)] {
                if let Some(s) = p.get(field).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                    dst.push(s);
                }
            }
        }
    }
    let join_redact = |v: Vec<&str>, sep: &str, max: usize| -> String {
        if v.is_empty() { String::new() } else { truncate_chars(&crate::privacy::text(&v.join(sep)), max) }
    };
    let upstream_text = join_redact(texts, "\n\n", 8000);
    let upstream_stdout = join_redact(stdouts, "\n", 8000);
    let upstream_stderr = join_redact(stderrs, "\n", 4000);

    if parts.is_empty() {
        let script_out = match (upstream_stdout.is_empty(), upstream_stderr.is_empty()) {
            (true, true) => None,
            (false, true) => Some(format!("### 脚本标准输出\n```\n{upstream_stdout}\n```")),
            (true, false) => Some(format!("### 脚本错误输出\n```\n{upstream_stderr}\n```")),
            (false, false) => Some(format!("### 脚本标准输出\n```\n{upstream_stdout}\n```\n\n### 脚本错误输出\n```\n{upstream_stderr}\n```")),
        };
        let fallback = (!upstream_text.is_empty()).then(|| upstream_text.clone())
            .or(script_out)
            .unwrap_or_else(|| crate::privacy::text(&upstream_run.output.markdown));
        if !fallback.trim().is_empty() { parts.push(truncate_chars(&fallback, DELTA_MAX_CHARS)); }
    }

    ChainTriggerContext {
        upstream_bot_id: upstream_bot.id.clone(),
        upstream_bot_name: upstream_bot.name.clone(),
        upstream_run_id: upstream_run.id,
        root_run_id,
        depth,
        trigger_reason: reason.into(),
        upstream_status: upstream_run.status.clone(),
        upstream_summary: crate::privacy::text(&upstream_run.output.summary),
        delta_markdown: truncate_chars(&crate::privacy::text(&parts.join("\n\n")), DELTA_MAX_CHARS),
        item_count: item_count.max(1),
        upstream_findings, upstream_metrics, upstream_stdout, upstream_stderr, upstream_text,
    }
}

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
    let Ok(db) = Database::open(&paths.db_path) else { return Vec::new() };
    let (mut produced, mut evaluated_any) = (Vec::new(), false);
    let mut visited_bots = HashSet::from([upstream_bot.id.clone()]);
    let mut queue = VecDeque::from([(upstream_bot, upstream_run, start_depth)]);

    while let Some((parent_bot, parent_run, parent_depth)) = queue.pop_front() {
        let next_depth = parent_depth.saturating_add(1);
        if next_depth > MAX_CHAIN_DEPTH { continue; }
        let Ok(all_bots) = db.list_bots() else { continue };
        let children = all_bots.into_iter().filter(|b| {
            b.enabled && b.config.chain_trigger.as_ref().is_some_and(|t| t.enabled && t.upstream_bot_id.trim() == parent_bot.id)
        });
        for child in children {
            if !visited_bots.insert(child.id.clone()) { continue; }
            evaluated_any = true;
            let trigger = child.config.chain_trigger.as_ref().cloned().unwrap_or_default();
            let (should_run, reason) = should_trigger_downstream_for(&trigger, &parent_run);
            if !should_run {
                emit_chain(&on_chain, ChainEvent::handoff("handoff_skipped", root_run_id, &parent_bot, &child, parent_run.id, None, reason, None, None, 0, next_depth));
                continue;
            }
            if trigger.require_approval {
                let ctx = build_chain_context(&parent_bot, &parent_run, root_run_id, next_depth, &reason);
                let items = ctx.item_count;
                let ctx_json = serde_json::to_string(&ctx).unwrap_or_else(|_| "{}".into());
                let now_iso = crate::config::format_local_sec(local_now());
                let _ = db.create_chain_approval(
                    root_run_id, parent_run.id, &parent_bot.id, &parent_bot.name,
                    &child.id, &child.name, next_depth, &reason, &ctx_json, &now_iso,
                );
                emit_chain(&on_chain, ChainEvent::handoff("handoff_approval_required", root_run_id, &parent_bot, &child, parent_run.id, None, format!("等待人工审批：{reason}"), Some("pending_approval".into()), None, items, next_depth));
                continue;
            }
            let Some((cancel, bot_guard)) = controller.acquire_bot_guard(&child.id) else {
                emit_chain(&on_chain, ChainEvent::handoff("handoff_skipped", root_run_id, &parent_bot, &child, parent_run.id, None, "下游 Bot 正在执行中，本次协同跳过".into(), None, None, 0, next_depth));
                continue;
            };
            let ctx = build_chain_context(&parent_bot, &parent_run, root_run_id, next_depth, &reason);
            let items = ctx.item_count;
            emit_chain(&on_chain, ChainEvent::handoff("handoff_start", root_run_id, &parent_bot, &child, parent_run.id, None, reason.clone(), None, None, items, next_depth));
            emit_chain(&on_chain, ChainEvent::handoff("bot_started", root_run_id, &parent_bot, &child, parent_run.id, None, reason.clone(), None, None, items, next_depth));
            emit_progress(&progress, &child.id, "prepare", format!("由「{}」协同触发：{}", parent_bot.name, reason), None);

            let opts = BotRunOptions {
                dry_run: false, deliver: true, trigger_type: "chain".into(),
                progress: progress.clone(), cancel: Some(cancel.clone()), chain_context: Some(ctx),
                ..BotRunOptions::default()
            };
            let res = tokio::select! {
                r = run_bot(&db, paths, &child.id, &opts) => r,
                _ = cancel.cancelled() => Err(anyhow::anyhow!("协同任务已手动停止")),
            };
            drop(bot_guard);
            match res {
                Ok(mut child_run) => {
                    if child_run.id > 0 {
                        let _ = db.update_bot_run_chain_meta(child_run.id, Some(parent_run.id), Some(&parent_bot.id), Some(root_run_id), next_depth);
                        child_run.parent_run_id = Some(parent_run.id);
                        child_run.parent_bot_id = Some(parent_bot.id.clone());
                        child_run.root_run_id = Some(root_run_id);
                        child_run.chain_depth = next_depth;
                    }
                    let child_delta = child_run.output.payload.get("delta").and_then(|v| v.as_str()).map(str::to_string);
                    emit_progress(&progress, &child.id, "finished", child_run.output.summary.clone(), None);
                    emit_chain(&on_chain, ChainEvent::handoff("bot_finished", root_run_id, &parent_bot, &child, parent_run.id, Some(child_run.id), child_run.output.summary.clone(), Some(child_run.status.clone()), child_delta, child_run.focus_count, next_depth));
                    produced.push(child_run.clone());
                    queue.push_back((child, child_run, next_depth));
                }
                Err(err) => {
                    // INV-CHAIN-03: symmetric "finished" progress on failure.
                    emit_progress(&progress, &child.id, "finished", err.to_string(), None);
                    emit_chain(&on_chain, ChainEvent::handoff("bot_finished", root_run_id, &parent_bot, &child, parent_run.id, None, err.to_string(), Some("failed".into()), None, 0, next_depth));
                }
            }
        }
    }
    if evaluated_any {
        emit_chain(&on_chain, ChainEvent {
            kind: "chain_completed".into(), root_run_id,
            from_bot_id: String::new(), from_bot_name: String::new(), to_bot_id: String::new(), to_bot_name: String::new(),
            from_run_id: root_run_id, to_run_id: None,
            reason: format!("协作链路流转完成（协同执行 {} 次）", produced.len()),
            status: None, delta: None, item_count: produced.len(), depth: start_depth, ts: now_hms(),
        });
    }
    produced
}

pub fn reject_chain_approval(db: &Database, approval_id: i64) -> Result<bool> {
    let now_iso = crate::config::format_local_sec(local_now());
    db.decide_chain_approval(approval_id, "rejected", &now_iso)
}

pub async fn approve_and_run_chain_handoff(
    paths: &RuntimePaths,
    controller: &SchedulerController,
    approval_id: i64,
    progress: Option<ProgressCallback>,
    on_chain: Option<ChainCallback>,
) -> Result<Vec<BotRunRecord>> {
    let db = Database::open(&paths.db_path)?;
    let approval = db.get_chain_approval(approval_id)?
        .ok_or_else(|| anyhow::anyhow!("审批记录 #{approval_id} 不存在"))?;
    if approval.status != "pending" {
        bail!("该交棒审批已处理（{}）", approval.status);
    }
    let child = db.get_bot(&approval.child_bot_id)?
        .ok_or_else(|| anyhow::anyhow!("下游 Bot '{}' 不存在", approval.child_bot_id))?;
    if !child.enabled { bail!("下游 Bot「{}」已暂停，请先启用后再批准执行", child.name); }
    let parent_bot = db.get_bot(&approval.parent_bot_id)?.unwrap_or_else(|| BotRecord {
        id: approval.parent_bot_id.clone(), name: approval.parent_bot_name.clone(),
        description: String::new(), bot_type: "custom".into(), enabled: true,
        config: crate::models::BotConfig::default(), spec: None,
        created_at: String::new(), updated_at: String::new(),
        last_run_at: None, last_status: None, last_focus_count: 0, last_secondary_count: 0, last_error: None,
    });
    let Some((cancel, bot_guard)) = controller.acquire_bot_guard(&child.id) else {
        bail!("下游 Bot「{}」正在执行中，请稍后再试", child.name);
    };
    let now_iso = crate::config::format_local_sec(local_now());
    if !db.decide_chain_approval(approval_id, "approved", &now_iso)? {
        drop(bot_guard);
        bail!("该交棒审批已被其他操作处理");
    }
    let ctx: ChainTriggerContext = serde_json::from_str(&approval.context_json).unwrap_or_default();
    let items = ctx.item_count;
    emit_chain(&on_chain, ChainEvent::handoff("handoff_start", approval.root_run_id, &parent_bot, &child, approval.parent_run_id, None, approval.reason.clone(), None, None, items, approval.depth));
    emit_chain(&on_chain, ChainEvent::handoff("bot_started", approval.root_run_id, &parent_bot, &child, approval.parent_run_id, None, approval.reason.clone(), None, None, items, approval.depth));
    emit_progress(&progress, &child.id, "prepare", format!("已批准「{} → {}」：{}", parent_bot.name, child.name, approval.reason), None);

    let opts = BotRunOptions {
        dry_run: false, deliver: true, trigger_type: "chain".into(),
        progress: progress.clone(), cancel: Some(cancel.clone()), chain_context: Some(ctx),
        ..BotRunOptions::default()
    };
    let res = tokio::select! {
        r = run_bot(&db, paths, &child.id, &opts) => r,
        _ = cancel.cancelled() => Err(anyhow::anyhow!("协同任务已手动停止")),
    };
    drop(bot_guard);
    let mut produced = Vec::new();
    match res {
        Ok(mut child_run) => {
            if child_run.id > 0 {
                let _ = db.update_bot_run_chain_meta(child_run.id, Some(approval.parent_run_id), Some(&parent_bot.id), Some(approval.root_run_id), approval.depth);
                child_run.parent_run_id = Some(approval.parent_run_id);
                child_run.parent_bot_id = Some(parent_bot.id.clone());
                child_run.root_run_id = Some(approval.root_run_id);
                child_run.chain_depth = approval.depth;
            }
            let child_delta = child_run.output.payload.get("delta").and_then(|v| v.as_str()).map(str::to_string);
            emit_progress(&progress, &child.id, "finished", child_run.output.summary.clone(), None);
            emit_chain(&on_chain, ChainEvent::handoff("bot_finished", approval.root_run_id, &parent_bot, &child, approval.parent_run_id, Some(child_run.id), child_run.output.summary.clone(), Some(child_run.status.clone()), child_delta, child_run.focus_count, approval.depth));
            let downstream = trigger_downstream_chains(paths, controller, child, child_run.clone(), approval.root_run_id, approval.depth, progress, on_chain).await;
            produced.push(child_run);
            produced.extend(downstream);
        }
        Err(err) => {
            emit_progress(&progress, &child.id, "finished", err.to_string(), None);
            emit_chain(&on_chain, ChainEvent::handoff("bot_finished", approval.root_run_id, &parent_bot, &child, approval.parent_run_id, None, err.to_string(), Some("failed".into()), None, 0, approval.depth));
            return Err(err);
        }
    }
    Ok(produced)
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

    #[test]
    fn metric_expr_parser_evaluates_precedence_missing_and_validation() {
        let m = BTreeMap::from([("disk_pct".into(), 91.5), ("exit_code".into(), 0.0)]);
        assert!(evaluate_metric_expr("disk_pct > 85 and exit_code == 0", &m).unwrap());
        assert!(!evaluate_metric_expr("disk_pct > 95 and exit_code == 0", &m).unwrap());
        assert!(evaluate_metric_expr("disk_pct > 95 or exit_code = 0", &m).unwrap());
        assert!(evaluate_metric_expr("exists disk_pct and missing latency_ms", &m).unwrap());
        // Missing metric fails closed on comparisons.
        assert!(!evaluate_metric_expr("latency_ms > 0", &m).unwrap());
        assert!(validate_metric_expr("cpu_pct >= 80 or mem_pct != 0").is_ok());
        assert!(validate_metric_expr("disk_pct >> 80").is_err());
        assert!(validate_metric_expr("disk_pct >").is_err());

        let mut run = run_with("ok");
        run.output.payload = json!({
            "observations": [{ "kind": "cli", "payload": { "custom_metrics": ["disk_pct"], "disk_pct": 91.5, "exit_code": 0 } }]
        });
        let tr = ChainTrigger { enabled: true, upstream_bot_id: "u".into(), when: "on_success".into(), metric_expr: "disk_pct > 85".into(), require_approval: false };
        assert!(should_trigger_downstream_for(&tr, &run).0);
        let tr_miss = ChainTrigger { metric_expr: "disk_pct > 99".into(), ..tr };
        assert!(!should_trigger_downstream_for(&tr_miss, &run).0);
    }
}
