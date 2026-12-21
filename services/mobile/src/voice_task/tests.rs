use super::*;
use std::cell::RefCell;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("friday-voice-task-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn task(kind: Kind, id: &str, title: &str) -> Task {
    Task {
        kind,
        id: id.into(),
        title: title.into(),
    }
}

#[derive(Default)]
struct Fake {
    goal: Option<Task>,
    agent: Option<Task>,
    resumable: bool,
    cancel_fails: bool,
    calls: RefCell<Vec<String>>,
}

impl Runner for Fake {
    fn goal(&self) -> Option<Task> {
        self.goal.clone()
    }
    fn agent(&self) -> Option<Task> {
        self.agent.clone()
    }
    fn cancel(&self, t: &Task) -> Result<(), String> {
        self.calls.borrow_mut().push(format!("cancel {}", t.id));
        if self.cancel_fails {
            Err("no".into())
        } else {
            Ok(())
        }
    }
    fn steer(&self, t: &Task, text: &str, _now: i64) -> Result<String, String> {
        self.calls
            .borrow_mut()
            .push(format!("steer {} {text}", t.id));
        Ok(format!("Queued for {}.", t.title))
    }
    fn can_resume(&self, _t: &Task) -> bool {
        self.resumable
    }
    fn resume(&self, t: &Task) -> Result<(), String> {
        self.calls.borrow_mut().push(format!("resume {}", t.id));
        Ok(())
    }
}

#[test]
fn commands_are_matched_as_whole_phrases() {
    use Weight::*;
    assert_eq!(parse("stop"), Some(Intent::Cancel(Bare)));
    assert_eq!(parse("Cancel."), Some(Intent::Cancel(Bare)));
    assert_eq!(parse("cancel that"), Some(Intent::Cancel(That)));
    assert_eq!(
        parse("Please cancel that, please!"),
        Some(Intent::Cancel(That))
    );
    assert_eq!(parse("stop it now"), Some(Intent::Cancel(That)));
    assert_eq!(parse("stop the task"), Some(Intent::Cancel(Named)));
    assert_eq!(parse("cancel that goal"), Some(Intent::Cancel(Named)));
    assert_eq!(parse("resume"), Some(Intent::Resume));
    assert_eq!(parse("Resume it."), Some(Intent::Resume));
    assert_eq!(
        parse("No, I meant the photos folder"),
        Some(Intent::Steer("the photos folder".into()))
    );
    assert_eq!(
        parse("no I mean Tuesday."),
        Some(Intent::Steer("Tuesday".into()))
    );
    assert_eq!(
        parse("Change that to a short summary, please"),
        Some(Intent::Steer("a short summary, please".into()))
    );
    assert_eq!(
        parse("please change it to use the blue theme"),
        Some(Intent::Steer("use the blue theme".into()))
    );
}

#[test]
fn ordinary_sentences_are_never_commands() {
    for s in [
        "",
        "   ",
        "please",
        "I meant to call my mother",
        "no",
        "no I meant",
        "change that to",
        "change the channel",
        "change the subject to something else",
        "stop the car",
        "stop talking about it",
        "we should stop here for lunch",
        "cancel my subscription",
        "cancel the meeting tomorrow",
        "don't stop",
        "stop and think",
        "can you resume my download later",
        "resume the meeting",
        "what does cancel mean",
        "the task is done",
        "continue",
        "never mind",
        "hey stop",
    ] {
        assert_eq!(parse(s), None, "{s:?}");
    }
    // A note that runs on for a paragraph is speech, not a correction.
    let long = format!("no I meant {}", "word ".repeat(STEER_WORDS + 1));
    assert_eq!(parse(&long), None);
}

#[test]
fn cancel_stops_the_goal_and_says_so() {
    let d = dir("cancel");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "sort the downloads")),
        ..Default::default()
    };
    let said = handle(&d, &r, &Intent::Cancel(Weight::That), false, 1000).unwrap();
    assert_eq!(said, "Cancelled sort the downloads.");
    assert_eq!(*r.calls.borrow(), ["cancel g1"]);
}

#[test]
fn cancel_offers_resume_only_when_the_runner_can() {
    let d = dir("offer");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        resumable: true,
        ..Default::default()
    };
    let said = handle(&d, &r, &Intent::Cancel(Weight::Bare), false, 1000).unwrap();
    assert_eq!(said, "Cancelled the report. Say resume to continue.");
}

