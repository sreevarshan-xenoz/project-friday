//! Quiet hours (switch: `learned-quiet`): a daily window, set by the person
//! (`friday quiet hours 22:00-07:00`), during which FRIDAY holds back
//! questions like it does on a call. FRIDAY never sets it by itself: it
//! counts, per hour band and day, the times the person turned quiet on or
//! dismissed a notice (counts only, no content) and, once, offers a window in
//! the brief when the same band shows up on three different days.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

const DAYS_NEEDED: usize = 3;
const KEEP_DAYS: i64 = 30;

#[derive(Debug, Default, Serialize, Deserialize)]
struct Learn {
    /// hour band -> day (`YYYY-MM-DD`) -> weight (quiet on counts 2, a dismissal 1).
    bands: BTreeMap<u32, BTreeMap<String, u32>>,
    offered: bool,
}

fn learn_file(dir: &Path) -> PathBuf {
    dir.join("quiet-learn.json")
}

fn hours_file(dir: &Path) -> PathBuf {
    dir.join("quiet-hours.json")
}

fn load(dir: &Path) -> Learn {
    std::fs::read(learn_file(dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, l: &Learn) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(learn_file(dir), serde_json::to_vec(l).unwrap_or_default())
}

/// Count one explicit act (`on`: quiet turned on; otherwise a dismissal).
pub fn record(dir: &Path, quiet_on: bool, at: NaiveDateTime) -> std::io::Result<()> {
    let mut l = load(dir);
    let day = at.date().to_string();
    let cutoff = (at.date() - chrono::Duration::days(KEEP_DAYS)).to_string();
    *l.bands
        .entry(at.hour())
        .or_default()
        .entry(day)
        .or_default() += if quiet_on { 2 } else { 1 };
    for days in l.bands.values_mut() {
        days.retain(|d, _| *d >= cutoff);
    }
    l.bands.retain(|_, d| !d.is_empty());
    save(dir, &l)
}

/// `HH:MM-HH:MM` as minutes of the day.
pub fn parse(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.split_once('-')?;
    let m = |t: &str| {
        let (h, m) = t.trim().split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let (a, b) = (m(a)?, m(b)?);
    (a != b).then_some((a, b))
}

pub fn clock(m: u32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn set(dir: &Path, window: Option<(u32, u32)>) -> std::io::Result<()> {
    match window {
        Some(w) => {
            std::fs::create_dir_all(dir)?;
            std::fs::write(hours_file(dir), serde_json::to_vec(&w).unwrap_or_default())
        }
        None => match std::fs::remove_file(hours_file(dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

pub fn get(dir: &Path) -> Option<(u32, u32)> {
    serde_json::from_slice(&std::fs::read(hours_file(dir)).ok()?).ok()
}

/// Whether `minute` (of the day) falls inside the window, which may wrap
/// past midnight.
pub fn inside(w: (u32, u32), minute: u32) -> bool {
    if w.0 < w.1 {
        minute >= w.0 && minute < w.1
    } else {
        minute >= w.0 || minute < w.1
    }
}

/// Whether the person's quiet hours hold questions back at `at`.
pub fn holding(dir: &Path, at: NaiveDateTime) -> bool {
    crate::features::on("learned-quiet")
        && get(dir).is_some_and(|w| inside(w, at.hour() * 60 + at.minute()))
}

/// The one-time offer for the brief, when no hours are set and an hour band
/// has three days of explicit quiet acts. Marks it offered.
pub fn suggestion(dir: &Path) -> Option<String> {
    if !crate::features::on("learned-quiet") || get(dir).is_some() {
        return None;
    }
    let mut l = load(dir);
    if l.offered {
        return None;
    }
    let band = l
        .bands
        .iter()
        .find(|(_, days)| days.values().filter(|n| **n >= 2).count() >= DAYS_NEEDED)
        .map(|(h, _)| *h)?;
    l.offered = true;
    save(dir, &l).ok()?;
    let (from, to) = (band * 60, (band + 8) % 24 * 60);
    Some(format!(
        "You often go quiet around {}. Make {}-{} quiet? friday quiet hours {}-{}",
        clock(from),
        clock(from),
        clock(to),
        clock(from),
        clock(to)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, h: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, day)
            .unwrap()
            .and_hms_opt(h, 30, 0)
            .unwrap()
    }

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-quiet-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn window_parses_and_wraps_midnight() {
        let w = parse("22:00-07:00").unwrap();
        assert!(inside(w, 23 * 60) && inside(w, 6 * 60 + 59));
        assert!(!inside(w, 7 * 60) && !inside(w, 12 * 60));
        assert_eq!(parse("9:15-10:00"), Some((555, 600)));
        assert!(parse("25:00-07:00").is_none() && parse("22:00-22:00").is_none());
        assert!(parse("22-7").is_none());
    }

    #[test]
    fn holding_follows_the_window() {
        let d = tmp("hold");
        assert!(!holding(&d, at(1, 23)));
        set(&d, parse("22:00-07:00")).unwrap();
        assert!(holding(&d, at(1, 23)));
        assert!(!holding(&d, at(2, 9)));
        set(&d, None).unwrap();
        assert!(!holding(&d, at(1, 23)));
    }

    #[test]
    fn three_days_of_quiet_in_one_band_offers_once() {
        let d = tmp("learn");
        record(&d, true, at(1, 22)).unwrap();
        record(&d, true, at(2, 22)).unwrap();
        assert!(suggestion(&d).is_none(), "two days is not enough");
        record(&d, true, at(3, 22)).unwrap();
        let s = suggestion(&d).unwrap();
        assert!(s.ends_with("friday quiet hours 22:00-06:00"), "{s}");
        assert!(suggestion(&d).is_none(), "offered once");
        assert!(get(&d).is_none(), "never turned on by itself");
    }

    #[test]
    fn one_dismissal_a_day_does_not_count_but_two_do() {
        let d = tmp("dismiss");
        for day in 1..=3 {
            record(&d, false, at(day, 21)).unwrap();
        }
        assert!(suggestion(&d).is_none());
        for day in 1..=3 {
            record(&d, false, at(day, 21)).unwrap();
        }
        assert!(suggestion(&d).is_some());
    }

    #[test]
    fn old_days_are_forgotten() {
        let d = tmp("old");
        record(&d, true, at(1, 22)).unwrap();
        let later = chrono::NaiveDate::from_ymd_opt(2027, 1, 20)
            .unwrap()
            .and_hms_opt(22, 0, 0)
            .unwrap();
        record(&d, true, later).unwrap();
        let l = load(&d);
        assert_eq!(l.bands[&22].len(), 1);
    }
}
