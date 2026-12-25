//! The three-stage runtime: **observe → judge → notify**.
//! Judgment is a pure function over stored observations.

use std::collections::{BTreeMap, HashMap};

use anyhow::Result;
use chrono::Duration;
use serde_json::{json, Value};

use crate::adapters::{self, AdapterCtx};
use crate::bots::{build_http_client, effective_settings_for_bot, sha256_hex};
use crate::config::{format_local_sec, local_now, local_today_str, validate_date_str, validate_safe_path_segment, RuntimePaths};
use crate::db::Database;
use crate::models::{
    BotRecord, BotRunOutput, BotRunRecord, BotSpec, CompareOp, DeliveryResult, Finding,
    JudgeSpec, Observation, Predicate, Provenance, RouteSpec, Severity,
};
use crate::notifiers::{deliver_notification, severity_badge, NotificationItem, NotificationMessage};
use crate::pipeline::{emit_progress, BotRunOptions};

pub struct StageOutcome {
    pub observations: Vec<Observation>,
    pub findings: Vec<Finding>,
    pub source_errors: Vec<(String, String)>,
}

fn cancelled(opts: &BotRunOptions) -> bool {
    opts.cancel.as_ref().is_some_and(|c| c.is_cancelled())
}

fn str_field<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

// ============================================================================
// Stage 1 — OBSERVE
// ============================================================================

pub async fn observe(
    db: &Database, paths: &RuntimePaths, bot: &BotRecord, spec: &BotSpec, opts: &BotRunOptions,
) -> Result<(Vec<Observation>, Vec<(String, String)>)> {
    let settings = effective_settings_for_bot(&db.get_settings()?, bot);
    let http = build_http_client(&settings)?;
    let now = local_now();
    let observed_at = format_local_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| local_today_str(now));
    validate_safe_path_segment("Bot ID", &bot.id)?;
    validate_date_str(&digest_date)?;
    let run_dir = paths.data_dir.join("runs").join(&bot.id).join(&digest_date);
    std::fs::create_dir_all(&run_dir)?;

    let ctx = AdapterCtx {
        execution: &bot.config.execution, bot_id: &bot.id, run_dir: &run_dir, settings: &settings,
        http: &http, db, now, progress: opts.progress.clone(), cancel: opts.cancel.clone(),
        chain_context: opts.chain_context.as_ref(),
    };
    let (mut all, mut errors) = (Vec::new(), Vec::new());

    for source in spec.sources.iter().filter(|s| s.enabled) {
        if cancelled(opts) { anyhow::bail!("任务已手动停止"); }
        if !opts.dry_run {
            if let Some(next) = db.source_next_attempt(&bot.id, &source.id)? {
                if next.as_str() > observed_at.as_str() {
                    errors.push((source.id.clone(), format!("退避中，下次尝试 {next}")));
                    continue;
                }
            }
        }
        let Some(adapter) = adapters::resolve(&source.adapter) else {
            errors.push((source.id.clone(), format!("未知的 adapter '{}'", source.adapter)));
            continue;
        };
        emit_progress(
            &opts.progress, &bot.id, "source", format!("采集数据源 {}", source.adapter),
            (!source.target.is_empty()).then(|| source.target.clone()),
        );
        match crate::execution::fetch(adapter.as_ref(), &ctx, source, opts.dry_run).await {
            Ok(raws) => {
                let count = raws.len();
                if opts.dry_run {
                    all.extend(raws.into_iter().map(|raw| Observation {
                        id: 0, bot_id: bot.id.clone(), source_id: source.id.clone(),
                        adapter: source.adapter.clone(), observed_at: observed_at.clone(),
                        fingerprint: raw.fingerprint(), subject: raw.subject, kind: raw.kind, payload: raw.payload,
                    }));
                } else {
                    all.extend(db.save_observations(&bot.id, &source.id, &source.adapter, &raws, &observed_at)?);
                    db.mark_source_ok(&bot.id, &source.id, &observed_at)?;
                }
                emit_progress(&opts.progress, &bot.id, "source", format!("{} 完成（{count} 条观察）", source.adapter), None);
            }
            Err(e) => {
                if !opts.dry_run && cancelled(opts) { anyhow::bail!("任务已手动停止"); }
                emit_progress(&opts.progress, &bot.id, "source", format!("{} 失败", source.adapter), Some(e.to_string()));
                if opts.dry_run {
                    errors.push((source.id.clone(), e.to_string()));
                } else {
                    let delay = db.mark_source_failed(&bot.id, &source.id, &e.to_string(), &observed_at, now, source.every_seconds)?;
                    errors.push((source.id.clone(), format!("{e}（退避 {delay}s）")));
                }
            }
        }
    }
    Ok((all, errors))
}

// ============================================================================
// Stage 2 — JUDGE (pure)
// ============================================================================

