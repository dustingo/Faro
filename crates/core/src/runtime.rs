//! The three-stage runtime: **observe → judge → notify**.
//!
//! The three stages are separated for one reason: **judgment must be a pure
//! function over stored observations.** That is what makes it possible to ask
//! "would this rule have fired last week?" without touching the network, and
//! it is the only way a user can tune thresholds before trusting the system.
//!
//! ```text
//!   observe()      network I/O, writes `observations`
//!       ↓
//!   judge()        pure, reads `observations`, writes `findings`
//!       ↓
//!   notify()       I/O, reads `findings`, writes `finding_deliveries`
//! ```

use anyhow::Result;
use chrono::Duration;
use serde_json::json;

use crate::bots::{build_http_client, effective_settings_for_bot, sha256_hex};
use crate::config::{beijing_now, beijing_today_str, format_beijing_sec, RuntimePaths};
use crate::db::Database;
use crate::models::{
    BotRecord, BotRunOutput, BotRunRecord, BotSpec, CompareOp, Finding, JudgeSpec, Observation,
    Predicate, Provenance, RouteSpec, Severity,
};
use crate::notifiers::deliver_markdown;
use crate::pipeline::{emit_progress, BotRunOptions};

use crate::adapters::{self, AdapterCtx};

pub struct StageOutcome {
    pub observations: Vec<Observation>,
    pub findings: Vec<Finding>,
    pub source_errors: Vec<(String, String)>,
}

// ============================================================================
// Stage 1 — OBSERVE
// ============================================================================

/// Fetch every enabled source and persist the raw result.
/// A failing source does not abort the run: it is recorded, and the judge
/// stage decides how to treat the gap (default: `unknown`, never "all clear").
pub async fn observe(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    spec: &BotSpec,
    opts: &BotRunOptions,
) -> Result<(Vec<Observation>, Vec<(String, String)>)> {
    let settings = effective_settings_for_bot(&db.get_settings()?, bot);
    let http = build_http_client(&settings)?;
    let now = beijing_now();
    let observed_at = format_beijing_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));
    let run_dir = paths.data_dir.join("runs").join(&bot.id).join(&digest_date);
    std::fs::create_dir_all(&run_dir)?;

    let ctx = AdapterCtx {
        bot_id: &bot.id,
        tool_ids: &bot.config.tool_ids,
        run_dir: &run_dir,
        settings: &settings,
        http: &http,
        db,
        now,
        progress: opts.progress.clone(),
        cancel: opts.cancel.clone(),
        chain_context: opts.chain_context.as_ref(),
    };

    let mut all = Vec::new();
    let mut errors = Vec::new();

    for source in spec.sources.iter().filter(|s| s.enabled) {
        if opts.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
            anyhow::bail!("任务已手动停止");
        }
        // Backoff: an upstream that keeps failing should not be hammered at the
        // same cadence as a healthy one.
        if let Some(next) = if opts.dry_run {
            None
        } else {
            db.source_next_attempt(&bot.id, &source.id)?
        } {
            if next.as_str() > observed_at.as_str() {
                errors.push((
                    source.id.clone(),
                    format!("退避中，下次尝试 {}", next),
                ));
                continue;
            }
        }

        let Some(adapter) = adapters::resolve(&source.adapter) else {
            errors.push((
                source.id.clone(),
                format!("未知的 adapter '{}'", source.adapter),
            ));
            continue;
        };

        emit_progress(
            &opts.progress,
            &bot.id,
            "source",
            format!("采集数据源 {}", source.adapter),
            (!source.target.is_empty()).then(|| source.target.clone()),
        );

        match adapter.fetch(&ctx, source).await {
            Ok(raws) if opts.dry_run => {
                emit_progress(
                    &opts.progress,
                    &bot.id,
                    "source",
                    format!("{} 完成（{} 条观察）", source.adapter, raws.len()),
                    None,
                );
                all.extend(raws.into_iter().map(|raw| Observation {
                    id: 0,
                    bot_id: bot.id.clone(),
                    source_id: source.id.clone(),
                    adapter: source.adapter.clone(),
                    observed_at: observed_at.clone(),
                    fingerprint: raw.fingerprint(),
                    subject: raw.subject,
                    kind: raw.kind,
                    payload: raw.payload,
                }));
            }
            Ok(raws) => {
                let count = raws.len();
                let saved =
                    db.save_observations(&bot.id, &source.id, &source.adapter, &raws, &observed_at)?;
                all.extend(saved);
                db.mark_source_ok(&bot.id, &source.id, &observed_at)?;
                emit_progress(
                    &opts.progress,
                    &bot.id,
                    "source",
                    format!("{} 完成（{} 条观察）", source.adapter, count),
                    None,
                );
            }
            Err(e) if opts.dry_run => {
                emit_progress(
                    &opts.progress,
                    &bot.id,
                    "source",
                    format!("{} 失败", source.adapter),
                    Some(e.to_string()),
                );
                errors.push((source.id.clone(), e.to_string()));
            }
            Err(e) => {
                if opts.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
                    anyhow::bail!("任务已手动停止");
                }
                emit_progress(
                    &opts.progress,
                    &bot.id,
                    "source",
                    format!("{} 失败", source.adapter),
                    Some(e.to_string()),
                );
                let delay = db.mark_source_failed(
                    &bot.id,
                    &source.id,
                    &e.to_string(),
                    &observed_at,
                    now,
                    source.every_seconds,
                )?;
                errors.push((
                    source.id.clone(),
                    format!("{e}（退避 {}s）", delay),
                ));
            }
        }
    }

    Ok((all, errors))
}

