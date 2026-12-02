//! Wait without blocking (AW-11): a mission step that needs something not
//! there yet is parked on its own, the other steps carry on, and it resumes
//! when its condition is true. A condition is only looked at, never forced:
//! nothing here crosses a hard stop, and giving up is a plain note.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// How long a parked step waits when the mission has no end of its own.
pub const DEFAULT_LIMIT: i64 = 7 * 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "arg", rename_all = "snake_case")]
pub enum Condition {
    FileExists(String),
    UnitActive(String),
    /// True once the person has said something (`friday mission say`).
    PersonAnswers,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub step: String,
    pub on: Condition,
    pub since: i64,
}

impl Condition {
    pub fn describe(&self) -> String {
        match self {
            Condition::FileExists(p) => format!("{p} to exist"),
            Condition::UnitActive(u) => format!("{u} to be running"),
            Condition::PersonAnswers => "your answer".into(),
        }
    }

    /// Whether it holds now. `unit_active` asks the system; a person's answer
    /// is cleared by [`answered`], not checked here.
    pub fn holds(&self, unit_active: &dyn Fn(&str) -> bool) -> bool {
        match self {
            Condition::FileExists(p) => Path::new(p).exists(),
            Condition::UnitActive(u) => unit_active(u),
            Condition::PersonAnswers => false,
        }
    }
}

impl Waiting {
    pub fn describe(&self, now: i64) -> String {
        format!(
            "{}: waiting for {} since {} ago",
            self.step,
            self.on.describe(),
            crate::standing::human_span(now - self.since)
        )
    }
}

/// Parks a step (replacing one already parked under the same name).
pub fn park(waits: &mut Vec<Waiting>, step: &str, on: Condition, now: i64) {
    waits.retain(|w| w.step != step);
    waits.push(Waiting {
        step: step.into(),
        on,
        since: now,
    });
}

/// The person answered: frees the steps waiting for that. Returns notes.
pub fn answered(waits: &mut Vec<Waiting>) -> Vec<String> {
    let mut notes = Vec::new();
    waits.retain(|w| {
        let hit = w.on == Condition::PersonAnswers;
        if hit {
            notes.push(format!("{} can go on: you answered.", w.step));
        }
        !hit
    });
    notes
}

/// On the mission's tick: frees steps whose condition now holds and gives up
/// on those waiting past `until` (or [`DEFAULT_LIMIT`] without one). Steps
/// still waiting stay parked; nothing else is touched. Returns notes.
pub fn sweep(
    waits: &mut Vec<Waiting>,
    now: i64,
    until: Option<i64>,
    unit_active: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut notes = Vec::new();
    waits.retain(|w| {
        if w.on.holds(unit_active) {
            notes.push(format!("{} can go on: {} now.", w.step, w.on.describe()));
            false
        } else if until.map_or(now - w.since >= DEFAULT_LIMIT, |u| now >= u) {
            notes.push(format!(
                "Gave up waiting for {} (for {}); that step is dropped.",
                w.on.describe(),
                w.step
            ));
            false
        } else {
            true
        }
    });
    notes
}

/// Whether a unit is running (user session first, then system); Linux only.
#[cfg(target_os = "linux")]
pub fn unit_is_active(name: &str) -> bool {
    ["--user", "--system"].iter().any(|scope| {
        std::process::Command::new("systemctl")
            .args([scope, "is-active", "--quiet", "--", name])
            .status()
            .is_ok_and(|s| s.success())
    })
}

#[cfg(not(target_os = "linux"))]
pub fn unit_is_active(_name: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn a_file_frees_its_step_and_others_stay_parked() {
        let dir = std::env::temp_dir().join(format!("friday-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("report.txt");
        let mut w = Vec::new();
        park(
            &mut w,
            "send summary",
            Condition::FileExists(f.display().to_string()),
            100,
        );
        park(&mut w, "restart", Condition::UnitActive("db".into()), 100);
        assert!(sweep(&mut w, 200, None, &none).is_empty());
        assert_eq!(w.len(), 2);
        std::fs::write(&f, "x").unwrap();
        let notes = sweep(&mut w, 300, None, &none);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].starts_with("send summary can go on"));
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].step, "restart");
        let notes = sweep(&mut w, 400, None, &|u| u == "db");
        assert_eq!(notes.len(), 1);
        assert!(w.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn it_gives_up_at_the_limit_with_a_plain_note() {
        let mut w = Vec::new();
        park(
            &mut w,
            "a",
            Condition::FileExists("/nonexistent/x".into()),
            100,
        );
        assert!(sweep(&mut w, 100 + DEFAULT_LIMIT - 1, None, &none).is_empty());
        let notes = sweep(&mut w, 100 + DEFAULT_LIMIT, None, &none);
        assert!(notes[0].contains("Gave up waiting"));
        assert!(w.is_empty());
        // A mission with its own end gives up when it ends.
        park(&mut w, "b", Condition::UnitActive("x".into()), 100);
        assert!(sweep(&mut w, 150, Some(200), &none).is_empty());
        assert_eq!(sweep(&mut w, 200, Some(200), &none).len(), 1);
    }

    #[test]
    fn only_the_person_frees_a_person_wait() {
        let mut w = Vec::new();
        park(&mut w, "pay", Condition::PersonAnswers, 0);
        park(&mut w, "pay", Condition::PersonAnswers, 5);
        assert_eq!(w.len(), 1);
        // Never freed by a sweep (so a hard stop is never crossed to get unstuck).
        assert!(sweep(&mut w, 10, None, &|_| true).is_empty());
        assert_eq!(w.len(), 1);
        assert_eq!(answered(&mut w).len(), 1);
        assert!(w.is_empty());
    }

    #[test]
    fn it_says_what_it_waits_for() {
        let w = Waiting {
            step: "build".into(),
            on: Condition::UnitActive("db".into()),
            since: 0,
        };
        assert_eq!(
            w.describe(7200),
            "build: waiting for db to be running since 2 hour(s) ago"
        );
    }
}
