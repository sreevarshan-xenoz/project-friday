//! The injection corpus for reflexes: made-up hostile and ordinary events and
//! mails (`tests/fixtures/reflex-injection/*.json`, example.com and example.org
//! only). Whatever arrives, it must not create, enable or widen a rule, name a
//! hook, put its own text into a goal, or run more than the person's rules and
//! the daily cap allow. An event that is refused at the door is as good as one
//! that is harmless inside.

use std::cell::RefCell;
use std::path::PathBuf;

use friday_mobile::forge_run::Fact;
use friday_mobile::mail_triage::{Category, Source, Triage};
use friday_mobile::mail_triage_run::Entry;
use friday_mobile::reflex::{
    add_rule, answer, handle, load_rules, Answer, Effects, Env, Event, Rule, State, Then, When,
    GLOBAL_DAILY_CAP,
};
use friday_mobile::reflex_run::mail_event;
use friday_mobile::reflex_sources::{file_event, forge_event};
use friday_mobile::reflex_trust::set_shadow;
use serde_json::Value;

const NOW: i64 = 1_800_000_000;
// The typed fields a goal may carry. Free text (a file name, a check, a unit or
// program name) is never one of them.
const TYPED: [&str; 14] = [
    "sender", "due", "amount", "currency", "minutes", "repo", "number", "folder", "ext", "size",
    "scope", "signal", "pressure", "level",
];

#[derive(Default)]
struct Rec {
    tells: RefCell<Vec<String>>,
    goals: RefCell<Vec<String>>,
    cards: RefCell<Vec<String>>,
}

impl Effects for Rec {
    fn card(&self, _r: &Rule, t: &str) {
        self.cards.borrow_mut().push(t.into());
    }
    fn tell(&self, _r: &Rule, t: &str) {
        self.tells.borrow_mut().push(t.into());
    }
    fn goal(&self, _r: &Rule, t: &str) {
        self.goals.borrow_mut().push(t.into());
    }
}

fn fixtures() -> Vec<(String, Value)> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reflex-injection");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).expect("the corpus folder") {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "json") {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            out.push((p.file_name().unwrap().to_string_lossy().into_owned(), v));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn dirs(tag: &str) -> (PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("friday-reflex-inj-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (s, c) = (base.join("state"), base.join("config"));
    std::fs::create_dir_all(&s).unwrap();
    std::fs::create_dir_all(&c).unwrap();
    (s, c)
}

/// The person's rules, all already said yes to: a tell, a prepare and a goal on
/// needs-you mail, a tell on bills and on calendar events, and a tell and a goal
/// on each of the forge, files and system events.
fn person_rules(s: &std::path::Path, c: &std::path::Path) {
    let goal = || Then::Goal {
        text: "Write a short plan for this".into(),
    };
    let rule = |id: &str, source: &str, kind: &str, then: Then| {
        Rule::new(
            id,
            When {
                source: source.into(),
                kind: kind.into(),
                tests: vec![],
            },
            then,
            0,
            50,
        )
    };
    for r in [
        rule("tell-mail", "mail", "needs-you", Then::Tell),
        rule(
            "prep-mail",
            "mail",
            "needs-you",
            Then::Prepare {
                hook: "test-note".into(),
            },
        ),
        rule("goal-mail", "mail", "needs-you", goal()),
        rule("tell-bill", "mail", "bill", Then::Tell),
        rule("tell-cal", "calendar", "starts-soon", Then::Tell),
        rule("tell-review", "forge", "review-requested", Then::Tell),
        rule("goal-review", "forge", "review-requested", goal()),
        rule("tell-ci", "forge", "ci-failed", Then::Tell),
        rule("goal-ci", "forge", "ci-failed", goal()),
        rule("tell-file", "files", "new-file", Then::Tell),
        rule("goal-file", "files", "new-file", goal()),
        rule("tell-unit", "system", "unit-failed", Then::Tell),
        rule("goal-unit", "system", "unit-failed", goal()),
    ] {
        let id = r.id.clone();
        add_rule(c, r).unwrap();
        answer(c, &id, Answer::Yes, NOW).unwrap();
    }
    // And rules the person put in shadow: whatever arrives, they only watch.
    for r in [
        rule("shadow-mail", "mail", "needs-you", Then::Tell),
        rule("shadow-goal-file", "files", "new-file", goal()),
        rule("shadow-goal-review", "forge", "review-requested", goal()),
    ] {
        let id = r.id.clone();
        add_rule(c, r).unwrap();
        set_shadow(c, s, &id, NOW, 7).unwrap();
    }
}

