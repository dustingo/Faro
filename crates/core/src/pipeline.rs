use crate::config::{local_now, RuntimePaths};
use crate::db::Database;
use crate::models::BotRunRecord;
use anyhow::Result;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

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
            message: crate::privacy::text(&message.into()),
            detail: detail.map(|v| crate::privacy::text(&v)),
            ts: local_now().format("%H:%M:%S").to_string(),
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

pub fn ensure_initialized(_db: &Database, _paths: &RuntimePaths) -> Result<()> {
    Ok(())
}

/// Decide whether a Bot is overdue for a run, used by the scheduler on startup
/// so a machine that was asleep does not silently skip its cadence forever.
pub fn is_overdue(
    last_run_at: Option<&str>,
    every_seconds: u64,
    now: DateTime<FixedOffset>,
) -> bool {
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
    let _lock = db
        .try_run_lock("bot", bot_id)?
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
            if settings.retention_days > 0 {
                let cutoff = crate::config::format_local_sec(
                    local_now() - chrono::Duration::days(i64::from(settings.retention_days)),
                );
                let _ = db.prune_bot_runs_older_than(&cutoff);
            }
        }
    }
    Ok(rec)
}