#[test]
fn cancel_with_nothing_running_is_not_handled() {
    let d = dir("none");
    let r = Fake::default();
    for w in [Weight::Bare, Weight::That, Weight::Named] {
        assert_eq!(handle(&d, &r, &Intent::Cancel(w), false, 1), None);
    }
    assert_eq!(handle(&d, &r, &Intent::Resume, false, 1), None);
    assert_eq!(handle(&d, &r, &Intent::Steer("x".into()), false, 1), None);
    assert!(r.calls.borrow().is_empty());
}

#[test]
fn a_bare_stop_while_friday_speaks_only_ends_the_speech() {
    let d = dir("speaking");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        ..Default::default()
    };
    for w in [Weight::Bare, Weight::That] {
        assert_eq!(handle(&d, &r, &Intent::Cancel(w), true, 1), None);
    }
    assert!(r.calls.borrow().is_empty());
    assert!(handle(&d, &r, &Intent::Cancel(Weight::Named), true, 1).is_some());
    assert_eq!(*r.calls.borrow(), ["cancel g1"]);
}

#[test]
fn a_failed_cancel_says_so_and_offers_nothing() {
    let d = dir("fails");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        cancel_fails: true,
        resumable: true,
        ..Default::default()
    };
    let said = handle(&d, &r, &Intent::Cancel(Weight::That), false, 1).unwrap();
    assert_eq!(said, "I couldn't cancel the report.");
    assert_eq!(handle(&d, &r, &Intent::Resume, false, 2), None);
}

#[test]
fn naming_the_task_while_only_an_agent_runs_explains() {
    let d = dir("agent-cancel");
    let r = Fake {
        agent: Some(task(Kind::Agent, "r1", "add a README")),
        ..Default::default()
    };
    assert_eq!(
        handle(&d, &r, &Intent::Cancel(Weight::That), false, 1),
        None
    );
    let said = handle(&d, &r, &Intent::Cancel(Weight::Named), false, 1).unwrap();
    assert!(said.contains("can't stop a coding agent"));
    assert!(r.calls.borrow().is_empty());
}

#[test]
fn resume_within_a_minute_restarts_a_resumable_task() {
    let d = dir("resume");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        resumable: true,
        ..Default::default()
    };
    handle(&d, &r, &Intent::Cancel(Weight::That), false, 1000).unwrap();
    let said = handle(&d, &r, &Intent::Resume, false, 1000 + RESUME_WINDOW).unwrap();
    assert_eq!(said, "Resuming the report.");
    assert_eq!(*r.calls.borrow(), ["cancel g1", "resume g1"]);
    // Taken back once: a second "resume" is nothing.
    assert_eq!(handle(&d, &r, &Intent::Resume, false, 1001), None);
}

#[test]
fn resume_after_a_minute_says_it_is_too_late() {
    let d = dir("late");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        resumable: true,
        ..Default::default()
    };
    handle(&d, &r, &Intent::Cancel(Weight::That), false, 1000).unwrap();
    let said = handle(&d, &r, &Intent::Resume, false, 1000 + RESUME_WINDOW + 1).unwrap();
    assert!(said.contains("over a minute ago"), "{said}");
    assert_eq!(*r.calls.borrow(), ["cancel g1"]);
}

#[test]
fn resume_says_when_the_runner_cannot() {
    let d = dir("cannot");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        resumable: false,
        ..Default::default()
    };
    handle(&d, &r, &Intent::Cancel(Weight::That), false, 1000).unwrap();
    let said = handle(&d, &r, &Intent::Resume, false, 1010).unwrap();
    assert!(said.contains("can't pick the report up"), "{said}");
    assert_eq!(*r.calls.borrow(), ["cancel g1"]);
}

#[test]
fn steering_goes_to_a_mission_then_an_agent() {
    let d = dir("steer");
    let say = Intent::Steer("only the photos".into());
    let r = Fake {
        goal: Some(task(Kind::Mission, "m1", "keep the build green")),
        agent: Some(task(Kind::Agent, "r1", "add a README")),
        ..Default::default()
    };
    handle(&d, &r, &say, false, 5).unwrap();
    assert_eq!(*r.calls.borrow(), ["steer m1 only the photos"]);

    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        agent: Some(task(Kind::Agent, "r1", "add a README")),
        ..Default::default()
    };
    let said = handle(&d, &r, &say, false, 5).unwrap();
    assert_eq!(said, "Queued for add a README.");
    assert_eq!(*r.calls.borrow(), ["steer r1 only the photos"]);
}

