use crate::collectors::collect_source;
use crate::collectors::external::{load_records_from_file, parse_external_records};
use crate::config::{
    beijing_now, format_beijing_sec, resolve_window, AppSettings, RuntimePaths, DEFAULT_SOURCES_JSON,
};
use crate::db::Database;
use crate::digest::build_digest_titled;
use crate::http::HttpClient;
use crate::models::{
    BotRunRecord, DailyDigest, DeliveryResult, DigestEntry, RawVulnItem, SourceConfig,
    SourceRecord, SourceRunStat, Vulnerability,
};
use crate::normalize::{
    canonical_identity, compute_content_hash, is_backfill_item, is_focus_vulnerability,
    is_high_risk, normalize_severity, normalize_url, parse_beijing_date_with_precision,
};
use crate::notifiers::deliver_digest;
use crate::summarizer::openai::summarize_with_slot_with_prompt;
use anyhow::Result;
use chrono::{DateTime, Duration, FixedOffset};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use tokio::task::JoinSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunOptions {
    pub date: Option<String>,
    pub lookback_hours: Option<i64>,
    pub all_high: Option<bool>,
    pub include_backfill: bool,
    pub dry_run: bool,
    pub deliver: bool,
    pub channels: Option<Vec<String>>,
    pub source_filter: Option<Vec<String>>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            date: None,
            lookback_hours: None,
            all_high: None,
            include_backfill: false,
            dry_run: false,
            deliver: true,
            channels: None,
            source_filter: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineRunResult {
    pub digest: DailyDigest,
    pub deliveries: Vec<DeliveryResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunProgressEvent {
    pub bot_id: String,
    pub phase: String,
    pub message: String,
    pub detail: Option<String>,
    pub ts: String,
}

#[derive(Clone)]
pub struct ProgressCallback(Arc<dyn Fn(RunProgressEvent) + Send + Sync>);

impl std::fmt::Debug for ProgressCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProgressCallback(..)")
    }
}