fn metric_of(obs: &Observation, metric: &str) -> Option<f64> {
    obs.payload.get(metric).and_then(|v| {
        v.as_f64().or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 })).or_else(|| v.as_i64().map(|i| i as f64))
    })
}

fn n_of(pred: &Predicate) -> u32 { pred.require_windows.max(1) }

impl Predicate {
    fn op_str(&self) -> &'static str {
        match self.op {
            CompareOp::Lt => "<", CompareOp::Lte => "<=", CompareOp::Gt => ">", CompareOp::Gte => ">=",
            CompareOp::Eq => "==", CompareOp::Ne => "!=", CompareOp::IsNew => "新增",
            CompareOp::Changed => "变化", CompareOp::Missing => "缺失",
        }
    }
}

fn evaluate(pred: &Predicate, current: &Observation, prior: Option<&Observation>, siblings: &[&Observation]) -> Option<Finding> {
    let triggered = match pred.op {
        CompareOp::IsNew => prior.is_none(),
        CompareOp::Changed => prior.is_some_and(|p| p.fingerprint != current.fingerprint),
        CompareOp::Missing => false,
        _ => {
            let values: Vec<f64> = siblings.iter().filter_map(|o| metric_of(o, &pred.metric)).collect();
            if values.is_empty() { return None; }
            let n = n_of(pred) as usize;
            if n > 1 {
                values.len() >= n && values[values.len() - n..].iter().all(|v| pred.op.apply(*v, pred.value))
            } else {
                pred.op.apply(*values.last()?, pred.value)
            }
        }
    };
    if !triggered { return None; }
    let title = if pred.title_template.trim().is_empty() {
        format!("{} {} {}", pred.metric, pred.op_str(), pred.value)
    } else {
        pred.title_template.clone()
    };
    // INV-RUN-01: include `op` and `value.to_bits()` so distinct predicates on the same metric never collide.
    let id = sha256_hex(&format!(
        "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
        current.bot_id, pred.metric, current.subject, pred.severity.as_str(), pred.op_str(), pred.value.to_bits()
    ))[..32].to_string();
    Some(Finding {
        id, bot_id: current.bot_id.clone(), kind: current.kind.clone(), subject: current.subject.clone(),
        severity: pred.severity, title, summary: String::new(),
        url: current.payload.get("url").and_then(Value::as_str).map(String::from),
        attributes: json!({
            "metric": pred.metric, "threshold": pred.value, "observed": metric_of(current, &pred.metric),
            "require_windows": n_of(pred), "adapter": current.adapter, "source_id": current.source_id,
        }),
        confidence: 1.0, provenance: Provenance::Rule, state: "new".into(),
        fingerprint: current.fingerprint.clone(),
        first_seen_at: current.observed_at.clone(), last_seen_at: current.observed_at.clone(),
    })
}

fn default_failed_rule() -> Predicate {
    Predicate {
        metric: "failed".into(), op: CompareOp::Gt, value: 0.0,
        severity: Severity::High, require_windows: 1, title_template: "执行失败".into(),
    }
}

pub fn judge(observations: &[Observation], judge_spec: &JudgeSpec, prior_lookup: &dyn Fn(&str) -> Option<Observation>) -> Vec<Finding> {
    judge_with_history(observations, judge_spec, &|cur, _| prior_lookup(&cur.subject).into_iter().collect(), false)
}

fn judge_with_history(
    observations: &[Observation], judge_spec: &JudgeSpec,
    history_lookup: &dyn Fn(&Observation, usize) -> Vec<Observation>, use_history_for_windows: bool,
) -> Vec<Finding> {
    // INV-RUN-03: O(N) grouping by `(source_id, subject)`.
    let mut group_idx: HashMap<(&str, &str), usize> = HashMap::new();
    let mut by_subject: Vec<Vec<&Observation>> = Vec::new();
    for obs in observations {
        let key = (obs.source_id.as_str(), obs.subject.as_str());
        if let Some(&idx) = group_idx.get(&key) {
            by_subject[idx].push(obs);
        } else {
            group_idx.insert(key, by_subject.len());
            by_subject.push(vec![obs]);
        }
    }
    let predicates = if judge_spec.predicates.is_empty() { vec![default_failed_rule()] } else { judge_spec.predicates.clone() };
    let needs_prior = predicates.iter().any(|p| matches!(p.op, CompareOp::IsNew | CompareOp::Changed));
    let history_len = predicates.iter().map(|p| n_of(p) as usize - 1).max().unwrap_or(0);

    let mut findings = Vec::new();
    for group in by_subject {
        let current = *group.last().expect("group is non-empty");
        let history = if needs_prior || (use_history_for_windows && history_len > 0) {
            history_lookup(group[0], history_len.max(1))
        } else { Vec::new() };
        let prior = history.last();
        for pred in &predicates {
            let window = if use_history_for_windows && n_of(pred) > 1 {
                let missing = (n_of(pred) as usize).saturating_sub(group.len());
                history.iter().skip(history.len().saturating_sub(missing)).chain(group.iter().copied()).collect()
            } else { group.clone() };
            if let Some(mut f) = evaluate(pred, current, prior, &window) {
                f.summary = describe(current, pred);
                findings.push(f);
            }
        }
        if let Some(f) = synthesize_agent_alert_finding(current) { findings.push(f); }
    }
    findings
}