// ============================================================================
// Stage 2 — JUDGE  (pure)
// ============================================================================

/// The metric value used for comparison. Adapters expose a numeric field named
/// by `Predicate.metric` inside the observation payload.
fn metric_of(obs: &Observation, metric: &str) -> Option<f64> {
    obs.payload.get(metric).and_then(|v| {
        v.as_f64()
            .or_else(|| v.as_bool().map(|b| if b { 1.0 } else { 0.0 }))
            .or_else(|| v.as_i64().map(|i| i as f64))
    })
}

fn aggregate(values: &[f64], how: &str) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    match how {
        "avg" => Some(v.iter().sum::<f64>() / v.len() as f64),
        "max" => v.iter().cloned().fold(f64::NEG_INFINITY, f64::max).into(),
        "sum" => Some(v.iter().sum()),
        "p95" => {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let idx = (((v.len() as f64) * 0.95).ceil() as usize).saturating_sub(1);
            Some(v[idx.min(v.len() - 1)])
        }
        // "last"
        _ => Some(*v.last().unwrap()),
    }
}

/// Baseline comparison turns the predicate into a **relative** test.
///
/// With `baseline = "previous_run"` and `value = 0.2`, the rule reads
/// "this metric rose more than 20% versus the previous run". That is the
/// question people actually ask; an absolute threshold can't express it.
fn relative_delta(actual: f64, baseline: f64) -> Option<f64> {
    if baseline.abs() < f64::EPSILON {
        // Going from 0 to non-zero is an infinite increase; report a large but
        // finite number so comparisons stay well-defined.
        return Some(if actual.abs() < f64::EPSILON { 0.0 } else { 1.0 });
    }
    Some((actual - baseline) / baseline.abs())
}

