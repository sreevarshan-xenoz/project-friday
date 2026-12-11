//! A local calendar (`calendar`, `meeting-heads-up`): events from .ics files
//! the person lists in `~/.config/friday/calendars` (a file or a folder of
//! files per line). No account, no network, read-only. Only the title, the
//! time and the place are read, and from each attendee only the domain of the
//! address (the meeting-prep reflex shows who a meeting is with by company,
//! never by name or address): descriptions are never parsed, and no address or
//! name is kept. Times with a zone name are taken as local time.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Weekday};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// One event as shown: title and time only (plus the place, for the list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub title: String,
    pub start: NaiveDateTime,
    pub all_day: bool,
    pub location: String,
    /// The domains of the attendees' addresses (lower case, each once, at
    /// most [`MAX_DOMAINS`]); never an address or a name.
    pub domains: Vec<String>,
}

pub const MAX_DOMAINS: usize = 8;

#[derive(Debug, Clone)]
pub struct Vevent {
    title: String,
    location: String,
    start: NaiveDateTime,
    end: NaiveDateTime,
    all_day: bool,
    rule: Option<Rule>,
    exdates: Vec<NaiveDateTime>,
    domains: Vec<String>,
}

/// The domain of an `ATTENDEE` or `ORGANIZER` value (`mailto:a@b.example`),
/// if it is a plain one. Nothing else of the address is kept.
fn domain_of(value: &str) -> Option<String> {
    let v = value.trim();
    let addr = v
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("mailto:"))
        .map(|_| &v[7..])?;
    let domain = addr.rsplit_once('@')?.1.trim().to_ascii_lowercase();
    let ok = domain.len() <= 60
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then_some(domain)
}

#[derive(Debug, Clone)]
struct Rule {
    weekly: bool,
    interval: i64,
    days: Vec<Weekday>,
    until: Option<NaiveDateTime>,
    count: Option<usize>,
}

fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        match (l.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => out.push(l.to_string()),
        }
    }
    out
}

fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => out.push(' '),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// A DTSTART-like value: the time (local) and whether it was a bare date.
fn parse_time(v: &str) -> Option<(NaiveDateTime, bool)> {
    let v = v.trim();
    if v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((d.and_time(NaiveTime::MIN), true));
    }
    let utc = v.ends_with('Z');
    let t = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    let t = if utc {
        Local.from_utc_datetime(&t).naive_local()
    } else {
        t
    };
    Some((t, false))
}

