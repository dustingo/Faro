//! Extended schedules use a minute-specific occurrence key. Existing weekly
//! schedules keep their date keys and the original catch-up semantics.
use crate::models::{SchedulePolicy, ScheduleRecord};
use anyhow::{ensure, Result};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Timelike};

type Time = DateTime<FixedOffset>;
enum Rule { Interval(i64), Once(NaiveDateTime), Calendar(Vec<Vec<u32>>, bool) }

pub fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let (hs, ms) = raw.trim().split_once(':')?;
    if hs.is_empty() || ms.is_empty() || hs.len() > 2 || ms.len() > 2 { return None; }
    let (h, m) = (hs.parse::<u32>().ok()?, ms.parse::<u32>().ok()?);
    (h <= 23 && m <= 59).then_some((h, m))
}

pub fn time_in_active_window(hour: u32, minute: u32, start: Option<&str>, end: Option<&str>) -> bool {
    let (Some(s), Some(e)) = (start.map(str::trim).filter(|v| !v.is_empty()), end.map(str::trim).filter(|v| !v.is_empty())) else {
        return true;
    };
    let (Some((sh, sm)), Some((eh, em))) = (parse_hhmm(s), parse_hhmm(e)) else {
        return true;
    };
    let cur = hour * 60 + minute;
    let lo = sh * 60 + sm;
    let hi = eh * 60 + em;
    if lo <= hi { cur >= lo && cur <= hi } else { cur >= lo || cur <= hi }
}

pub fn parse_ends_at(raw: &str, tz: FixedOffset) -> Option<DateTime<FixedOffset>> {
    let t = raw.trim();
    if t.is_empty() { return None; }
    if let Ok(dt) = DateTime::parse_from_rfc3339(t) { return Some(dt.with_timezone(&tz)); }
    for fmt in ["%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(t, fmt) {
            return tz.from_local_datetime(&ndt).single();
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return tz.from_local_datetime(&d.and_hms_opt(23, 59, 59)?).single();
    }
    None
}

pub fn estimate_runs_per_day(interval_mins: u32, start: Option<&str>, end: Option<&str>) -> Option<u32> {
    if interval_mins == 0 { return None; }
    let (Some(s), Some(e)) = (start.map(str::trim).filter(|v| !v.is_empty()), end.map(str::trim).filter(|v| !v.is_empty())) else {
        return Some((1440 / interval_mins).max(1));
    };
    let ((sh, sm), (eh, em)) = (parse_hhmm(s)?, parse_hhmm(e)?);
    let lo = sh * 60 + sm;
    let hi = eh * 60 + em;
    let span = if lo <= hi { hi - lo } else { 1440 - lo + hi };
    Some((span / interval_mins) + 1)
}

fn field(expr: &str, min: u32, max: u32) -> Result<Vec<u32>> {
    let mut values = Vec::new();
    for part in expr.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((s, n)) => (s, n.parse::<u32>()?),
            None => (part, 1),
        };
        ensure!(step > 0, "Cron 步长必须大于零");
        let (lo, hi) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            (a.parse()?, b.parse()?)
        } else {
            let v = range.parse()?;
            (v, if part.contains('/') { max } else { v })
        };
        ensure!(min <= lo && lo <= hi && hi <= max, "Cron 数值超出 {min} 到 {max}");
        values.extend((lo..=hi).step_by(step as usize));
    }
    values.sort_unstable();
    values.dedup();
    Ok(values)
}

fn parse(raw: &str, hour: u32, minute: u32) -> Result<Rule> {
    let (kind, arg) = raw.split_once(':').ok_or_else(|| anyhow::anyhow!("无效的重复类型"))?;
    let cron = match kind {
        "interval" => {
            let n = arg.parse::<i64>()?;
            ensure!((1..=525600).contains(&n), "间隔应为 1 至 525600 分钟");
            return Ok(Rule::Interval(n));
        }
        "once" => return Ok(Rule::Once(NaiveDateTime::parse_from_str(arg, "%Y-%m-%dT%H:%M")?)),
        "monthly" => format!("{minute} {hour} {} * *", arg.parse::<u32>()?),
        "cron" => arg.to_owned(),
        _ => anyhow::bail!("不支持的重复类型"),
    };
    let parts: Vec<_> = cron.split_whitespace().collect();
    ensure!(parts.len() == 5, "请输入五段 Cron（分 时 日 月 星期）");
    let bounds = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
    let fields = parts.iter().zip(bounds).map(|(s, (a, b))| field(s, a, b)).collect::<Result<_>>()?;
    Ok(Rule::Calendar(fields, parts[2] != "*" && parts[4] != "*"))
}