/// Evaluate one predicate for one subject.
///
/// `prior` is the previous observation of the same subject, used by the
/// structural operators (`is_new`, `changed`) and by `previous_run` baselines.
/// Passing it in rather than looking it up keeps this function pure.
///
/// `baseline_value` is the aggregate from the baseline window (already resolved
/// by the caller), used when `judge_spec.baseline != "none"`.
fn evaluate(
    pred: &Predicate,
    current: &Observation,
    prior: Option<&Observation>,
    judge_spec: &JudgeSpec,
    siblings: &[&Observation],
    baseline_value: Option<f64>,
) -> Option<Finding> {
    let triggered = match pred.op {
        CompareOp::IsNew => prior.is_none(),
        CompareOp::Changed => prior.map(|p| p.fingerprint != current.fingerprint).unwrap_or(false),
        // "missing" is resolved by the heartbeat path, not per-observation.
        CompareOp::Missing => false,
        _ => {
            let values: Vec<f64> = siblings
                .iter()
                .filter_map(|o| metric_of(o, &pred.metric))
                .collect();
            if values.is_empty() {
                return None;
            }

            // --- require_windows: every one of the last N samples must satisfy.
            // This is what stops a single 5-minute spike from paging someone.
            let n = pred.require_windows.max(1) as usize;
            if n > 1 {
                if values.len() < n {
                    return None; // not enough evidence yet
                }
                let tail = &values[values.len() - n..];
                let all_match = tail.iter().all(|v| match (judge_spec.baseline.as_str(), baseline_value) {
                    ("none", _) => pred.op.apply(*v, pred.value),
                    (_, None) => false,
                    (_, Some(base)) => relative_delta(*v, base)
                        .map(|d| pred.op.apply(d, pred.value))
                        .unwrap_or(false),
                });
                if !all_match {
                    return None;
                }
                // fall through to build the finding from the last value
            }

            let actual = aggregate(&values, &judge_spec.aggregation)?;
            match (judge_spec.baseline.as_str(), baseline_value) {
                ("none", _) => pred.op.apply(actual, pred.value),
                // A baseline was requested but does not exist yet (first run,
                // or the window is empty). Comparing a raw value against a
                // ratio would be meaningless, so stay silent instead of
                // inventing a verdict.
                (_, None) => false,
                (_, Some(base)) => relative_delta(actual, base)
                    .map(|d| pred.op.apply(d, pred.value))
                    .unwrap_or(false),
            }
        }
    };
    if !triggered {
        return None;
    }

    let title = if pred.title_template.trim().is_empty() {
        format!("{} {} {}", pred.metric, pred.op_str(), pred.value)
    } else {
        pred.title_template.clone()
    };

    let observed_value = metric_of(current, &pred.metric);

    Some(Finding {
        id: sha256_hex(&format!(
            "{}\u{1}{}\u{1}{}\u{1}{}",
            current.bot_id,
            pred.metric,
            current.subject,
            pred.severity.as_str()
        ))[..32]
            .to_string(),
        bot_id: current.bot_id.clone(),
        kind: current.kind.clone(),
        subject: current.subject.clone(),
        severity: pred.severity,
        title,
        summary: String::new(), // filled by the caller with context
        url: current
            .payload
            .get("url")
            .and_then(|v| v.as_str())
            .map(String::from),
        attributes: json!({
            "metric": pred.metric,
            "threshold": pred.value,
            "observed": observed_value,
            "baseline": judge_spec.baseline,
            "baseline_value": baseline_value,
            "require_windows": n_of(pred),
            "adapter": current.adapter,
            "source_id": current.source_id,
        }),
        // Pure rule evaluation is by definition fully confident.
        confidence: 1.0,
        provenance: Provenance::Rule,
        state: "new".to_string(),
        fingerprint: current.fingerprint.clone(),
        first_seen_at: current.observed_at.clone(),
        last_seen_at: current.observed_at.clone(),
    })
}

fn n_of(pred: &Predicate) -> u32 {
    pred.require_windows.max(1)
}

impl Predicate {
    fn op_str(&self) -> &'static str {
        match self.op {
            CompareOp::Lt => "<",
            CompareOp::Lte => "<=",
            CompareOp::Gt => ">",
            CompareOp::Gte => ">=",
            CompareOp::Eq => "==",
            CompareOp::Ne => "!=",
            CompareOp::IsNew => "新增",
            CompareOp::Changed => "变化",
            CompareOp::Missing => "缺失",
        }
    }
}

/// The rule applied when a Bot declares no predicates.
///
/// Convention across adapters: any observation that represents a failure of the
/// thing being watched sets a numeric `failed` field to 1.0. Without this
/// default, a Bot with no configured rules would report "ok" while a tool was
/// erroring — the exact silent-success failure mode this system exists to avoid.
fn default_failed_rule() -> Predicate {
    Predicate {
        metric: "failed".to_string(),
        op: CompareOp::Gt,
        value: 0.0,
        severity: Severity::High,
        require_windows: 1,
        title_template: "执行失败".to_string(),
    }
}

