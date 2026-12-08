use crate::config::{beijing_now, beijing_today_str, beijing_tz, format_beijing_sec, RuntimePaths};
use crate::db::Database;
use crate::models::{BotRunRecord, ScheduleRecord, SchedulerState};
use crate::pipeline::{
    ensure_initialized, run_bot, run_pipeline, BotRunOptions, PipelineRunResult, RunOptions,
};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, TimeZone};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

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
    let tz = beijing_tz();
    let today = now.date_naive();
    let target_time = NaiveTime::from_hms_opt(hour.min(23), minute.min(59), 0).unwrap();
    let today_target = tz
        .from_local_datetime(&today.and_time(target_time))
        .single()
        .unwrap_or(now);
    if now < today_target {
        return None;
    }
    let today_str = beijing_today_str(now);
    if last_run_date == Some(today_str.as_str()) {
        None
    } else {
        Some(today_str)
    }
}

/// Weekday-aware schedule due check for multi-Bot ScheduleRecord.
pub fn is_schedule_record_due(
    now: DateTime<FixedOffset>,
    schedule: &ScheduleRecord,
) -> Option<String> {
    if !schedule.enabled || schedule.bot_ids.is_empty() {
        return None;
    }
    let tz = *now.offset();
    let today = now.date_naive();
    let wd = today.weekday().number_from_monday() as u8;
    if !schedule.weekdays.is_empty() && !schedule.weekdays.contains(&wd) {
        return None;
    }
    let target_time =
        NaiveTime::from_hms_opt(schedule.hour.min(23), schedule.minute.min(59), 0).unwrap();
    let today_target = tz
        .from_local_datetime(&today.and_time(target_time))
        .single()
        .unwrap_or(now);
    if now < today_target {
        return None;
    }
    if !schedule.updated_at.trim().is_empty() {
        if let Ok(updated_dt) = DateTime::parse_from_rfc3339(schedule.updated_at.trim()) {
            if updated_dt > today_target {
                return None;
            }
        }
    }
    let today_str = now.format("%Y-%m-%d").to_string();
    if schedule.last_run_date.as_deref() == Some(today_str.as_str()) {
        None
    } else {
        Some(today_str)
    }
}

pub fn list_schedules_with_next(db: &Database) -> anyhow::Result<Vec<ScheduleRecord>> {
    let now = beijing_now();
    let mut schedules = db.list_schedules()?;
    for s in &mut schedules {
        s.next_run_at = next_schedule_run_for_record(now, s)
            .map(format_beijing_sec)
            .unwrap_or_default();
    }
    Ok(schedules)
}

pub fn current_scheduler_state(
    db: &Database,
    running_now: bool,
) -> anyhow::Result<SchedulerState> {
    let schedules = list_schedules_with_next(db)?;
    let enabled_list: Vec<&ScheduleRecord> = schedules
        .iter()
        .filter(|s| s.enabled && !s.next_run_at.is_empty())
        .collect();
    if let Some(first) = enabled_list
        .iter()
        .min_by(|a, b| a.next_run_at.cmp(&b.next_run_at))
    {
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
        beijing_now(),
        settings.schedule_hour,
        settings.schedule_minute,
    );
    Ok(SchedulerState {
        enabled: !schedules.is_empty() && schedules.iter().any(|s| s.enabled),
        hour: settings.schedule_hour,
        minute: settings.schedule_minute,
        last_run_date,
        next_run_at: format_beijing_sec(next_dt),
        running_now,
    })
}

#[derive(Clone)]
pub struct SchedulerController {
    pub running_now: Arc<AtomicBool>,
    pub running_bots: Arc<Mutex<HashSet<String>>>,
    pub wake_notify: Arc<Notify>,
}

impl Default for SchedulerController {
    fn default() -> Self {
        Self::new()
    }
}

