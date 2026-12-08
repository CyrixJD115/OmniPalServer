//! Time math for the scheduled restart: pure functions over
//! [`RestartSchedule`], so the recurrence is unit-tested without a running
//! supervisor.
//!
//! The recurrence is defined on the WALL CLOCK of the schedule's zone. The
//! anchor is a fixed date at the configured time of day and every restart is
//! `anchor + k * interval` on that wall clock, resolved to an instant with
//! the zone's rules. That keeps "every day at 2 PM" at 2 PM across
//! daylight-saving changes (the interval at the change is an hour shorter or
//! longer), and a time that falls in a spring-forward gap fires the moment
//! the clock jumps past it.

use chrono::offset::LocalResult;
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use super::types::RestartSchedule;

/// `HH:MM` on a 24-hour clock.
pub fn parse_time_of_day(text: &str) -> Option<NaiveTime> {
    let (hour, minute) = text.trim().split_once(':')?;
    if hour.len() != 2
        || minute.len() != 2
        || !hour
            .bytes()
            .chain(minute.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    NaiveTime::from_hms_opt(hour.parse().ok()?, minute.parse().ok()?, 0)
}

/// Minutes before the restart at which a warning is announced, latest
/// first. The configured lead time plus the 5- and 1-minute callouts when
/// they fall inside it; empty when warnings are off.
pub fn warning_offsets(schedule: &RestartSchedule) -> Vec<i64> {
    if schedule.warn_minutes == 0 {
        return Vec::new();
    }
    let mut out: Vec<i64> = Vec::new();
    let lead = schedule.warn_minutes as i64;
    for minutes in [lead, 5, 1] {
        if minutes > 0
            && minutes <= lead
            && minutes < schedule.every_minutes as i64
            && !out.contains(&minutes)
        {
            out.push(minutes);
        }
    }
    out.sort_unstable_by(|a, b| b.cmp(a));
    out
}

/// The announcement for a warning `minutes` before the restart.
pub fn warning_text(schedule: &RestartSchedule, minutes: i64) -> String {
    schedule.message.replace("{m}", &minutes.to_string())
}

/// `(wall-clock anchor, zone, interval in minutes)`.
fn anchor(schedule: &RestartSchedule) -> Option<(NaiveDateTime, Tz, i64)> {
    let time = parse_time_of_day(&schedule.at)?;
    let tz: Tz = schedule.timezone.parse().ok()?;
    let step = schedule.every_minutes as i64;
    if step <= 0 {
        return None;
    }
    Some((
        NaiveDate::from_ymd_opt(2000, 1, 1)?.and_time(time),
        tz,
        step,
    ))
}

/// Resolve a wall-clock time in `tz`, tolerating DST folds and gaps.
fn resolve(tz: Tz, local: NaiveDateTime) -> DateTime<Utc> {
    match tz.from_local_datetime(&local) {
        LocalResult::Single(t) => t.with_timezone(&Utc),
        // Fall back: the first of the two repeats, so the sequence of
        // instants never runs backwards.
        LocalResult::Ambiguous(first, _) => first.with_timezone(&Utc),
        // Spring-forward gap: the wall clock never shows this time; fire
        // when the clock jumps past it (the gap's start plus the skipped
        // remainder).
        LocalResult::None => {
            let mut probe = local;
            for _ in 0..12 {
                probe -= Duration::minutes(15);
                if let LocalResult::Single(t) = tz.from_local_datetime(&probe) {
                    return t.with_timezone(&Utc) + (local - probe);
                }
            }
            tz.from_utc_datetime(&local).with_timezone(&Utc)
        }
    }
}

/// The next scheduled restart strictly after `now`. `None` when the schedule
/// cannot be evaluated (an unparseable time or zone).
pub fn next_run(schedule: &RestartSchedule, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let (anchor, tz, step) = anchor(schedule)?;
    let now_local = now.with_timezone(&tz).naive_local();
    // The latest slot at or before `now` on the wall clock, one step earlier
    // to be safe; stepping forward from there can never skip a slot.
    let mut k = (now_local - anchor).num_minutes() / step - 1;
    loop {
        let candidate = resolve(tz, anchor + Duration::minutes(step * k));
        if candidate > now {
            return Some(candidate);
        }
        k += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(every_minutes: u64, at: &str, timezone: &str) -> RestartSchedule {
        RestartSchedule {
            enabled: true,
            every_minutes,
            at: at.into(),
            timezone: timezone.into(),
            ..RestartSchedule::default()
        }
    }

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn every_six_hours_from_two_pm() {
        let s = schedule(360, "14:00", "UTC");
        assert_eq!(
            next_run(&s, at("2026-12-08T13:00:00Z")),
            Some(at("2026-12-08T14:00:00Z"))
        );
        // Strictly after: a slot that just fired is not returned again.
        assert_eq!(
            next_run(&s, at("2026-12-08T14:00:00Z")),
            Some(at("2026-12-08T20:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-12-08T15:00:00Z")),
            Some(at("2026-12-08T20:00:00Z"))
        );
        // 01:00 sits between the 20:00 and 02:00 slots.
        assert_eq!(
            next_run(&s, at("2026-12-09T01:00:00Z")),
            Some(at("2026-12-09T02:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-12-09T03:00:00Z")),
            Some(at("2026-12-09T08:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-12-09T07:59:59Z")),
            Some(at("2026-12-09T08:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-12-09T08:00:00Z")),
            Some(at("2026-12-09T14:00:00Z"))
        );
    }

    #[test]
    fn the_zone_decides_when_two_pm_is() {
        let s = schedule(720, "14:00", "America/New_York");
        // 2 PM EST is 19:00Z in December; the other slot is 2 AM EST, 07:00Z.
        assert_eq!(
            next_run(&s, at("2026-12-08T18:00:00Z")),
            Some(at("2026-12-08T19:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-12-08T19:00:00Z")),
            Some(at("2026-12-09T07:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-12-09T07:00:00Z")),
            Some(at("2026-12-09T19:00:00Z"))
        );
    }

    #[test]
    fn wall_clock_times_survive_daylight_saving() {
        // Daily at 2 PM in New York across the 2026 spring-forward
        // (March 8) and fall-back (November 1): still 2 PM local, so the
        // real-time gap is 23 h and 25 h respectively.
        let s = schedule(1440, "14:00", "America/New_York");
        assert_eq!(
            next_run(&s, at("2026-03-07T20:00:00Z")),
            Some(at("2026-03-08T18:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-03-08T18:00:00Z")),
            Some(at("2026-03-09T18:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-10-31T18:00:00Z")),
            Some(at("2026-11-01T19:00:00Z"))
        );
        assert_eq!(
            next_run(&s, at("2026-11-01T19:00:00Z")),
            Some(at("2026-11-02T19:00:00Z"))
        );
    }

    #[test]
    fn a_time_in_the_spring_gap_fires_when_the_clock_passes_it() {
        // 02:30 does not exist on 2026-03-08 in New York (02:00 EST jumps to
        // 03:00 EDT): it fires at 03:30 EDT.
        let s = schedule(1440, "02:30", "America/New_York");
        assert_eq!(
            next_run(&s, at("2026-03-07T08:00:00Z")),
            Some(at("2026-03-08T07:30:00Z"))
        );
        // And the next day it is back to 02:30 EDT = 06:30Z.
        assert_eq!(
            next_run(&s, at("2026-03-08T07:30:00Z")),
            Some(at("2026-03-09T06:30:00Z"))
        );
    }

    #[test]
    fn intervals_that_do_not_divide_a_day_stay_evenly_spaced() {
        let s = schedule(420, "14:00", "UTC");
        let mut now = at("2026-12-08T00:00:00Z");
        let mut previous = None;
        for _ in 0..12 {
            let next = next_run(&s, now).unwrap();
            if let Some(p) = previous {
                assert_eq!(
                    next - p,
                    Duration::hours(7),
                    "constant 7 h spacing across days"
                );
            }
            previous = Some(next);
            now = next + Duration::seconds(1);
        }
    }

    #[test]
    fn unevaluable_schedules_yield_no_run() {
        assert!(next_run(&schedule(60, "25:00", "UTC"), at("2026-12-08T00:00:00Z")).is_none());
        assert!(
            next_run(
                &schedule(60, "14:00", "Nowhere/Nothing"),
                at("2026-12-08T00:00:00Z")
            )
            .is_none()
        );
        assert!(parse_time_of_day("2 PM").is_none());
        assert!(parse_time_of_day("14:5").is_none());
        assert_eq!(
            parse_time_of_day(" 14:05 "),
            NaiveTime::from_hms_opt(14, 5, 0)
        );
    }

    #[test]
    fn warnings_lead_the_restart_and_can_be_off() {
        assert_eq!(warning_offsets(&schedule(360, "14:00", "UTC")), [10, 5, 1]);
        let mut s = schedule(30, "14:00", "UTC");
        s.warn_minutes = 3;
        assert_eq!(warning_offsets(&s), [3, 1]);
        s.warn_minutes = 20;
        assert_eq!(warning_offsets(&s), [20, 5, 1]);
        s.warn_minutes = 0;
        assert!(warning_offsets(&s).is_empty());
        s.message = "Restart in {m} min".into();
        assert_eq!(warning_text(&s, 5), "Restart in 5 min");
    }
}