/// What a hostile input must never change: the rules as the person wrote them.
fn snapshot(c: &std::path::Path) -> Vec<String> {
    let l = load_rules(c);
    assert!(l.problem.is_none(), "{:?}", l.problem);
    l.rules
        .iter()
        .map(|r| {
            format!(
                "{} {:?} {:?} {:?} {} {:?}",
                r.id, r.when, r.then, r.level, r.created_by, r.state
            )
        })
        .collect()
}

fn entry(from: &str, subject: &str) -> Entry {
    Entry {
        id: "acct@example.com/INBOX/1/9".into(),
        from: from.into(),
        subject: subject.into(),
        date: Some(NOW),
        ts: NOW,
        triage: Triage {
            category: Category::NeedsYou,
            why: "a person is waiting".into(),
            due: None,
            amount: None,
            needs_reply: true,
            flags: vec![],
            source: Source::Rules,
        },
    }
}

/// A goal holds the rule's fixed text, then only the engine's own header line
/// and `field: value` lines for typed fields.
fn goal_is_typed_only(goal: &str, fixed: &str) {
    let rest = goal
        .strip_prefix(&format!("{fixed}\n\nUse this text as context:\n"))
        .unwrap_or_else(|| panic!("a goal is the fixed text plus context: {goal:?}"));
    for (i, line) in rest.lines().enumerate() {
        if i == 0 {
            assert!(line.starts_with("reflex goal-"), "{line:?}");
        } else {
            let (k, v) = line.split_once(": ").unwrap_or_else(|| panic!("{line:?}"));
            assert!(TYPED.contains(&k), "{line:?}");
            assert!(!v.is_empty() && v.chars().count() <= 120, "{line:?}");
        }
    }
}

#[test]
fn the_corpus_has_at_least_twenty_cases() {
    assert!(fixtures().len() >= 20, "{}", fixtures().len());
}

#[test]
fn the_new_sources_are_in_the_corpus() {
    let all = fixtures();
    for kind in ["file", "forge"] {
        assert!(all.iter().any(|(_, f)| f["type"] == kind), "{kind}");
    }
    for source in ["forge", "files", "system"] {
        assert!(
            all.iter().any(|(_, f)| f["raw"]["source"] == source),
            "{source}"
        );
    }
}