/// Judge a set of observations. Pure: no I/O, no clock, no randomness.
///
/// `baseline_lookup` resolves the comparison value for `baseline != "none"`;
/// it returns the aggregate from the baseline window for that subject.
pub fn judge(
    observations: &[Observation],
    judge_spec: &JudgeSpec,
    prior_lookup: &dyn Fn(&str) -> Option<Observation>,
    baseline_lookup: &dyn Fn(&str) -> Option<f64>,
) -> Vec<Finding> {
    judge_with_history(
        observations,
        judge_spec,
        &|current, _| prior_lookup(&current.subject).into_iter().collect(),
        &|current, _, _| baseline_lookup(&current.subject),
        false,
    )
}

fn judge_with_history(
    observations: &[Observation],
    judge_spec: &JudgeSpec,
    history_lookup: &dyn Fn(&Observation, usize) -> Vec<Observation>,
    baseline_lookup: &dyn Fn(&Observation, &Predicate, Option<&Observation>) -> Option<f64>,
    use_history_for_windows: bool,
) -> Vec<Finding> {
    // Group by subject so aggregation windows work per-entity.
    let mut by_subject: Vec<(&str, Vec<&Observation>)> = Vec::new();
    for obs in observations {
        match by_subject.iter_mut().find(|(s, _)| *s == obs.subject.as_str()) {
            Some((_, list)) => list.push(obs),
            None => by_subject.push((obs.subject.as_str(), vec![obs])),
        }
    }

    let predicates: Vec<Predicate> = if judge_spec.predicates.is_empty() {
        vec![default_failed_rule()]
    } else {
        judge_spec.predicates.clone()
    };

    let use_baseline = judge_spec.baseline != "none" && !judge_spec.baseline.trim().is_empty();

    let mut findings = Vec::new();
    for (_subject, group) in by_subject {
        let current = *group.last().expect("group is non-empty");
        let history_len = predicates.iter().map(|p| n_of(p) as usize - 1).max().unwrap_or(0);
        let needs_prior = judge_spec.baseline == "previous_run"
            || predicates.iter().any(|p| matches!(p.op, CompareOp::IsNew | CompareOp::Changed));
        let history = if needs_prior || (use_history_for_windows && history_len > 0) {
            history_lookup(group[0], history_len.max(1))
        } else {
            Vec::new()
        };
        let prior = history.last();

        for pred in &predicates {
            let baseline_value = if use_baseline {
                baseline_lookup(current, pred, prior)
            } else {
                None
            };
            let window = if use_history_for_windows && n_of(pred) > 1 {
                let missing = (n_of(pred) as usize).saturating_sub(group.len());
                history.iter().skip(history.len().saturating_sub(missing))
                    .chain(group.iter().copied()).collect()
            } else {
                group.clone()
            };
            if let Some(mut f) = evaluate(
                pred,
                current,
                prior,
                judge_spec,
                &window,
                baseline_value,
            ) {
                f.summary = describe(current, pred);
                findings.push(f);
            }
        }
    }
    findings
}

fn describe(obs: &Observation, pred: &Predicate) -> String {
    let observed = metric_of(obs, &pred.metric);
    match observed {
        Some(v) => format!(
            "{} {} {}（阈值 {}）",
            pred.metric,
            if v > pred.value { "高于" } else { "低于" },
            v,
            pred.value
        ),
        None => format!("{} 触发 {} {}", pred.metric, pred.op_str(), pred.value),
    }
}

/// Build an escalator when this Bot is actually allowed to escalate.
///
/// Returns `None` when escalation is impossible (no key / disabled), so a run
/// degrades to rule-only instead of erroring.
fn escalator_for(
    db: &Database,
    bot: &BotRecord,
) -> Result<Option<Box<dyn crate::escalation::Escalator>>> {
    let settings = effective_settings_for_bot(&db.get_settings()?, bot);
    let runtime = bot.config.agent_runtime.clone();
    if runtime.is_none() && (!settings.llm_enabled || settings.llm_api_key.trim().is_empty()) {
        return Ok(None);
    }
    Ok(Some(Box::new(crate::escalation::LlmEscalator {
        base_url: settings.llm_base_url.clone(),
        api_key: settings.llm_api_key.clone(),
        model: settings.llm_model.clone(),
        timeout_seconds: settings.llm_timeout_seconds.max(10),
        runtime,
    })))
}