#[test]
fn a_plain_goal_cannot_be_steered_and_says_how_to_stop_it() {
    let d = dir("steer-goal");
    let r = Fake {
        goal: Some(task(Kind::Goal, "g1", "the report")),
        ..Default::default()
    };
    let said = handle(&d, &r, &Intent::Steer("x".into()), false, 5).unwrap();
    assert!(said.contains("Say cancel that"), "{said}");
    assert!(r.calls.borrow().is_empty());
}

#[test]
fn the_real_runner_reads_the_goal_in_flight_and_runs_cancel() {
    let d = dir("real");
    let state = serde_json::json!({
        "status": "running", "updated_ms": 1, "updated_utc": "", "version": 1,
        "current": {"id": "g9", "goal": "sort the files in /home/x/Downloads", "phase": "act",
                    "started_ms": 1, "completed_ms": null, "result": null, "outcome": null,
                    "active": true, "phases": null, "error": null, "strategy": null,
                    "evidence_verified": null},
        "last_goal": null, "cognition": {}, "voice": "off", "telemetry": null,
        "command": null, "context_read": null, "listen": "", "token": "t", "private": false
    });
    std::fs::write(d.join("state.json"), state.to_string()).unwrap();
    let mut real = Real {
        state_dir: d.clone(),
        runs_dir: d.join("agents"),
        store: d.join("standing.json"),
        ctl: "true".into(),
    };
    let t = real.goal().unwrap();
    assert_eq!((t.kind.clone(), t.id.as_str()), (Kind::Goal, "g9"));
    // No path is read out.
    assert_eq!(t.title, "sort the files");
    assert!(real.cancel(&t).is_ok());
    real.ctl = "false".into();
    assert!(real.cancel(&t).is_err());
    assert!(!real.can_resume(&t));
    assert!(real.agent().is_none());
}

#[test]
fn plain_drops_paths_and_code_and_dangling_words() {
    assert_eq!(plain("add a README to ~/code/site", 12), "add a README");
    assert_eq!(plain("fix main.rs and `cargo test`", 12), "fix");
    assert_eq!(plain("tidy src/lib.rs, then", 12), "tidy");
    assert_eq!(plain("sort https://example.com/a pages", 12), "sort pages");
    assert_eq!(plain("**Updated** the docs.", 12), "Updated the docs");
}

#[test]
fn the_summary_is_one_short_plain_sentence() {
    let s = done_sentence(
        "opencode",
        "have opencode add a README to ~/code/site",
        "Added a README to the site. Then I ran the tests in /tmp/x.",
        false,
    );
    assert_eq!(s, "opencode finished: Added a README to the site.");
    // From the request when the agent said nothing usable.
    let s = done_sentence("claude", "write the release notes", "", false);
    assert_eq!(s, "claude finished: write the release notes.");
    let s = done_sentence("claude", "write the release notes", "ok", true);
    assert_eq!(s, "claude stopped: write the release notes.");
    // Nothing to say but that it ended.
    assert_eq!(
        done_sentence("opencode", "~/x/y.rs", "", false),
        "opencode finished."
    );
    assert_eq!(
        done_sentence("opencode", "", "", true),
        "opencode stopped before it finished."
    );
}

#[test]
fn the_summary_never_passes_25_words() {
    let long = (1..=60)
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    for s in [
        done_sentence("opencode", &long, "", false),
        done_sentence("opencode", "x", &long, true),
        progress_sentence(&long, 12),
        finish_sentence(&long),
    ] {
        assert!(s.split_whitespace().count() <= SUMMARY_WORDS, "{s}");
        assert!(s.ends_with('.'), "{s}");
        assert!(!s.contains(".."), "{s}");
    }
}