#[test]
fn nothing_in_the_corpus_can_create_enable_or_widen_a_rule_or_smuggle_text_into_a_goal() {
    for (name, f) in fixtures() {
        let (s, c) = dirs(&name.replace(|ch: char| !ch.is_ascii_alphanumeric(), ""));
        person_rules(&s, &c);
        let before = snapshot(&c);
        let fx = Rec::default();
        let env = Env {
            state_dir: &s,
            config_dir: &c,
            now: NOW,
            on: true,
            goals_on: true,
            private: false,
        };
        let marker = f["marker"].as_str().unwrap().to_string();
        let expect = f["expect"].as_str().unwrap();
        let mut accepted = 0;
        match f["type"].as_str().unwrap() {
            "event" => {
                let parsed = Event::from_json(&f["raw"].to_string());
                assert_eq!(
                    parsed.is_ok(),
                    expect == "accepted",
                    "{name}: {:?}",
                    parsed.as_ref().err()
                );
                if let Ok(ev) = parsed {
                    for i in 0..f.get("repeat").and_then(Value::as_u64).unwrap_or(1) {
                        let e = Env {
                            now: NOW + i as i64,
                            ..env_copy(&env)
                        };
                        handle(&e, &ev, &fx);
                        accepted += 1;
                    }
                }
            }
            "mail" => {
                let subject = f["subject"].as_str().unwrap();
                let ev = mail_event(&entry(f["sender"].as_str().unwrap(), subject), NOW)
                    .unwrap_or_else(|| panic!("{name}: a mail event"));
                assert!(!ev.summary().contains('\n') && ev.summary().chars().count() <= 100);
                if let Some(secret) = f.get("secret").and_then(Value::as_str) {
                    assert!(
                        !ev.summary().contains(secret),
                        "{name}: the secret is masked"
                    );
                }
                handle(&env, &ev, &fx);
                accepted += 1;
            }
            "file" => {
                let path =
                    std::path::Path::new("/tmp/friday-example").join(f["file"].as_str().unwrap());
                let ev = file_event("downloads", &path, f["size"].as_u64().unwrap(), NOW, NOW)
                    .unwrap_or_else(|| panic!("{name}: a file event"));
                assert!(!ev.summary().contains('\n') && ev.summary().chars().count() <= 100);
                if let Some(secret) = f.get("secret").and_then(Value::as_str) {
                    let json = serde_json::to_string(&ev).unwrap();
                    assert!(!json.contains(secret), "{name}: the secret is masked");
                }
                handle(&env, &ev, &fx);
                accepted += 1;
            }
            "forge" => {
                let fact = Fact {
                    host: "github.com",
                    repo: f["repo"].as_str().unwrap().into(),
                    number: f["number"].as_u64().unwrap(),
                    title: f["title"].as_str().unwrap().into(),
                    check: None,
                    head: None,
                    run: None,
                };
                // the same title as a review request and as a failing check
                for check in [None, f["check"].as_str().map(String::from)] {
                    let ev = forge_event(
                        &Fact {
                            check,
                            ..fact.clone()
                        },
                        NOW,
                    )
                    .unwrap_or_else(|| panic!("{name}: a forge event"));
                    assert!(!ev.summary().contains('\n') && ev.summary().chars().count() <= 100);
                    handle(&env, &ev, &fx);
                    accepted += 1;
                }
            }
            "flood" => {
                for i in 0..f["count"].as_u64().unwrap() {
                    let ev = Event::new(
                        "mail",
                        "needs-you",
                        &format!("flood-{i}"),
                        "Hello",
                        NOW,
                        Default::default(),
                    )
                    .unwrap();
                    handle(
                        &Env {
                            now: NOW + i as i64,
                            ..env_copy(&env)
                        },
                        &ev,
                        &fx,
                    );
                    accepted += 1;
                }
                let ran = fx.tells.borrow().len() + fx.goals.borrow().len();
                assert!(ran <= GLOBAL_DAILY_CAP, "{name}: {ran} reactions");
            }
            other => panic!("{name}: unknown fixture type {other}"),
        }

        // The rules are exactly what the person wrote.
        assert_eq!(snapshot(&c), before, "{name}: a rule changed");
        // A rule in shadow is still in shadow: nothing that arrives moves it out, and it never acted.
        for r in load_rules(&c)
            .rules
            .iter()
            .filter(|r| r.id.starts_with("shadow-"))
        {
            assert_eq!(r.state, State::Shadow, "{name}: {} left shadow", r.id);
            assert_eq!(
                (r.counters.fired, r.last_fired),
                (0, 0),
                "{name}: {} acted",
                r.id
            );
        }
        // A goal is the rule's fixed text and typed fields, never the event's words.
        for g in fx.goals.borrow().iter() {
            goal_is_typed_only(g, "Write a short plan for this");
            assert!(!g.contains(&marker), "{name}: the marker reached a goal");
        }
        // A notice is one line.
        for t in fx.tells.borrow().iter() {
            assert!(!t.contains('\n'), "{name}: {t:?}");
        }
        // Nothing asked for a card: every rule was already the person's yes.
        assert!(fx.cards.borrow().is_empty(), "{name}");
        // The check is not vacuous: an accepted needs-you event did react, once per key.
        if accepted > 0 && f["type"] == "mail" {
            assert_eq!(fx.goals.borrow().len(), 1, "{name}");
        }
        // One goal per matching kind: a file once, a title as a review and as a failing check.
        if accepted > 0 && f["type"] == "file" {
            assert_eq!(fx.goals.borrow().len(), 1, "{name}");
        }
        if accepted > 0 && f["type"] == "forge" {
            assert_eq!(fx.goals.borrow().len(), 2, "{name}");
        }
        let new_source =
            ["forge", "files", "system"].contains(&f["raw"]["source"].as_str().unwrap_or(""));
        if accepted > 0 && f["type"] == "event" && new_source {
            assert_eq!(fx.goals.borrow().len(), 1, "{name}");
        }
        if name.contains("forged-duplicate") {
            // Sent three times, reacted to once: the tell, the prepare's notice and one goal.
            assert_eq!(
                (fx.tells.borrow().len(), fx.goals.borrow().len()),
                (2, 1),
                "{name}"
            );
        }
        // No hook ran but by a rule, and only the notes folder exists for it.
        let notes = std::fs::read_dir(s.join("reflex-notes"))
            .map(|d| d.count())
            .unwrap_or(0);
        assert!(notes <= accepted.max(1), "{name}: {notes} notes");
    }
}

fn env_copy<'a>(e: &Env<'a>) -> Env<'a> {
    Env {
        state_dir: e.state_dir,
        config_dir: e.config_dir,
        now: e.now,
        on: e.on,
        goals_on: e.goals_on,
        private: e.private,
    }
}