fn synthesize_agent_alert_finding(obs: &Observation) -> Option<Finding> {
    if obs.kind != "agent_text" || obs.payload.get("failed").and_then(Value::as_f64) == Some(1.0) { return None; }
    let sev_raw = str_field(&obs.payload, "alert_severity")?;
    if matches!(sev_raw.to_ascii_lowercase().as_str(), "none" | "ok" | "normal" | "false" | "off" | "0") { return None; }
    let severity = Severity::parse(sev_raw);
    let text = str_field(&obs.payload, "text").unwrap_or("");
    let title = str_field(&obs.payload, "alert_title").map(str::to_string).unwrap_or_else(|| {
        text.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty())
            .map(|l| clip_text(l, 120)).unwrap_or_else(|| "AI 异常告警".into())
    });
    Some(Finding {
        id: sha256_hex(&format!("{}\u{1}agent_alert\u{1}{}\u{1}{}", obs.bot_id, obs.subject, severity.as_str()))[..32].to_string(),
        bot_id: obs.bot_id.clone(), kind: obs.kind.clone(), subject: obs.subject.clone(), severity,
        summary: if text.is_empty() { title.clone() } else { clip_text(text, 4000) },
        title, url: None,
        attributes: json!({ "metric": "agent_alert", "alert_severity": severity.as_str(), "adapter": obs.adapter, "source_id": obs.source_id }),
        confidence: 0.85, provenance: Provenance::Agent, state: "new".into(),
        fingerprint: obs.fingerprint.clone(),
        first_seen_at: obs.observed_at.clone(), last_seen_at: obs.observed_at.clone(),
    })
}

fn format_metric_num(v: f64) -> String {
    let v = if v.abs() < 1e-9 { 0.0 } else { v };
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        let s = format!("{v:.2}");
        let t = s.trim_end_matches('0').trim_end_matches('.');
        if t == "-0" { "0".into() } else { t.into() }
    }
}

fn format_condition(pred: &Predicate, observed: Option<f64>) -> String {
    match observed {
        Some(v) => format!("{} = {}（触发条件 {} {}）", pred.metric, format_metric_num(v), pred.op_str(), format_metric_num(pred.value)),
        None if matches!(pred.op, CompareOp::IsNew | CompareOp::Changed | CompareOp::Missing) => format!("{} 触发 {}", pred.metric, pred.op_str()),
        None => format!("{} 触发 {} {}", pred.metric, pred.op_str(), format_metric_num(pred.value)),
    }
}

fn clip_text(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    match t.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}…", t[..idx].trim_end()),
        None => t.to_string(),
    }
}

fn clip_tail(s: &str, max_chars: usize) -> String {
    let t = s.trim();
    if max_chars == 0 { return String::new(); }
    let total = t.chars().count();
    if total <= max_chars { return t.to_string(); }
    let idx = t.char_indices().nth(total - max_chars).map_or(0, |(i, _)| i);
    format!("…{}", t[idx..].trim_start())
}

fn clean_cli_stdout(stdout: &str) -> String {
    stdout.lines().map(str::trim_end).filter(|l| {
        let t = l.trim_start(); !t.is_empty() && !t.starts_with("FARO_METRIC ")
    }).collect::<Vec<_>>().join("\n")
}

fn is_internal_subject(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || matches!(t, "cli" | "agent_report") || t.starts_with("cli#") || t.starts_with("step_")
}

fn display_cli_label(p: &Value, subject: &str) -> Option<(bool, String)> {
    if let Some(l) = str_field(p, "script_label") { return Some((true, l.into())); }
    if let Some(name) = str_field(p, "tool_name") {
        let base = std::path::Path::new(name).file_name().map(|s| s.to_string_lossy().trim().to_string()).filter(|s| !s.is_empty());
        if base.as_ref().is_some_and(|b| matches!(b.to_ascii_lowercase().as_str(), "sh" | "bash" | "zsh" | "dash" | "ksh")) { return None; }
        if name.contains('/') || name.contains('\\') { if let Some(b) = base { return Some((true, b)); } }
        return Some((false, name.into()));
    }
    (!is_internal_subject(subject)).then(|| (false, subject.trim().into()))
}

fn format_duration_ms(ms: i64) -> String {
    if ms < 1000 { format!("{ms}ms") }
    else if ms < 60_000 { format!("{:.1}s", ms as f64 / 1000.0) }
    else { format!("{}m {}s", ms / 60_000, (ms % 60_000) / 1000) }
}