fn weekday(s: &str) -> Option<Weekday> {
    // "MO", or "1MO" / "-1FR" (the count is ignored).
    let s = s
        .trim()
        .trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit());
    Some(match s {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

/// Only FREQ=DAILY and WEEKLY; anything else is a one-off event.
fn parse_rule(v: &str) -> Option<Rule> {
    let mut r = Rule {
        weekly: false,
        interval: 1,
        days: Vec::new(),
        until: None,
        count: None,
    };
    let mut freq = false;
    for part in v.split(';') {
        let (k, val) = part.split_once('=')?;
        match k {
            "FREQ" => {
                r.weekly = val == "WEEKLY";
                freq = val == "WEEKLY" || val == "DAILY";
            }
            "INTERVAL" => r.interval = val.parse::<i64>().ok().filter(|n| *n > 0)?,
            "COUNT" => r.count = val.parse().ok(),
            "UNTIL" => {
                let (t, all_day) = parse_time(val)?;
                r.until = Some(if all_day { t + Duration::days(1) } else { t });
            }
            "BYDAY" => r.days = val.split(',').filter_map(weekday).collect(),
            _ => {}
        }
    }
    freq.then_some(r)
}

/// The events in an .ics text, before recurrence is expanded. A cheap parse
/// worth caching; descriptions are skipped, never read, and an attendee is
/// reduced to the domain of its address.
pub fn parse(text: &str) -> Vec<Vevent> {
    let mut out = Vec::new();
    let mut cur: Option<Vevent> = None;
    for line in unfold(text) {
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let name = head.split(';').next().unwrap_or("").to_ascii_uppercase();
        let date_only = head.to_ascii_uppercase().contains("VALUE=DATE")
            && !head.to_ascii_uppercase().contains("DATE-TIME");
        if name == "BEGIN" && value.eq_ignore_ascii_case("VEVENT") {
            cur = Some(Vevent {
                title: String::new(),
                location: String::new(),
                start: NaiveDateTime::MIN,
                end: NaiveDateTime::MIN,
                all_day: false,
                rule: None,
                exdates: Vec::new(),
                domains: Vec::new(),
            });
            continue;
        }
        if name == "END" && value.eq_ignore_ascii_case("VEVENT") {
            if let Some(mut e) = cur.take() {
                if e.start != NaiveDateTime::MIN {
                    if e.end == NaiveDateTime::MIN {
                        e.end = if e.all_day {
                            e.start + Duration::days(1)
                        } else {
                            e.start
                        };
                    }
                    out.push(e);
                }
            }
            continue;
        }
        let Some(e) = cur.as_mut() else { continue };
        match name.as_str() {
            "SUMMARY" => e.title = unescape(value),
            "LOCATION" => e.location = unescape(value),
            "DTSTART" => {
                if let Some((t, d)) = parse_time(value) {
                    e.start = t;
                    e.all_day = d || date_only;
                }
            }
            "DTEND" => {
                if let Some((t, _)) = parse_time(value) {
                    e.end = t;
                }
            }
            "ATTENDEE" | "ORGANIZER" => {
                if let Some(d) = domain_of(value) {
                    if e.domains.len() < MAX_DOMAINS && !e.domains.contains(&d) {
                        e.domains.push(d);
                    }
                }
            }
            "RRULE" => e.rule = parse_rule(value),
            "EXDATE" => e
                .exdates
                .extend(value.split(',').filter_map(|v| parse_time(v).map(|t| t.0))),
            _ => {}
        }
    }
    out
}

const MAX_DAYS: i64 = 20_000;

/// The events that start inside `[from, to)` (or are still going at `from`).
pub fn expand(events: &[Vevent], from: NaiveDateTime, to: NaiveDateTime) -> Vec<Event> {
    let mut out = Vec::new();
    for e in events {
        let len = e.end - e.start;
        let mut push = |start: NaiveDateTime| {
            let end = start + len;
            let in_range = start < to && (start >= from || end > from);
            let skipped = e
                .exdates
                .iter()
                .any(|x| *x == start || (e.all_day && x.date() == start.date()));
            if in_range && !skipped {
                out.push(Event {
                    title: e.title.clone(),
                    start,
                    all_day: e.all_day,
                    location: e.location.clone(),
                    domains: e.domains.clone(),
                });
            }
        };
        let Some(r) = &e.rule else {
            push(e.start);
            continue;
        };
        let time = e.start.time();
        let first = e.start.date();
        let monday = |d: NaiveDate| d - Duration::days(d.weekday().num_days_from_monday() as i64);
        let mut n = 0usize;
        for k in 0..MAX_DAYS {
            let d = first + Duration::days(k);
            let start = d.and_time(time);
            if start >= to || r.until.is_some_and(|u| start >= u) {
                break;
            }
            let hit = if r.weekly {
                let weeks = (monday(d) - monday(first)).num_days() / 7;
                let on = if r.days.is_empty() {
                    d.weekday() == first.weekday()
                } else {
                    r.days.contains(&d.weekday())
                };
                on && weeks % r.interval == 0
            } else {
                k % r.interval == 0
            };
            if !hit {
                continue;
            }
            n += 1;
            if r.count.is_some_and(|c| n > c) {
                break;
            }
            push(start);
        }
    }
    out.sort_by_key(|e| (e.start, e.title.clone()));
    out
}

pub fn events_between(text: &str, from: NaiveDateTime, to: NaiveDateTime) -> Vec<Event> {
    expand(&parse(text), from, to)
}

/// The paths in the `calendars` file: `~` allowed, `#` lines ignored; a
/// folder stands for the .ics files in it.
pub fn sources(list: &str, home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for l in list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let p = match l.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(l),
        };
        if p.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("ics")))
                .collect();
            files.sort();
            out.extend(files);
        } else {
            out.push(p);
        }
    }
    out
}

type Cache = HashMap<PathBuf, (SystemTime, Vec<Vevent>)>;

fn cache() -> &'static Mutex<Cache> {
    static C: std::sync::OnceLock<Mutex<Cache>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

/// Every listed file's events, each file parsed again only when its
/// modification time changed.
fn all_events(config: &Path, home: &Path) -> Vec<Vevent> {
    let list = std::fs::read_to_string(config.join("calendars")).unwrap_or_default();
    let mut cache = cache().lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    let paths = sources(&list, home);
    cache.retain(|p, _| paths.contains(p));
    for p in paths {
        let Some(m) = std::fs::metadata(&p).and_then(|m| m.modified()).ok() else {
            continue;
        };
        if cache.get(&p).is_none_or(|(t, _)| *t != m) {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            cache.insert(p.clone(), (m, parse(&text)));
        }
        out.extend(cache[&p].1.iter().cloned());
    }
    out
}

