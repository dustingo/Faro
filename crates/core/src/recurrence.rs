//! Extended schedules use a minute-specific occurrence key. Existing weekly
//! schedules keep their date keys and the original catch-up semantics.
use crate::models::ScheduleRecord;
use anyhow::{ensure, Result};
use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDateTime, TimeZone, Timelike};

type Time = DateTime<FixedOffset>;
enum Rule {
    Interval(i64),
    Once(NaiveDateTime),
    Calendar(Vec<Vec<u32>>, bool),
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
        ensure!(
            min <= lo && lo <= hi && hi <= max,
            "Cron 数值超出 {min} 到 {max}"
        );
        values.extend((lo..=hi).step_by(step as usize));
    }
    values.sort_unstable();
    values.dedup();
    Ok(values)
}

fn parse(raw: &str, hour: u32, minute: u32) -> Result<Rule> {
    let (kind, arg) = raw
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("无效的重复类型"))?;
    let cron = match kind {
        "interval" => {
            let n = arg.parse::<i64>()?;
            ensure!((1..=525600).contains(&n), "间隔应为 1 至 525600 分钟");
            return Ok(Rule::Interval(n));
        }
        "once" => {
            return Ok(Rule::Once(NaiveDateTime::parse_from_str(
                arg,
                "%Y-%m-%dT%H:%M",
            )?))
        }
        "monthly" => format!("{minute} {hour} {} * *", arg.parse::<u32>()?),
        "cron" => arg.to_owned(),
        _ => anyhow::bail!("不支持的重复类型"),
    };
    let parts: Vec<_> = cron.split_whitespace().collect();
    ensure!(parts.len() == 5, "请输入五段 Cron（分 时 日 月 星期）");
    let fields = parts
        .iter()
        .zip([(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)])
        .map(|(s, (a, b))| field(s, a, b))
        .collect::<Result<_>>()?;
    Ok(Rule::Calendar(fields, parts[2] != "*" && parts[4] != "*"))
}

fn snap(t: Time) -> Time {
    t.with_second(0).unwrap().with_nanosecond(0).unwrap()
}

impl Rule {
    fn next(&self, after: Time, anchor: Time) -> Option<Time> {
        let tz = *after.offset();
        match self {
            Self::Once(t) => tz.from_local_datetime(t).single().filter(|t| *t > after),
            Self::Interval(n) => {
                let start = snap(anchor);
                let elapsed = (after - start).num_minutes().max(0);
                let steps = (elapsed / n).checked_add(1)?;
                let delta_mins = steps.checked_mul(*n)?;
                // Normalize output offset to `after`'s offset (fixes INV-SCHED-01 mixed-offset sort)
                Some((start + Duration::minutes(delta_mins)).with_timezone(&tz))
            }
            Self::Calendar(f, either) => {
                for offset in 0..=366 * 9 {
                    let day = after.date_naive() + Duration::days(offset);
                    let dom = f[2].contains(&day.day());
                    let wd = day.weekday().num_days_from_sunday();
                    let dow = f[4].contains(&wd) || (wd == 0 && f[4].contains(&7));
                    if !f[3].contains(&day.month())
                        || !(if *either { dom || dow } else { dom && dow })
                    {
                        continue;
                    }
                    for &hour in &f[1] {
                        if offset == 0 && hour < after.hour() {
                            continue;
                        }
                        for &minute in &f[0] {
                            if offset == 0 && hour == after.hour() && minute <= after.minute() {
                                continue;
                            }
                            return tz
                                .from_local_datetime(&day.and_hms_opt(hour, minute, 0)?)
                                .single();
                        }
                    }
                }
                None
            }
        }
    }
}

pub fn validate(raw: &str, hour: u32, minute: u32, now: &str) -> Result<()> {
    if raw.is_empty() {
        return Ok(());
    }
    let t = DateTime::parse_from_rfc3339(now)?;
    let rule = parse(raw, hour, minute)?;
    ensure!(
        rule.next(t, t).is_some(),
        "请设置未来时间或有效的 Cron 日期"
    );
    Ok(())
}

pub fn next(now: Time, s: &ScheduleRecord) -> Option<Time> {
    let anchor = DateTime::parse_from_rfc3339(&s.updated_at).ok()?;
    parse(&s.recurrence, s.hour, s.minute)
        .ok()?
        .next(now, anchor)
}

pub fn due(now: Time, s: &ScheduleRecord, hours: u32) -> Option<String> {
    let anchor = DateTime::parse_from_rfc3339(&s.updated_at).ok()?;
    let rule = parse(&s.recurrence, s.hour, s.minute).ok()?;
    let earliest = (snap(now) - Duration::hours(hours.min(48) as i64)).max(anchor);
    // Coalesce missed ticks; never replay a backlog of side effects.
    let mut at = rule.next(earliest - Duration::seconds(1), anchor)?;
    if at < earliest {
        at = rule.next(at, anchor)?;
    }
    if at > now {
        return None;
    }
    if let Rule::Interval(n) = rule {
        at += Duration::minutes((now - at).num_minutes() / n * n);
    } else if let Rule::Calendar(..) = rule {
        // Binary search the last slot in the allowed catch-up window.
        let mut high = snap(now);
        while high > at {
            let pivot = at + Duration::minutes((high - at).num_minutes() / 2);
            if let Some(later) = rule.next(pivot, anchor).filter(|t| *t <= now) {
                at = later;
            } else {
                high = pivot;
            }
        }
    }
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
            assert_eq!(parse(raw, 9, 0).unwrap().next(a, a), Some(t(expected)));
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
}
