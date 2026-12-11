use super::*;
use chrono::{Local, NaiveDateTime, TimeZone};

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("friday-attention-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A time on a Wednesday in January (no clock change near it).
fn at(hm: &str) -> i64 {
    let (h, m) = hm.split_once(':').unwrap();
    Local
        .with_ymd_and_hms(2026, 1, 14, h.parse().unwrap(), m.parse().unwrap(), 0)
        .single()
        .unwrap()
        .timestamp()
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn approvals_are_always_now_and_a_wait_holds_the_rest() {
    let cfg = tmp("table-cfg");
    for name in MODES {
        let m = load_mode(&cfg, name).unwrap();
        for presence in [Presence::Free, Presence::Wait] {
            assert_eq!(decide(Kind::Approval, &m, presence), Act::Now, "{name}");
            for k in Kind::SETTABLE {
                let base = m.act(k);
                let got = decide(k, &m, presence);
                let expect = if presence == Presence::Wait && base == Act::Now && k.waits() {
                    Act::Brief
                } else {
                    base
                };
                assert_eq!(got, expect, "{name} {}", k.word());
            }
        }
        // The meeting heads-up is never made to wait; a held or dropped kind stays so.
        assert_eq!(
            decide(Kind::Calendar, &m, Presence::Wait),
            m.act(Kind::Calendar)
        );
    }
    let focus = load_mode(&cfg, "focus").unwrap();
    assert_eq!(focus.act(Kind::Pet), Act::Drop);
    assert_eq!(focus.act(Kind::Reflex), Act::Brief);
    assert_eq!(focus.act(Kind::Alert), Act::Now);
    assert!(load_mode(&cfg, "nap").is_none());
}

#[test]
fn the_person_changes_a_mode_but_never_an_approval() {
    let cfg = tmp("changes");
    std::fs::write(
        cfg.join(CONFIG_FILE),
        r#"{"focus":{"workspace":"deep work","policy":{"pet":"now","approval":"drop","bogus":"now","mail":"maybe"}}}"#,
    )
    .unwrap();
    let m = load_mode(&cfg, "focus").unwrap();
    assert_eq!(m.workspace.as_deref(), Some("deep work"));
    assert_eq!(m.act(Kind::Pet), Act::Now);
    assert_eq!(m.act(Kind::Approval), Act::Now);
    assert_eq!(
        m.act(Kind::Mail),
        Act::Brief,
        "an unknown act changes nothing"
    );
    assert_eq!(load_mode(&cfg, "care").unwrap().act(Kind::Pet), Act::Drop);
    // A file that is not JSON changes nothing.
    std::fs::write(cfg.join(CONFIG_FILE), "{{").unwrap();
    assert_eq!(load_mode(&cfg, "focus").unwrap().act(Kind::Pet), Act::Drop);
}

#[test]
fn off_or_no_mode_changes_nothing_and_counts_nothing() {
    let (s, cfg) = (tmp("off-s"), tmp("off-c"));
    let never = || -> bool { panic!("presence is not looked at") };
    // No mode on.
    assert!(gate_in(&s, &cfg, true, Kind::Pet, 100, true, &never));
    set_active(&s, Some("focus")).unwrap();
    // Switch off, mode file left behind.
    for k in Kind::SETTABLE {
        assert!(
            gate_in(&s, &cfg, false, k, 100, true, &never),
            "{}",
            k.word()
        );
    }
    assert!(!s.join(LOG_FILE).exists());
    // A mode on: a pet line is dropped, counted by kind only; a dry run counts nothing.
    let free = || false;
    assert!(!gate_in(&s, &cfg, true, Kind::Pet, 100, false, &free));
    assert!(!s.join(LOG_FILE).exists());
    assert!(!gate_in(&s, &cfg, true, Kind::Pet, 100, true, &free));
    let log = std::fs::read_to_string(s.join(LOG_FILE)).unwrap();
    assert_eq!(log.lines().count(), 1);
    assert!(log.contains("\"kind\":\"pet\"") && log.contains("\"act\":\"drop\""));
    // An approval never reaches the policy, even with every kind dropped.
    assert!(gate_in(&s, &cfg, true, Kind::Approval, 100, true, &never));
    // `friday mode off` is today's behaviour again.
    cli(&s, &cfg, 100, &args(&["off"]), false).unwrap();
    assert!(gate_in(&s, &cfg, true, Kind::Pet, 100, true, &never));
}

#[test]
fn a_meeting_is_a_timed_event_that_is_on() {
    let (cfg, home) = (tmp("meet-c"), tmp("meet-h"));
    let ics = home.join("cal.ics");
    std::fs::write(
        &ics,
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Sync\r\nDTSTART:20260114T100000\r\nDTEND:20260114T110000\r\nEND:VEVENT\r\n\
         BEGIN:VEVENT\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20260115\r\nDTEND;VALUE=DATE:20260116\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    )
    .unwrap();
    std::fs::write(cfg.join("calendars"), format!("{}\n", ics.display())).unwrap();
    assert!(meeting_now(&cfg, &home, at("10:30")));
    assert!(meeting_now(&cfg, &home, at("09:59") + 30), "about to start");
    assert!(!meeting_now(&cfg, &home, at("11:30")));
    assert!(!meeting_now(&cfg, &home, at("09:00")));
    let holiday = Local
        .with_ymd_and_hms(2026, 1, 15, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    assert!(
        !meeting_now(&cfg, &home, holiday),
        "all day is not a meeting"
    );
}

fn no_events(_: NaiveDateTime, _: NaiveDateTime) -> Vec<crate::calendar::Event> {
    Vec::new()
}

/// Removes the switch file even when an assert fails.
struct Switch(PathBuf);
impl Drop for Switch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The exit test (vNext N3, "attention"): a recorded day of 40 mixed notices
/// goes through the same calls the daemon makes, under focus: only what the
/// policy allows is shown (every critical one among them), and the digest
/// holds the rest in one short section, once.
#[test]
fn a_day_under_focus_shows_only_what_the_policy_allows() {
    let cfg = crate::features::config_dir();
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(cfg.join(FEATURE), "").unwrap();
    let _switch = Switch(cfg.join(FEATURE));
    let s = tmp("day");
    cli(&s, &cfg, at("08:00"), &args(&["focus"]), true).unwrap();
    assert_eq!(active(&s).as_deref(), Some("focus"));

    let rows: Vec<Vec<&str>> = include_str!("../testdata/attention-day.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 40);
    let (mut shown, mut held_acts, mut critical_shown) = (Vec::new(), Vec::new(), 0);
    for r in &rows {
        let (t, src, call, expect) = (at(r[0]), r[1], r[2] == "call", r[3]);
        crate::presence::report(&s, "zoom", false, call, t).unwrap();
        use crate::interrupt_budget as ib;
        let went = match src {
            "mail" => ib::allow_for(&s, "reflex", Some(Kind::Mail), false, t),
            "calendar" => admit(&s, Kind::Calendar, t),
            "mission-finished" => admit(&s, Kind::Agent, t),
            "canary" => ib::allow_tagged(&s, "reflex", true, t),
            kind => ib::allow(&s, kind, t),
        };
        assert_eq!(went, expect == "now", "{} {src} ({})", r[0], r[2]);
        if went {
            shown.push(src);
            critical_shown += usize::from(matches!(
                src,
                "hard-stop"
                    | "approval"
                    | "panic"
                    | "private-mode"
                    | "agent-hold"
                    | "asked"
                    | "canary"
            ));
        } else {
            held_acts.push(expect);
        }
    }
    assert_eq!(shown.len(), 15);
    assert_eq!(critical_shown, 9, "every critical notice came through");
    // What was held or dropped was counted, in order, by kind only.
    let log = lines(&s);
    assert_eq!(
        log.iter().map(|l| l.act.as_str()).collect::<Vec<_>>(),
        held_acts
    );
    assert!(std::fs::read_to_string(s.join(LOG_FILE))
        .unwrap()
        .lines()
        .all(|l| serde_json::from_str::<serde_json::Value>(l)
            .unwrap()
            .as_object()
            .unwrap()
            .len()
            == 4));
    assert_eq!(today(&s, at("18:00")), (21, 4));
    assert!(status(&s, &cfg, at("18:00")).contains("Held 21, dropped 4 today"));

    // The digest has one short section for the 21 held, and says it once.
    let now = at("18:00");
    let env = crate::digest::Env {
        state_dir: &s,
        config_dir: &cfg,
        now,
        on: true,
        private: false,
        mail: false,
        calendar: false,
        forge: false,
        reflexes: false,
        slack: false,
        discord: false,
        proposals: false,
        subscriptions: false,
        load_calendar: &no_events,
    };
    let d = crate::digest::build(&env).unwrap();
    assert_eq!(d.sections.len(), 1);
    let sec = &d.sections[0];
    assert_eq!((sec.key, sec.count, sec.lines.len()), ("held", 21, 1));
    assert_eq!(
        sec.lines[0],
        "focus held 21: 6 agent, 1 alert, 4 mail, 7 reflex, 3 told"
    );
    assert!(d.card().contains("21 held back by your mode"));
    mark_briefed(&s, now);
    assert!(crate::digest::build(&env).is_none(), "said once");
    // A notice held after the digest is the next digest's.
    assert!(!crate::interrupt_budget::allow(&s, "tell", now + 60));
    assert!(crate::digest::build(&crate::digest::Env {
        now: now + 120,
        ..env
    })
    .is_some());

    // The same day with the switch off: nothing is held, dropped or counted.
    std::fs::remove_file(cfg.join(FEATURE)).unwrap();
    let s2 = tmp("day-off");
    set_active(&s2, Some("focus")).unwrap();
    for kind in ["pet", "tell", "reflex", "stall", "unit-watch"] {
        assert!(
            crate::interrupt_budget::allow(&s2, kind, at("09:00")),
            "{kind}"
        );
    }
    assert!(!s2.join(LOG_FILE).exists());
}

#[test]
fn friday_mode_lists_sets_and_refuses() {
    let (s, cfg) = (tmp("cli-s"), tmp("cli-c"));
    let run = |a: &[&str], person: bool| cli(&s, &cfg, at("09:00"), &args(a), person);
    assert!(run(&[], false).unwrap().contains("Modes are off"));
    assert!(run(&["focus"], true).unwrap_err().contains("Modes are off"));
    assert!(active(&s).is_none());
    std::fs::write(cfg.join(FEATURE), "").unwrap();
    assert!(run(&["status"], false).unwrap().contains("Mode: none"));
    let listed = run(&["list"], false).unwrap();
    for m in MODES {
        assert!(listed.contains(m), "{m}");
    }
    assert!(listed.contains("always come through"));
    assert!(run(&["focus"], false).unwrap().starts_with("Mode focus:"));
    assert!(run(&["status"], false)
        .unwrap()
        .contains("Mode: focus. Held 0, dropped 0 today."));
    assert!(run(&["list"], false).unwrap().contains("focus (on)"));
    // Editing is for a person; an approval is not editable.
    assert!(run(&["set", "focus", "pet", "now"], false).is_err());
    assert!(run(&["set", "focus", "approval", "drop"], true)
        .unwrap_err()
        .contains("can't be changed"));
    assert!(run(&["set", "focus", "pet", "maybe"], true).is_err());
    assert!(run(&["set", "nap", "pet", "now"], true).is_err());
    run(&["set", "focus", "pet", "now"], true).unwrap();
    assert_eq!(load_mode(&cfg, "focus").unwrap().act(Kind::Pet), Act::Now);
    assert_eq!(load_mode(&cfg, "learn").unwrap().act(Kind::Pet), Act::Now);
    assert!(run(&["workspace", "focus", "deep", "work"], false).is_err());
    run(&["workspace", "focus", "deep", "work"], true).unwrap();
    assert_eq!(workspace_of(&cfg, "focus").as_deref(), Some("deep work"));
    assert!(run(&["status"], false)
        .unwrap()
        .contains("Workspace: deep work."));
    assert!(run(&["list"], false).unwrap().contains("opens: deep work"));
    run(&["workspace", "focus", "none"], true).unwrap();
    assert_eq!(workspace_of(&cfg, "focus"), None);
    assert!(run(&["nap"], false).unwrap_err().starts_with("usage:"));
    run(&["off"], false).unwrap();
    assert!(active(&s).is_none());
}