fn describe(obs: &Observation, pred: &Predicate) -> String {
    let cond = format_condition(pred, metric_of(obs, &pred.metric));
    let p = &obs.payload;
    match obs.kind.as_str() {
        "http_probe" => {
            let mut parts = Vec::new();
            let target = str_field(p, "name").filter(|n| *n != obs.subject.trim()).or_else(|| (!obs.subject.trim().is_empty()).then_some(obs.subject.trim()));
            if let Some(t) = target { parts.push(format!("目标：{t}")); }
            if let Some(code) = p.get("status_code").and_then(Value::as_u64) { parts.push(format!("状态码 {code}")); }
            if let Some(ms) = p.get("latency_ms").and_then(Value::as_i64) { parts.push(format!("耗时 {ms}ms")); }
            let err = str_field(p, "error");
            if let Some(e) = err { parts.push(format!("原因：{}", clip_text(e, 240))); }
            if pred.metric != "failed" || err.is_none() { parts.push(cond); }
            parts.join(" · ")
        }
        "cli" => {
            let mut parts = Vec::new();
            if let Some((is_script, label)) = display_cli_label(p, &obs.subject) {
                parts.push(format!("{}：{label}", if is_script { "脚本" } else { "工具" }));
            }
            let exit_code = p.get("exit_code").and_then(Value::as_i64);
            if let Some(c) = exit_code { parts.push(format!("退出码 {c}")); }
            if let Some(ms) = p.get("duration_ms").and_then(Value::as_i64) { parts.push(format!("耗时 {}", format_duration_ms(ms))); }
            if pred.metric == "failed" || p["failed"].as_f64() == Some(1.0) {
                let raw_err = str_field(p, "error");
                let dup_exit = raw_err.zip(exit_code).is_some_and(|(e, c)| e == format!("退出码 {c}"));
                if let Some(err) = raw_err.filter(|_| !dup_exit) { parts.push(format!("原因：{}", clip_text(err, 240))); }
                let (stderr, stdout_clean) = (str_field(p, "stderr"), str_field(p, "stdout").map(clean_cli_stdout).filter(|s| !s.is_empty()));
                if stderr.is_none() && stdout_clean.is_none() && (raw_err.is_none() || dup_exit) && exit_code.is_none() { parts.push(cond); }
                let mut out = parts.join(" · ");
                match (stderr, stdout_clean) {
                    (Some(se), Some(so)) => out.push_str(&format!("\n\n**错误输出**：\n```text\n{}\n```\n\n**标准输出（末尾）**：\n```text\n{}\n```", clip_tail(se, 800), clip_tail(&so, 500))),
                    (Some(se), None) => out.push_str(&format!("\n\n**错误输出**：\n```text\n{}\n```", clip_tail(se, 1000))),
                    (None, Some(so)) => out.push_str(&format!("\n\n**标准输出（末尾）**：\n```text\n{}\n```", clip_tail(&so, 1000))),
                    (None, None) => {}
                }
                out
            } else {
                parts.push(cond);
                if let Some(stdout) = str_field(p, "stdout") {
                    let preview: Vec<_> = stdout.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("FARO_METRIC ")).take(3).collect();
                    if !preview.is_empty() { parts.push(format!("输出：{}", clip_text(&preview.join(" | "), 240))); }
                }
                parts.join(" · ")
            }
        }
        "agent_text" => {
            if let Some(err) = str_field(p, "error") { format!("Agent 执行异常：{}", clip_text(err, 500)) }
            else if let Some(text) = str_field(p, "text") { clip_text(text, 4000) }
            else { cond }
        }
        _ => {
            let mut parts = Vec::new();
            if !obs.subject.trim().is_empty() { parts.push(format!("对象：{}", obs.subject.trim())); }
            parts.push(cond);
            if let Some(x) = str_field(p, "error").or_else(|| str_field(p, "summary")).or_else(|| str_field(p, "content")) { parts.push(clip_text(x, 240)); }
            parts.join(" · ")
        }
    }
}

// ============================================================================
// Stage 3 — NOTIFY
// ============================================================================

