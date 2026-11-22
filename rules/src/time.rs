//! The one rules function: may this person use the screen right now, and if
//! so until when?
//!
//! The server uses it to show "time left"; the agent uses it to decide when
//! to lock. Both call [`evaluate`] with the same inputs and get the same
//! answer.
//!
//! ## Semantics (these are promises — keep them)
//!
//! * **No window means no restriction.** A weekday without an allowed-hours
//!   window of its own is unrestricted. Only a day that *has* a window is
//!   limited to its windows.
//! * **A window ending at `00:00` ends at midnight** (24:00), and
//!   `00:00 – 00:00` is the whole day.
//! * **A window whose end is before its start crosses midnight**: Friday
//!   `20:00 – 01:00` allows Friday 20:00–24:00 *and* Saturday 00:00–01:00. The
//!   tail never makes Saturday a restricted day on its own.
//! * **An empty or unreadable window is ignored — it never locks anyone out.**
//!   The server refuses these on save ([`validate`]); the agent still won't
//!   turn one into a 24/7 lock if an old document carries it.
//! * **Bedtime** is every night, may cross midnight; a bedtime covering the
//!   whole day is invalid and ignored for the same reason.
//! * **Daily limit `0` means no limit**, never "0 left of 0". The budget is
//!   `limit + granted`; it resets at local midnight.
//! * **An override beats the limit, bedtime and allowed hours** (a parent's
//!   explicit "unlock until 18:00"). Time used during it still counts.
//! * **A pause beats everything**, including an override.
//!
//! [`evaluate`] walks forward minute by minute — every rule changes only on a
//! minute boundary — as if the person keeps using the screen, until something
//! stops them or 48 hours pass.

use crate::Rules;
use chrono::{DateTime, Datelike, Duration, NaiveDateTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

/// How far ahead [`evaluate`] looks for the next stop.
pub const HORIZON_HOURS: i64 = 48;

const DAY_MIN: u16 = 24 * 60;

/// Why a person is (or will be) stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The day's budget (limit + granted) is used up.
    Limit,
    /// Inside bedtime.
    Bedtime,
    /// The day has allowed hours and now is outside all of them.
    OutsideHours,
    /// A parent paused this person.
    Paused,
}

/// The answer. All times are in the caller's time zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict<Tz: TimeZone> {
    /// May the person use the screen right now?
    pub allowed: bool,
    /// Why they are stopped now, or why the next stop will happen.
    pub reason: Option<StopReason>,
    /// When the (next) stop lands; `now` when stopped; `None` = nothing stops
    /// them within the horizon.
    pub stop_at: Option<DateTime<Tz>>,
    /// Whole minutes until `stop_at`, rounded up; `Some(0)` when stopped.
    pub minutes_left: Option<u32>,
    /// When stopped: the first moment they could use the screen again with
    /// nobody doing anything (bedtime ends, the window opens, midnight).
    pub resume_at: Option<DateTime<Tz>>,
    /// Today's budget left (limit + granted − used) in seconds; `None` = no
    /// daily limit. This is the number the ring shows.
    pub budget_left_secs: Option<u64>,
}

/// What [`evaluate`] needs to know about the person's day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Day {
    /// Seconds of screen time used today, across all their computers.
    pub used_secs: u64,
    /// Seconds granted on top of the limit today ("+30 min").
    pub granted_secs: u64,
}