fn snap(t: Time) -> Time { t.with_second(0).unwrap().with_nanosecond(0).unwrap() }

fn parse_record(s: &ScheduleRecord) -> Option<(Time, Rule)> {
    Some((DateTime::parse_from_rfc3339(&s.updated_at).ok()?, parse(&s.recurrence, s.hour, s.minute).ok()?))
}

impl Rule {
    fn next_in_window(&self, after: Time, anchor: Time, w_start: Option<&str>, w_end: Option<&str>) -> Option<Time> {
        let tz = *after.offset();
        match self {
            Self::Once(t) => tz.from_local_datetime(t).single().filter(|t| *t > after),
            Self::Interval(n) => {
                let start = snap(anchor);
                let steps = ((after - start).num_minutes().max(0) / n).checked_add(1)?;
                // Normalize output offset to `after`'s offset (fixes INV-SCHED-01) & checked math (INV-SCHED-02).
                let mut cand = (start + Duration::minutes(steps.checked_mul(*n)?)).with_timezone(&tz);
                let ws = w_start.map(str::trim).filter(|v| !v.is_empty());
                let we = w_end.map(str::trim).filter(|v| !v.is_empty());
                let (Some((sh, sm)), Some((eh, em))) = (ws.and_then(parse_hhmm), we.and_then(parse_hhmm)) else {
                    return Some(cand);
                };
                let lo = sh * 60 + sm;
                let hi = eh * 60 + em;
                for _ in 0..368 {
                    if (cand - after).num_days() > 366 { return None; }
                    if time_in_active_window(cand.hour(), cand.minute(), ws, we) {
                        return Some(cand);
                    }
                    let cur_mins = cand.hour() * 60 + cand.minute();
                    let next_day = if lo <= hi && cur_mins > hi { cand.date_naive() + Duration::days(1) } else { cand.date_naive() };
                    let target_dt = tz.from_local_datetime(&next_day.and_hms_opt(sh, sm, 0)?).single()?;
                    let delta = (target_dt - start).num_minutes().max(0);
                    let k = (delta + *n - 1) / *n;
                    let jumped = (start + Duration::minutes(k.checked_mul(*n)?)).with_timezone(&tz);
                    cand = if jumped > cand { jumped } else { (cand + Duration::minutes(*n)).with_timezone(&tz) };
                }
                None
            }
            Self::Calendar(f, either) => {
                for offset in 0..=366 * 9 {
                    let day = after.date_naive() + Duration::days(offset);
                    let dom = f[2].contains(&day.day());
                    let wd = day.weekday().num_days_from_sunday();
                    let dow = f[4].contains(&wd) || (wd == 0 && f[4].contains(&7));
                    if !f[3].contains(&day.month()) || !(if *either { dom || dow } else { dom && dow }) {
                        continue;
                    }
                    for &hour in &f[1] {
                        if offset == 0 && hour < after.hour() { continue; }
                        for &minute in &f[0] {
                            if offset == 0 && hour == after.hour() && minute <= after.minute() { continue; }
                            if !time_in_active_window(hour, minute, w_start, w_end) { continue; }
                            return tz.from_local_datetime(&day.and_hms_opt(hour, minute, 0)?).single();
                        }
                    }
                }
                None
            }
        }
    }
}

pub fn validate(raw: &str, hour: u32, minute: u32, now: &str) -> Result<()> {
    if raw.is_empty() { return Ok(()); }
    let t = DateTime::parse_from_rfc3339(now)?;
    ensure!(parse(raw, hour, minute)?.next_in_window(t, t, None, None).is_some(), "请设置未来时间或有效的 Cron 日期");
    Ok(())
}