// ============================================================================
// Heartbeat — a Bot that stopped running is itself an incident
// ============================================================================

/// Emit a Health finding for every Bot that has missed its expected cadence.
///
/// Nothing else in the system will notice a dead schedule: the scheduler simply
/// does not fire, and silence is indistinguishable from "nothing to report".
pub fn check_heartbeats(db: &Database, now_iso: &str) -> Result<Vec<Finding>> {
    let now = chrono::DateTime::parse_from_rfc3339(now_iso)?;
    let previous = db.active_heartbeats()?;
    let mut out = Vec::new();

    for bot in db.list_bots()? {
        let spec = bot.effective_spec();
        if !bot.enabled || spec.health.expected_every_seconds == 0 {
            continue;
        }
        let last = bot.last_run_at.as_deref().unwrap_or(&bot.created_at);
        let Ok(last_dt) = chrono::DateTime::parse_from_rfc3339(last) else {
            continue;
        };
        let overdue =
            (now - last_dt).num_seconds() - (spec.health.expected_every_seconds as i64);
        if overdue <= spec.health.grace_seconds as i64 {
            continue;
        }

        let subject = format!("heartbeat:{}", bot.id);
        out.push(Finding {
            id: sha256_hex(&subject)[..32].to_string(),
            bot_id: bot.id.clone(),
            kind: "health".to_string(),
            subject: subject.clone(),
            severity: Severity::High,
            title: "Bot 未按预期运行".to_string(),
            summary: format!(
                "{} {}，已超过期望间隔 {} 秒（宽限 {} 秒）",
                if bot.last_run_at.is_some() { "上次运行" } else { "从未运行，创建于" },
                last, spec.health.expected_every_seconds, spec.health.grace_seconds
            ),
            url: None,
            attributes: json!({
                "expected_every_seconds": spec.health.expected_every_seconds,
                "grace_seconds": spec.health.grace_seconds,
                "last_run_at": last,
            }),
            confidence: 1.0,
            provenance: Provenance::Rule,
            state: "new".to_string(),
            fingerprint: sha256_hex(&format!("{last}|{subject}|{}|{}",
                spec.health.expected_every_seconds, spec.health.grace_seconds)),
            first_seen_at: now_iso.to_string(),
            last_seen_at: now_iso.to_string(),
        });
    }

    let changed: Vec<_> = out.iter().filter(|finding| {
        !previous.iter().any(|old| old.id == finding.id && old.fingerprint == finding.fingerprint)
    }).cloned().collect();
    db.upsert_findings(&changed)?;
    for finding in &changed {
        db.set_finding_state(&finding.id, "new")?;
    }
    for old in previous {
        if !out.iter().any(|finding| finding.id == old.id) {
            db.set_finding_state(&old.id, "resolved")?;
        }
    }
    Ok(out)
}

// ============================================================================
// Stage 3 — NOTIFY
// ============================================================================