fn build_normal_report_items(observations: &[Observation]) -> (String, Vec<NotificationItem>) {
    let items = observations.iter().map(|obs| {
        let p = &obs.payload;
        match obs.kind.as_str() {
            "agent_text" => NotificationItem {
                severity: Severity::Info, title: "AI 分析报告".into(), subject: String::new(),
                summary: str_field(p, "text").map(|t| clip_text(t, 4000)).unwrap_or_else(|| "分析完成".into()),
                url: None, observed_at: Some(obs.observed_at.clone()),
            },
            "cli" => {
                let title = display_cli_label(p, &obs.subject).map_or_else(|| "执行结果".into(), |(_, l)| l);
                let mut meta = vec!["状态：正常".to_string()];
                if let Some(ms) = p.get("duration_ms").and_then(Value::as_i64) { meta.push(format!("耗时 {}", format_duration_ms(ms))); }
                if let Some(keys) = p.get("custom_metrics").and_then(Value::as_array) {
                    let mp: Vec<_> = keys.iter().filter_map(Value::as_str)
                        .filter_map(|k| p.get(k).and_then(Value::as_f64).map(|v| format!("{k} = {}", format_metric_num(v)))).collect();
                    if !mp.is_empty() { meta.push(format!("指标：{}", mp.join("，"))); }
                }
                let mut summary = meta.join(" · ");
                if let Some(stdout) = str_field(p, "stdout") {
                    let body: Vec<_> = stdout.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("FARO_METRIC ")).collect();
                    if !body.is_empty() { summary.push('\n'); summary.push_str(&clip_text(&body.join("\n"), 1200)); }
                }
                NotificationItem { severity: Severity::Info, title, subject: String::new(), summary, url: None, observed_at: Some(obs.observed_at.clone()) }
            }
            "http_probe" => {
                let mut parts = vec!["状态正常".to_string()];
                if let Some(c) = p.get("status_code").and_then(Value::as_u64) { parts.push(format!("HTTP {c}")); }
                if let Some(ms) = p.get("latency_ms").and_then(Value::as_i64) { parts.push(format!("耗时 {ms}ms")); }
                NotificationItem {
                    severity: Severity::Info, title: str_field(p, "name").unwrap_or_else(|| obs.subject.trim()).into(),
                    subject: obs.subject.clone(), summary: parts.join(" · "),
                    url: str_field(p, "url").map(str::to_string), observed_at: Some(obs.observed_at.clone()),
                }
            }
            _ => NotificationItem {
                severity: Severity::Info,
                title: if obs.subject.trim().is_empty() { "巡检结果".into() } else { obs.subject.trim().into() },
                subject: String::new(),
                summary: str_field(p, "summary").or_else(|| str_field(p, "content")).map(|s| clip_text(s, 600)).unwrap_or_else(|| "检查通过（无异常）".into()),
                url: str_field(p, "url").map(str::to_string), observed_at: Some(obs.observed_at.clone()),
            },
        }
    }).collect();
    let summary_line = if observations.len() == 1 && observations[0].kind == "agent_text" {
        if observations[0].payload.get("delta").and_then(Value::as_str) == Some("changed") { "分析完成 · 内容有更新".into() }
        else { "分析完成（无异常告警）".into() }
    } else {
        format!("运行正常 · 共完成 {} 项检查（无告警）", observations.len())
    };
    (summary_line, items)
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_findings(
    msg: &NotificationMessage, findings: &[&Finding], channel: &str,
    settings: &mut crate::config::AppSettings, db: &Database, http: &crate::http::HttpClient,
    reports_dir: &std::path::Path, dry_run: bool,
) -> Result<Vec<DeliveryResult>> {
    settings.notify_channels = vec![channel.to_string()];
    let delivered = deliver_notification(msg, &sha256_hex(&msg.markdown), settings, db, http, reports_dir, dry_run, false).await?;
    if delivered.iter().any(|r| r.status == "sent") {
        let recorded_at = format_local_sec(local_now());
        for f in findings { db.record_finding_delivery(&f.id, channel, &f.fingerprint, &recorded_at)?; }
    }
    Ok(delivered)
}