/// Events in `[from, to)` from the person's listed files (nothing if none).
pub fn load(from: NaiveDateTime, to: NaiveDateTime) -> Vec<Event> {
    let config = crate::mcp_servers::config_dir();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    load_in(&config, &home, from, to)
}

/// [`load`] with the config folder (where `calendars` is) and the home folder
/// named.
pub fn load_in(config: &Path, home: &Path, from: NaiveDateTime, to: NaiveDateTime) -> Vec<Event> {
    expand(&all_events(config, home), from, to)
}

fn mask(s: &str) -> String {
    let (m, _) = friday_goal_execution::mask_secrets(s);
    crate::brief::piece(&m)
}

fn hhmm(e: &Event) -> String {
    if e.all_day {
        "all day".into()
    } else {
        e.start.format("%H:%M").to_string()
    }
}

/// `friday calendar [today|tomorrow|week]`.
pub fn list(events: &[Event], title: &str, week: bool) -> String {
    if events.is_empty() {
        return format!("Nothing {title}.");
    }
    events
        .iter()
        .map(|e| {
            let day = if week {
                format!("{} ", e.start.format("%a %d %b"))
            } else {
                String::new()
            };
            let place = if e.location.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", mask(&e.location))
            };
            format!("{day}{} {}{place}", hhmm(e), mask(&e.title))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// "Today: 10:00 stand-up, 14:30 dentist": up to three of what is left today.
pub fn brief_line(now: NaiveDateTime) -> Option<String> {
    if !crate::features::on("calendar") {
        return None;
    }
    let end = now.date().succ_opt()?.and_time(NaiveTime::MIN);
    let events = load(now, end);
    let first: Vec<String> = events
        .iter()
        .take(3)
        .map(|e| {
            if e.all_day {
                mask(&e.title)
            } else {
                format!("{} {}", hhmm(e), mask(&e.title))
            }
        })
        .collect();
    (!first.is_empty()).then(|| format!("Today: {}", first.join(", ")))
}

/// Timed events starting within the next ten minutes, never one told before.
/// `told` holds `"<start>|<title>"` keys; old keys are dropped.
pub fn due_heads_up(events: &[Event], now: NaiveDateTime, told: &mut Vec<String>) -> Vec<Event> {
    told.retain(|k| {
        k.split_once('|')
            .and_then(|(t, _)| NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S").ok())
            .is_some_and(|t| t > now - Duration::days(1))
    });
    let mut out = Vec::new();
    for e in events {
        if e.all_day || e.start <= now || e.start > now + Duration::minutes(10) {
            continue;
        }
        let key = format!("{}|{}", e.start.format("%Y-%m-%dT%H:%M:%S"), e.title);
        if !told.contains(&key) {
            told.push(key);
            out.push(e.clone());
        }
    }
    out
}

/// How far ahead a calendar event says "starts soon" to the reflexes.
pub const LEAD_MINUTES: i64 = 10;

/// Timed events starting within [`LEAD_MINUTES`], with the whole minutes left
/// (rounded up).
pub fn starting_soon(events: &[Event], now: NaiveDateTime) -> Vec<(i64, Event)> {
    events
        .iter()
        .filter(|e| !e.all_day && e.start > now && e.start <= now + Duration::minutes(LEAD_MINUTES))
        .map(|e| (((e.start - now).num_seconds() + 59) / 60, e.clone()))
        .collect()
}

/// The next moment a timed event comes within [`LEAD_MINUTES`]: what the one
/// timer sleeps until. `None` when no event is that far ahead.
pub fn next_lead_time(events: &[Event], now: NaiveDateTime) -> Option<NaiveDateTime> {
    next_before(events, now, LEAD_MINUTES)
}

/// The next moment a timed event comes within `minutes`.
pub fn next_before(events: &[Event], now: NaiveDateTime, minutes: i64) -> Option<NaiveDateTime> {
    events
        .iter()
        .filter(|e| !e.all_day)
        .map(|e| e.start - Duration::minutes(minutes))
        .filter(|t| *t > now)
        .min()
}

/// The daemon's minute tick: one notification per event ten minutes ahead.
/// Held in quiet hours (`quiet`, the standing store's) and by the quiet flag.
pub fn heads_up(state_dir: &Path, now: NaiveDateTime, quiet: bool) {
    if quiet
        || !crate::features::on("calendar")
        || !crate::features::on("meeting-heads-up")
        || crate::shell_state::quiet_active_in(state_dir, chrono::Local::now().timestamp())
    {
        return;
    }
    let events = load(now, now + Duration::minutes(11));
    if events.is_empty() {
        return;
    }
    let file = state_dir.join("calendar-notified.json");
    let mut told: Vec<String> = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let due = due_heads_up(&events, now, &mut told);
    if due.is_empty() {
        return;
    }
    let _ = std::fs::write(&file, serde_json::to_string(&told).unwrap_or_default());
    let ts = chrono::Local::now().timestamp();
    for e in due {
        // The active mode's policy (switch: modes) may hold or drop it.
        if !crate::attention::admit(state_dir, crate::attention::Kind::Calendar, ts) {
            continue;
        }
        let body = format!("{} at {}", mask(&e.title), e.start.format("%H:%M"));
        if cfg!(target_os = "linux") {
            crate::notify::send(&["--app-name=FRIDAY", "--"], "Meeting in 10 minutes", &body);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    const ICS: &str = "BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\nSUMMARY:Stand-up\\, team\r\nDTSTART;TZID=Europe/Paris:20301104T100000\r\nDTEND;TZID=Europe/Paris:20301104T101500\r\nLOCATION:Room 4\r\nDESCRIPTION:secret agenda\r\nATTENDEE:mailto:a@example.com\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nSUMMARY:Long title that is\r\n  folded here\r\nDTSTART:20301104T143000\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20301105\r\nDTEND;VALUE=DATE:20301106\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn starting_soon_and_the_one_timer_to_the_next_event() {
        let ev = events_between(ICS, at("2030-11-04 00:00"), at("2030-11-06 00:00"));
        // 09:55: stand-up (10:00) is 5 minutes away; 14:30 is far; all-day is never "soon"
        let soon = starting_soon(&ev, at("2030-11-04 09:55"));
        assert_eq!(soon.len(), 1);
        assert_eq!((soon[0].0, soon[0].1.title.as_str()), (5, "Stand-up, team"));
        assert!(starting_soon(&ev, at("2030-11-04 09:40")).is_empty());
        assert!(
            starting_soon(&ev, at("2030-11-04 10:00")).is_empty(),
            "already started"
        );
        // the timer sleeps until ten minutes before the next one, and never for the past
        assert_eq!(
            next_lead_time(&ev, at("2030-11-04 08:00")),
            Some(at("2030-11-04 09:50"))
        );
        assert_eq!(
            next_lead_time(&ev, at("2030-11-04 09:55")),
            Some(at("2030-11-04 14:20"))
        );
        assert_eq!(next_lead_time(&ev, at("2030-11-04 15:00")), None);
    }

    #[test]
    fn reads_titles_times_all_day_folds_and_escapes() {
        let ev = events_between(ICS, at("2030-11-04 00:00"), at("2030-11-06 00:00"));
        assert_eq!(ev.len(), 3);
        assert_eq!(ev[0].title, "Stand-up, team");
        assert_eq!(ev[0].start, at("2030-11-04 10:00"));
        assert_eq!(ev[0].location, "Room 4");
        assert_eq!(ev[1].title, "Long title that is folded here");
        assert!(ev[2].all_day && ev[2].title == "Holiday");
        let shown = list(&ev, "today", false);
        assert!(!shown.contains("secret") && !shown.contains("example.com"));
    }

    #[test]
    fn utc_is_converted_to_local_and_a_zone_name_is_local() {
        let ics = "BEGIN:VEVENT\nSUMMARY:x\nDTSTART:20301104T100000Z\nEND:VEVENT\n";
        let want = Local
            .from_utc_datetime(&at("2030-11-04 10:00"))
            .naive_local();
        let ev = events_between(ics, want - Duration::hours(1), want + Duration::hours(1));
        assert_eq!(ev[0].start, want);
    }

    #[test]
    fn weekly_by_day_with_interval_until_and_exdate() {
        // Mon 2030-11-04 start, Mondays and Wednesdays, every 2nd week.
        let ics = "BEGIN:VEVENT\nSUMMARY:Gym\nDTSTART:20301104T180000\nDTEND:20301104T190000\n\
RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20301125T000000\nEXDATE:20301106T180000\nEND:VEVENT\n";
        let ev = events_between(ics, at("2030-11-01 00:00"), at("2030-12-31 00:00"));
        let days: Vec<String> = ev
            .iter()
            .map(|e| e.start.format("%m-%d").to_string())
            .collect();
        // 11-04 Mon, 11-06 Wed is excluded, 11-18 Mon, 11-20 Wed; 12-02 is past UNTIL.
        assert_eq!(days, ["11-04", "11-18", "11-20"]);
    }

    #[test]
    fn daily_count_and_interval() {
        let ics = "BEGIN:VEVENT\nSUMMARY:Pills\nDTSTART:20301104T080000\nRRULE:FREQ=DAILY;INTERVAL=2;COUNT=3\nEND:VEVENT\n";
        let ev = events_between(ics, at("2030-11-01 00:00"), at("2030-12-31 00:00"));
        let days: Vec<String> = ev
            .iter()
            .map(|e| e.start.format("%d").to_string())
            .collect();
        assert_eq!(days, ["04", "06", "08"]);
        // Asking later still counts from the first one.
        let later = events_between(ics, at("2030-11-07 00:00"), at("2030-12-31 00:00"));
        assert_eq!(later.len(), 1);
    }

    #[test]
    fn all_day_exdate_and_a_running_event() {
        let ics = "BEGIN:VEVENT\nSUMMARY:Off\nDTSTART;VALUE=DATE:20301104\nRRULE:FREQ=DAILY;COUNT=3\nEXDATE;VALUE=DATE:20301105\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Workshop\nDTSTART:20301104T090000\nDTEND:20301104T170000\nEND:VEVENT\n";
        let ev = events_between(ics, at("2030-11-04 12:00"), at("2030-11-07 00:00"));
        let t: Vec<_> = ev
            .iter()
            .map(|e| (e.title.as_str(), e.start.format("%d").to_string()))
            .collect();
        assert!(
            t.contains(&("Workshop", "04".into())),
            "still going at noon"
        );
        assert!(t.contains(&("Off", "06".into())));
        assert!(!t.contains(&("Off", "05".into())));
    }

    #[test]
    fn the_calendars_file_lists_files_and_folders() {
        let dir = std::env::temp_dir().join(format!("cal-src-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sync")).unwrap();
        std::fs::write(dir.join("sync/a.ics"), "").unwrap();
        std::fs::write(dir.join("sync/b.txt"), "").unwrap();
        let list = format!("# mine\n\n~/one.ics\n{}\n", dir.join("sync").display());
        let s = sources(&list, Path::new("/home/x"));
        assert_eq!(
            s,
            [PathBuf::from("/home/x/one.ics"), dir.join("sync/a.ics")]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_heads_up_comes_once_ten_minutes_ahead_and_never_for_all_day() {
        let ev = events_between(ICS, at("2030-11-04 00:00"), at("2030-11-06 00:00"));
        let mut told = Vec::new();
        assert!(due_heads_up(&ev, at("2030-11-04 09:40"), &mut told).is_empty());
        let due = due_heads_up(&ev, at("2030-11-04 09:51"), &mut told);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].title, "Stand-up, team");
        assert!(due_heads_up(&ev, at("2030-11-04 09:52"), &mut told).is_empty());
        // The holiday never notifies, even the minute before midnight.
        assert!(due_heads_up(&ev, at("2030-11-04 23:55"), &mut told).is_empty());
        assert!(due_heads_up(&ev, at("2030-11-05 00:00"), &mut told).is_empty());
        // Old keys are dropped.
        due_heads_up(&[], at("2030-11-08 00:00"), &mut told);
        assert!(told.is_empty());
    }

    #[test]
    fn an_attendee_is_kept_as_a_domain_only() {
        let ics = "BEGIN:VEVENT\nSUMMARY:Review\nDTSTART:20301104T100000\nDTEND:20301104T110000\n\
ORGANIZER;CN=Alice Example:mailto:alice@Example.COM\n\
ATTENDEE;CN=Bob;PARTSTAT=ACCEPTED:mailto:bob@partner.example.org\n\
ATTENDEE;CN=Carol:mailto:carol@example.com\nATTENDEE:mailto:not-an-address\n\
ATTENDEE:MAILTO:dan@bad_domain\nEND:VEVENT\n";
        let ev = events_between(ics, at("2030-11-04 00:00"), at("2030-11-05 00:00"));
        assert_eq!(ev[0].domains, ["example.com", "partner.example.org"]);
        let shown = format!("{:?}", ev);
        assert!(!shown.contains("alice") && !shown.contains("Bob") && !shown.contains("carol"));
    }

    #[test]
    fn secrets_in_a_title_are_masked() {
        let e = Event {
            title: "call api_key=sk-abcdefghijklmnopqrstuvwxyz123456".into(),
            start: at("2030-11-04 10:00"),
            all_day: false,
            location: String::new(),
            domains: vec![],
        };
        assert!(!list(&[e], "today", false).contains("abcdefghijklmnopqrstuvwxyz"));
    }
}