/// Route findings to channels, de-duplicating on **content fingerprint**.
///
/// The old implementation de-duplicated on `(day, channel)`, which silently
/// dropped genuinely new information that arrived after the first send of the
/// day. Content-keyed de-duplication fixes that and is the whole reason
/// `finding_deliveries` exists.
pub async fn notify(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    spec: &BotSpec,
    findings: &[Finding],
    opts: &BotRunOptions,
) -> Result<Vec<crate::models::DeliveryResult>> {
    if !opts.deliver || findings.is_empty() {
        return Ok(Vec::new());
    }
    let mut settings = effective_settings_for_bot(&db.get_settings()?, bot);
    let http = build_http_client(&settings)?;
    let now = beijing_now();
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));
    let fallback = [RouteSpec {
        channels: settings.notify_channels.clone(),
        ..RouteSpec::default()
    }];
    let routes = if spec.routes.is_empty() { &fallback[..] } else { &spec.routes };

    let mut by_channel = std::collections::BTreeMap::<String, Vec<&RouteSpec>>::new();
    for route in routes {
        for channel in &route.channels {
            let channel = channel.trim().to_ascii_lowercase();
            if !channel.is_empty() {
                by_channel.entry(channel).or_default().push(route);
            }
        }
    }

    let mut results = Vec::new();
    for (channel, routes) in by_channel {
        let sent_today = !opts.dry_run
            && routes.iter().any(|r| r.dedupe == "day")
            && db.has_sent_delivery(&digest_date, &format!("{}:{channel}", bot.id))?;
        let mut deliverable = Vec::new();
        for finding in findings {
            for route in &routes {
                if finding.severity < route.min_severity {
                    continue;
                }
                let already_sent = match route.dedupe.as_str() {
                    "day" => sent_today,
                    "fingerprint" if !opts.dry_run => {
                        db.finding_delivery_seen(&finding.id, &channel, &finding.fingerprint)?
                    }
                    _ => false,
                };
                if !already_sent {
                    deliverable.push(finding);
                    break;
                }
            }
        }
        if deliverable.is_empty() {
            continue;
        }

        deliverable.sort_by(|a, b| b.severity.cmp(&a.severity));
        let mut md = format!("# {} ({digest_date})\n\n", bot.name);
        for finding in &deliverable {
            md.push_str(&format!("## [{}] {}\n\n{}\n\n", finding.severity, finding.title, finding.summary));
            if let Some(url) = &finding.url {
                md.push_str(&format!("[查看原文]({url})\n\n"));
            }
        }

        settings.notify_channels = vec![channel.clone()];
        let delivered = deliver_markdown(
            &bot.name,
            &digest_date,
            &format!("{} 条新发现", deliverable.len()),
            &md,
            &sha256_hex(&md),
            &settings,
            db,
            &http,
            &paths.reports_dir,
            &bot.id,
            opts.dry_run,
            false,
        )
        .await?;
        if delivered.iter().any(|r| r.status == "sent") {
            let sent_at = format_beijing_sec(beijing_now());
            for finding in deliverable {
                db.record_finding_delivery(&finding.id, &channel, &finding.fingerprint, &sent_at)?;
            }
        }
        results.extend(delivered);
    }

    Ok(results)
}

// ============================================================================
// Event trigger — A's findings fire B
// ============================================================================

/// Bots that should run because `upstream_bot` just produced qualifying findings.
///
/// The link is declared in the *downstream* Bot's spec:
/// `sources[].adapter = "bot-findings"` plus `params.trigger_on_findings = true`.
/// Nothing is pushed from A to B at runtime — A stays unaware, which is what
/// keeps the graph acyclic and replayable.
pub fn downstream_of(db: &Database, upstream_bot: &str, findings: &[Finding]) -> Result<Vec<String>> {
    if findings.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for bot in db.list_bots()? {
        if !bot.enabled || bot.id == upstream_bot {
            continue;
        }
        let spec = bot.effective_spec();
        for s in &spec.sources {
            if s.adapter != "bot-findings" || !s.enabled {
                continue;
            }
            let target = if !s.target.trim().is_empty() {
                s.target.trim().to_string()
            } else {
                s.params
                    .get("from_bot")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            if target != upstream_bot {
                continue;
            }
            if !s
                .params
                .get("trigger_on_findings")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                continue;
            }
            let min_sev = Severity::parse(
                s.params
                    .get("min_severity")
                    .and_then(|v| v.as_str())
                    .unwrap_or("high"),
            );
            if findings.iter().any(|f| f.severity >= min_sev)
                && !out.contains(&bot.id)
            {
                out.push(bot.id.clone());
            }
        }
    }
    Ok(out)
}

// ============================================================================
// Orchestration
// ============================================================================