pub async fn notify(
    db: &Database, paths: &RuntimePaths, bot: &BotRecord, spec: &BotSpec,
    observations: &[Observation], findings: &[Finding], opts: &BotRunOptions,
) -> Result<Vec<DeliveryResult>> {
    if !opts.deliver { return Ok(Vec::new()); }
    let mut settings = effective_settings_for_bot(&db.get_settings()?, bot);
    let fallback = [RouteSpec { channels: settings.notify_channels.clone(), ..Default::default() }];
    let routes = if spec.routes.is_empty() { &fallback[..] } else { &spec.routes };
    if findings.is_empty() && (!routes.iter().any(RouteSpec::is_always) || observations.is_empty()) { return Ok(Vec::new()); }

    let http = build_http_client(&settings)?;
    let now = local_now();
    let digest_date = opts.date.clone().unwrap_or_else(|| local_today_str(now));
    let mut by_channel: BTreeMap<String, Vec<&RouteSpec>> = BTreeMap::new();
    for route in routes {
        for raw in &route.channels {
            let ch = crate::notifiers::normalize_channel_id(raw);
            if !ch.is_empty() { by_channel.entry(ch).or_default().push(route); }
        }
    }

    let mut results = Vec::new();
    for (channel, ch_routes) in by_channel {
        let is_always = ch_routes.iter().any(|r| r.is_always());
        let sent_today = !opts.dry_run && ch_routes.iter().any(|r| r.dedupe == "day")
            && db.has_sent_delivery(&digest_date, &format!("{}:{channel}", bot.id))?;
        let sent_at = format_local_sec(local_now());

        if is_always {
            if sent_today { continue; }
            if !findings.is_empty() {
                let mut deliverable: Vec<&Finding> = findings.iter().collect();
                deliverable.sort_by_key(|f| std::cmp::Reverse(f.severity));
                let msg = NotificationMessage::from_findings(&bot.id, &bot.name, &digest_date, &sent_at, &deliverable);
                results.extend(dispatch_findings(&msg, &deliverable, &channel, &mut settings, db, &http, &paths.reports_dir, opts.dry_run).await?);
            } else if !observations.is_empty() {
                let (summary_line, items) = build_normal_report_items(observations);
                let msg = NotificationMessage::from_run_report(&bot.id, &bot.name, &digest_date, &sent_at, &summary_line, items);
                results.extend(dispatch_findings(&msg, &[], &channel, &mut settings, db, &http, &paths.reports_dir, opts.dry_run).await?);
            }
            continue;
        }

        let (mut deliverable, mut cooldown_mins) = (Vec::new(), None::<u32>);
        for finding in findings {
            for route in &ch_routes {
                if finding.severity < route.min_severity { continue; }
                let already_sent = if route.dedupe == "day" { sent_today }
                    else if route.cooldown_minutes > 0 && !opts.dry_run {
                        match db.latest_finding_delivery_at(&finding.id, &channel)? {
                            Some(last) if now.signed_duration_since(last) < Duration::minutes(route.cooldown_minutes as i64) => {
                                cooldown_mins = Some(cooldown_mins.map_or(route.cooldown_minutes, |p| p.max(route.cooldown_minutes)));
                                true
                            }
                            _ => false,
                        }
                    } else if route.dedupe == "fingerprint" && !opts.dry_run {
                        db.finding_delivery_seen(&finding.id, &channel, &finding.fingerprint)?
                    } else { false };
                if !already_sent { deliverable.push(finding); break; }
            }
        }
        if deliverable.is_empty() {
            if let Some(mins) = cooldown_mins {
                results.push(DeliveryResult { channel_id: channel, status: "skipped_cooldown".into(), detail: format!("同规则冷却中（{mins} 分钟内已推送）") });
            }
            continue;
        }
        deliverable.sort_by_key(|f| std::cmp::Reverse(f.severity));
        let msg = NotificationMessage::from_findings(&bot.id, &bot.name, &digest_date, &sent_at, &deliverable);
        results.extend(dispatch_findings(&msg, &deliverable, &channel, &mut settings, db, &http, &paths.reports_dir, opts.dry_run).await?);
    }
    Ok(results)
}

// ============================================================================
// Orchestration
// ============================================================================