/// The one rules function. Pure: no clock, no I/O.
///
/// `override_until` is the end of a parent's override (ignored unless in the
/// future); `paused` is a parent's pause.
pub fn evaluate<Tz: TimeZone>(
    rules: &Rules,
    now: &DateTime<Tz>,
    day: Day,
    override_until: Option<&DateTime<Tz>>,
    paused: bool,
) -> Verdict<Tz> {
    let c = Compiled::new(rules);
    let limit = c.limit_secs();
    let budget_left_secs =
        limit.map(|l| (l + day.granted_secs as i64 - day.used_secs as i64).max(0) as u64);
    let ov_end = override_until.filter(|u| *u > now).cloned();

    let stopped = |reason: StopReason, resume_at: Option<DateTime<Tz>>| Verdict {
        allowed: false,
        reason: Some(reason),
        stop_at: Some(now.clone()),
        minutes_left: Some(0),
        resume_at,
        budget_left_secs,
    };
    let stops_later = |reason: StopReason, at: DateTime<Tz>| Verdict {
        allowed: true,
        reason: Some(reason),
        minutes_left: Some(minutes_until(now, &at)),
        stop_at: Some(at),
        resume_at: None,
        budget_left_secs,
    };

    if paused {
        return stopped(StopReason::Paused, None);
    }

    let horizon = now.clone() + Duration::hours(HORIZON_HOURS);
    let mut t = now.clone();
    // Milliseconds, so a stop computed far ahead and one computed in its last
    // minute land on the same second.
    let mut used = day.used_secs as i64 * 1000;
    let mut budget = limit.map(|l| (l + day.granted_secs as i64) * 1000);
    loop {
        let in_override = ov_end.as_ref().is_some_and(|e| t < *e);
        if !in_override {
            let reason = c
                .clock_reason(&t.naive_local())
                .or_else(|| budget.filter(|b| used >= *b).map(|_| StopReason::Limit));
            if let Some(reason) = reason {
                return if t == *now {
                    stopped(reason, c.resume_at(now, day, limit))
                } else {
                    stops_later(reason, t)
                };
            }
        }
        if t >= horizon {
            break;
        }
        let mut next = next_minute(&t);
        if let Some(e) = ov_end.as_ref().filter(|e| **e > t && **e < next) {
            next = e.clone();
        }
        if next > horizon {
            next = horizon.clone();
        }
        // The budget can run out mid-minute.
        if let (false, Some(b)) = (in_override, budget) {
            let at = t.clone() + Duration::milliseconds(b - used);
            if at < next {
                return stops_later(StopReason::Limit, at);
            }
        }
        used += (next.clone() - t.clone()).num_milliseconds();
        if next.date_naive() != t.date_naive() {
            // Midnight: a fresh day and a fresh budget.
            used = 0;
            budget = limit.map(|l| l * 1000);
        }
        t = next;
    }
    Verdict {
        allowed: true,
        reason: None,
        stop_at: None,
        minutes_left: None,
        resume_at: None,
        budget_left_secs,
    }
}

/// Check allowed hours, bedtime and the limit before saving.
pub fn validate(r: &Rules) -> Result<(), String> {
    if r.daily_limit_minutes > u32::from(DAY_MIN) {
        return Err(format!(
            "the daily limit is {} minutes — a day only has {DAY_MIN}",
            r.daily_limit_minutes
        ));
    }
    for w in &r.allowed_hours {
        let label = format!("allowed hours {} – {}", w.start, w.end);
        if parse_hm(&w.start).is_none() || parse_hm(&w.end).is_none() {
            return Err(format!("{label}: times must be HH:MM, like 07:30"));
        }
        if w.days.is_empty() {
            return Err(format!("{label}: pick at least one day"));
        }
        if let Some(d) = w.days.iter().find(|d| **d > 6) {
            return Err(format!(
                "{label}: day {d} doesn't exist (0 = Sunday … 6 = Saturday)"
            ));
        }
        if span(&w.start, &w.end).is_none() {
            return Err(format!(
                "{label}: start and end are the same, so the window is empty"
            ));
        }
    }
    if let Some(b) = &r.bedtime {
        let label = format!("bedtime {} – {}", b.start, b.end);
        if parse_hm(&b.start).is_none() || parse_hm(&b.end).is_none() {
            return Err(format!("{label}: times must be HH:MM, like 21:00"));
        }
        match span(&b.start, &b.end) {
            None | Some((0, DAY_MIN)) => {
                return Err(format!("{label}: that bedtime covers the whole day"))
            }
            _ => {}
        }
    }
    for (app, min) in &r.app_limits {
        if *min > u32::from(DAY_MIN) {
            return Err(format!("{app}: {min} minutes — a day only has {DAY_MIN}"));
        }
    }
    Ok(())
}

/// Parse `"HH:MM"` into minutes after midnight.
pub fn parse_hm(s: &str) -> Option<u16> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// `start`/`end` as minutes with `end` in `1..=1440` (`00:00` = midnight at
/// the end). `None` when unreadable or empty (`00:00 – 00:00` is the whole day).
fn span(start: &str, end: &str) -> Option<(u16, u16)> {
    let s = parse_hm(start)?;
    let e = match parse_hm(end)? {
        0 => DAY_MIN,
        e => e,
    };
    (s != e).then_some((s, e))
}