impl SchedulerController {
    pub fn new() -> Self {
        Self {
            running_now: Arc::new(AtomicBool::new(false)),
            running_bots: Arc::new(Mutex::new(HashSet::new())),
            wake_notify: Arc::new(Notify::new()),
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

    pub fn try_acquire_bot(&self, bot_id: &str) -> bool {
        if let Ok(mut guard) = self.running_bots.lock() {
            if guard.contains(bot_id) {
                return false;
            }
            guard.insert(bot_id.to_string());
            true
        } else {
            false
        }
    }

    pub fn release_bot(&self, bot_id: &str) {
        if let Ok(mut guard) = self.running_bots.lock() {
            guard.remove(bot_id);
        }
    }

    pub fn running_bot_ids(&self) -> Vec<String> {
        self.running_bots
            .lock()
            .map(|g| g.iter().cloned().collect())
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
    ensure_initialized(db, paths)?;
    let sched = db
        .get_schedule(schedule_id)?
        .ok_or_else(|| anyhow::anyhow!("定时任务 '{schedule_id}' 不存在"))?;

    let digest_date = date_override.unwrap_or_else(|| beijing_today_str(beijing_now()));
    let mut results = Vec::new();
    let mut any_err = false;
    let mut any_ok = false;

    for bot_id in &sched.bot_ids {
        let Some(bot) = db.get_bot(bot_id)? else {
            continue;
        };
        if !bot.enabled {
            continue;
        }
        if !controller.try_acquire_bot(bot_id) {
            continue;
        }
        let opts = BotRunOptions {
            date: None,
            schedule_id: Some(sched.id.clone()),
            trigger_type: trigger_type.to_string(),
            deliver: true,
            ..BotRunOptions::default()
        };
        let res = run_bot(db, paths, bot_id, &opts).await;
        controller.release_bot(bot_id);
        match res {
            Ok(rec) => {
                if rec.status == "failed" {
                    any_err = true;
                } else {
                    any_ok = true;
                }
                results.push(rec);
            }
            Err(_) => {
                any_err = true;
            }
        }
    }

    let status = if any_err && !any_ok {
        "failed"
    } else if any_err {
        "partial"
    } else {
        "ok"
    };
    let now_iso = format_beijing_sec(beijing_now());
    if trigger_type == "schedule" {
        db.mark_schedule_run(&sched.id, &digest_date, &now_iso, status)?;
    } else {
        db.mark_schedule_manual_run(&sched.id, &now_iso, status)?;
    }
    Ok(results)
}

/// Legacy single-schedule check (kept for compatibility).
pub async fn check_and_run_due<F>(
    db: &Database,
    paths: &RuntimePaths,
    controller: &SchedulerController,
    mut on_complete: F,
) -> Option<anyhow::Result<PipelineRunResult>>
where
    F: FnMut(&PipelineRunResult),
{
    let settings = match db.get_settings() {
        Ok(s) => s,
        Err(e) => return Some(Err(e)),
    };
    if !settings.schedule_enabled {
        return None;
    }
    let last_run = db.get_last_scheduled_run_date().ok().flatten();
    let now = beijing_now();
    let due_date = is_schedule_due(
        now,
        last_run.as_deref(),
        settings.schedule_hour,
        settings.schedule_minute,
    )?;

    if controller
        .running_now
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return None;
    }

    let opts = RunOptions {
        date: Some(due_date.clone()),
        deliver: true,
        ..RunOptions::default()
    };
    let res = run_pipeline(db, paths, &opts).await;
    if let Ok(ref run_res) = res {
        let now_iso = format_beijing_sec(beijing_now());
        let _ = db.set_last_scheduled_run_date(&due_date, &now_iso);
        on_complete(run_res);
    }
    controller.running_now.store(false, Ordering::SeqCst);
    Some(res)
}

#[derive(Debug, Clone)]
pub struct ScheduleTickEvent {
    pub event: String,
    pub schedule_id: String,
    pub runs: Vec<BotRunRecord>,
    pub error: Option<String>,
}

/// Long-running in-process loop executing multi-Bot ScheduleRecords for CLI `daemon` & GUI tray.
pub async fn run_scheduler_loop<F>(
    paths: RuntimePaths,
    controller: SchedulerController,
    mut on_event: F,
) where
    F: FnMut(ScheduleTickEvent) + Send,
{
    loop {
        let mut next_wait_secs: u64 = 15;
        if let Ok(db) = Database::open(&paths.db_path) {
            let _ = ensure_initialized(&db, &paths);
            if let Ok(schedules) = db.list_schedules() {
                let now = beijing_now();
                for sched in schedules {
                    let Some(due_date) = is_schedule_record_due(now, &sched) else {
                        continue;
                    };
                    if controller
                        .running_now
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_err()
                    {
                        continue;
                    }
                    let res = run_schedule_now(
                        &db,
                        &paths,
                        &controller,
                        &sched.id,
                        "schedule",
                        Some(due_date),
                    )
                    .await;
                    controller.running_now.store(false, Ordering::SeqCst);
                    match res {
                        Ok(runs) => {
                            on_event(ScheduleTickEvent {
                                event: "schedule_run_ok".to_string(),
                                schedule_id: sched.id,
                                runs,
                                error: None,
                            });
                        }
                        Err(err) => {
                            on_event(ScheduleTickEvent {
                                event: "schedule_run_err".to_string(),
                                schedule_id: sched.id,
                                runs: Vec::new(),
                                error: Some(err.to_string()),
                            });
                        }
                    }
                }
            }
            if let Ok(refreshed) = db.list_schedules() {
                let now = beijing_now();
                if let Some(earliest_secs) = refreshed
                    .iter()
                    .filter_map(|s| next_schedule_run_for_record(now, s))
                    .map(|dt| (dt - now).num_seconds().max(1) as u64)
                    .min()
                {
                    next_wait_secs = earliest_secs.clamp(1, 15);
                }
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(next_wait_secs)) => {}
            _ = controller.wake_notify.notified() => {}
        }
    }
}