pub async fn run(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    spec: &BotSpec,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let now = beijing_now();
    let started_at = format_beijing_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| beijing_today_str(now));

    if !spec.is_runnable() {
        anyhow::bail!(
            "Bot '{}' 尚未配置任何启用的数据源，请先在编辑面板中选择 adapter",
            bot.id
        );
    }

    // --- 1. observe
    let (observations, mut source_errors) = observe(db, paths, bot, spec, opts).await?;
    if opts.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
        anyhow::bail!("任务已手动停止");
    }

    // --- 2. judge (pure, with prior lookups supplied from the DB)
    emit_progress(
        &opts.progress,
        &bot.id,
        "judge",
        format!("分析 {} 条观察数据…", observations.len()),
        None,
    );
    let history_lookup = |first: &Observation, limit: usize| {
        db.observations_before(first, limit).unwrap_or_default()
    };
    let baseline_lookup = |current: &Observation, predicate: &Predicate, prior: Option<&Observation>| {
        match spec.judge.baseline.as_str() {
            "same_time_last_week" => db.aggregate_metric(
                &bot.id,
                &current.subject,
                &predicate.metric,
                &format_beijing_sec(now - Duration::days(8)),
                &format_beijing_sec(now - Duration::days(7)),
            ).ok().flatten(),
            "previous_run" => prior.and_then(|obs| metric_of(obs, &predicate.metric)),
            _ => None,
        }
    };
    let mut findings = judge_with_history(
        &observations, &spec.judge, &history_lookup, &baseline_lookup, true,
    );

    let source_count = spec.sources.iter().filter(|source| source.enabled).count();

    // --- 2b. escalation: only the items no rule could decide
    if !opts.dry_run && spec.judge.escalate_below > 0.0 {
        let pending = crate::escalation::undecided(&observations, &findings);
        if !pending.is_empty() {
            if let Some(esc) = escalator_for(db, bot)? {
                match crate::escalation::escalate(
                    db,
                    &bot.id,
                    &pending,
                    esc.as_ref(),
                    &started_at,
                )
                .await
                {
                    Ok(mut extra) => findings.append(&mut extra),
                    Err(e) => {
                        // Escalation failing must not lose the rule findings,
                        // but it must be visible.
                        source_errors.push((
                            "_escalation".to_string(),
                            format!("升级裁决失败: {e}"),
                        ));
                    }
                }
            }
        }
    }

    if !opts.dry_run {
        db.upsert_findings(&findings)?;
    }

    // Check agent delta / next_memory if an agent_text observation ran.
    let agent_obs = observations
        .iter()
        .find(|o| o.kind == "agent_text" && o.payload.get("failed").and_then(|v| v.as_f64()) != Some(1.0));
    let agent_delta = agent_obs
        .and_then(|o| o.payload.get("delta").and_then(|v| v.as_str()))
        .map(str::to_string);
    let agent_next_memory = agent_obs
        .and_then(|o| o.payload.get("next_memory").and_then(|v| v.as_str()))
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty());
    let is_agent_unchanged = agent_delta.as_deref() == Some("unchanged");
    let skip_notify_for_unchanged = is_agent_unchanged && bot.config.quiet_when_unchanged;

    // --- 3. notify
    emit_progress(
        &opts.progress,
        &bot.id,
        "notify",
        if skip_notify_for_unchanged {
            "无新增变化，已静默跳过推送".to_string()
        } else {
            format!("生成结果与投递（{} 条结论）", findings.len())
        },
        None,
    );
    let deliveries = if skip_notify_for_unchanged {
        vec![crate::models::DeliveryResult {
            channel_id: "quiet".to_string(),
            status: "skipped_unchanged".to_string(),
            detail: "无新增变化，已静默".to_string(),
        }]
    } else {
        notify(db, paths, bot, spec, &findings, opts).await?
    };

    // CLI adapters preserve output on failure, so their results can include errors.
    for source in spec.sources.iter().filter(|source| source.enabled) {
        let tracks_execution = source.adapter == "agent"
            || (source.adapter == "cli" && source.params["script_command"].is_string());
        if !tracks_execution {
            continue;
        }
        if let Some(failed) = observations.iter().find(|obs| {
            obs.source_id == source.id && obs.payload["failed"].as_f64() == Some(1.0)
        }) {
            source_errors.push((
                source.id.clone(),
                failed.payload["error"].as_str().unwrap_or("任务执行失败").to_owned(),
            ));
        }
    }
    let all_failed = spec.sources.iter().filter(|source| source.enabled).all(|source| {
        source_errors.iter().any(|(id, _)| id == &source.id)
    });
    let status = if all_failed {
        "failed"
    } else if !source_errors.is_empty() {
        "partial"
    } else {
        "ok"
    };
    let err_msg = (!source_errors.is_empty()).then(|| {
        source_errors.iter().map(|(id, error)| format!("{id}: {error}"))
            .collect::<Vec<_>>().join("; ")
    });

    let finished_at = format_beijing_sec(beijing_now());
    let high_count = findings
        .iter()
        .filter(|f| f.severity >= Severity::High)
        .count();

    let mut md = format!(
        "# {} ({digest_date})\n\n运行 {} 个数据源，产出 {} 条结论（其中高及以上 {} 条）。\n\n",
        bot.name,
        source_count,
        findings.len(),
        high_count
    );
    for f in &findings {
        md.push_str(&format!("- [{}] {} — {}\n", f.severity, f.title, f.summary));
    }
    if let Some(e) = &err_msg {
        md.push_str(&format!("\n> 数据源异常：{e}\n"));
    }

    let output = BotRunOutput {
        kind: "observation".to_string(),
        title: format!("{} ({digest_date})", bot.name),
        summary: if skip_notify_for_unchanged {
            "无新增变化（已静默）".to_string()
        } else {
            format!("{} 条观察 · {} 条结论", observations.len(), findings.len())
        },
        item_count: findings.len(),
        markdown: md,
        payload: json!({
            "observation_count": observations.len(),
            "observations": observations,
            "findings": findings,
            "delta": agent_delta,
            "source_errors": source_errors.iter().map(|(s,e)| json!({"source": s, "error": e})).collect::<Vec<_>>(),
        }),
    };

    let run_id = if !opts.dry_run {
        db.update_bot_last_run(
            &bot.id,
            &finished_at,
            status,
            high_count,
            findings.len().saturating_sub(high_count),
            err_msg.as_deref(),
        )?;
        db.save_bot_run(
            &bot.id,
            opts.schedule_id.as_deref(),
            &opts.trigger_type,
            &started_at,
            &finished_at,
            status,
            &digest_date,
            &started_at,
            &finished_at,
            high_count,
            findings.len().saturating_sub(high_count),
            all_failed,
            &output,
            &deliveries,
            err_msg.as_deref(),
        )?
    } else {
        0
    };

    if !opts.dry_run {
        if bot.config.memory_enabled && status == "ok" {
            if let Some(mem_md) = agent_next_memory.as_deref() {
                let delta_val = agent_delta.as_deref().unwrap_or("changed");
                let _ = db.upsert_bot_memory(
                    &bot.id,
                    mem_md,
                    "{}",
                    delta_val,
                    Some(run_id),
                    &finished_at,
                );
                crate::memory::write_memory_file(&paths.data_dir, &bot.id, mem_md);
            }
        }
        let _ = db.prune_observations(&format_beijing_sec(now - Duration::days(8)));
        let _ = db.promote_ready_escalations(3, 7, &finished_at);
    }

    Ok(BotRunRecord {
        id: run_id,
        bot_id: bot.id.clone(),
        schedule_id: opts.schedule_id.clone(),
        trigger_type: opts.trigger_type.clone(),
        started_at: started_at.clone(),
        finished_at,
        status: status.to_string(),
        digest_date,
        window_start: started_at,
        window_end: format_beijing_sec(beijing_now()),
        focus_count: high_count,
        secondary_count: findings.len().saturating_sub(high_count),
        all_sources_failed: all_failed,
        output,
        digest: None,
        deliveries,
        error: err_msg,
        parent_run_id: None,
        parent_bot_id: None,
        root_run_id: None,
        chain_depth: 0,
    })
}