fn minutes_until<Tz: TimeZone>(a: &DateTime<Tz>, b: &DateTime<Tz>) -> u32 {
    let secs = (b.clone() - a.clone()).num_seconds().max(0);
    u32::try_from((secs + 59) / 60).unwrap_or(u32::MAX)
}

/// The next whole minute strictly after `t` (every real UTC offset is whole
/// minutes, so local minute boundaries are UTC ones).
fn next_minute<Tz: TimeZone>(t: &DateTime<Tz>) -> DateTime<Tz> {
    let ts = t.timestamp();
    let next = ts - ts.rem_euclid(60) + 60;
    t.timezone()
        .timestamp_opt(next, 0)
        .single()
        .unwrap_or_else(|| t.clone() + Duration::seconds(60 - ts.rem_euclid(60)))
}

/// The clock rules, parsed once.
struct Compiled {
    limit_min: u32,
    /// Per weekday (0 = Sunday): does the day have allowed hours at all?
    restricted: [bool; 7],
    /// Per weekday: allowed `[start, end)` spans, own windows plus the
    /// after-midnight tails of the previous day's crossing windows.
    allowed: [Vec<(u16, u16)>; 7],
    /// Bedtime as spans within one day (a crossing bedtime is two spans).
    bedtime: Vec<(u16, u16)>,
}

impl Compiled {
    fn new(r: &Rules) -> Self {
        let mut restricted = [false; 7];
        let mut allowed: [Vec<(u16, u16)>; 7] = Default::default();
        for w in &r.allowed_hours {
            let Some((s, e)) = span(&w.start, &w.end) else {
                continue; // an empty or unreadable window never locks anyone out
            };
            for d in w.days.iter().filter(|d| **d < 7).map(|d| *d as usize) {
                restricted[d] = true;
                if s < e {
                    allowed[d].push((s, e));
                } else {
                    allowed[d].push((s, DAY_MIN));
                    allowed[(d + 1) % 7].push((0, e));
                }
            }
        }
        let bedtime = match r.bedtime.as_ref().and_then(|b| span(&b.start, &b.end)) {
            Some((0, DAY_MIN)) | None => Vec::new(), // a whole-day bedtime is never honoured
            Some((s, e)) if s < e => vec![(s, e)],
            Some((s, e)) => vec![(s, DAY_MIN), (0, e)],
        };
        Compiled {
            limit_min: r.daily_limit_minutes,
            restricted,
            allowed,
            bedtime,
        }
    }

    fn limit_secs(&self) -> Option<i64> {
        (self.limit_min > 0).then(|| i64::from(self.limit_min) * 60)
    }

    fn clock_reason(&self, t: &NaiveDateTime) -> Option<StopReason> {
        let m = (t.hour() * 60 + t.minute()) as u16;
        let inside = |spans: &[(u16, u16)]| spans.iter().any(|(s, e)| m >= *s && m < *e);
        if inside(&self.bedtime) {
            return Some(StopReason::Bedtime);
        }
        let d = t.weekday().num_days_from_sunday() as usize;
        (self.restricted[d] && !inside(&self.allowed[d])).then_some(StopReason::OutsideHours)
    }

    /// First moment after `now` a stopped person could use the screen again
    /// with no further use and nobody doing anything.
    fn resume_at<Tz: TimeZone>(
        &self,
        now: &DateTime<Tz>,
        day: Day,
        limit: Option<i64>,
    ) -> Option<DateTime<Tz>> {
        let horizon = now.clone() + Duration::hours(HORIZON_HOURS);
        let mut spent = limit.is_some_and(|l| day.used_secs as i64 >= l + day.granted_secs as i64);
        let (mut prev, mut t) = (now.clone(), next_minute(now));
        while t <= horizon {
            if t.date_naive() != prev.date_naive() {
                spent = false; // midnight resets the budget
            }
            if !spent && self.clock_reason(&t.naive_local()).is_none() {
                return Some(t);
            }
            prev = t.clone();
            t = next_minute(&t);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bedtime, Window};
    use chrono::FixedOffset;

    fn at(d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
        // 2026-11-16 is a Monday.
        FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 11, d, h, mi, 0)
            .unwrap()
    }
    fn win(days: &[u8], s: &str, e: &str) -> Window {
        Window {
            days: days.to_vec(),
            start: s.into(),
            end: e.into(),
        }
    }
    fn used(min: u64) -> Day {
        Day {
            used_secs: min * 60,
            granted_secs: 0,
        }
    }

