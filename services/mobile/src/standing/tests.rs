use super::*;

#[test]
fn a_look_stops_at_its_token_limit_and_ignores_unset_or_zero() {
    let m = Mission {
        max_tokens: Some(500),
        ..Mission::default()
    };
    assert!(m.check_tokens(0).is_ok());
    assert!(m.check_tokens(499).is_ok());
    let err = m.check_tokens(500).unwrap_err();
    assert!(err.contains("500 tokens"), "{err}");
    assert!(m.check_tokens(900).is_err());
    // 0 or unset means no limit, for both max_tokens and max_steps.
    assert!(Mission::default().check_tokens(999_999).is_ok());
    assert!(Mission {
        max_tokens: Some(0),
        max_steps: Some(0),
        ..Mission::default()
    }
    .check_tokens(999_999)
    .is_ok());
    assert!(Mission {
        max_steps: Some(0),
        ..Mission::default()
    }
    .check_step(99, None)
    .is_ok());
}

#[test]
fn mission_token_budget_with_temp_state_dir_and_fake_usage() {
    let env = TestStateEnv::new("friday-mission-tokens");
    let egress_path = env.dir().join("egress.jsonl");

    let save_mission = |max_tokens: Option<u32>| {
        let mut store = Store::default();
        store
            .add_mission("keep build green", 60, None, 100)
            .unwrap();
        store.tasks[0].mission.as_mut().unwrap().max_tokens = max_tokens;
        store.save(&store_path()).unwrap();
    };

    let append_usage =
        |goal_id: Option<&str>, outcome: &str, tokens: Option<u64>, text_chars: usize| {
            let entry = friday_intelligence::EgressEntry {
                ts: "2026-12-06T12:00:00Z".into(),
                goal_id: goal_id.map(str::to_string),
                provider: "kilo".into(),
                model: "k".into(),
                kinds: vec!["text".into()],
                text_chars,
                outcome: outcome.into(),
                tokens,
                ..Default::default()
            };
            friday_intelligence::append_entry(&egress_path, &entry);
        };

    // Prior usage before the look starts does not count against the new look.
    append_usage(Some("old-goal"), "ok", Some(10_000), 100);
    save_mission(Some(300));
    set_look(Some("t1"));
    assert!(look_tokens().is_ok());
    assert!(look_step(None, true).is_ok());

    // Accumulates explicit tokens (120) and estimated ok tokens (400 / 4 = 100): 220 < 300.
    append_usage(None, "ok", Some(120), 0);
    append_usage(None, "ok", None, 400);
    // Failed uncounted calls add 0.
    append_usage(None, "error", None, 4000);
    assert!(look_tokens().is_ok());
    assert!(look_step(None, true).is_ok());

    // Reaching the budget (220 + 80 = 300) stops the look cleanly.
    append_usage(None, "ok", Some(80), 0);
    let err = look_tokens().unwrap_err();
    assert!(err.contains("300 tokens"), "{err}");
    assert!(look_step(None, true).unwrap_err().contains("300 tokens"));

    // With mission-card switch off, the limit is ignored.
    std::env::set_var("FRIDAY_FEATURES_OFF", "mission-card");
    assert!(look_tokens().is_ok());
    assert!(look_step(None, true).is_ok());
    std::env::remove_var("FRIDAY_FEATURES_OFF");

    // Unset or 0 max_tokens ignores usage too.
    for limit in [None, Some(0)] {
        save_mission(limit);
        assert!(look_tokens().is_ok());
        assert!(look_step(None, true).is_ok());
    }
}