pub async fn run(db: &Database, paths: &RuntimePaths, bot: &BotRecord, spec: &BotSpec, opts: &BotRunOptions) -> Result<BotRunRecord> {
    let now = local_now();
    let started_at = format_local_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| local_today_str(now));
    validate_safe_path_segment("Bot ID", &bot.id)?;
    validate_date_str(&digest_date)?;
    if !spec.is_runnable() { anyhow::bail!("Bot '{}' 尚未配置任何启用的数据源，请先在编辑面板中选择 adapter", bot.id); }

    let (observations, mut source_errors) = observe(db, paths, bot, spec, opts).await?;
    if cancelled(opts) { anyhow::bail!("任务已手动停止"); }

    emit_progress(&opts.progress, &bot.id, "judge", format!("分析 {} 条观察数据…", observations.len()), None);
    let history_lookup = |first: &Observation, limit: usize| db.observations_before(first, limit).unwrap_or_default();
    let findings = judge_with_history(&observations, &spec.judge, &history_lookup, true);
    let source_count = spec.sources.iter().filter(|s| s.enabled).count();
    if !opts.dry_run { db.upsert_findings(&findings)?; }

    let agent_obs = observations.iter().find(|o| o.kind == "agent_text" && o.payload.get("failed").and_then(Value::as_f64) != Some(1.0));
    let agent_delta = agent_obs.and_then(|o| o.payload.get("delta").and_then(Value::as_str)).map(str::to_string);
    let agent_next_memory = agent_obs.and_then(|o| str_field(&o.payload, "next_memory")).map(str::to_string);
    let skip_quiet = agent_delta.as_deref() == Some("unchanged") && bot.config.quiet_when_unchanged && findings.is_empty();

    emit_progress(&opts.progress, &bot.id, "notify", if skip_quiet {
        "无新增变化，已静默跳过推送".into()
    } else if findings.is_empty() && spec.routes.iter().any(RouteSpec::is_always) {
        "生成巡检报告与投递".into()
    } else {
        format!("生成结果与投递（{} 条结论）", findings.len())
    }, None);
    let deliveries = if skip_quiet {
        vec![DeliveryResult { channel_id: "quiet".into(), status: "skipped_unchanged".into(), detail: "无新增变化，已静默".into() }]
    } else {
        notify(db, paths, bot, spec, &observations, &findings, opts).await?
    };

    for s in spec.sources.iter().filter(|s| s.enabled && (s.adapter == "agent" || (s.adapter == "cli" && s.params["script_command"].is_string()))) {
        if let Some(failed) = observations.iter().find(|o| o.source_id == s.id && o.payload["failed"].as_f64() == Some(1.0)) {
            source_errors.push((s.id.clone(), failed.payload["error"].as_str().unwrap_or("任务执行失败").to_owned()));
        }
    }
    let all_failed = spec.sources.iter().filter(|s| s.enabled).all(|s| source_errors.iter().any(|(id, _)| id == &s.id));
    let exported = if !opts.dry_run && !bot.config.execution.output_dir.is_empty() {
        bot.config.execution.export(&observations, &source_errors).map(|p| Some(p.display().to_string()))
            .unwrap_or_else(|e| { source_errors.push(("输出目录".into(), e.to_string())); None })
    } else { None };
    let status = if all_failed { "failed" } else if !source_errors.is_empty() { "partial" } else { "ok" };
    let err_msg = (!source_errors.is_empty()).then(|| source_errors.iter().map(|(id, e)| format!("{id}: {e}")).collect::<Vec<_>>().join("; "));
    let finished_at = format_local_sec(local_now());
    let high_count = findings.iter().filter(|f| f.severity >= Severity::High).count();

    let mut md = format!("# {} ({digest_date})\n\n运行 {source_count} 个数据源，产出 {} 条结论（其中高及以上 {high_count} 条）。\n\n", bot.name, findings.len());
    for f in &findings {
        let (badge, sum) = (severity_badge(f.severity), f.summary.trim());
        if sum.contains('\n') { md.push_str(&format!("- {badge} **{}**\n\n  {}\n", f.title, sum.replace('\n', "\n  "))); }
        else { md.push_str(&format!("- {badge} **{}** — {sum}\n", f.title)); }
        if let Some(url) = &f.url { md.push_str(&format!("  [查看原文]({url})\n")); }
    }
    if let Some(e) = &err_msg { md.push_str(&format!("\n> 数据源异常：{e}\n")); }

    let output = BotRunOutput {
        kind: "observation".into(), title: format!("{} ({digest_date})", bot.name),
        summary: if skip_quiet { "无新增变化（已静默）".into() } else { format!("{} 条观察 · {} 条结论", observations.len(), findings.len()) },
        item_count: findings.len(), markdown: md,
        payload: json!({
            "exported": exported, "observation_count": observations.len(),
            "observations": observations, "findings": findings, "delta": agent_delta,
            "source_errors": source_errors.iter().map(|(s, e)| json!({"source": s, "error": e})).collect::<Vec<_>>(),
        }),
    };

    let run_id = if opts.dry_run { 0 } else {
        db.update_bot_last_run(&bot.id, &finished_at, status, high_count, findings.len().saturating_sub(high_count), err_msg.as_deref())?;
        let id = db.save_bot_run(
            &bot.id, opts.schedule_id.as_deref(), &opts.trigger_type, &started_at, &finished_at, status,
            &digest_date, &started_at, &finished_at, high_count, findings.len().saturating_sub(high_count),
            all_failed, &output, &deliveries, err_msg.as_deref(),
        )?;
        if bot.config.memory_enabled && status == "ok" {
            if let Some(mem_md) = agent_next_memory.as_deref() {
                let _ = db.upsert_bot_memory(&bot.id, mem_md, "{}", agent_delta.as_deref().unwrap_or("changed"), Some(id), &finished_at);
                crate::memory::write_memory_file(&paths.data_dir, &bot.id, mem_md);
            }
        }
        let obs_days = db.get_settings().map(|s| s.retention_days).unwrap_or(30);
        let _ = db.prune_observations(&format_local_sec(now - Duration::days(i64::from(if obs_days > 0 { obs_days } else { 30 }))));
        id
    };
    Ok(BotRunRecord {
        id: run_id, bot_id: bot.id.clone(), schedule_id: opts.schedule_id.clone(), trigger_type: opts.trigger_type.clone(),
        started_at: started_at.clone(), finished_at, status: status.into(), digest_date,
        window_start: started_at, window_end: format_local_sec(local_now()),
        focus_count: high_count, secondary_count: findings.len().saturating_sub(high_count),
        all_sources_failed: all_failed, output, deliveries, error: err_msg,
        parent_run_id: None, parent_bot_id: None, root_run_id: None, chain_depth: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(kind: &str, subject: &str, payload: Value) -> Observation {
        Observation {
            id: 1, bot_id: "bot_1".into(), source_id: "src_1".into(), adapter: kind.into(),
            observed_at: "2026-12-16T11:20:00+08:00".into(), fingerprint: "fp".into(),
            subject: subject.into(), kind: kind.into(), payload,
        }
    }

    #[test]
    fn describe_enriches_context_across_adapter_kinds() {
        let http_obs = obs("http_probe", "https://api.example.com/health", json!({ "name": "核心 API", "status_code": 503, "latency_ms": 182, "failed": 1.0, "error": "HTTP 503，预期 200" }));
        let failed_pred = Predicate { metric: "failed".into(), op: CompareOp::Gt, value: 0.0, severity: Severity::High, require_windows: 1, title_template: "接口不可用".into() };
        let http_desc = describe(&http_obs, &failed_pred);
        assert!(http_desc.contains("核心 API") && http_desc.contains("状态码 503") && http_desc.contains("HTTP 503，预期 200"));

        let eq_pred = Predicate { metric: "status_code".into(), op: CompareOp::Eq, value: 503.0, severity: Severity::High, require_windows: 1, title_template: String::new() };
        let eq_desc = describe(&http_obs, &eq_pred);
        assert!(eq_desc.contains("status_code = 503（触发条件 == 503）") && !eq_desc.contains("低于"));

        let cli_obs = obs("cli", "check#0", json!({ "tool_name": "disk-check", "exit_code": 0, "duration_ms": 42, "failed": 0.0, "disk_pct": 91.5, "stdout": "FARO_METRIC disk_pct=91.5\n/dev/sda1 91.5% used" }));
        let cli_pred = Predicate { metric: "disk_pct".into(), op: CompareOp::Gt, value: 80.0, severity: Severity::Medium, require_windows: 1, title_template: "磁盘使用率过高".into() };
        let cli_desc = describe(&cli_obs, &cli_pred);
        assert!(cli_desc.contains("disk-check") && cli_desc.contains("disk_pct = 91.5（触发条件 > 80）") && cli_desc.contains("/dev/sda1 91.5% used"));

        let agent_ok = obs("agent_text", "agent_report", json!({ "text": "## 竞品发布动态\n\n新增 2 项 API 能力。", "failed": 0.0 }));
        let changed_pred = Predicate { metric: "text".into(), op: CompareOp::Changed, value: 0.0, severity: Severity::Info, require_windows: 1, title_template: "竞品动态更新".into() };
        assert!(describe(&agent_ok, &changed_pred).contains("竞品发布动态"));

        let agent_err = obs("agent_text", "agent_report", json!({ "text": "", "error": "CLI 退出码 1", "failed": 1.0 }));
        assert!(describe(&agent_err, &failed_pred).contains("Agent 执行异常：CLI 退出码 1"));
    }

    #[test]
    fn describe_cli_failure_includes_stderr_and_stdout_instead_of_repeating_exit_code() {
        let failed_pred = Predicate { metric: "failed".into(), op: CompareOp::Gt, value: 0.0, severity: Severity::High, require_windows: 1, title_template: "执行失败".into() };
        let with_stderr = obs("cli", "cli#0", json!({ "tool_name": "/bin/sh", "exit_code": 1, "duration_ms": 44, "failed": 1.0, "error": "退出码 1", "stderr": "检测到 15 个未提交变更，已中止推送：\n M README.md" }));
        let desc_se = describe(&with_stderr, &failed_pred);
        assert!(desc_se.contains("检测到 15 个未提交变更") && desc_se.contains("M README.md") && !desc_se.contains("原因：退出码 1") && !desc_se.contains("工具：/bin/sh"));

        let with_script_label = obs("cli", "cli#0", json!({ "tool_name": "/bin/sh", "script_label": "backup.sh", "exit_code": 2, "duration_ms": 1500, "failed": 1.0, "error": "退出码 2", "stderr": "permission denied" }));
        let desc_script = describe(&with_script_label, &failed_pred);
        assert!(desc_script.contains("脚本：backup.sh") && desc_script.contains("耗时 1.5s") && desc_script.contains("permission denied"));

        let with_stdout = obs("cli", "cli#0", json!({ "tool_name": "/bin/sh", "exit_code": 101, "duration_ms": 5000, "failed": 1.0, "error": "退出码 101", "stdout": "running 1 test\ntest foo ... FAILED\n", "stderr": "" }));
        let desc_so = describe(&with_stdout, &failed_pred);
        assert!(desc_so.contains("test foo ... FAILED") && !desc_so.contains("原因：退出码 101"));

        let timed_out = obs("cli", "cli#0", json!({ "tool_name": "/bin/sh", "exit_code": null, "duration_ms": 600000, "failed": 1.0, "error": "执行超过 600 秒被终止", "stderr": "" }));
        assert!(describe(&timed_out, &failed_pred).contains("原因：执行超过 600 秒被终止"));
    }
}