    #[test]
    fn no_rules_never_stop() {
        let v = evaluate(&Rules::default(), &at(16, 10, 0), used(500), None, false);
        assert!(v.allowed && v.stop_at.is_none() && v.budget_left_secs.is_none());
    }

    #[test]
    fn limit_counts_down_and_stops() {
        let r = Rules {
            daily_limit_minutes: 60,
            ..Default::default()
        };
        let v = evaluate(&r, &at(16, 10, 0), used(45), None, false);
        assert_eq!(
            (v.allowed, v.minutes_left, v.reason),
            (true, Some(15), Some(StopReason::Limit))
        );
        let v = evaluate(&r, &at(16, 10, 0), used(60), None, false);
        assert!(!v.allowed);
        assert_eq!(v.resume_at, Some(at(17, 0, 0)), "budget resets at midnight");
    }

    #[test]
    fn grants_extend_the_budget() {
        let r = Rules {
            daily_limit_minutes: 60,
            ..Default::default()
        };
        let d = Day {
            used_secs: 60 * 60,
            granted_secs: 30 * 60,
        };
        assert_eq!(
            evaluate(&r, &at(16, 10, 0), d, None, false).minutes_left,
            Some(30)
        );
    }

    #[test]
    fn crossing_window_tail_belongs_to_next_day_without_restricting_it() {
        // Friday 20:00 – 01:00. 2026-11-20 is Friday.
        let r = Rules {
            allowed_hours: vec![win(&[5], "20:00", "01:00")],
            ..Default::default()
        };
        assert!(
            evaluate(&r, &at(21, 0, 30), used(0), None, false).allowed,
            "Sat 00:30 in the tail"
        );
        assert!(
            evaluate(&r, &at(21, 14, 0), used(0), None, false).allowed,
            "Saturday is unrestricted"
        );
        assert!(
            !evaluate(&r, &at(20, 19, 0), used(0), None, false).allowed,
            "Friday before the window"
        );
    }

    #[test]
    fn bedtime_crosses_midnight() {
        let r = Rules {
            bedtime: Some(Bedtime {
                start: "21:00".into(),
                end: "07:00".into(),
            }),
            ..Default::default()
        };
        let v = evaluate(&r, &at(16, 22, 0), used(0), None, false);
        assert_eq!((v.allowed, v.reason), (false, Some(StopReason::Bedtime)));
        assert_eq!(v.resume_at, Some(at(17, 7, 0)));
        assert!(evaluate(&r, &at(16, 7, 0), used(0), None, false).allowed);
    }

    #[test]
    fn whole_day_bedtime_or_empty_window_never_locks() {
        let r = Rules {
            bedtime: Some(Bedtime {
                start: "07:00".into(),
                end: "07:00".into(),
            }),
            allowed_hours: vec![win(&[1], "15:00", "15:00"), win(&[1], "late", "19:00")],
            ..Default::default()
        };
        assert!(evaluate(&r, &at(16, 3, 0), used(0), None, false).allowed);
        assert!(validate(&r).is_err());
    }

    #[test]
    fn override_beats_rules_but_pause_beats_override() {
        let r = Rules {
            daily_limit_minutes: 10,
            ..Default::default()
        };
        let until = at(16, 18, 0);
        let v = evaluate(&r, &at(16, 17, 0), used(10), Some(&until), false);
        assert_eq!((v.allowed, v.minutes_left), (true, Some(60)));
        assert!(!evaluate(&r, &at(16, 17, 0), used(0), Some(&until), true).allowed);
    }

    #[test]
    fn shared_vectors_agree() {
        let v: serde_json::Value =
            serde_json::from_str(include_str!("../tests/vectors.json")).unwrap();
        for w in v["windows"].as_array().unwrap() {
            let r = Rules {
                allowed_hours: vec![win(
                    &[1],
                    w["start"].as_str().unwrap(),
                    w["end"].as_str().unwrap(),
                )],
                ..Default::default()
            };
            assert_eq!(validate(&r).is_ok(), w["valid"].as_bool().unwrap(), "{w}");
        }
        for b in v["bedtimes"].as_array().unwrap() {
            let r = Rules {
                bedtime: Some(Bedtime {
                    start: b["start"].as_str().unwrap().into(),
                    end: b["end"].as_str().unwrap().into(),
                }),
                ..Default::default()
            };
            assert_eq!(validate(&r).is_ok(), b["valid"].as_bool().unwrap(), "{b}");
        }
    }
}