#[test]
fn a_watched_page_is_looked_at_at_once_then_every_so_often_and_old_stores_load() {
    let url = "https://example.com/releases".to_string();
    let trig = Trigger::PageChanges {
        url: url.clone(),
        minutes: 60,
    };
    let now = at(2026, 12, 2, 10, 0);
    let mut store = Store::default();
    store.add("Watch it", trig.clone(), ts(now)).unwrap();
    let t = store.tasks[0].clone();
    assert!(due(&t, now, ts(now), None), "first look at once");
    let mut t = t;
    t.last_run = Some(ts(now));
    assert!(!due(&t, now, ts(now) + 59 * 60, None));
    assert!(due(&t, now, ts(now) + 60 * 60, None));
    // Minutes default when a stored task lacks them; other kinds still load.
    let old: Trigger =
        serde_json::from_str(r#"{"kind":"page_changes","url":"https://example.com/"}"#).unwrap();
    assert_eq!(
        old,
        Trigger::PageChanges {
            url: "https://example.com/".into(),
            minutes: 360
        }
    );
    let every: Trigger = serde_json::from_str(r#"{"kind":"every","minutes":30}"#).unwrap();
    assert_eq!(every, Trigger::Every { minutes: 30 });
    // Too often, or a private address, is refused.
    for bad in [
        Trigger::PageChanges {
            url: url.clone(),
            minutes: 29,
        },
        Trigger::PageChanges {
            url: "http://192.168.1.1/".into(),
            minutes: 60,
        },
    ] {
        assert!(Store::default().add("Watch it", bad, 0).is_err());
    }
    // At most 20.
    let mut many = Store::default();
    for _ in 0..crate::page_watch::MAX_WATCHES {
        many.add("Watch it", trig.clone(), 0).unwrap();
    }
    assert!(many.add("Watch it", trig, 0).is_err());
}

#[test]
fn a_look_stops_at_its_step_limit_and_outside_its_folders() {
    let m = Mission {
        max_steps: Some(2),
        folders: vec!["/work/site".into()],
        ..Mission::default()
    };
    assert!(m.check_step(1, Some("/work/site/a.txt")).is_ok());
    assert!(m.check_step(2, None).unwrap_err().contains("2 steps"));
    assert!(m.check_step(0, Some("/etc/passwd")).is_err());
    assert!(m.check_step(0, Some("/work/site/../x")).is_err());
    assert!(m.check_step(0, Some("/work/site2/a")).is_err());
    // No limits set (an old mission): anything goes.
    assert!(Mission::default()
        .check_step(99, Some("/etc/passwd"))
        .is_ok());
    let old: Mission = serde_json::from_str(r#"{"notes":["a"]}"#).unwrap();
    assert!(old.folders.is_empty() && old.consent.is_none());
}

#[test]
fn a_consent_ends_with_the_mission_and_with_panic_or_private() {
    let m = Mission {
        until: Some(1_000),
        consent: Some("web-search".into()),
        ..Mission::default()
    };
    assert!(m.consent_active("web-search", 999, false));
    assert!(!m.consent_active("screen-text", 999, false));
    assert!(!m.consent_active("web-search", 1_000, false));
    assert!(!m.consent_active("web-search", 999, true));
    assert!(!Mission::default().consent_active("web-search", 1, false));
    assert!(m
        .card("g", "act", 999)
        .contains("Standing consent: web-search"));
    assert!(m.card("g", "act", 1_001).contains("Standing consent: none"));
    assert!(!CONSENTS.contains(&"microphone"));
}

#[test]
fn what_the_person_says_reaches_every_later_look_and_is_kept_to_five() {
    let mut m = Mission::default();
    assert!(!m.steer_with("   "));
    for i in 0..7 {
        assert!(m.steer_with(&format!("do it {i}")));
    }
    assert_eq!(m.steer.len(), MISSION_STEER);
    assert_eq!(m.steer.last().unwrap(), "do it 6");
    let now = at(2026, 11, 22, 10, 0);
    let mut store = Store::default();
    store
        .add_mission("keep the build green", 180, None, ts(now))
        .unwrap();
    let task = store.tasks.last_mut().unwrap();
    assert!(!mission_prompt(task).contains("told you"));
    task.mission
        .as_mut()
        .unwrap()
        .steer_with("leave the docs alone");
    let p = mission_prompt(task);
    assert!(p.contains("follow these") && p.contains("leave the docs alone"));
    // A mission saved before this existed still loads.
    let old: Mission = serde_json::from_str(r#"{"notes":["a"]}"#).unwrap();
    assert!(old.steer.is_empty());
}

#[test]
fn a_mission_keeps_notes_between_looks_and_survives_a_restart() {
    let dir = std::env::temp_dir().join(format!("mission-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("standing.json");
    let mut store = Store::default();
    let now = 1_000_000;
    store
        .add_mission("keep the build green", 180, Some(now + 7 * 86_400), now)
        .unwrap();
    for n in 0..12 {
        store.tasks[0]
            .mission
            .as_mut()
            .unwrap()
            .note(&format!("look {n}: all fine"));
    }
    store.save(&path).unwrap();
    // The daemon restarts: the mission and its latest notes are still there.
    let back = Store::load(&path);
    let m = back.tasks[0].mission.as_ref().expect("still a mission");
    assert_eq!(m.notes.len(), MISSION_NOTES);
    assert_eq!(m.notes.last().unwrap(), "look 11: all fine");
    assert_eq!(m.until, Some(now + 7 * 86_400));
    assert_eq!(back.tasks[0].trigger, Trigger::Every { minutes: 180 });
    let prompt = mission_prompt(&back.tasks[0]);
    assert!(prompt.contains("keep the build green") && prompt.contains("look 11"));
    assert!(prompt.contains("only what can be undone"));
    assert!(mission_report(&back, now).contains("keep the build green"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_first_look_says_so_and_a_past_end_is_refused() {
    let mut store = Store::default();
    store.add_mission("tidy downloads", 60, None, 100).unwrap();
    let prompt = mission_prompt(&store.tasks[0]);
    assert!(prompt.contains("first look"));
    assert!(store.add_mission("x", 60, Some(50), 100).is_err());
    // A mission is a standing task: it cannot make another schedule.
    assert!(store.add_mission("every day do x", 60, None, 100).is_err());
}

#[test]
fn mission_card_and_report_show_planned_claimed_checked_and_failed_labels() {
    use crate::evidence_labels::Stage;
    let mut store = Store::default();
    store
        .add_mission("keep the build green", 180, None, 1_000)
        .unwrap();
    {
        let m = store.tasks[0].mission.as_ref().unwrap();
        assert!(m
            .card_inner("keep the build green", "act", 0, 1_000, true)
            .contains("Status: planned, not run"));
    }
    assert!(mission_report_with(&store, 1_000, true).contains("planned, not run"));

    // Running without a recorded check stays Claimed, never Checked.
    {
        let t = &mut store.tasks[0];
        t.runs = 1;
        let m = t.mission.as_mut().unwrap();
        m.record_look(Stage::Checked, Some("   "));
        let card = m.card_inner("keep the build green", "act", 1, 1_000, true);
        assert!(
            card.contains("Status: reported done by the agent, nothing checked it"),
            "{card}"
        );
        assert!(!card.contains("Status: checked:"), "{card}");

        // A real recorded check shows checked.
        m.record_look(Stage::Checked, Some("cargo test passed"));
        let card = m.card_inner("keep the build green", "act", 2, 1_000, true);
        assert!(
            card.contains("Status: checked: cargo test passed"),
            "{card}"
        );
    }
    assert!(mission_report_with(&store, 1_000, true).contains("checked: cargo test passed"));

    // Failure names what failed.
    let m = store.tasks[0].mission.as_mut().unwrap();
    m.record_look(Stage::Failed, Some("2 tests failed"));
    assert!(m
        .card_inner("keep the build green", "act", 3, 1_000, true)
        .contains("Status: failed: 2 tests failed"));

    // Switch off omits the evidence status line.
    assert!(!m
        .card_inner("keep the build green", "act", 3, 1_000, false)
        .contains("Status:"));
}

#[test]
fn spans_and_end_dates() {
    assert_eq!(parse_span("90m"), Some(5400));
    assert_eq!(parse_span("3h"), Some(10_800));
    assert_eq!(parse_span("7d"), Some(604_800));
    assert_eq!(parse_span("2w"), Some(1_209_600));
    for bad in ["", "h", "0h", "-3h", "3x", "abc"] {
        assert_eq!(parse_span(bad), None, "{bad}");
    }
    assert_eq!(parse_until("1d", 1000), Some(1000 + 86_400));
    assert!(parse_until("2099-01-01", 1000).unwrap() > 1000);
    assert_eq!(parse_until("soon", 1000), None);
}

#[test]
fn every_recipe_is_a_valid_task_and_adding_one_twice_adds_it_once() {
    let path = std::env::temp_dir().join(format!(
        "friday-recipes-{}-{}.json",
        std::process::id(),
        rand::random::<u32>()
    ));
    for r in &RECIPES {
        assert!(r.trigger.valid().is_ok(), "{}", r.id);
        assert!(!looks_like_schedule(r.goal), "{}", r.id);
        assert!(
            add_recipe(&path, r.id, 1_000).unwrap().starts_with("Added"),
            "{}",
            r.id
        );
    }
    assert!(add_recipe(&path, "weather", 1_000)
        .unwrap()
        .starts_with("Already"));
    assert_eq!(Store::load(&path).tasks.len(), RECIPES.len());
    assert!(add_recipe(&path, "nope", 1_000)
        .unwrap_err()
        .contains("weather"));
    let _ = std::fs::remove_file(&path);
}
use chrono::NaiveDate;

fn at(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

fn ts(n: NaiveDateTime) -> i64 {
    Local
        .from_local_datetime(&n)
        .earliest()
        .unwrap()
        .timestamp()
}

fn task(trigger: Trigger, created: NaiveDateTime) -> Task {
    Task {
        id: "t1".into(),
        goal: "tell me the weather".into(),
        trigger,
        paused: false,
        created: ts(created),
        last_run: None,
        runs: 0,
        armed: true,
        mark: None,
        mission: None,
        stall_noted_at: None,
        last_checked: None,
    }
}

#[test]
fn a_check_fires_once_when_it_starts_failing_not_when_it_was_already() {
    let now = at(2026, 11, 22, 10, 0);
    let check = || {
        task(
            Trigger::CheckFails {
                command: "make test".into(),
                minutes: 10,
            },
            now,
        )
    };
    let seen = |v: i64| move |_: &Trigger| Some(v);
    // Already failing at the first look: noted, nothing said.
    let mut store = Store {
        tasks: vec![check()],
        ..Store::default()
    };
    assert!(tick(&mut store, now, ts(now), None, &seen(1)).is_empty());
    assert!(tick(&mut store, now, ts(now), None, &seen(1)).is_empty());
    // Passes, then fails: fires once, and not again while it stays broken.
    let mut store = Store {
        tasks: vec![check()],
        ..Store::default()
    };
    assert!(tick(&mut store, now, ts(now), None, &seen(0)).is_empty());
    assert_eq!(tick(&mut store, now, ts(now), None, &seen(1)).len(), 1);
    assert!(tick(&mut store, now, ts(now), None, &seen(1)).is_empty());
    // Fixed and broken again: fires again.
    assert!(tick(&mut store, now, ts(now), None, &seen(0)).is_empty());
    assert_eq!(tick(&mut store, now, ts(now), None, &seen(1)).len(), 1);
}

#[test]
fn a_bad_check_is_refused() {
    let t = Trigger::CheckFails {
        command: "make test".into(),
        minutes: 10,
    };
    assert!(t.valid().is_ok());
    assert!(t.describe().contains("make test"));
    for (c, m) in [("", 10), ("make test", 1), ("make test", 5000)] {
        let bad = Trigger::CheckFails {
            command: c.into(),
            minutes: m,
        };
        assert!(bad.valid().is_err(), "{c:?} every {m}");
    }
}

#[cfg(unix)]
#[test]
fn a_check_reports_failure_and_success_and_waits_between_looks() {
    assert_eq!(check_fails("exit 3", 10), Some(1));
    assert_eq!(check_fails("true", 10), Some(0));
    // Within its interval the answer is the one from the last look.
    assert_eq!(check_fails("true", 10), Some(0));
}

#[test]
fn an_event_task_fires_on_a_change_not_on_what_was_there() {
    let now = at(2026, 11, 22, 10, 0);
    let mut store = Store {
        tasks: vec![
            task(Trigger::DownloadDone, now),
            Task {
                id: "t2".into(),
                ..task(
                    Trigger::AppOpens {
                        app: "firefox".into(),
                    },
                    now,
                )
            },
        ],
        ..Store::default()
    };
    let seen = |download: i64, app: i64| {
        move |t: &Trigger| match t {
            Trigger::DownloadDone => Some(download),
            Trigger::AppOpens { .. } => Some(app),
            _ => None,
        }
    };
    // The first look notes what's there: a download already done and an
    // app already open don't fire.
    assert!(tick(&mut store, now, ts(now), None, &seen(500, 1)).is_empty());
    assert!(tick(&mut store, now, ts(now), None, &seen(500, 1)).is_empty());
    // A new download fires once.
    let run = tick(&mut store, now, ts(now), None, &seen(900, 1));
    assert_eq!(
        run,
        vec![("t1".to_string(), "tell me the weather".to_string())]
    );
    assert!(tick(&mut store, now, ts(now), None, &seen(900, 1)).is_empty());
    // The app closes, then opens: that fires once.
    assert!(tick(&mut store, now, ts(now), None, &seen(900, 0)).is_empty());
    assert_eq!(tick(&mut store, now, ts(now), None, &seen(900, 1)).len(), 1);
    assert!(tick(&mut store, now, ts(now), None, &seen(900, 1)).is_empty());
    // Paused: a change is noted, not run, and doesn't fire on resume.
    store.tasks[0].paused = true;
    assert!(tick(&mut store, now, ts(now), None, &seen(1200, 1)).is_empty());
    store.tasks[0].paused = false;
    assert!(tick(&mut store, now, ts(now), None, &seen(1200, 1)).is_empty());
    // Quiet hours hold them like other recurring tasks, and the download
    // seen then is still told once they end.
    store.quiet = Some([22, 7]);
    let night = at(2026, 11, 22, 23, 0);
    assert!(tick(&mut store, night, ts(night), None, &seen(1500, 1)).is_empty());
    let morning = at(2026, 11, 23, 8, 0);
    assert_eq!(
        tick(&mut store, morning, ts(morning), None, &seen(1500, 1)).len(),
        1
    );
    assert!(tick(&mut store, morning, ts(morning), None, &seen(1500, 1)).is_empty());
}

#[test]
fn event_triggers_are_checked_and_read_from_the_model() {
    let file = |p: &str| Trigger::FileChanged { path: p.into() };
    let full = if cfg!(windows) {
        r"C:\Users\me\notes.txt"
    } else {
        "/home/me/notes.txt"
    };
    assert!(file(full).valid().is_ok());
    assert!(file("~/notes.txt").valid().is_ok());
    assert!(file("notes.txt").valid().is_err());
    let app = |a: &str| Trigger::AppOpens { app: a.into() };
    assert!(app("firefox").valid().is_ok());
    assert!(app("rm -rf /").valid().is_err());
    assert!(app("").valid().is_err());
    let t: Trigger = serde_json::from_value(serde_json::json!({"kind": "download_done"})).unwrap();
    assert_eq!(t.describe(), "when a download finishes");
    let t: Trigger =
        serde_json::from_value(serde_json::json!({"kind": "app_opens", "app": "slack"})).unwrap();
    assert_eq!(t.describe(), "when slack opens");
}

#[test]
fn a_finished_download_counts_and_one_still_coming_does_not() {
    let d = std::env::temp_dir().join(format!("friday-dl-{}", rand::random::<u32>()));
    std::fs::create_dir_all(&d).unwrap();
    let mtime = |p: &Path| {
        if p.extension().is_some_and(|e| e == "part") {
            99
        } else {
            10
        }
    };
    assert_eq!(newest_finished(&d, mtime), 0);
    std::fs::write(d.join("big.iso.part"), "x").unwrap();
    std::fs::write(d.join(".hidden"), "x").unwrap();
    assert_eq!(newest_finished(&d, mtime), 0);
    std::fs::write(d.join("photo.jpg"), "x").unwrap();
    assert_eq!(newest_finished(&d, mtime), 10);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_task_sees_the_file_change_and_appear() {
    let d = std::env::temp_dir().join(format!("friday-fc-{}", rand::random::<u32>()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("notes.txt");
    let trig = Trigger::FileChanged {
        path: f.display().to_string(),
    };
    assert_eq!(observe(&trig), Some(0), "not there yet");
    std::fs::write(&f, "x").unwrap();
    assert!(observe(&trig).unwrap() > 0);
    let _ = std::fs::remove_dir_all(&d);
}

fn daily(h: u8, m: u8) -> Trigger {
    Trigger::Daily {
        hour: h,
        minute: m,
        weekdays_only: false,
    }
}

// 2026-11-16 is a Monday.
#[test]
fn a_daily_task_runs_once_when_its_time_comes() {
    let mut t = task(daily(8, 0), at(2026, 11, 15, 20, 0));
    assert!(!due(&t, at(2026, 11, 16, 7, 59), 0, None));
    let now = at(2026, 11, 16, 8, 0);
    assert!(due(&t, now, ts(now), None));
    t.last_run = Some(ts(now));
    assert!(!due(&t, at(2026, 11, 16, 8, 20), 0, None));
    assert!(due(&t, at(2026, 11, 17, 8, 1), 0, None));
}

#[test]
fn a_run_dated_days_ahead_by_a_wrong_clock_does_not_stop_a_task() {
    let now = at(2026, 11, 16, 8, 1);
    for trigger in [daily(8, 0), Trigger::Every { minutes: 60 }] {
        let mut t = task(trigger, at(2026, 11, 10, 20, 0));
        t.last_run = Some(ts(at(2029, 1, 1, 8, 0)));
        assert!(due(&t, now, ts(now), None), "{:?}", t.trigger);
        // A clock that was a time zone ahead: it has run today.
        t.last_run = Some(ts(at(2026, 11, 16, 13, 30)));
        assert!(!due(&t, now, ts(now), None), "{:?}", t.trigger);
    }
}

#[test]
fn a_damaged_file_is_kept_when_a_task_is_saved() {
    let dir = std::env::temp_dir().join(format!("friday-damaged-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("standing.json");
    let kept = || {
        std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("damaged"))
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect::<Vec<_>>()
    };
    let mut store = Store::default();
    store.tasks.push(task(daily(8, 0), at(2026, 11, 16, 9, 0)));
    // A file that reads well, and an empty one, leave nothing behind.
    store.save(&path).unwrap();
    store.save(&path).unwrap();
    std::fs::write(&path, "").unwrap();
    store.save(&path).unwrap();
    assert!(kept().is_empty());
    // Damaged twice: both are kept.
    for text in [
        r#"{"tasks":[{"goal":"water the pl"#,
        r#"{"tasks":[{"goal":"feed"#,
    ] {
        std::fs::write(&path, text).unwrap();
        assert!(Store::load(&path).tasks.is_empty());
        store.save(&path).unwrap();
        assert!(kept().contains(&text.to_string()));
        assert_eq!(Store::load(&path).tasks.len(), 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(kept().len(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_task_made_after_todays_time_waits_for_tomorrow() {
    let t = task(daily(8, 0), at(2026, 11, 16, 9, 0));
    assert!(!due(&t, at(2026, 11, 16, 9, 5), 0, None));
    assert!(due(&t, at(2026, 11, 17, 8, 0), 0, None));
}

#[test]
fn a_missed_morning_runs_late_but_not_in_the_evening() {
    let t = task(daily(8, 0), at(2026, 11, 14, 12, 0));
    assert!(due(&t, at(2026, 11, 16, 11, 59), 0, None));
    assert!(!due(&t, at(2026, 11, 16, 14, 1), 0, None));
}

#[test]
fn weekday_tasks_skip_the_weekend() {
    let t = task(
        Trigger::Daily {
            hour: 9,
            minute: 0,
            weekdays_only: true,
        },
        at(2026, 11, 10, 0, 0),
    );
    assert!(!due(&t, at(2026, 11, 14, 9, 5), 0, None)); // Saturday
    assert!(!due(&t, at(2026, 11, 15, 9, 5), 0, None)); // Sunday
    assert!(due(&t, at(2026, 11, 16, 9, 5), 0, None)); // Monday
}

#[test]
fn a_repeat_counts_from_the_last_run() {
    let created = at(2026, 11, 16, 8, 0);
    let mut t = task(Trigger::Every { minutes: 60 }, created);
    assert!(!due(&t, created, ts(created) + 59 * 60, None));
    assert!(due(&t, created, ts(created) + 60 * 60, None));
    t.last_run = Some(ts(created) + 3600);
    assert!(!due(&t, created, ts(created) + 3600 + 59 * 60, None));
}

#[test]
fn a_task_is_stalled_only_past_three_intervals_and_30_minutes() {
    let c = at(2026, 11, 16, 8, 0);
    let t = task(Trigger::Every { minutes: 10 }, c);
    assert_eq!(stalled(&t, ts(c) + 30 * 60), None); // exactly the limit
    assert_eq!(stalled(&t, ts(c) + 30 * 60 + 1), Some(10));
    let t = task(Trigger::Every { minutes: 60 }, c);
    assert_eq!(stalled(&t, ts(c) + 180 * 60), None);
    assert_eq!(stalled(&t, ts(c) + 181 * 60), Some(60));
}

#[test]
fn a_paused_parked_or_intervalless_task_is_never_stalled() {
    let c = at(2026, 11, 16, 8, 0);
    let late = ts(c) + 86_400;
    let mut t = task(Trigger::Every { minutes: 10 }, c);
    t.paused = true;
    assert_eq!(stalled(&t, late), None);
    let mut t = task(Trigger::Every { minutes: 10 }, c);
    t.armed = false;
    assert_eq!(stalled(&t, late), None);
    let mut t = task(Trigger::Every { minutes: 10 }, c);
    t.mission = Some(Mission {
        waits: vec![crate::wait_park::Waiting {
            step: "s".into(),
            on: crate::wait_park::Condition::PersonAnswers,
            since: ts(c),
        }],
        ..Mission::default()
    });
    assert_eq!(stalled(&t, late), None);
    for trigger in [
        Trigger::Daily {
            hour: 9,
            minute: 0,
            weekdays_only: false,
        },
        Trigger::Once { at: ts(c) },
        Trigger::DownloadDone,
    ] {
        assert_eq!(stalled(&task(trigger, c), late), None);
    }
}

#[test]
fn a_stall_is_said_once_until_the_task_runs_again() {
    let c = at(2026, 11, 16, 8, 0);
    let mut store = Store {
        tasks: vec![task(Trigger::Every { minutes: 10 }, c)],
        ..Store::default()
    };
    let late = ts(c) + 3 * 3600;
    let said = stall_sweep(&mut store, late);
    assert_eq!(said.len(), 1);
    assert!(said[0].1.contains("3 hours") && said[0].1.contains("every 10 minutes"));
    assert!(stall_sweep(&mut store, late + 600).is_empty());
    // A run clears it, and a later stall is said again.
    store.tasks[0].last_run = Some(late);
    store.tasks[0].stall_noted_at = None;
    assert!(stall_sweep(&mut store, late + 60).is_empty());
    assert_eq!(stall_sweep(&mut store, late + 3 * 3600).len(), 1);
}

fn guard(c: NaiveDateTime) -> Task {
    task(
        Trigger::CheckFails {
            command: "make test".into(),
            minutes: 10,
        },
        c,
    )
}

#[test]
fn a_guard_that_stopped_being_checked_is_said_once_until_checked_again() {
    let c = at(2026, 11, 16, 8, 0);
    let mut g = guard(c);
    // A guard that never fails has no last run: only its check counts.
    g.last_checked = Some(ts(c) + 3600);
    let mut store = Store {
        tasks: vec![g],
        ..Store::default()
    };
    // Fresh: not flagged.
    assert!(stall_sweep(&mut store, ts(c) + 3600 + 30 * 60).is_empty());
    let late = ts(c) + 3 * 3600;
    let said = stall_sweep(&mut store, late);
    assert_eq!(said.len(), 1);
    assert!(said[0].1.contains("been checked") && said[0].1.contains("every 10 minutes"));
    assert!(stall_sweep(&mut store, late + 600).is_empty());
    // A tick that sees the check working clears it, and a later stall is said again.
    let seen = |_: &Trigger| Some(0);
    store.tasks[0].mark = Some(0);
    tick(&mut store, at(2026, 11, 16, 11, 0), late + 60, None, &seen);
    assert_eq!(store.tasks[0].last_checked, Some(late + 60));
    assert_eq!(store.tasks[0].stall_noted_at, None);
    assert!(stall_sweep(&mut store, late + 120).is_empty());
    assert_eq!(stall_sweep(&mut store, late + 60 + 3 * 3600).len(), 1);
}

#[test]
fn a_guard_checked_again_within_an_interval_is_not_rewritten() {
    let c = at(2026, 11, 16, 8, 0);
    let mut g = guard(c);
    g.mark = Some(0);
    g.last_checked = Some(ts(c));
    let mut store = Store {
        tasks: vec![g],
        ..Store::default()
    };
    tick(&mut store, c, ts(c) + 60, None, &|_| Some(0));
    assert_eq!(store.tasks[0].last_checked, Some(ts(c)));
}

#[test]
fn a_task_saved_before_stall_notes_still_loads() {
    let t: Task = serde_json::from_str(
        r#"{"id":"t1","goal":"g","trigger":{"kind":"every","minutes":10},"created":1}"#,
    )
    .unwrap();
    assert_eq!(t.stall_noted_at, None);
}

#[test]
fn a_battery_task_fires_once_per_drop_and_rearms_when_it_recovers() {
    let now = at(2026, 11, 16, 8, 0);
    let mut store = Store::default();
    store
        .add(
            "tell me the battery is low",
            Trigger::BatteryBelow { percent: 20 },
            ts(now),
        )
        .unwrap();
    let low = Some(Battery {
        percent: 15,
        charging: false,
    });
    assert_eq!(tick(&mut store, now, ts(now), low, &|_| None).len(), 1);
    assert!(
        tick(&mut store, now, ts(now), low, &|_| None).is_empty(),
        "not again while low"
    );
    let plugged = Some(Battery {
        percent: 15,
        charging: true,
    });
    assert!(tick(&mut store, now, ts(now), plugged, &|_| None).is_empty());
    assert_eq!(
        tick(&mut store, now, ts(now), low, &|_| None).len(),
        1,
        "plugging in re-armed it"
    );
    // No battery reading (a desktop): nothing fires.
    assert!(tick(&mut store, now, ts(now), None, &|_| None).is_empty());
    let high = Some(Battery {
        percent: 80,
        charging: false,
    });
    assert!(tick(&mut store, now, ts(now), high, &|_| None).is_empty());
}

#[tokio::test]
async fn the_tray_queue_gets_one_line_per_due_goal() {
    let dir = std::env::temp_dir().join(format!("friday-standing-queue-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let q = TrayQueue(dir.join("standing-due.jsonl"));
    let _ = std::fs::remove_file(&q.0);
    q.run("tell me the weather").await;
    q.run("check my mail").await;
    let text = std::fs::read_to_string(&q.0).unwrap();
    let goals: Vec<String> = text
        .lines()
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).unwrap()["goal"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(goals, ["tell me the weather", "check my mail"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reminder_resolves_to_the_next_such_time() {
    let now = at(2026, 11, 22, 12, 30);
    let n = ts(now);
    let once = |w| serde_json::from_value::<Trigger>(resolve_once(w, now, n)).ok();
    let later = ts(at(2026, 11, 22, 12, 57));
    assert_eq!(
        once(serde_json::json!({"kind": "at", "hour": 12, "minute": 57})),
        Some(Trigger::Once { at: later })
    );
    // Already past today: tomorrow.
    let tomorrow = ts(at(2026, 11, 23, 9, 0));
    assert_eq!(
        once(serde_json::json!({"kind": "at", "hour": 9, "minute": 0})),
        Some(Trigger::Once { at: tomorrow })
    );
    assert_eq!(
        once(serde_json::json!({"kind": "at", "hour": 9, "minute": 0, "days": 1})),
        Some(Trigger::Once { at: tomorrow })
    );
    assert_eq!(
        once(serde_json::json!({"kind": "in", "minutes": 20})),
        Some(Trigger::Once { at: n + 1200 })
    );
    // Nonsense isn't a trigger; the others pass through.
    assert_eq!(
        once(serde_json::json!({"kind": "at", "hour": 25, "minute": 0})),
        None
    );
    assert_eq!(once(serde_json::json!({"kind": "in", "minutes": 0})), None);
    assert_eq!(
        once(serde_json::json!({"kind": "every", "minutes": 60})),
        Some(Trigger::Every { minutes: 60 })
    );
}

#[test]
fn a_reminder_runs_once_then_goes() {
    let made = at(2026, 11, 22, 12, 30);
    let due_at = ts(at(2026, 11, 22, 12, 57));
    let mut store = Store {
        tasks: vec![task(Trigger::Once { at: due_at }, made)],
        ..Default::default()
    };
    store.tasks[0].goal = "say: Time to dance.".into();
    assert!(tick(
        &mut store,
        at(2026, 11, 22, 12, 56),
        due_at - 60,
        None,
        &|_| None
    )
    .is_empty());
    assert_eq!(store.tasks.len(), 1);
    let run = tick(&mut store, at(2026, 11, 22, 12, 57), due_at, None, &|_| {
        None
    });
    assert_eq!(
        run,
        vec![("t1".to_string(), "say: Time to dance.".to_string())]
    );
    assert!(store.tasks.is_empty(), "said once, then removed");
    // Missed by more than six hours (the computer was off): dropped unsaid.
    let mut store = Store {
        tasks: vec![task(Trigger::Once { at: due_at }, made)],
        ..Default::default()
    };
    assert!(tick(
        &mut store,
        at(2026, 11, 22, 19, 0),
        due_at + 7 * 3600,
        None,
        &|_| None
    )
    .is_empty());
    assert!(store.tasks.is_empty());
}

#[test]
fn a_reminder_goal_cant_remind_again() {
    let mut s = Store::default();
    assert!(s
        .add("remind me to dance", Trigger::Once { at: 10 }, 0)
        .is_err());
    assert!(s
        .add("say: Time to dance.", Trigger::Once { at: 10 }, 0)
        .is_ok());
}

#[test]
fn a_paused_task_never_runs() {
    let mut t = task(Trigger::Every { minutes: 5 }, at(2026, 11, 16, 8, 0));
    t.paused = true;
    assert!(!due(
        &t,
        at(2026, 11, 16, 9, 0),
        ts(at(2026, 11, 16, 9, 0)),
        None
    ));
}

/// Quiet hours hold recurring tasks until morning (a missed one catches
/// up then), never a reminder; the day's limit holds everything.
#[test]
fn quiet_hours_and_the_days_limit_hold_tasks() {
    let created = at(2026, 11, 16, 20, 0);
    let mut store = Store {
        quiet: Some([22, 7]),
        ..Default::default()
    };
    store
        .add("tell me the news", daily(6, 30), ts(created))
        .unwrap();
    let reminder = ts(at(2026, 11, 16, 23, 0));
    store
        .add("say: Bed.", Trigger::Once { at: reminder }, ts(created))
        .unwrap();
    let night = at(2026, 11, 16, 23, 0);
    let run = tick(&mut store, night, ts(night), None, &|_| None);
    assert_eq!(
        run,
        vec![("t2".to_string(), "say: Bed.".to_string())],
        "a reminder still comes"
    );
    let early = at(2026, 11, 17, 6, 31);
    assert!(
        tick(&mut store, early, ts(early), None, &|_| None).is_empty(),
        "6:30 is quiet"
    );
    let morning = at(2026, 11, 17, 7, 0);
    assert_eq!(
        tick(&mut store, morning, ts(morning), None, &|_| None).len(),
        1,
        "caught up after"
    );

    let mut store = Store {
        daily_cap: Some(2),
        ..Default::default()
    };
    store
        .add(
            "check the build",
            Trigger::Every { minutes: 5 },
            ts(created),
        )
        .unwrap();
    let mut ran = 0;
    for m in (0..60).step_by(5) {
        let now = at(2026, 11, 16, 21, m);
        ran += tick(&mut store, now, ts(now), None, &|_| None).len();
    }
    assert_eq!(ran, 2, "no more than the day's limit");
    let next_day = at(2026, 11, 17, 9, 0);
    assert_eq!(
        tick(&mut store, next_day, ts(next_day), None, &|_| None).len(),
        1,
        "a new day, a new count"
    );
    assert!(
        in_quiet(23, [22, 7])
            && in_quiet(3, [22, 7])
            && !in_quiet(7, [22, 7])
            && in_quiet(13, [12, 14])
    );
}

#[test]
fn tick_marks_what_it_returns_as_run() {
    let created = at(2026, 11, 16, 7, 0);
    let mut store = Store::default();
    store
        .add("play the news", daily(8, 0), ts(created))
        .unwrap();
    let now = at(2026, 11, 16, 8, 1);
    assert_eq!(
        tick(&mut store, now, ts(now), None, &|_| None),
        vec![("t1".into(), "play the news".into())]
    );
    assert_eq!(store.tasks[0].runs, 1);
    assert!(tick(&mut store, now, ts(now), None, &|_| None).is_empty());
}

#[test]
fn adding_checks_the_goal_and_the_trigger() {
    let mut s = Store::default();
    assert!(s.add("  ", daily(8, 0), 0).is_err());
    assert!(s.add(&"x".repeat(MAX_GOAL + 1), daily(8, 0), 0).is_err());
    assert!(s.add("every day tell me", daily(8, 0), 0).is_err());
    assert!(s
        .add("when my battery is low tell me", daily(8, 0), 0)
        .is_err());
    assert!(s.add("hi", daily(24, 0), 0).is_err());
    assert!(s.add("hi", Trigger::Every { minutes: 1 }, 0).is_err());
    assert!(s
        .add("hi", Trigger::BatteryBelow { percent: 0 }, 0)
        .is_err());
    assert!(s.tasks.is_empty());
    for _ in 0..MAX_TASKS {
        s.add("hi", daily(8, 0), 0).unwrap();
    }
    assert!(s
        .add("hi", daily(8, 0), 0)
        .unwrap_err()
        .contains("delete one"));
    let ids: std::collections::HashSet<_> = s.tasks.iter().map(|t| t.id.clone()).collect();
    assert_eq!(ids.len(), MAX_TASKS);
}

#[test]
fn a_deleted_id_is_reused_not_duplicated() {
    let mut s = Store::default();
    s.add("a", daily(8, 0), 0).unwrap();
    s.add("b", daily(9, 0), 0).unwrap();
    s.tasks.retain(|t| t.id != "t1");
    assert_eq!(s.add("c", daily(10, 0), 0).unwrap().id, "t1");
}

#[test]
fn the_file_round_trips_is_private_and_a_bad_file_is_empty() {
    let dir = std::env::temp_dir().join(format!("friday-standing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("standing.json");
    assert_eq!(Store::load(&path), Store::default());
    let mut s = Store::default();
    s.add("tell me the weather", daily(8, 30), 5).unwrap();
    s.save(&path).unwrap();
    assert_eq!(Store::load(&path), s);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(Store::load(&path), Store::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_cli_can_edit_the_file_with_plain_json() {
    // `friday tasks` writes this shape with jq: keep it stable.
    let text = r#"{"tasks":[{"id":"t1","goal":"hi","trigger":{"kind":"daily","hour":8,"minute":0},"created":1}]}"#;
    let s: Store = serde_json::from_str(text).unwrap();
    assert!(!s.tasks[0].paused && s.tasks[0].armed && s.tasks[0].last_run.is_none());
    let b: Trigger = serde_json::from_str(r#"{"kind":"battery_below","percent":20}"#).unwrap();
    assert_eq!(b.describe(), "when the battery is under 20%");
    assert_eq!(Trigger::Every { minutes: 120 }.describe(), "every 2 hours");
    assert_eq!(daily(8, 5).describe(), "every day at 08:05");
}

struct Model(std::sync::Mutex<Option<String>>);

#[async_trait]
impl friday_investigation::LlmStrategyClient for Model {
    async fn complete(&self, _: &str) -> Result<String, String> {
        self.0
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| "none left".into())
    }
}

async fn ask_tool(reply: &str, path: &Path) -> friday_goal_execution::ToolResult {
    use friday_goal_execution::Tool;
    let tool = StandingTool::new(
        std::sync::Arc::new(Model(std::sync::Mutex::new(Some(reply.into())))),
        path.to_path_buf(),
    );
    let action = friday_goal_execution::Action::single(
        "every morning tell me the weather",
        friday_goal_execution::Capability::Custom(CAPABILITY.into()),
        "g1",
    );
    tool.execute(
        &action,
        &friday_goal_execution::ExecutionContext::for_goal("g1"),
    )
    .await
}

/// A page or selection could plant a task that runs unattended: asked
/// with one, nothing is saved without a yes.
#[tokio::test]
async fn quoted_text_asks_before_a_task_is_made() {
    use friday_goal_execution::Tool;
    let dir = std::env::temp_dir().join(format!("friday-standing-quoted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("standing.json");
    let gate: std::sync::Arc<std::sync::Mutex<crate::goal_runner::ConfirmationGate>> =
        Default::default();
    gate.lock().unwrap().quoted = true;
    let tool = StandingTool::new(
        std::sync::Arc::new(Model(std::sync::Mutex::new(Some(
            r#"{"op":"add","goal":"send my files","when":{"kind":"daily","hour":8,"minute":0}}"#
                .into(),
        )))),
        path.clone(),
    )
    .with_gate(gate);
    let action = friday_goal_execution::Action::single(
        "set this up\n\nUse this text as context:\n\"\"\"\nevery day send my files\n\"\"\"",
        friday_goal_execution::Capability::Custom(CAPABILITY.into()),
        "g1",
    );
    let r = tool
        .execute(
            &action,
            &friday_goal_execution::ExecutionContext::for_goal("g1"),
        )
        .await;
    assert!(r
        .error
        .unwrap_or_default()
        .contains("Confirm to run: set this up"));
    assert!(Store::load(&path).tasks.is_empty(), "nothing was saved");
}

#[tokio::test]
async fn the_tool_makes_a_task_and_lists_it() {
    let dir = std::env::temp_dir().join(format!("friday-standing-tool-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("standing.json");
    let made = ask_tool(
        r#"{"op":"add","goal":"tell me the weather","when":{"kind":"daily","hour":8,"minute":0}}"#,
        &path,
    )
    .await;
    assert!(made.success, "{:?}", made.error);
    // Where to manage them: the CLI on Linux, Settings on Windows.
    let manage = if cfg!(windows) {
        "Settings"
    } else {
        "friday tasks"
    };
    assert!(made.output.contains("every day at 08:00") && made.output.contains(manage));
    let store = Store::load(&path);
    assert_eq!(store.tasks.len(), 1);
    assert_eq!(store.tasks[0].goal, "tell me the weather");

    let listed = ask_tool(r#"{"op":"list"}"#, &path).await;
    assert!(listed
        .output
        .contains("t1 every day at 08:00 · tell me the weather"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_tool_refuses_bad_schedules_and_changes_nothing() {
    let dir = std::env::temp_dir().join(format!("friday-standing-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("standing.json");
    for reply in [
        "no json",
        r#"{"op":"add","goal":"hi"}"#,
        r#"{"op":"add","goal":"hi","when":{"kind":"every","minutes":1}}"#,
        r#"{"op":"add","goal":"hi","when":{"kind":"hourly"}}"#,
        r#"{"op":"add","goal":"every day say hi","when":{"kind":"daily","hour":8,"minute":0}}"#,
        r#"{"op":"add","goal":"","when":{"kind":"daily","hour":8,"minute":0}}"#,
        r#"{"op":"none","say":"that isn't a schedule"}"#,
    ] {
        let res = ask_tool(reply, &path).await;
        assert!(!res.success, "{reply}");
        // K7: nothing was saved, so a second try is safe.
        assert_eq!(
            res.dispatch(),
            Some(friday_goal_execution::DispatchClass::PreDispatch),
            "{reply}"
        );
    }
    assert!(!path.exists());
    let empty = ask_tool(r#"{"op":"list"}"#, &path).await;
    assert!(empty.output.contains("No standing tasks yet"));
}

#[test]
fn a_task_that_fails_unsaid_still_reaches_you() {
    assert_eq!(unsaid_failure(RunEnd::Exited(0)), None);
    // friday ask told its own failure already.
    assert_eq!(unsaid_failure(RunEnd::Exited(1)), None);
    assert!(unsaid_failure(RunEnd::NotStarted)
        .unwrap()
        .contains("couldn't start"));
    assert!(unsaid_failure(RunEnd::Killed).is_some());
    assert!(unsaid_failure(RunEnd::TimedOut)
        .unwrap()
        .contains("10 minutes"));
}

/// K7 (replay paths): a goal handed to `run_loop`'s runner, which tells the test when a
/// goal starts. `hang`: it never returns, as a run that is still going when the process
/// dies.
struct Probe {
    started: tokio::sync::mpsc::UnboundedSender<String>,
    hang: bool,
}

#[async_trait]
impl Runner for Probe {
    async fn run(&self, goal: &str) {
        let _ = self.started.send(goal.to_string());
        if self.hang {
            std::future::pending::<()>().await;
        }
    }
}

fn probe(
    hang: bool,
) -> (
    std::sync::Arc<Probe>,
    tokio::sync::mpsc::UnboundedReceiver<String>,
) {
    let (started, rx) = tokio::sync::mpsc::unbounded_channel();
    (std::sync::Arc::new(Probe { started, hang }), rx)
}

/// Adds a task that is due at once (created an hour ago, every five minutes, never run).
fn add_due(path: &Path, goal: &str, trigger: Trigger) {
    let mut store = Store::load(path);
    let now = chrono::Utc::now().timestamp();
    store.add(goal, trigger, now - 3600).unwrap();
    store.save(path).unwrap();
}

/// Switches off what reads this computer's battery, so the loop runs what is due.
fn without_battery_deferral() {
    std::env::set_var("FRIDAY_FEATURES_OFF", "battery-aware");
}

/// K7 (D11-D12): the loop saves a due occurrence as run BEFORE it starts it, so a crash
/// in the middle of it never makes it run again after a restart. The first loop starts
/// the occurrence and is then killed with the run still going (aborted: the process is
/// gone); a task that is due only for the restarted loop proves the restart looked at the
/// file and ran what was due, in file order (the occurrence first, had it been due).
/// Run before save, the restart would run the occurrence again.
#[tokio::test(start_paused = true)]
#[allow(clippy::await_holding_lock)]
async fn a_crash_during_an_occurrence_does_not_run_it_again_after_a_restart() {
    let env = TestStateEnv::new("friday-k7-standing-crash");
    without_battery_deferral();
    let path = env.dir().join("standing.json");
    add_due(&path, "the occurrence", Trigger::Every { minutes: 5 });

    let (hanging, mut first) = probe(true);
    let run = tokio::spawn(run_loop(path.clone(), hanging));
    assert_eq!(first.recv().await.as_deref(), Some("the occurrence"));
    // The crash: the run was started and never finished.
    run.abort();
    assert!(run.await.unwrap_err().is_cancelled());

    add_due(
        &path,
        "a task due after the restart",
        Trigger::Every { minutes: 5 },
    );
    let (ok, mut second) = probe(false);
    let restarted = tokio::spawn(run_loop(path.clone(), ok));
    assert_eq!(
        second.recv().await.as_deref(),
        Some("a task due after the restart"),
        "the occurrence was marked run before it started, so it is not the first thing run"
    );
    restarted.abort();
    assert!(
        second.try_recv().is_err(),
        "and it did not run after the restart either"
    );
}

/// K7 (replay paths): a reminder said once stays said: the loop's next look at the file
/// does not say it again.
#[tokio::test(start_paused = true)]
#[allow(clippy::await_holding_lock)]
async fn a_reminder_that_was_said_is_not_said_again_on_the_next_look() {
    let env = TestStateEnv::new("friday-k7-standing-once");
    without_battery_deferral();
    let path = env.dir().join("standing.json");
    let now = chrono::Utc::now().timestamp();
    add_due(&path, "the reminder", Trigger::Once { at: now - 60 });

    let (ok, mut said) = probe(false);
    let run = tokio::spawn(run_loop(path.clone(), ok));
    assert_eq!(said.recv().await.as_deref(), Some("the reminder"));
    // A task that is due at the next look (after the reminder in the file).
    add_due(&path, "the next look", Trigger::Every { minutes: 5 });
    assert_eq!(
        said.recv().await.as_deref(),
        Some("the next look"),
        "the reminder must not come again before it"
    );
    run.abort();
}

/// K7 review: `Store::add` reuses the smallest free id, so while a tick runs `friday tasks`
/// may delete a one-time `t1` and add a new task that is also `t1`. What the tick changed
/// must not touch (or delete) that other task.
#[test]
fn a_new_task_that_reuses_an_id_survives_what_the_tick_merges() {
    let made = at(2026, 11, 22, 12, 30);
    let due_at = ts(at(2026, 11, 22, 12, 57));
    // What the tick saw: the reminder A (t1), which it said and so removed.
    let a = task(Trigger::Once { at: due_at }, made);
    let before = Store {
        tasks: vec![a.clone()],
        ..Default::default()
    };
    let after = Store::default();
    // The file now: A deleted, a different task B added with the same id.
    let mut b = task(Trigger::Every { minutes: 30 }, at(2026, 11, 22, 12, 58));
    b.goal = "something else".into();
    assert_eq!(a.id, b.id);
    let mut latest = Store {
        tasks: vec![b.clone()],
        ..Default::default()
    };
    merge_tick(&mut latest, &after, &before);
    assert_eq!(latest.tasks, vec![b.clone()], "B is untouched");

    // The same, with A's run recorded and A still in the file: A's state lands on A, and
    // a B with A's id (a second file read) would not get it.
    let mut ran = a.clone();
    ran.runs = 1;
    ran.last_run = Some(due_at);
    let after = Store {
        tasks: vec![ran.clone()],
        ..Default::default()
    };
    let mut latest = Store {
        tasks: vec![b.clone()],
        ..Default::default()
    };
    merge_tick(&mut latest, &after, &before);
    assert_eq!(latest.tasks, vec![b], "A's run is not written onto B");
    let mut latest = Store {
        tasks: vec![a],
        ..Default::default()
    };
    merge_tick(&mut latest, &after, &before);
    assert_eq!(latest.tasks, vec![ran]);
}