impl ProgressCallback {
    pub fn new(f: impl Fn(RunProgressEvent) + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn emit(&self, ev: RunProgressEvent) {
        (self.0)(ev);
    }
}

pub fn emit_progress(
    cb: &Option<ProgressCallback>,
    bot_id: &str,
    phase: &str,
    message: impl Into<String>,
    detail: Option<String>,
) {
    if let Some(cb) = cb {
        cb.emit(RunProgressEvent {
            bot_id: bot_id.to_string(),
            phase: phase.to_string(),
            message: message.into(),
            detail,
            ts: beijing_now().format("%H:%M:%S").to_string(),
        });
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRunOptions {
    pub date: Option<String>,
    pub lookback_hours: Option<i64>,
    pub all_high: Option<bool>,
    pub include_backfill: Option<bool>,
    pub dry_run: bool,
    pub deliver: bool,
    pub schedule_id: Option<String>,
    pub trigger_type: String,
    #[serde(skip)]
    pub progress: Option<ProgressCallback>,
    #[serde(skip)]
    pub cancel: Option<crate::scheduler::CancelToken>,
    #[serde(skip)]
    pub chain_context: Option<crate::memory::ChainTriggerContext>,
}

impl Default for BotRunOptions {
    fn default() -> Self {
        Self {
            date: None,
            lookback_hours: None,
            all_high: None,
            include_backfill: None,
            dry_run: false,
            deliver: true,
            schedule_id: None,
            trigger_type: "manual".to_string(),
            progress: None,
            cancel: None,
            chain_context: None,
        }
    }
}

pub fn ensure_initialized(db: &Database, paths: &RuntimePaths) -> Result<()> {
    let now_iso = format_beijing_sec(beijing_now());
    let json_text = paths
        .sources_path
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SOURCES_JSON.to_string());
    let parsed: serde_json::Value = serde_json::from_str(&json_text)?;
    let configs: Vec<SourceConfig> = if let Some(arr) = parsed.get("sources") {
        serde_json::from_value(arr.clone())?
    } else {
        serde_json::from_value(parsed)?
    };
    db.sync_sources_if_empty(&configs, &now_iso)?;
    db.seed_default_bots_and_schedules(&now_iso)?;
    db.seed_prompt_profiles_if_empty(&now_iso)?;
    Ok(())
}

pub async fn run_pipeline(
    db: &Database,
    paths: &RuntimePaths,
    opts: &RunOptions,
) -> Result<PipelineRunResult> {
    ensure_initialized(db, paths)?;
    let mut settings = db.get_settings()?;
    settings.apply_env_overrides();
    let lookback_hours = opts.lookback_hours.unwrap_or(settings.lookback_hours).max(1);
    let now = beijing_now();
    let (digest_date, window_start, window_end) = resolve_window(
        opts.date.as_deref(),
        now,
        lookback_hours,
        settings.schedule_hour,
        settings.schedule_minute,
    )?;

    let http = Arc::new(crate::bots::build_http_client(&settings)?);

    let all_sources = db.list_sources(false)?;
    let filter_set: Option<HashSet<String>> = opts
        .source_filter
        .as_ref()
        .map(|v| v.iter().cloned().collect());

    let targets: Vec<SourceRecord> = all_sources
        .into_iter()
        .filter(|s| match &filter_set {
            Some(f) => f.contains(&s.id),
            None => s.enabled,
        })
        .collect();

    let lookback_days = ((lookback_hours + 23) / 24).max(1);
    let mut source_stats = collect_all_sources(
        db,
        &targets,
        &settings,
        &http,
        &paths.data_dir,
        now,
        window_start,
        lookback_days,
    )
    .await;

    // Sort stats consistently by source_id
    source_stats.sort_by(|a, b| a.source_id.cmp(&b.source_id));

    let any_enabled = !targets.is_empty();
    let any_succeeded = source_stats.iter().any(|s| s.status == "ok");
    let all_sources_failed = any_enabled && !any_succeeded;

    let digest = assemble_digest(
        db,
        paths,
        &settings,
        &http,
        digest_date,
        window_start,
        window_end,
        opts.all_high.unwrap_or(settings.all_high),
        opts.include_backfill,
        opts.dry_run,
        source_stats,
        all_sources_failed,
    )
    .await?;

    let deliveries = if opts.deliver {
        deliver_digest(
            &digest,
            &settings,
            db,
            &http,
            &paths.reports_dir,
            opts.channels.as_deref(),
            opts.dry_run,
        )
        .await?
    } else {
        Vec::new()
    };

    Ok(PipelineRunResult { digest, deliveries })
}

/// Decide whether a Bot is overdue for a run, used by the scheduler on startup
/// so a machine that was asleep does not silently skip its cadence forever.
pub fn is_overdue(last_run_at: Option<&str>, every_seconds: u64, now: DateTime<FixedOffset>) -> bool {
    if every_seconds == 0 {
        return false;
    }
    let Some(last) = last_run_at else { return true };
    let Ok(dt) = DateTime::parse_from_rfc3339(last) else {
        return true;
    };
    (now - dt).num_seconds() >= every_seconds as i64
}

pub async fn run_bot(
    db: &Database,
    paths: &RuntimePaths,
    bot_id: &str,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let _lock = db.try_run_lock("bot", bot_id)?
        .ok_or_else(|| anyhow::anyhow!("Bot '{bot_id}' 正在执行中，请稍候"))?;
    run_locked_bot(db, paths, bot_id, opts).await
}

pub(crate) async fn run_locked_bot(
    db: &Database,
    paths: &RuntimePaths,
    bot_id: &str,
    opts: &BotRunOptions,
) -> Result<BotRunRecord> {
    let rec = crate::bots::dispatch_bot_run(db, paths, bot_id, opts).await?;
    if !opts.dry_run {
        if let Ok(settings) = db.get_settings() {
            if settings.max_runs_per_bot > 0 {
                let _ = db.prune_bot_runs(bot_id, settings.max_runs_per_bot);
            }
        }
    }
    Ok(rec)
}

pub async fn preview_bot_digest(
    db: &Database,
    paths: &RuntimePaths,
    bot_id: &str,
    date: Option<&str>,
    lookback_hours: Option<i64>,
    all_high: Option<bool>,
) -> Result<DailyDigest> {
    ensure_initialized(db, paths)?;
    let bot = db
        .get_bot(bot_id)?
        .ok_or_else(|| anyhow::anyhow!("Bot '{bot_id}' 不存在"))?;
    let global = db.get_settings()?;
    let vp = bot.config.vuln_params();
    let mut settings = crate::bots::effective_settings_for_bot(&global, &bot);
    settings.lookback_hours = vp.lookback_hours.max(1);
    settings.all_high = vp.all_high;
    let lb = lookback_hours.unwrap_or(settings.lookback_hours).max(1);
    let now = beijing_now();
    let (digest_date, window_start, window_end) = resolve_window(
        date,
        now,
        lb,
        global.schedule_hour,
        global.schedule_minute,
    )?;

    let http = crate::bots::build_http_client(&settings)?;

    let mut stats = db.latest_source_stats()?;
    if !vp.source_ids.is_empty() {
        let allowed: HashSet<&str> = vp.source_ids.iter().map(|s| s.as_str()).collect();
        stats.retain(|s| allowed.contains(s.source_id.as_str()));
    }
    let scoped = if vp.source_ids.is_empty() {
        None
    } else {
        Some(vp.source_ids.as_slice())
    };
    let resolved_prompt = crate::bots::resolve_prompt(&global, &bot, crate::config::PURPOSE_SUMMARY);
    let prompt_override = resolved_prompt.as_deref();

    assemble_digest_scoped(
        db,
        paths,
        &settings,
        &http,
        digest_date,
        window_start,
        window_end,
        all_high.unwrap_or(vp.all_high),
        vp.include_backfill,
        true,
        false,
        scoped,
        Some(&bot.name),
        prompt_override,
        stats,
        false,
    )
    .await
}

pub async fn build_digest_only(
    db: &Database,
    paths: &RuntimePaths,
    date: Option<&str>,
    lookback_hours: Option<i64>,
    all_high: Option<bool>,
    include_backfill: bool,
) -> Result<DailyDigest> {
    ensure_initialized(db, paths)?;
    let mut settings = db.get_settings()?;
    settings.apply_env_overrides();
    let lb = lookback_hours.unwrap_or(settings.lookback_hours).max(1);
    let now = beijing_now();
    let (digest_date, window_start, window_end) = resolve_window(
        date,
        now,
        lb,
        settings.schedule_hour,
        settings.schedule_minute,
    )?;

    let http = crate::bots::build_http_client(&settings)?;

    let stats = db.latest_source_stats()?;
    assemble_digest(
        db,
        paths,
        &settings,
        &http,
        digest_date,
        window_start,
        window_end,
        all_high.unwrap_or(settings.all_high),
        include_backfill,
        true,
        stats,
        false,
    )
    .await
}

pub fn ingest_external_file(
    db: &Database,
    paths: &RuntimePaths,
    source_id: &str,
    file_path: &Path,
) -> Result<(usize, usize)> {
    ensure_initialized(db, paths)?;
    let source = db
        .get_source(source_id)?
        .unwrap_or_else(|| SourceRecord {
            id: source_id.to_string(),
            name: source_id.to_string(),
            kind: "external".to_string(),
            tier: "T1_5".to_string(),
            enabled: true,
            config: json!({ "curated_focus": true }),
            cursor: None,
            initialized_at: None,
            last_fetch_at: None,
            last_ok_at: None,
            last_error: None,
        });
    let records = load_records_from_file(file_path)?;
    let items = parse_external_records(&source.id, &records);
    let now = beijing_now();
    let window_start = now - Duration::hours(24);
    let started_iso = format_beijing_sec(now);
    let (high_count, new_count) = persist_collected_items(db, &source, items, now, window_start)?;
    let finished_iso = format_beijing_sec(beijing_now());
    db.record_fetch_run(
        &source.id,
        &started_iso,
        &finished_iso,
        "ok",
        high_count,
        high_count,
        new_count,
        0,
        None,
        None,
        source.initialized_at.is_none(),
    )?;
    Ok((high_count, new_count))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn collect_all_sources(
    db: &Database,
    targets: &[SourceRecord],
    settings: &AppSettings,
    http: &Arc<HttpClient>,
    data_dir: &Path,
    now: DateTime<FixedOffset>,
    window_start: DateTime<FixedOffset>,
    lookback_days: i64,
) -> Vec<SourceRunStat> {
    let mut join_set = JoinSet::new();
    for src in targets.iter().cloned() {
        let cfg = SourceConfig {
            id: src.id.clone(),
            name: src.name.clone(),
            kind: src.kind.clone(),
            tier: src.tier.clone(),
            enabled: src.enabled,
            config: src.config.clone(),
        };
        let settings_cl = settings.clone();
        let http_cl = Arc::clone(http);
        let data_dir_cl = data_dir.to_path_buf();
        let cursor = src.cursor.clone();
        join_set.spawn(async move {
            let t0 = Instant::now();
            let started_at = format_beijing_sec(beijing_now());
            let res = collect_source(
                &cfg,
                &settings_cl,
                &http_cl,
                &data_dir_cl,
                now,
                lookback_days,
                cursor,
            )
            .await;
            let latency_ms = t0.elapsed().as_millis() as i64;
            let finished_at = format_beijing_sec(beijing_now());
            (src, started_at, finished_at, latency_ms, res)
        });
    }

    let mut stats = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok((src, started_at, finished_at, latency_ms, Ok((items, next_cursor)))) => {
                let found_count = items.len();
                match persist_collected_items(db, &src, items, now, window_start) {
                    Ok((high_risk_count, new_count)) => {
                        let _ = db.record_fetch_run(
                            &src.id,
                            &started_at,
                            &finished_at,
                            "ok",
                            found_count,
                            high_risk_count,
                            new_count,
                            latency_ms,
                            None,
                            next_cursor.as_deref(),
                            src.initialized_at.is_none(),
                        );
                        stats.push(SourceRunStat {
                            source_id: src.id,
                            source_name: src.name,
                            kind: src.kind,
                            tier: src.tier,
                            status: "ok".to_string(),
                            latency_ms,
                            found_count,
                            high_risk_count,
                            new_count,
                            window_count: 0,
                            exclusive_count: 0,
                            corroborated_count: 0,
                            error: None,
                        });
                    }
                    Err(e) => {
                        let msg = format!("persist error: {e}");
                        let _ = db.record_fetch_run(
                            &src.id,
                            &started_at,
                            &finished_at,
                            "failed",
                            found_count,
                            0,
                            0,
                            latency_ms,
                            Some(&msg),
                            None,
                            false,
                        );
                        stats.push(SourceRunStat {
                            source_id: src.id,
                            source_name: src.name,
                            kind: src.kind,
                            tier: src.tier,
                            status: "failed".to_string(),
                            latency_ms,
                            found_count,
                            high_risk_count: 0,
                            new_count: 0,
                            window_count: 0,
                            exclusive_count: 0,
                            corroborated_count: 0,
                            error: Some(msg),
                        });
                    }
                }
            }
            Ok((src, started_at, finished_at, latency_ms, Err(err))) => {
                let msg = err.to_string();
                let _ = db.record_fetch_run(
                    &src.id,
                    &started_at,
                    &finished_at,
                    "failed",
                    0,
                    0,
                    0,
                    latency_ms,
                    Some(&msg),
                    None,
                    false,
                );
                stats.push(SourceRunStat {
                    source_id: src.id,
                    source_name: src.name,
                    kind: src.kind,
                    tier: src.tier,
                    status: "failed".to_string(),
                    latency_ms,
                    found_count: 0,
                    high_risk_count: 0,
                    new_count: 0,
                    window_count: 0,
                    exclusive_count: 0,
                    corroborated_count: 0,
                    error: Some(msg),
                });
            }
            Err(_) => {}
        }
    }

    stats
}

fn persist_collected_items(
    db: &Database,
    src: &SourceRecord,
    items: Vec<RawVulnItem>,
    now: DateTime<FixedOffset>,
    window_start: DateTime<FixedOffset>,
) -> Result<(usize, usize)> {
    let now_iso = format_beijing_sec(now);
    let default_offset = src
        .config
        .get("default_timezone")
        .and_then(|v| v.as_str())
        .unwrap_or("+00:00");
    let first_init = src.initialized_at.is_none();

    let mut high_risk_count = 0usize;
    let mut new_count = 0usize;

    for item in items {
        let severity = normalize_severity(Some(&item.severity), item.cvss_score, item.is_kev);
        if !is_high_risk(&severity, item.cvss_score, item.is_kev) {
            continue;
        }
        high_risk_count += 1;

        let (canonical_key, cve_id, mut aliases) = canonical_identity(&item);
        if cve_id.is_none() {
            if let Some(first_cve) = crate::normalize::extract_cve_ids(&item.title).into_iter().next() {
                if !aliases.contains(&first_cve) {
                    aliases.push(first_cve);
                }
            }
        }

        let (disclosed_dt, disclosed_date_only) =
            parse_beijing_date_with_precision(item.disclosed_at.as_deref(), default_offset);
        let disclosed_iso = disclosed_dt.map(format_beijing_sec);
        let backfill = is_backfill_item(disclosed_dt, first_init, window_start, disclosed_date_only);
        let norm_url = normalize_url(&item.url);
        let content_hash = compute_content_hash(
            &item.title,
            &severity,
            item.cvss_score,
            &item.summary,
            &item.affected_products,
        );

        let (_, inserted) = db.upsert_vulnerability_and_sighting(
            &canonical_key,
            cve_id.as_deref(),
            &aliases,
            &item.title,
            &severity,
            item.cvss_score,
            item.is_kev,
            &item.affected_products,
            disclosed_iso.as_deref(),
            disclosed_date_only,
            &now_iso,
            backfill,
            &src.id,
            &src.tier,
            &item.source_item_id,
            &norm_url,
            &item.summary,
            &content_hash,
            &item.raw,
            &now_iso,
        )?;
        if inserted {
            new_count += 1;
        }
    }

    Ok((high_risk_count, new_count))
}

#[allow(clippy::too_many_arguments)]
async fn assemble_digest(
    db: &Database,
    paths: &RuntimePaths,
    settings: &AppSettings,
    http: &HttpClient,
    digest_date: String,
    window_start: DateTime<FixedOffset>,
    window_end: DateTime<FixedOffset>,
    all_high: bool,
    include_backfill: bool,
    dry_run: bool,
    source_stats: Vec<SourceRunStat>,
    all_sources_failed: bool,
) -> Result<DailyDigest> {
    assemble_digest_scoped(
        db,
        paths,
        settings,
        http,
        digest_date,
        window_start,
        window_end,
        all_high,
        include_backfill,
        dry_run,
        !dry_run,
        None,
        None,
        None,
        source_stats,
        all_sources_failed,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn assemble_digest_scoped(
    db: &Database,
    paths: &RuntimePaths,
    settings: &AppSettings,
    http: &HttpClient,
    digest_date: String,
    window_start: DateTime<FixedOffset>,
    window_end: DateTime<FixedOffset>,
    all_high: bool,
    include_backfill: bool,
    dry_run: bool,
    mark_reported: bool,
    source_ids: Option<&[String]>,
    title_prefix: Option<&str>,
    prompt_override: Option<&str>,
    source_stats: Vec<SourceRunStat>,
    all_sources_failed: bool,
) -> Result<DailyDigest> {
    let ws_iso = format_beijing_sec(window_start);
    let we_iso = format_beijing_sec(window_end);
    let candidates = db.query_window_vulnerabilities_for_sources(
        &ws_iso,
        &we_iso,
        include_backfill,
        source_ids,
        if dry_run || !mark_reported {
            None
        } else {
            Some(&digest_date)
        },
    )?;

    let all_sources = db.list_sources(false)?;
    let curated_sources: BTreeSet<String> = all_sources
        .into_iter()
        .filter(|s| {
            s.config
                .get("curated_focus")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .map(|s| s.id)
        .collect();

    let mut focus_vulns: Vec<Vulnerability> = Vec::new();
    let mut secondary_vulns: Vec<Vulnerability> = Vec::new();
    for v in candidates {
        if all_high || is_focus_vulnerability(&v, &curated_sources) {
            focus_vulns.push(v);
        } else {
            secondary_vulns.push(v);
        }
    }

    let mut entries = Vec::with_capacity(focus_vulns.len());
    let mut reported_keys = Vec::with_capacity(focus_vulns.len());
    for vuln in focus_vulns {
        let summary = summarize_with_slot_with_prompt(
            settings,
            db,
            http,
            paths.prompts_dir.as_deref(),
            &vuln,
            prompt_override,
        )
        .await;
        reported_keys.push(vuln.canonical_key.clone());
        entries.push(DigestEntry { vuln, summary });
    }

    if mark_reported && !dry_run && !reported_keys.is_empty() {
        db.mark_vulnerabilities_reported(&digest_date, &reported_keys)?;
    }

    Ok(build_digest_titled(
        title_prefix,
        digest_date,
        ws_iso,
        we_iso,
        entries,
        secondary_vulns,
        source_stats,
        all_sources_failed,
    ))
}
