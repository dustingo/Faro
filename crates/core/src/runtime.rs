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
use crate::config::{format_local_sec, local_now, local_today_str, RuntimePaths};
use crate::db::Database;
use crate::models::{
    BotRecord, BotRunOutput, BotRunRecord, BotSpec, CompareOp, Finding, JudgeSpec, Observation,
    Predicate, Provenance, RouteSpec, Severity,
};
use crate::notifiers::{deliver_notification, severity_badge, NotificationItem, NotificationMessage};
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
    let now = local_now();
    let observed_at = format_local_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| local_today_str(now));
    let run_dir = paths.data_dir.join("runs").join(&bot.id).join(&digest_date);
    std::fs::create_dir_all(&run_dir)?;

    let ctx = AdapterCtx {
        execution: &bot.config.execution,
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
                errors.push((source.id.clone(), format!("退避中，下次尝试 {}", next)));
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

        match crate::execution::fetch(adapter.as_ref(), &ctx, source, opts.dry_run).await {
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
                let saved = db.save_observations(
                    &bot.id,
                    &source.id,
                    &source.adapter,
                    &raws,
                    &observed_at,
                )?;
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
                errors.push((source.id.clone(), format!("{e}（退避 {}s）", delay)));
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

/// Evaluate one predicate for one subject.
///
/// `prior` is the previous observation of the same subject, used by the
/// structural operators (`is_new`, `changed`).
fn evaluate(
    pred: &Predicate,
    current: &Observation,
    prior: Option<&Observation>,
    siblings: &[&Observation],
) -> Option<Finding> {
    let triggered = match pred.op {
        CompareOp::IsNew => prior.is_none(),
        CompareOp::Changed => prior
            .map(|p| p.fingerprint != current.fingerprint)
            .unwrap_or(false),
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
                tail.iter().all(|v| pred.op.apply(*v, pred.value))
            } else {
                let actual = *values.last()?;
                pred.op.apply(actual, pred.value)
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
pub fn judge(
    observations: &[Observation],
    judge_spec: &JudgeSpec,
    prior_lookup: &dyn Fn(&str) -> Option<Observation>,
) -> Vec<Finding> {
    judge_with_history(
        observations,
        judge_spec,
        &|current, _| prior_lookup(&current.subject).into_iter().collect(),
        false,
    )
}

fn judge_with_history(
    observations: &[Observation],
    judge_spec: &JudgeSpec,
    history_lookup: &dyn Fn(&Observation, usize) -> Vec<Observation>,
    use_history_for_windows: bool,
) -> Vec<Finding> {
    // Group by subject so window checks work per-entity.
    let mut by_subject: Vec<(&str, Vec<&Observation>)> = Vec::new();
    for obs in observations {
        match by_subject
            .iter_mut()
            .find(|(s, _)| *s == obs.subject.as_str())
        {
            Some((_, list)) => list.push(obs),
            None => by_subject.push((obs.subject.as_str(), vec![obs])),
        }
    }

    let predicates: Vec<Predicate> = if judge_spec.predicates.is_empty() {
        vec![default_failed_rule()]
    } else {
        judge_spec.predicates.clone()
    };

    let mut findings = Vec::new();
    for (_subject, group) in by_subject {
        let current = *group.last().expect("group is non-empty");
        let history_len = predicates
            .iter()
            .map(|p| n_of(p) as usize - 1)
            .max()
            .unwrap_or(0);
        let needs_prior = predicates
            .iter()
            .any(|p| matches!(p.op, CompareOp::IsNew | CompareOp::Changed));
        let history = if needs_prior || (use_history_for_windows && history_len > 0) {
            history_lookup(group[0], history_len.max(1))
        } else {
            Vec::new()
        };
        let prior = history.last();

        for pred in &predicates {
            let window = if use_history_for_windows && n_of(pred) > 1 {
                let missing = (n_of(pred) as usize).saturating_sub(group.len());
                history
                    .iter()
                    .skip(history.len().saturating_sub(missing))
                    .chain(group.iter().copied())
                    .collect()
            } else {
                group.clone()
            };
            if let Some(mut f) = evaluate(pred, current, prior, &window) {
                f.summary = describe(current, pred);
                findings.push(f);
            }
        }
    }
    findings
}

fn format_metric_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{:.0}", v)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn format_condition(pred: &Predicate, observed: Option<f64>) -> String {
    match observed {
        Some(v) => format!(
            "{} = {}（触发条件 {} {}）",
            pred.metric,
            format_metric_num(v),
            pred.op_str(),
            format_metric_num(pred.value)
        ),
        None if matches!(
            pred.op,
            CompareOp::IsNew | CompareOp::Changed | CompareOp::Missing
        ) =>
        {
            format!("{} 触发 {}", pred.metric, pred.op_str())
        }
        None => format!(
            "{} 触发 {} {}",
            pred.metric,
            pred.op_str(),
            format_metric_num(pred.value)
        ),
    }
}

fn clip_text(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let mut split_idx = None;
    for (count, (idx, _)) in trimmed.char_indices().enumerate() {
        if count == max_chars {
            split_idx = Some(idx);
            break;
        }
    }
    match split_idx {
        Some(idx) => format!("{}…", trimmed[..idx].trim_end()),
        None => trimmed.to_string(),
    }
}

fn clip_tail(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if max_chars == 0 {
        return String::new();
    }
    let total = trimmed.chars().count();
    if total <= max_chars {
        return trimmed.to_string();
    }
    let skip = total - max_chars;
    let byte_idx = trimmed
        .char_indices()
        .nth(skip)
        .map(|(idx, _)| idx)
        .unwrap_or(0);
    format!("…{}", trimmed[byte_idx..].trim_start())
}

fn clean_cli_stdout(stdout: &str) -> String {
    stdout
        .lines()
        .map(str::trim_end)
        .filter(|l| {
            let t = l.trim_start();
            !t.is_empty() && !t.starts_with("FARO_METRIC ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_bare_shell_name(name: &str) -> bool {
    std::path::Path::new(name.trim())
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|b| matches!(b.as_str(), "sh" | "bash" | "zsh" | "dash" | "ksh"))
}

fn is_internal_subject(s: &str) -> bool {
    let trimmed = s.trim();
    trimmed.is_empty()
        || trimmed == "cli"
        || trimmed == "agent_report"
        || trimmed.starts_with("cli#")
        || trimmed.starts_with("step_")
}

fn display_cli_label(p: &serde_json::Value, subject: &str) -> Option<(bool, String)> {
    if let Some(label) = str_field(p, "script_label") {
        return Some((true, label.to_string()));
    }
    if let Some(name) = str_field(p, "tool_name") {
        if is_bare_shell_name(name) {
            return None;
        }
        if name.contains('/') || name.contains('\\') {
            if let Some(base) = std::path::Path::new(name)
                .file_name()
                .map(|s| s.to_string_lossy().trim().to_string())
                .filter(|s| !s.is_empty())
            {
                return Some((true, base));
            }
        }
        return Some((false, name.to_string()));
    }
    if !is_internal_subject(subject) {
        return Some((false, subject.trim().to_string()));
    }
    None
}

fn format_duration_ms(ms: i64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        format!("{}m {}s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

fn str_field<'a>(payload: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn describe(obs: &Observation, pred: &Predicate) -> String {
    let observed = metric_of(obs, &pred.metric);
    let cond = format_condition(pred, observed);
    let p = &obs.payload;

    match obs.kind.as_str() {
        "http_probe" => {
            let mut parts = Vec::new();
            let target_label = str_field(p, "name").filter(|n| *n != obs.subject.trim());
            if let Some(name) = target_label {
                parts.push(format!("目标：{name}"));
            } else if !obs.subject.trim().is_empty() {
                parts.push(format!("目标：{}", obs.subject.trim()));
            }
            if let Some(code) = p.get("status_code").and_then(|v| v.as_u64()) {
                parts.push(format!("状态码 {code}"));
            }
            if let Some(ms) = p.get("latency_ms").and_then(|v| v.as_i64()) {
                parts.push(format!("耗时 {ms}ms"));
            }
            let err = str_field(p, "error");
            if let Some(err_msg) = err {
                parts.push(format!("原因：{}", clip_text(err_msg, 240)));
            }
            if pred.metric != "failed" || err.is_none() {
                parts.push(cond);
            }
            parts.join(" · ")
        }
        "cli" => {
            let mut parts = Vec::new();
            if let Some((is_script, label)) = display_cli_label(p, &obs.subject) {
                parts.push(if is_script {
                    format!("脚本：{label}")
                } else {
                    format!("工具：{label}")
                });
            }
            let exit_code = p.get("exit_code").and_then(|v| v.as_i64());
            if let Some(code) = exit_code {
                parts.push(format!("退出码 {code}"));
            }
            if let Some(ms) = p.get("duration_ms").and_then(|v| v.as_i64()) {
                parts.push(format!("耗时 {}", format_duration_ms(ms)));
            }
            let is_failed = pred.metric == "failed" || p["failed"].as_f64() == Some(1.0);
            if is_failed {
                let raw_err = str_field(p, "error");
                let redundant_exit_err = raw_err
                    .zip(exit_code)
                    .is_some_and(|(e, code)| e == format!("退出码 {code}"));
                if let Some(err) = raw_err.filter(|_| !redundant_exit_err) {
                    parts.push(format!("原因：{}", clip_text(err, 240)));
                }
                let stderr = str_field(p, "stderr");
                let stdout_clean = str_field(p, "stdout")
                    .map(clean_cli_stdout)
                    .filter(|s| !s.is_empty());
                if stderr.is_none()
                    && stdout_clean.is_none()
                    && (raw_err.is_none() || redundant_exit_err)
                    && exit_code.is_none()
                {
                    parts.push(cond);
                }
                let mut out = parts.join(" · ");
                match (stderr, stdout_clean) {
                    (Some(se), Some(so)) => {
                        out.push_str(&format!(
                            "\n\n**错误输出**：\n```text\n{}\n```\n\n**标准输出（末尾）**：\n```text\n{}\n```",
                            clip_tail(se, 800),
                            clip_tail(&so, 500)
                        ));
                    }
                    (Some(se), None) => {
                        out.push_str(&format!(
                            "\n\n**错误输出**：\n```text\n{}\n```",
                            clip_tail(se, 1000)
                        ));
                    }
                    (None, Some(so)) => {
                        out.push_str(&format!(
                            "\n\n**标准输出（末尾）**：\n```text\n{}\n```",
                            clip_tail(&so, 1000)
                        ));
                    }
                    (None, None) => {}
                }
                out
            } else {
                parts.push(cond);
                if let Some(stdout) = str_field(p, "stdout") {
                    let preview_lines: Vec<&str> = stdout
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty() && !l.starts_with("FARO_METRIC "))
                        .take(3)
                        .collect();
                    if !preview_lines.is_empty() {
                        parts.push(format!("输出：{}", clip_text(&preview_lines.join(" | "), 240)));
                    }
                }
                parts.join(" · ")
            }
        }
        "agent_text" => {
            if let Some(err) = str_field(p, "error") {
                format!("Agent 执行异常：{}", clip_text(err, 500))
            } else if let Some(text) = str_field(p, "text") {
                clip_text(text, 4000)
            } else {
                cond
            }
        }
        "upstream_finding" => {
            let from_bot = str_field(p, "from_bot").unwrap_or("上游 Bot");
            let up_title = str_field(p, "title").unwrap_or("");
            let up_summary = str_field(p, "summary").unwrap_or("");
            let mut head = if up_title.is_empty() {
                format!("上游「{from_bot}」")
            } else {
                format!("上游「{from_bot}」：{up_title}")
            };
            if !up_summary.is_empty() {
                head.push_str(&format!(" — {}", clip_text(up_summary, 400)));
            }
            if pred.metric != "failed" {
                format!("{head}（{cond}）")
            } else {
                head
            }
        }
        _ => {
            let mut parts = Vec::new();
            if !obs.subject.trim().is_empty() {
                parts.push(format!("对象：{}", obs.subject.trim()));
            }
            parts.push(cond);
            if let Some(extra) = str_field(p, "error")
                .or_else(|| str_field(p, "summary"))
                .or_else(|| str_field(p, "content"))
            {
                parts.push(clip_text(extra, 240));
            }
            parts.join(" · ")
        }
    }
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
fn build_normal_report_items(observations: &[Observation]) -> (String, Vec<NotificationItem>) {
    let mut items = Vec::with_capacity(observations.len());
    for obs in observations {
        let p = &obs.payload;
        let item = match obs.kind.as_str() {
            "agent_text" => NotificationItem {
                severity: Severity::Info,
                title: "AI 分析报告".to_string(),
                subject: String::new(),
                summary: str_field(p, "text")
                    .map(|t| clip_text(t, 4000))
                    .unwrap_or_else(|| "分析完成".to_string()),
                url: None,
                observed_at: Some(obs.observed_at.clone()),
            },
            "cli" => {
                let title = display_cli_label(p, &obs.subject)
                    .map(|(_, label)| label)
                    .unwrap_or_else(|| "执行结果".to_string());
                let mut meta = vec!["状态：正常".to_string()];
                if let Some(ms) = p.get("duration_ms").and_then(|v| v.as_i64()) {
                    meta.push(format!("耗时 {}", format_duration_ms(ms)));
                }
                if let Some(keys) = p.get("custom_metrics").and_then(|v| v.as_array()) {
                    let metric_parts: Vec<String> = keys
                        .iter()
                        .filter_map(|k| k.as_str())
                        .filter_map(|k| {
                            p.get(k)
                                .and_then(|v| v.as_f64())
                                .map(|val| format!("{k} = {}", format_metric_num(val)))
                        })
                        .collect();
                    if !metric_parts.is_empty() {
                        meta.push(format!("指标：{}", metric_parts.join("，")));
                    }
                }
                let mut summary = meta.join(" · ");
                if let Some(stdout) = str_field(p, "stdout") {
                    let body_lines: Vec<&str> = stdout
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty() && !l.starts_with("FARO_METRIC "))
                        .collect();
                    if !body_lines.is_empty() {
                        summary.push('\n');
                        summary.push_str(&clip_text(&body_lines.join("\n"), 1200));
                    }
                }
                NotificationItem {
                    severity: Severity::Info,
                    title,
                    subject: String::new(),
                    summary,
                    url: None,
                    observed_at: Some(obs.observed_at.clone()),
                }
            }
            "http_probe" => {
                let title = str_field(p, "name")
                    .unwrap_or_else(|| obs.subject.trim())
                    .to_string();
                let mut parts = vec!["状态正常".to_string()];
                if let Some(code) = p.get("status_code").and_then(|v| v.as_u64()) {
                    parts.push(format!("HTTP {code}"));
                }
                if let Some(ms) = p.get("latency_ms").and_then(|v| v.as_i64()) {
                    parts.push(format!("耗时 {ms}ms"));
                }
                NotificationItem {
                    severity: Severity::Info,
                    title,
                    subject: obs.subject.clone(),
                    summary: parts.join(" · "),
                    url: str_field(p, "url").map(str::to_string),
                    observed_at: Some(obs.observed_at.clone()),
                }
            }
            "upstream_finding" => {
                let from_bot = str_field(p, "from_bot").unwrap_or("上游 Bot");
                let up_title = str_field(p, "title").unwrap_or("上游结论");
                let up_summary = str_field(p, "summary").unwrap_or("已完成");
                NotificationItem {
                    severity: Severity::Info,
                    title: up_title.to_string(),
                    subject: String::new(),
                    summary: format!("上游「{from_bot}」：{}", clip_text(up_summary, 400)),
                    url: str_field(p, "url").map(str::to_string),
                    observed_at: Some(obs.observed_at.clone()),
                }
            }
            _ => {
                let title = if obs.subject.trim().is_empty() {
                    "巡检结果".to_string()
                } else {
                    obs.subject.trim().to_string()
                };
                let summary = str_field(p, "summary")
                    .or_else(|| str_field(p, "content"))
                    .map(|s| clip_text(s, 600))
                    .unwrap_or_else(|| "检查通过（无异常）".to_string());
                NotificationItem {
                    severity: Severity::Info,
                    title,
                    subject: String::new(),
                    summary,
                    url: str_field(p, "url").map(str::to_string),
                    observed_at: Some(obs.observed_at.clone()),
                }
            }
        };
        items.push(item);
    }

    let summary_line = if observations.len() == 1 && observations[0].kind == "agent_text" {
        if observations[0]
            .payload
            .get("delta")
            .and_then(|v| v.as_str())
            == Some("changed")
        {
            "分析完成 · 内容有更新".to_string()
        } else {
            "分析完成（无异常告警）".to_string()
        }
    } else {
        format!("运行正常 · 共完成 {} 项检查（无告警）", observations.len())
    };
    (summary_line, items)
}

pub async fn notify(
    db: &Database,
    paths: &RuntimePaths,
    bot: &BotRecord,
    spec: &BotSpec,
    observations: &[Observation],
    findings: &[Finding],
    opts: &BotRunOptions,
) -> Result<Vec<crate::models::DeliveryResult>> {
    if !opts.deliver {
        return Ok(Vec::new());
    }
    let mut settings = effective_settings_for_bot(&db.get_settings()?, bot);
    let fallback = [RouteSpec {
        channels: settings.notify_channels.clone(),
        ..RouteSpec::default()
    }];
    let routes = if spec.routes.is_empty() {
        &fallback[..]
    } else {
        &spec.routes
    };
    let has_always_route = routes.iter().any(RouteSpec::is_always);
    if findings.is_empty() && (!has_always_route || observations.is_empty()) {
        return Ok(Vec::new());
    }
    let http = build_http_client(&settings)?;
    let now = local_now();
    let digest_date = opts.date.clone().unwrap_or_else(|| local_today_str(now));

    let mut by_channel = std::collections::BTreeMap::<String, Vec<&RouteSpec>>::new();
    for route in routes {
        for raw_ch in &route.channels {
            let trimmed = raw_ch.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            let channel = match lower.as_str() {
                "file" | "feishu" | "dingtalk" | "wecom" | "generic" | "tuitui" => lower,
                _ => trimmed.to_string(),
            };
            by_channel.entry(channel).or_default().push(route);
        }
    }

    let mut results = Vec::new();
    for (channel, routes) in by_channel {
        let is_always = routes.iter().any(|r| r.is_always());
        let sent_today = !opts.dry_run
            && routes.iter().any(|r| r.dedupe == "day")
            && db.has_sent_delivery(&digest_date, &format!("{}:{channel}", bot.id))?;

        if is_always {
            if sent_today {
                continue;
            }
            let sent_at = format_local_sec(local_now());
            if !findings.is_empty() {
                let mut deliverable: Vec<&Finding> = findings.iter().collect();
                deliverable.sort_by_key(|finding| std::cmp::Reverse(finding.severity));
                let msg = NotificationMessage::from_findings(
                    &bot.id,
                    &bot.name,
                    &digest_date,
                    &sent_at,
                    &deliverable,
                );
                settings.notify_channels = vec![channel.clone()];
                let delivered = deliver_notification(
                    &msg,
                    &sha256_hex(&msg.markdown),
                    &settings,
                    db,
                    &http,
                    &paths.reports_dir,
                    opts.dry_run,
                    false,
                )
                .await?;
                if delivered.iter().any(|r| r.status == "sent") {
                    let recorded_at = format_local_sec(local_now());
                    for finding in deliverable {
                        db.record_finding_delivery(
                            &finding.id,
                            &channel,
                            &finding.fingerprint,
                            &recorded_at,
                        )?;
                    }
                }
                results.extend(delivered);
            } else if !observations.is_empty() {
                let (summary_line, items) = build_normal_report_items(observations);
                let msg = NotificationMessage::from_run_report(
                    &bot.id,
                    &bot.name,
                    &digest_date,
                    &sent_at,
                    &summary_line,
                    items,
                );
                settings.notify_channels = vec![channel.clone()];
                let delivered = deliver_notification(
                    &msg,
                    &sha256_hex(&msg.markdown),
                    &settings,
                    db,
                    &http,
                    &paths.reports_dir,
                    opts.dry_run,
                    false,
                )
                .await?;
                results.extend(delivered);
            }
            continue;
        }

        let mut deliverable = Vec::new();
        let mut skipped_cooldown_minutes: Option<u32> = None;
        for finding in findings {
            for route in &routes {
                if finding.severity < route.min_severity {
                    continue;
                }
                let already_sent = if route.dedupe == "day" {
                    sent_today
                } else if route.cooldown_minutes > 0 && !opts.dry_run {
                    match db.latest_finding_delivery_at(&finding.id, &channel)? {
                        Some(last_sent)
                            if is_in_cooldown(last_sent, now, route.cooldown_minutes) =>
                        {
                            skipped_cooldown_minutes = Some(
                                skipped_cooldown_minutes
                                    .map_or(route.cooldown_minutes, |prev| {
                                        prev.max(route.cooldown_minutes)
                                    }),
                            );
                            true
                        }
                        _ => false,
                    }
                } else if route.dedupe == "fingerprint" && !opts.dry_run {
                    db.finding_delivery_seen(&finding.id, &channel, &finding.fingerprint)?
                } else {
                    false
                };
                if !already_sent {
                    deliverable.push(finding);
                    break;
                }
            }
        }
        if deliverable.is_empty() {
            if let Some(mins) = skipped_cooldown_minutes {
                results.push(crate::models::DeliveryResult {
                    channel_id: channel.clone(),
                    status: "skipped_cooldown".to_string(),
                    detail: format!("同规则冷却中（{mins} 分钟内已推送）"),
                });
            }
            continue;
        }

        deliverable.sort_by_key(|finding| std::cmp::Reverse(finding.severity));
        let sent_at = format_local_sec(local_now());
        let msg = NotificationMessage::from_findings(
            &bot.id,
            &bot.name,
            &digest_date,
            &sent_at,
            &deliverable,
        );

        settings.notify_channels = vec![channel.clone()];
        let delivered = deliver_notification(
            &msg,
            &sha256_hex(&msg.markdown),
            &settings,
            db,
            &http,
            &paths.reports_dir,
            opts.dry_run,
            false,
        )
        .await?;
        if delivered.iter().any(|r| r.status == "sent") {
            let sent_at = format_local_sec(local_now());
            for finding in deliverable {
                db.record_finding_delivery(&finding.id, &channel, &finding.fingerprint, &sent_at)?;
            }
        }
        results.extend(delivered);
    }

    Ok(results)
}

fn is_in_cooldown(
    last_sent: chrono::DateTime<chrono::FixedOffset>,
    now: chrono::DateTime<chrono::FixedOffset>,
    cooldown_minutes: u32,
) -> bool {
    cooldown_minutes > 0
        && now.signed_duration_since(last_sent) < Duration::minutes(cooldown_minutes as i64)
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
pub fn downstream_of(
    db: &Database,
    upstream_bot: &str,
    findings: &[Finding],
) -> Result<Vec<String>> {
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
            if findings.iter().any(|f| f.severity >= min_sev) && !out.contains(&bot.id) {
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
    let now = local_now();
    let started_at = format_local_sec(now);
    let digest_date = opts.date.clone().unwrap_or_else(|| local_today_str(now));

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
    let findings = judge_with_history(&observations, &spec.judge, &history_lookup, true);

    let source_count = spec.sources.iter().filter(|source| source.enabled).count();

    if !opts.dry_run {
        db.upsert_findings(&findings)?;
    }

    // Check agent delta / next_memory if an agent_text observation ran.
    let agent_obs = observations.iter().find(|o| {
        o.kind == "agent_text" && o.payload.get("failed").and_then(|v| v.as_f64()) != Some(1.0)
    });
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
        } else if findings.is_empty() && spec.routes.iter().any(RouteSpec::is_always) {
            "生成巡检报告与投递".to_string()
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
        notify(db, paths, bot, spec, &observations, &findings, opts).await?
    };

    // CLI adapters preserve output on failure, so their results can include errors.
    for source in spec.sources.iter().filter(|source| source.enabled) {
        let tracks_execution = source.adapter == "agent"
            || (source.adapter == "cli" && source.params["script_command"].is_string());
        if !tracks_execution {
            continue;
        }
        if let Some(failed) = observations
            .iter()
            .find(|obs| obs.source_id == source.id && obs.payload["failed"].as_f64() == Some(1.0))
        {
            source_errors.push((
                source.id.clone(),
                failed.payload["error"]
                    .as_str()
                    .unwrap_or("任务执行失败")
                    .to_owned(),
            ));
        }
    }
    let all_failed = spec
        .sources
        .iter()
        .filter(|source| source.enabled)
        .all(|source| source_errors.iter().any(|(id, _)| id == &source.id));
    let exported = if !opts.dry_run && !bot.config.execution.output_dir.is_empty() {
        match bot.config.execution.export(&observations, &source_errors) {
            Ok(path) => Some(path.display().to_string()),
            Err(e) => {
                source_errors.push(("输出目录".into(), e.to_string()));
                None
            }
        }
    } else {
        None
    };
    let status = if all_failed {
        "failed"
    } else if !source_errors.is_empty() {
        "partial"
    } else {
        "ok"
    };
    let err_msg = (!source_errors.is_empty()).then(|| {
        source_errors
            .iter()
            .map(|(id, error)| format!("{id}: {error}"))
            .collect::<Vec<_>>()
            .join("; ")
    });

    let finished_at = format_local_sec(local_now());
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
        let badge = severity_badge(f.severity);
        let summary = f.summary.trim();
        if summary.contains('\n') {
            md.push_str(&format!("- {badge} **{}**\n\n  {}\n", f.title, summary.replace('\n', "\n  ")));
        } else {
            md.push_str(&format!("- {badge} **{}** — {}\n", f.title, summary));
        }
        if let Some(url) = &f.url {
            md.push_str(&format!("  [查看原文]({url})\n"));
        }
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
            "exported": exported,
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
        let _ = db.prune_observations(&format_local_sec(now - Duration::days(8)));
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
        window_end: format_local_sec(local_now()),
        focus_count: high_count,
        secondary_count: findings.len().saturating_sub(high_count),
        all_sources_failed: all_failed,
        output,
        deliveries,
        error: err_msg,
        parent_run_id: None,
        parent_bot_id: None,
        root_run_id: None,
        chain_depth: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(kind: &str, subject: &str, payload: serde_json::Value) -> Observation {
        Observation {
            id: 1,
            bot_id: "bot_1".to_string(),
            source_id: "src_1".to_string(),
            adapter: kind.to_string(),
            observed_at: "2026-12-16T11:20:00+08:00".to_string(),
            fingerprint: "fp".to_string(),
            subject: subject.to_string(),
            kind: kind.to_string(),
            payload,
        }
    }

    #[test]
    fn describe_enriches_context_across_adapter_kinds() {
        let http_obs = obs(
            "http_probe",
            "https://api.example.com/health",
            json!({
                "name": "核心 API",
                "status_code": 503,
                "latency_ms": 182,
                "failed": 1.0,
                "error": "HTTP 503，预期 200"
            }),
        );
        let failed_pred = Predicate {
            metric: "failed".to_string(),
            op: CompareOp::Gt,
            value: 0.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "接口不可用".to_string(),
        };
        let http_desc = describe(&http_obs, &failed_pred);
        assert!(http_desc.contains("核心 API"));
        assert!(http_desc.contains("状态码 503"));
        assert!(http_desc.contains("HTTP 503，预期 200"));

        let eq_pred = Predicate {
            metric: "status_code".to_string(),
            op: CompareOp::Eq,
            value: 503.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: String::new(),
        };
        let eq_desc = describe(&http_obs, &eq_pred);
        assert!(eq_desc.contains("status_code = 503（触发条件 == 503）"));
        assert!(!eq_desc.contains("低于"));

        let cli_obs = obs(
            "cli",
            "check#0",
            json!({
                "tool_name": "disk-check",
                "exit_code": 0,
                "duration_ms": 42,
                "failed": 0.0,
                "disk_pct": 91.5,
                "stdout": "FARO_METRIC disk_pct=91.5\n/dev/sda1 91.5% used"
            }),
        );
        let cli_pred = Predicate {
            metric: "disk_pct".to_string(),
            op: CompareOp::Gt,
            value: 80.0,
            severity: Severity::Medium,
            require_windows: 1,
            title_template: "磁盘使用率过高".to_string(),
        };
        let cli_desc = describe(&cli_obs, &cli_pred);
        assert!(cli_desc.contains("disk-check"));
        assert!(cli_desc.contains("disk_pct = 91.5（触发条件 > 80）"));
        assert!(cli_desc.contains("/dev/sda1 91.5% used"));

        let agent_ok = obs(
            "agent_text",
            "agent_report",
            json!({
                "text": "## 竞品发布动态\n\n新增 2 项 API 能力。",
                "failed": 0.0
            }),
        );
        let changed_pred = Predicate {
            metric: "text".to_string(),
            op: CompareOp::Changed,
            value: 0.0,
            severity: Severity::Info,
            require_windows: 1,
            title_template: "竞品动态更新".to_string(),
        };
        assert!(describe(&agent_ok, &changed_pred).contains("竞品发布动态"));

        let agent_err = obs(
            "agent_text",
            "agent_report",
            json!({
                "text": "",
                "error": "CLI 退出码 1",
                "failed": 1.0
            }),
        );
        assert!(describe(&agent_err, &failed_pred).contains("Agent 执行异常：CLI 退出码 1"));

        let upstream = obs(
            "upstream_finding",
            "upstream_bot::svc",
            json!({
                "from_bot": "基础巡检",
                "title": "节点宕机",
                "summary": "连续 3 次探测超时",
                "severity_rank": 3.0,
                "failed": 0.0
            }),
        );
        let up_pred = Predicate {
            metric: "severity_rank".to_string(),
            op: CompareOp::Gte,
            value: 3.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "上游高危联动".to_string(),
        };
        let up_desc = describe(&upstream, &up_pred);
        assert!(up_desc.contains("上游「基础巡检」：节点宕机 — 连续 3 次探测超时"));
    }

    #[test]
    fn describe_cli_failure_includes_stderr_and_stdout_instead_of_repeating_exit_code() {
        let failed_pred = Predicate {
            metric: "failed".to_string(),
            op: CompareOp::Gt,
            value: 0.0,
            severity: Severity::High,
            require_windows: 1,
            title_template: "执行失败".to_string(),
        };

        let with_stderr = obs(
            "cli",
            "cli#0",
            json!({
                "tool_name": "/bin/sh",
                "exit_code": 1,
                "duration_ms": 44,
                "failed": 1.0,
                "error": "退出码 1",
                "stderr": "检测到 15 个未提交变更，已中止推送：\n M README.md"
            }),
        );
        let desc_se = describe(&with_stderr, &failed_pred);
        assert!(desc_se.contains("检测到 15 个未提交变更"));
        assert!(desc_se.contains("M README.md"));
        assert!(!desc_se.contains("原因：退出码 1"));
        assert!(!desc_se.contains("工具：/bin/sh"));

        let with_script_label = obs(
            "cli",
            "cli#0",
            json!({
                "tool_name": "/bin/sh",
                "script_label": "backup.sh",
                "exit_code": 2,
                "duration_ms": 1500,
                "failed": 1.0,
                "error": "退出码 2",
                "stderr": "permission denied"
            }),
        );
        let desc_script = describe(&with_script_label, &failed_pred);
        assert!(desc_script.contains("脚本：backup.sh"));
        assert!(desc_script.contains("耗时 1.5s"));
        assert!(desc_script.contains("permission denied"));

        let with_stdout = obs(
            "cli",
            "cli#0",
            json!({
                "tool_name": "/bin/sh",
                "exit_code": 101,
                "duration_ms": 5000,
                "failed": 1.0,
                "error": "退出码 101",
                "stdout": "running 1 test\ntest foo ... FAILED\n",
                "stderr": ""
            }),
        );
        let desc_so = describe(&with_stdout, &failed_pred);
        assert!(desc_so.contains("test foo ... FAILED"));
        assert!(!desc_so.contains("原因：退出码 101"));

        let timed_out = obs(
            "cli",
            "cli#0",
            json!({
                "tool_name": "/bin/sh",
                "exit_code": null,
                "duration_ms": 600000,
                "failed": 1.0,
                "error": "执行超过 600 秒被终止",
                "stderr": ""
            }),
        );
        let desc_to = describe(&timed_out, &failed_pred);
        assert!(desc_to.contains("原因：执行超过 600 秒被终止"));
    }
}