pub fn validate_policy(raw: &str, hour: u32, minute: u32, now: &str, policy: &SchedulePolicy) -> Result<()> {
    let t = DateTime::parse_from_rfc3339(now)?;
    let ws = policy.active_start.as_deref().map(str::trim).filter(|v| !v.is_empty());
    let we = policy.active_end.as_deref().map(str::trim).filter(|v| !v.is_empty());
    ensure!(ws.is_some() == we.is_some(), "活跃时间窗需要同时填写开始和结束时间");
    if let (Some(s), Some(e)) = (ws, we) {
        ensure!(parse_hhmm(s).is_some(), "活跃开始时间格式无效（需 HH:MM）");
        ensure!(parse_hhmm(e).is_some(), "活跃结束时间格式无效（需 HH:MM）");
    }
    ensure!(matches!(policy.missed_policy.trim(), "" | "skip" | "run_once"), "不支持的漏跑策略");
    if let Some(ea) = policy.ends_at.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        if !raw.starts_with("once:") {
            let end_dt = parse_ends_at(ea, *t.offset()).ok_or_else(|| anyhow::anyhow!("截止时间格式无效（需 YYYY-MM-DD HH:MM）"))?;
            ensure!(end_dt > t, "截止时间必须晚于当前时间");
        }
    }
    if !raw.is_empty() {
        let rule = parse(raw, hour, minute)?;
        let next_t = rule.next_in_window(t, t, ws, we).ok_or_else(|| anyhow::anyhow!("请设置未来时间或有效的 Cron 日期"))?;
        if let Some(ea) = policy.ends_at.as_deref().map(str::trim).filter(|v| !v.is_empty() && !raw.starts_with("once:")) {
            if let Some(end_dt) = parse_ends_at(ea, *t.offset()) {
                ensure!(next_t <= end_dt, "截止时间早于首次触发时间");
            }
        }
    }
    Ok(())
}

pub fn next(now: Time, s: &ScheduleRecord) -> Option<Time> {
    let tz = *now.offset();
    let end_dt = s.ends_at.as_deref().and_then(|raw| parse_ends_at(raw, tz));
    if end_dt.is_some_and(|e| now >= e) { return None; }
    let (anchor, rule) = parse_record(s)?;
    let effective_after = match s.backoff_until.as_deref().and_then(|raw| DateTime::parse_from_rfc3339(raw).ok()).map(|d| d.with_timezone(&tz)) {
        Some(bk) if bk > now => bk - Duration::seconds(1),
        _ => now,
    };
    let cand = rule.next_in_window(effective_after, anchor, s.active_start.as_deref(), s.active_end.as_deref())?;
    if end_dt.is_some_and(|e| cand > e) { None } else { Some(cand) }
}