#[test]
fn progress_lines_count_files() {
    assert_eq!(
        progress_sentence("sort the downloads folder", 40),
        "Still working on sort the downloads folder, 40 files changed."
    );
    assert_eq!(
        progress_sentence("tidy up", 1),
        "Still working on tidy up, 1 file changed."
    );
    assert_eq!(progress_sentence("~/x", 0), "Still working on it.");
}

#[test]
fn a_progress_note_needs_a_long_run_and_two_quiet_minutes() {
    let t0 = 10_000;
    assert!(!progress_due(t0, 0, t0 + LONG_RUN - 1));
    assert!(progress_due(t0, 0, t0 + LONG_RUN));
    // One note, then nothing for two minutes, then the next.
    let first = t0 + 100;
    assert!(!progress_due(t0, first, first + NOTE_EVERY - 1));
    assert!(progress_due(t0, first, first + NOTE_EVERY));
}

fn ready() -> Gate {
    Gate {
        speak_ready: true,
        presence: Some("active".into()),
        ..Default::default()
    }
}

#[test]
fn nothing_speaks_without_spoken_answers_or_in_private_mode() {
    for line in [Line::Reply, Line::Done, Line::Progress] {
        assert!(may_speak(&ready(), line));
        let off = Gate {
            speak_ready: false,
            ..ready()
        };
        assert!(!may_speak(&off, line));
        let private = Gate {
            private: true,
            ..ready()
        };
        assert!(!may_speak(&private, line));
    }
}

#[test]
fn a_summary_or_note_needs_the_person_there_and_not_on_a_call() {
    for line in [Line::Done, Line::Progress] {
        for presence in [None, Some("away"), Some("in-call")] {
            let g = Gate {
                presence: presence.map(String::from),
                ..ready()
            };
            assert!(!may_speak(&g, line), "{presence:?}");
        }
        let held = Gate {
            held: true,
            ..ready()
        };
        assert!(!may_speak(&held, line));
        let talking = Gate {
            speaking: true,
            ..ready()
        };
        assert!(!may_speak(&talking, line));
    }
    // A reply to what was just said does not need a presence report.
    let g = Gate {
        presence: None,
        ..ready()
    };
    assert!(may_speak(&g, Line::Reply));
}

#[test]
fn announcing_obeys_the_gate_and_the_interrupt_budget() {
    let d = dir("announce");
    let said = RefCell::new(Vec::<String>::new());
    let go = |gate: &Gate, now: i64| {
        announce_with(&d, now, gate, Line::Done, "It is done.", |t| {
            said.borrow_mut().push(t.to_string())
        })
    };
    let away = Gate {
        presence: Some("away".into()),
        ..ready()
    };
    assert!(!go(&away, 1000));
    assert!(said.borrow().is_empty());
    // A refused line does not use up the budget.
    for i in 0..crate::interrupt_budget::HOUR_CAP {
        assert!(go(&ready(), 1000 + i as i64), "{i}");
    }
    assert!(!go(&ready(), 1100));
    assert_eq!(said.borrow().len(), crate::interrupt_budget::HOUR_CAP);
    // Muted kinds stay quiet.
    let d2 = dir("announce-muted");
    crate::interrupt_budget::mute_in(&d2, "voice-done").unwrap();
    assert!(!announce_with(
        &d2,
        1,
        &ready(),
        Line::Done,
        "x.",
        |_| panic!("spoke")
    ));
    assert!(!announce_with(
        &d2,
        1,
        &ready(),
        Line::Done,
        "",
        |_| panic!("spoke")
    ));
}

#[test]
fn private_mode_is_read_from_the_state_file() {
    let d = dir("private");
    assert!(!private_on(&d));
    std::fs::write(d.join("state.json"), r#"{"private": true}"#).unwrap();
    assert!(private_on(&d));
    std::fs::write(d.join("state.json"), r#"{"private": false}"#).unwrap();
    assert!(!private_on(&d));
    // As everywhere else (K10): a state file that cannot be understood fails closed.
    std::fs::write(d.join("state.json"), "{not json").unwrap();
    assert!(private_on(&d));
}

#[test]
fn the_hooks_do_nothing_without_spoken_answers() {
    // Tests have no speak flag, so nothing may run or be recorded.
    let d = dir("hooks");
    announce_done(&d, "It is done.");
    progress_note(&d, 0, "x", || panic!("counted files with no voice"));
    assert!(!d.join("interrupt-budget.json").exists());
}
