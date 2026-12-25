use crate::config::{format_local_sec, local_now, local_today_str, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRunRecord, ScheduleRecord, SchedulerState};
use crate::pipeline::{ensure_initialized, run_locked_bot, BotRunOptions};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, TimeZone};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[derive(Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl std::fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancelToken")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

pub fn next_scheduled_run(
    now: DateTime<FixedOffset>,
    hour: u32,
    minute: u32,
) -> DateTime<FixedOffset> {
    next_schedule_run_for(now, hour, minute, &[1, 2, 3, 4, 5, 6, 7])
}

pub fn next_schedule_run_for(
    now: DateTime<FixedOffset>,
    hour: u32,
    minute: u32,
    weekdays: &[u8],
) -> DateTime<FixedOffset> {
    let tz = *now.offset();
    let target_time = NaiveTime::from_hms_opt(hour.min(23), minute.min(59), 0).unwrap();
    let today = now.date_naive();
    let allow_all = weekdays.is_empty();

    for offset in 0..=7i64 {
        let date = today + Duration::days(offset);
        let wd = date.weekday().number_from_monday() as u8;
        if !allow_all && !weekdays.contains(&wd) {
            continue;
        }
        let candidate = tz
            .from_local_datetime(&date.and_time(target_time))
            .single()
            .unwrap_or(now);
        if candidate > now {
            return candidate;
        }
    }
    tz.from_local_datetime(&(today + Duration::days(1)).and_time(target_time))
        .single()
        .unwrap_or(now + Duration::days(1))
}

pub fn next_schedule_run_for_record(
    now: DateTime<FixedOffset>,
    schedule: &ScheduleRecord,
) -> Option<DateTime<FixedOffset>> {
    if !schedule.enabled || schedule.bot_ids.is_empty() {
        return None;
    }
    if !schedule.recurrence.is_empty() {
        return crate::recurrence::next(now, schedule);
    }
    let tz = *now.offset();
    let target_time =
        NaiveTime::from_hms_opt(schedule.hour.min(23), schedule.minute.min(59), 0).unwrap();
    let today = now.date_naive();
    let today_str = now.format("%Y-%m-%d").to_string();
    let allow_all = schedule.weekdays.is_empty();

    for offset in 0..=7i64 {
        let date = today + Duration::days(offset);
        let wd = date.weekday().number_from_monday() as u8;
        if !allow_all && !schedule.weekdays.contains(&wd) {
            continue;
        }
        if offset == 0 && schedule.last_run_date.as_deref() == Some(today_str.as_str()) {
            continue;
        }
        let candidate = tz
            .from_local_datetime(&date.and_time(target_time))
            .single()
            .unwrap_or(now);
        if candidate > now {
            return Some(candidate);
        }
    }
    None
}

/// Legacy single-schedule due check (kept for compatibility and unit tests).
pub fn is_schedule_due(
    now: DateTime<FixedOffset>,
    last_run_date: Option<&str>,
    hour: u32,
    minute: u32,
) -> Option<String> {
    let tz = *now.offset();
    let today = now.date_naive();
    let target_time = NaiveTime::from_hms_opt(hour.min(23), minute.min(59), 0).unwrap();
    let today_target = tz
        .from_local_datetime(&today.and_time(target_time))
        .single()
        .unwrap_or(now);
    if now < today_target {
        return None;
    }
    let today_str = local_today_str(now);
    if last_run_date == Some(today_str.as_str()) {
        None
    } else {
        Some(today_str)
    }
}

/// Weekday-aware schedule due check with optional wake-from-sleep catch-up window.
pub fn is_schedule_record_due_with_catchup(
    now: DateTime<FixedOffset>,
    schedule: &ScheduleRecord,
    catch_up_hours: u32,
) -> Option<String> {
    if !schedule.enabled || schedule.bot_ids.is_empty() {
        return None;
    }
    if !schedule.recurrence.is_empty() {
        return crate::recurrence::due(now, schedule, catch_up_hours);
    }
    let tz = *now.offset();
    let today = now.date_naive();
    let target_time =
        NaiveTime::from_hms_opt(schedule.hour.min(23), schedule.minute.min(59), 0).unwrap();
    let updated_dt = (!schedule.updated_at.trim().is_empty())
        .then(|| DateTime::parse_from_rfc3339(schedule.updated_at.trim()).ok())
        .flatten();

    let today_wd = today.weekday().number_from_monday() as u8;
    let today_allowed = schedule.weekdays.is_empty() || schedule.weekdays.contains(&today_wd);
    let today_str = now.format("%Y-%m-%d").to_string();
    let today_target = tz
        .from_local_datetime(&today.and_time(target_time))
        .single()
        .unwrap_or(now);

    if today_allowed
        && now >= today_target
        && updated_dt.is_none_or(|u| u <= today_target)
        && schedule.last_run_date.as_deref() != Some(today_str.as_str())
    {
        return Some(today_str);
    }

    if catch_up_hours > 0 {
        let yesterday = today - Duration::days(1);
        let y_wd = yesterday.weekday().number_from_monday() as u8;
        let y_allowed = schedule.weekdays.is_empty() || schedule.weekdays.contains(&y_wd);
        if y_allowed {
            let y_target = tz
                .from_local_datetime(&yesterday.and_time(target_time))
                .single()
                .unwrap_or(now);
            let y_str = yesterday.format("%Y-%m-%d").to_string();
            let elapsed = now - y_target;
            if now > y_target
                && elapsed <= Duration::hours(catch_up_hours as i64)
                && updated_dt.is_none_or(|u| u <= y_target)
                && schedule.last_run_date.as_deref() != Some(y_str.as_str())
                && schedule.last_run_date.as_deref() != Some(today_str.as_str())
            {
                return Some(y_str);
            }
        }
    }

    None
}

/// Weekday-aware schedule due check for multi-Bot ScheduleRecord.
pub fn is_schedule_record_due(
    now: DateTime<FixedOffset>,
    schedule: &ScheduleRecord,
) -> Option<String> {
    is_schedule_record_due_with_catchup(now, schedule, 0)
}

pub fn list_schedules_with_next(db: &Database) -> anyhow::Result<Vec<ScheduleRecord>> {
    let now = local_now();
    let mut schedules = db.list_schedules()?;
    for s in &mut schedules {
        s.next_run_at = next_schedule_run_for_record(now, s)
            .map(format_local_sec)
            .unwrap_or_default();
    }
    Ok(schedules)
}

pub fn current_scheduler_state(db: &Database, running_now: bool) -> anyhow::Result<SchedulerState> {
    let schedules = list_schedules_with_next(db)?;
    let enabled_list: Vec<&ScheduleRecord> = schedules
        .iter()
        .filter(|s| s.enabled && !s.next_run_at.is_empty())
        .collect();
    if let Some(first) = enabled_list.iter().min_by(|a, b| {
        let pa = DateTime::parse_from_rfc3339(&a.next_run_at).ok();
        let pb = DateTime::parse_from_rfc3339(&b.next_run_at).ok();
        match (pa, pb) {
            (Some(ta), Some(tb)) => ta.cmp(&tb),
            _ => a.next_run_at.cmp(&b.next_run_at),
        }
    }) {
        return Ok(SchedulerState {
            enabled: true,
            hour: first.hour,
            minute: first.minute,
            last_run_date: first.last_run_date.clone(),
            next_run_at: first.next_run_at.clone(),
            running_now,
        });
    }

    let settings = db.get_settings()?;
    let last_run_date = db.get_last_scheduled_run_date()?;
    let next_dt = next_scheduled_run(
        local_now(),
        settings.schedule_hour,
        settings.schedule_minute,
    );
    Ok(SchedulerState {
        enabled: !schedules.is_empty() && schedules.iter().any(|s| s.enabled),
        hour: settings.schedule_hour,
        minute: settings.schedule_minute,
        last_run_date,
        next_run_at: format_local_sec(next_dt),
        running_now,
    })
}

#[derive(Clone)]
pub struct SchedulerController {
    pub running_now: Arc<AtomicBool>,
    pub running_bots: Arc<Mutex<HashMap<String, CancelToken>>>,
    pub wake_notify: Arc<Notify>,
    pub power: crate::power::PowerManager,
}

impl Default for SchedulerController {
    fn default() -> Self {
        Self::new()
    }
}

/// RAII lock guard for an active Bot execution slot (TLA+ verified in `LockOrderAndCancel.tla`).
/// Guarantees `release_bot` + `power.end_run()` + `wake()` even if the async future is dropped.
pub struct BotRunGuard {
    controller: SchedulerController,
    bot_id: String,
    released: bool,
}

impl Drop for BotRunGuard {
    fn drop(&mut self) {
        if !self.released {
            self.controller.release_bot(&self.bot_id);
            self.released = true;
        }
    }
}

impl SchedulerController {
    pub fn new() -> Self {
        Self {
            running_now: Arc::new(AtomicBool::new(false)),
            running_bots: Arc::new(Mutex::new(HashMap::new())),
            wake_notify: Arc::new(Notify::new()),
            power: crate::power::PowerManager::new(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running_now.load(Ordering::SeqCst)
            || !self
                .running_bots
                .lock()
                .map(|g| g.is_empty())
                .unwrap_or(true)
    }

    pub fn acquire_bot_guard(&self, bot_id: &str) -> Option<(CancelToken, BotRunGuard)> {
        let token = self.acquire_bot_with_cancel(bot_id)?;
        Some((
            token,
            BotRunGuard {
                controller: self.clone(),
                bot_id: bot_id.to_string(),
                released: false,
            },
        ))
    }

    pub fn acquire_bot_with_cancel(&self, bot_id: &str) -> Option<CancelToken> {
        let mut guard = self.running_bots.lock().ok()?;
        if guard.contains_key(bot_id) {
            return None;
        }
        let token = CancelToken::new();
        guard.insert(bot_id.to_string(), token.clone());
        drop(guard);
        self.power.begin_run();
        Some(token)
    }

    pub fn try_acquire_bot(&self, bot_id: &str) -> bool {
        self.acquire_bot_with_cancel(bot_id).is_some()
    }

    pub fn cancel_bot(&self, bot_id: &str) -> bool {
        if let Ok(guard) = self.running_bots.lock() {
            if let Some(token) = guard.get(bot_id) {
                token.cancel();
                return true;
            }
        }
        false
    }

    pub fn release_bot(&self, bot_id: &str) {
        let removed = if let Ok(mut guard) = self.running_bots.lock() {
            guard.remove(bot_id).is_some()
        } else {
            false
        };
        if removed {
            self.power.end_run();
            // Wake deferred pending schedules immediately upon release (INV-SCHED-05).
            self.wake();
        }
    }

    pub fn running_bot_ids(&self) -> Vec<String> {
        self.running_bots
            .lock()
            .map(|g| g.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn wake(&self) {
        self.wake_notify.notify_one();
    }
}

pub async fn run_schedule_now(
    db: &Database,
    paths: &RuntimePaths,
    controller: &SchedulerController,
    schedule_id: &str,
    trigger_type: &str,
    date_override: Option<String>,
) -> anyhow::Result<Vec<BotRunRecord>> {
    run_schedule_now_with_callbacks(
        db,
        paths,
        controller,
        schedule_id,
        trigger_type,
        date_override,
        None,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_schedule_now_with_callbacks(
    db: &Database,
    paths: &RuntimePaths,
    controller: &SchedulerController,
    schedule_id: &str,
    trigger_type: &str,
    date_override: Option<String>,
    progress: Option<crate::pipeline::ProgressCallback>,
    on_chain: Option<crate::chain::ChainCallback>,
) -> anyhow::Result<Vec<BotRunRecord>> {
    execute_schedule(
        db,
        paths,
        controller,
        schedule_id,
        trigger_type,
        date_override,
        progress,
        on_chain,
    )
    .await
    .map(|(runs, _)| runs)
}

#[allow(clippy::too_many_arguments)]
async fn execute_schedule(
    db: &Database,
    paths: &RuntimePaths,
    controller: &SchedulerController,
    schedule_id: &str,
    trigger_type: &str,
    date_override: Option<String>,
    progress: Option<crate::pipeline::ProgressCallback>,
    on_chain: Option<crate::chain::ChainCallback>,
) -> anyhow::Result<(Vec<BotRunRecord>, Option<String>)> {
    ensure_initialized(db, paths)?;
    let automated = trigger_type == "schedule";
    let _schedule_lock = if automated {
        let Some(lock) = db.try_run_lock("schedule", schedule_id)? else {
            return Ok((Vec::new(), None));
        };
        Some(lock)
    } else {
        None
    };
    let sched = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| anyhow::anyhow!("定时任务 '{schedule_id}' 不存在"))?;

    if automated {
        if !sched.enabled {
            return Ok((Vec::new(), None));
        }
        if let Some(expected_date) = date_override.as_deref() {
            let catch_up = db.get_settings()?.schedule_catch_up_hours;
            if is_schedule_record_due_with_catchup(local_now(), &sched, catch_up).as_deref()
                != Some(expected_date)
            {
                return Ok((Vec::new(), None));
            }
        }
    }
    let digest_date = date_override.unwrap_or_else(|| local_today_str(local_now()));
    if automated && sched.last_run_date.as_deref() == Some(&digest_date) {
        return Ok((Vec::new(), None));
    }
    let mut results = Vec::new();
    let mut statuses = Vec::new();
    let mut pending = false;

    for bot_id in &sched.bot_ids {
        if automated {
            if let Some(mut status) = db.schedule_attempt_status(&sched.id, &digest_date, bot_id)? {
                // A previous owner died during the attempt. Its external effects may have happened.
                if status == "running" {
                    status = "interrupted".into();
                    db.finish_schedule_attempt(&sched.id, &digest_date, bot_id, &status)?;
                }
                statuses.push(status);
                continue;
            }
        }
        let Some(bot) = db.get_bot(bot_id)?.filter(|bot| bot.enabled) else {
            continue;
        };
        // Unified lock order matching chain.rs & bridge.rs: bot_lock (RAII) THEN file_lock (INV-SCHED-05).
        let Some((cancel, bot_guard)) = controller.acquire_bot_guard(bot_id) else {
            pending = true;
            continue;
        };
        let Some(lock) = db.try_run_lock("bot", bot_id)? else {
            drop(bot_guard);
            pending = true;
            continue;
        };
        if automated {
            match db.start_schedule_attempt(&sched, &digest_date, bot_id) {
                Ok(true) => {}
                result => {
                    drop(lock);
                    drop(bot_guard);
                    result?;
                    return Ok((results, None));
                }
            }
        }
        let opts = BotRunOptions {
            date: None,
            schedule_id: Some(sched.id.clone()),
            trigger_type: trigger_type.to_string(),
            deliver: true,
            progress: progress.clone(),
            cancel: Some(cancel.clone()),
            ..BotRunOptions::default()
        };
        let res = tokio::select! {
            r = run_locked_bot(db, paths, bot_id, &opts) => r,
            _ = cancel.cancelled() => Err(anyhow::anyhow!("任务已手动停止")),
        };
        let status = res
            .as_ref()
            .map(|rec| rec.status.as_str())
            .unwrap_or("failed");
        let persisted = if automated {
            db.finish_schedule_attempt(&sched.id, &digest_date, bot_id, status)
        } else {
            Ok(())
        };
        drop(lock);
        drop(bot_guard);
        crate::pipeline::emit_progress(
            &progress,
            bot_id,
            "finished",
            if status == "ok" {
                "执行完成"
            } else {
                "执行结束"
            },
            None,
        );
        persisted?;
        statuses.push(status.to_owned());
        if let Ok(mut rec) = res {
            if rec.id > 0 {
                let _ = db.update_bot_run_chain_meta(rec.id, None, None, Some(rec.id), 0);
                rec.root_run_id = Some(rec.id);
            }
            let root_id = rec.id;
            let downstream = crate::chain::trigger_downstream_chains(
                paths,
                controller,
                bot,
                rec.clone(),
                root_id,
                0,
                progress.clone(),
                on_chain.clone(),
            )
            .await;
            results.push(rec);
            results.extend(downstream);
        }
    }

    // INV-SCHED-04: Schedule with zero runnable enabled bots must not falsely record "failed".
    if statuses.is_empty() && !pending {
        return Ok((results, None));
    }
    let status = if !statuses
        .iter()
        .any(|status| status == "ok" || status == "partial")
    {
        "failed"
    } else if pending || statuses.iter().any(|status| status != "ok") {
        "partial"
    } else {
        "ok"
    };
    let now_iso = format_local_sec(local_now());
    if automated {
        if !pending {
            db.finish_scheduled_occurrence(&sched, &digest_date, &now_iso, status)?;
        }
    } else {
        db.mark_schedule_manual_run(&sched.id, &now_iso, status)?;
    }
    Ok((results, (!automated || !pending).then(|| status.to_owned())))
}

#[derive(Debug, Clone)]
pub struct ScheduleTickEvent {
    pub event: String,
    pub schedule_id: String,
    pub runs: Vec<BotRunRecord>,
    pub status: Option<String>,
    pub error: Option<String>,
}

/// Long-running in-process loop executing multi-Bot ScheduleRecords for CLI `daemon` & GUI tray.
pub async fn run_scheduler_loop<F>(
    paths: RuntimePaths,
    controller: SchedulerController,
    on_event: F,
) where
    F: FnMut(ScheduleTickEvent) + Send,
{
    run_scheduler_loop_with_callbacks(paths, controller, None, None, on_event).await;
}

pub async fn run_scheduler_loop_with_callbacks<F>(
    paths: RuntimePaths,
    controller: SchedulerController,
    progress: Option<crate::pipeline::ProgressCallback>,
    on_chain: Option<crate::chain::ChainCallback>,
    mut on_event: F,
) where
    F: FnMut(ScheduleTickEvent) + Send,
{
    let mut last_maintenance = std::time::Instant::now();
    loop {
        let mut next_wait_secs: u64 = 300;
        if let Ok(db) = Database::open(&paths.db_path) {
            let _ = ensure_initialized(&db, &paths);
            let settings = db.get_settings().unwrap_or_default();
            if let Ok(schedules) = db.list_schedules() {
                let has_enabled = schedules.iter().any(|s| s.enabled && !s.bot_ids.is_empty());
                let watch_active = settings.keep_awake_on_ac_watch
                    && has_enabled
                    && crate::power::is_on_ac_power();
                controller
                    .power
                    .sync_policy(settings.keep_awake_while_running, watch_active);
                let max_idle_secs: u64 = if watch_active { 60 } else { 300 };
                next_wait_secs = max_idle_secs;

                let now = local_now();
                let mut ran_any = false;
                for sched in &schedules {
                    let Some(due_date) = is_schedule_record_due_with_catchup(
                        now,
                        sched,
                        settings.schedule_catch_up_hours,
                    ) else {
                        continue;
                    };
                    if controller
                        .running_now
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_err()
                    {
                        continue;
                    }
                    ran_any = true;
                    let res = execute_schedule(
                        &db,
                        &paths,
                        &controller,
                        &sched.id,
                        "schedule",
                        Some(due_date),
                        progress.clone(),
                        on_chain.clone(),
                    )
                    .await;
                    controller.running_now.store(false, Ordering::SeqCst);
                    match res {
                        Ok((runs, status)) if status.is_some() || !runs.is_empty() => {
                            on_event(ScheduleTickEvent {
                                event: "schedule_run_update".to_string(),
                                schedule_id: sched.id.clone(),
                                runs,
                                status,
                                error: None,
                            });
                        }
                        Ok(_) => {}
                        Err(err) => {
                            on_event(ScheduleTickEvent {
                                event: "schedule_run_err".to_string(),
                                schedule_id: sched.id.clone(),
                                runs: Vec::new(),
                                status: None,
                                error: Some(err.to_string()),
                            });
                        }
                    }
                }
                let refreshed = if ran_any {
                    db.list_schedules().ok()
                } else {
                    None
                };
                let active_list = refreshed.as_deref().unwrap_or(&schedules);
                let now_after = if ran_any { local_now() } else { now };
                if let Some(earliest_secs) = active_list
                    .iter()
                    .filter_map(|s| next_schedule_run_for_record(now_after, s))
                    .map(|dt| (dt - now_after).num_seconds().max(1) as u64)
                    .min()
                {
                    next_wait_secs = earliest_secs.clamp(1, max_idle_secs);
                }
            }
            if last_maintenance.elapsed() >= std::time::Duration::from_secs(86_400) {
                let settings = db.get_settings().unwrap_or_default();
                let _ = crate::db::run_storage_maintenance(&db, &paths, &settings, false);
                last_maintenance = std::time::Instant::now();
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(next_wait_secs)) => {}
            _ = controller.wake_notify.notified() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn interrupted_schedule_attempt_is_reported_without_replaying_it() {
        use crate::models::{BotConfig, BotSpec, SourceSpec};

        let directory = tempfile::tempdir().unwrap();
        let paths = RuntimePaths::from_data_dir(directory.path());
        let db = Database::open(&paths.db_path).unwrap();
        let created = "2025-01-01T00:00:00+08:00";
        let spec = BotSpec {
            sources: vec![SourceSpec {
                id: "fixture".into(),
                adapter: "test".into(),
                ..SourceSpec::default()
            }],
            ..BotSpec::default()
        };
        db.upsert_bot_with_spec(
            "bot",
            "Bot",
            "",
            "custom",
            true,
            &BotConfig::default(),
            Some(&spec),
            created,
        )
        .unwrap();
        let schedule = db
            .upsert_schedule("test", "Test", true, 0, 0, &[], &["bot".into()], created)
            .unwrap();
        let today = local_today_str(local_now());
        assert!(db.start_schedule_attempt(&schedule, &today, "bot").unwrap());

        // The previous owner exited between launching the bot and recording a result.
        let (runs, status) = execute_schedule(
            &db,
            &paths,
            &SchedulerController::new(),
            "test",
            "schedule",
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(runs.is_empty());
        assert_eq!(status.as_deref(), Some("failed"));
        assert_eq!(
            db.schedule_attempt_status("test", &today, "bot")
                .unwrap()
                .as_deref(),
            Some("interrupted")
        );
        assert!(db.list_bot_runs("bot", 1).unwrap().is_empty());
    }

    fn sample_schedule(
        hour: u32,
        minute: u32,
        updated_at: &str,
        last_run_date: Option<&str>,
    ) -> ScheduleRecord {
        ScheduleRecord {
            recurrence: String::new(),
            id: "s1".into(),
            name: "Nightly".into(),
            enabled: true,
            hour,
            minute,
            weekdays: vec![1, 2, 3, 4, 5, 6, 7],
            bot_ids: vec!["b1".into()],
            last_run_date: last_run_date.map(str::to_string),
            last_run_at: None,
            last_status: None,
            next_run_at: String::new(),
            created_at: updated_at.to_string(),
            updated_at: updated_at.to_string(),
        }
    }

    #[tokio::test]
    async fn cancel_bot_signals_active_token_and_clears_on_release() {
        let ctrl = SchedulerController::new();
        let token = ctrl.acquire_bot_with_cancel("b1").unwrap();
        assert!(ctrl.acquire_bot_with_cancel("b1").is_none());
        assert!(!token.is_cancelled());
        assert!(ctrl.cancel_bot("b1"));
        token.cancelled().await;
        assert!(token.is_cancelled());
        ctrl.release_bot("b1");
        assert!(!ctrl.cancel_bot("b1"));
    }

    #[test]
    fn missed_schedule_catchup_handles_overnight_window_and_boundaries() {
        let tz = crate::config::beijing_tz();
        let sched = sample_schedule(23, 0, "2026-04-01T10:00:00+08:00", Some("2026-04-08"));

        // Next morning 04:30 -> 5.5h after 23:00 on 2026-04-09 -> inside 6h window.
        let wake_in_window = tz
            .from_local_datetime(
                &chrono::NaiveDate::from_ymd_opt(2026, 4, 10)
                    .unwrap()
                    .and_hms_opt(4, 30, 0)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            is_schedule_record_due_with_catchup(wake_in_window, &sched, 6).as_deref(),
            Some("2026-04-09")
        );
        // Zero catch-up hours skips missed run.
        assert_eq!(
            is_schedule_record_due_with_catchup(wake_in_window, &sched, 0),
            None
        );

        // Next morning 08:00 -> 9h after 23:00 -> outside 6h window.
        let wake_too_late = tz
            .from_local_datetime(
                &chrono::NaiveDate::from_ymd_opt(2026, 4, 10)
                    .unwrap()
                    .and_hms_opt(8, 0, 0)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            is_schedule_record_due_with_catchup(wake_too_late, &sched, 6),
            None
        );

        // Already ran on 2026-04-09 -> do not catch up again.
        let already_ran = sample_schedule(23, 0, "2026-04-01T10:00:00+08:00", Some("2026-04-09"));
        assert_eq!(
            is_schedule_record_due_with_catchup(wake_in_window, &already_ran, 6),
            None
        );

        // Updated after 2026-04-09 23:00 -> do not back-fire newly edited schedule.
        let edited_after = sample_schedule(23, 0, "2026-04-10T01:00:00+08:00", None);
        assert_eq!(
            is_schedule_record_due_with_catchup(wake_in_window, &edited_after, 6),
            None
        );
    }
}