pub fn due(now: Time, s: &ScheduleRecord, hours: u32) -> Option<String> {
    let tz = *now.offset();
    let end_dt = s.ends_at.as_deref().and_then(|raw| parse_ends_at(raw, tz));
    if end_dt.is_some_and(|e| now >= e) { return None; }
    if let Some(bk) = s.backoff_until.as_deref().and_then(|raw| DateTime::parse_from_rfc3339(raw).ok()) {
        if now < bk.with_timezone(&tz) { return None; }
    }
    let (anchor, rule) = parse_record(s)?;
    let (ws, we) = (s.active_start.as_deref(), s.active_end.as_deref());
    let earliest = match s.missed_policy.trim() {
        "skip" => (snap(now) - Duration::minutes(2)).max(anchor),
        "run_once" => (snap(now) - Duration::hours(hours.max(24).min(48) as i64)).max(anchor),
        _ => (snap(now) - Duration::hours(hours.min(48) as i64)).max(anchor),
    };
    // Coalesce missed ticks; never replay a backlog of side effects.
    let mut at = rule.next_in_window(earliest - Duration::seconds(1), anchor, ws, we)?;
    if at < earliest { at = rule.next_in_window(at, anchor, ws, we)?; }
    if at > now { return None; }
    if !matches!(rule, Rule::Once(_)) {
        let mut high = snap(now);
        while high > at {
            let pivot = at + Duration::minutes((high - at).num_minutes() / 2);
            if let Some(later) = rule.next_in_window(pivot, anchor, ws, we).filter(|t| *t <= now) { at = later; } else { high = pivot; }
        }
    }
    if end_dt.is_some_and(|e| at > e) { return None; }
    let key = at.format("%Y-%m-%dT%H:%M").to_string();
    (!s.last_run_date.as_ref().is_some_and(|last| last >= &key)).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: &str) -> Time {
        DateTime::parse_from_rfc3339(s).unwrap()
    }
    #[test]
    fn calendar_slots() {
        let a = t("2026-12-01T11:05:09+08:00");
        for (raw, expected) in [
            ("interval:15", "2026-12-01T11:20:00+08:00"),
            ("interval:120", "2026-12-01T13:05:00+08:00"),
            ("monthly:31", "2026-12-31T09:00:00+08:00"),
            ("once:2027-02-11T08:00", "2027-02-11T08:00:00+08:00"),
            ("cron:*/10 9-18 * * 1,2,3", "2026-12-01T11:10:00+08:00"),
        ] {
            assert_eq!(parse(raw, 9, 0).unwrap().next_in_window(a, a, None, None), Some(t(expected)));
        }
        for invalid in [
            "interval:0",
            "monthly:32",
            "cron:0 0 31 2 *",
            "cron:*/0 * * * *",
            "once:2020-01-01T10:00",
        ] {
            assert!(validate(invalid, 9, 0, &a.to_rfc3339()).is_err());
        }
    }

    #[test]
    fn active_window_missed_policy_and_ends_at_behave_cleanly() {
        assert_eq!(estimate_runs_per_day(60, Some("09:00"), Some("18:00")), Some(10));
        assert_eq!(estimate_runs_per_day(60, Some("22:00"), Some("02:00")), Some(5));
        assert!(time_in_active_window(23, 30, Some("22:00"), Some("06:00")));
        assert!(time_in_active_window(5, 59, Some("22:00"), Some("06:00")));
        assert!(!time_in_active_window(12, 0, Some("22:00"), Some("06:00")));

        // Daytime window jumps past 18:00 to next day 09:00 without spinning.
        let s_day = ScheduleRecord {
            id: "w".into(), name: "W".into(), enabled: true, hour: 9, minute: 0,
            recurrence: "interval:60".into(), updated_at: "2026-12-01T08:00:00+08:00".into(),
            active_start: Some("09:00".into()), active_end: Some("18:00".into()),
            ..Default::default()
        };
        assert_eq!(next(t("2026-12-01T18:30:00+08:00"), &s_day), Some(t("2026-12-02T09:00:00+08:00")));

        // Missed policy "skip" ignores >2m late ticks; "run_once" coalesces and fires.
        let s_skip = ScheduleRecord {
            missed_policy: "skip".into(),
            recurrence: "interval:30".into(),
            updated_at: "2026-12-01T08:00:00+08:00".into(),
            enabled: true,
            ..Default::default()
        };
        assert_eq!(due(t("2026-12-01T09:05:00+08:00"), &s_skip, 6), None);
        assert_eq!(due(t("2026-12-01T09:01:00+08:00"), &s_skip, 6).as_deref(), Some("2026-12-01T09:00"));

        let mut s_once = s_skip.clone();
        s_once.missed_policy = "run_once".into();
        assert_eq!(due(t("2026-12-01T09:10:00+08:00"), &s_once, 0).as_deref(), Some("2026-12-01T09:00"));

        // ends_at cuts off next() and due().
        let mut s_end = s_day.clone();
        s_end.ends_at = Some("2026-12-01T12:00".into());
        assert_eq!(next(t("2026-12-01T12:00:00+08:00"), &s_end), None);
        assert_eq!(due(t("2026-12-01T12:01:00+08:00"), &s_end, 6), None);

        // validate_policy rejects unpaired window or past ends_at.
        let bad_win = SchedulePolicy { active_start: Some("09:00".into()), ..Default::default() };
        assert!(validate_policy("interval:60", 9, 0, "2026-12-01T08:00:00+08:00", &bad_win).is_err());
        let past_end = SchedulePolicy { ends_at: Some("2026-12-01T07:00".into()), ..Default::default() };
        assert!(validate_policy("interval:60", 9, 0, "2026-12-01T08:00:00+08:00", &past_end).is_err());
    }
}
