//! The confidence gate (AW-20, `docs/design/CONFIDENCE-GATE-2026-12.md`).
//!
//! A step that can be taken back runs without asking at `friday autonomy
//! act`. This asks one more question of it: how sure is FRIDAY that it is the
//! right step? One deterministic score from facts the daemon already has, no
//! model call, nothing read from the screen:
//!
//! `score = risk x uncertainty x irreversibility`, each 0.1 to 1.0.
//!
//! Above [`THRESHOLD`] the step asks, with the strongest reason on the card
//! in one plain line. At or below it, nothing changes. It only ever turns
//! "do and tell" into "ask": it never runs anything, never loosens a hard
//! stop, and never learns from answers. The switch is [`SWITCH`] (opt-in,
//! off by default).

use crate::risk_table::{self, Level};

/// The switch (opt-in: its flag file in the config folder).
pub const SWITCH: &str = "confidence-gate";

/// Above this a step asks. Fixed: there is no knob.
pub const THRESHOLD: f64 = 0.25;

/// A reason to doubt a step, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// The window or app was found by part of its name, not exactly.
    FuzzyTarget,
    /// The ask did not name this target: the tool had to guess it.
    GuessedTarget,
    /// A step of this task already failed.
    FailedBefore,
    /// The task has used most of the steps it is allowed.
    LateInBudget,
}

impl Signal {
    /// A short name for the action log (`friday autonomy why`).
    pub fn name(self) -> &'static str {
        match self {
            Signal::FuzzyTarget => "fuzzy-target",
            Signal::GuessedTarget => "guessed-target",
            Signal::FailedBefore => "failed-before",
            Signal::LateInBudget => "late-in-budget",
        }
    }

    /// The one plain line for the approval card.
    pub fn reason(self) -> &'static str {
        match self {
            Signal::FuzzyTarget => "I'm not sure this is the right window.",
            Signal::GuessedTarget => "Your ask didn't name exactly this, so I had to guess.",
            Signal::FailedBefore => "An earlier step of this task already failed.",
            Signal::LateInBudget => "This task has used up most of the steps it is allowed.",
        }
    }
}

/// What the daemon knows about how sure it is, for the step being checked.
/// `fuzzy`, `guessed` and `late` describe the next step only (the gate
/// clears them when it takes them); `failed` counts the steps of this task
/// that failed so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doubts {
    pub fuzzy: bool,
    pub guessed: bool,
    pub late: bool,
    pub failed: u32,
}

impl Doubts {
    /// The signals that hold, strongest first.
    pub fn signals(&self) -> Vec<Signal> {
        [
            (self.fuzzy, Signal::FuzzyTarget),
            (self.guessed, Signal::GuessedTarget),
            (self.failed > 0, Signal::FailedBefore),
            (self.late, Signal::LateInBudget),
        ]
        .into_iter()
        .filter_map(|(on, s)| on.then_some(s))
        .collect()
    }
}

/// Why a step was held: for the card and the action log.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub score: f64,
    pub signals: Vec<Signal>,
}

impl Held {
    /// The card's one line, from the strongest signal.
    pub fn reason(&self) -> &'static str {
        self.signals
            .first()
            .map_or("I'm not sure about this one.", |s| s.reason())
    }
}

/// How bad a wrong step of this kind is: the risk table's level for it.
fn risk(tool: &str, exact: &str) -> f64 {
    let level = match tool {
        "filesystem.read" => risk_table::level("files", "read a file"),
        "filesystem.write" => risk_table::level("files", "write a file"),
        "terminal" => risk_table::level("terminal", "run a command"),
        "windows.open" => risk_table::level("apps", "open an app you name (\"open notepad\")"),
        "desktop" => {
            let verb = exact.strip_prefix("desktop ").unwrap_or(exact);
            risk_table::desktop_level(verb.split_whitespace().next().unwrap_or(""))
        }
        _ => None,
    }
    // What the table does not name asks anyway: treat it as the top row.
    .unwrap_or(Level::Ask);
    match level {
        Level::Safe => 0.1,
        Level::Watched => 0.4,
        Level::Ask => 0.8,
        Level::Block => 1.0,
    }
}

/// How hard a wrong step is to put back: only looks 0.1, an inverse is
/// recorded 0.5, none 1.0.
fn irreversibility(tool: &str, exact: &str) -> f64 {
    let verb = exact
        .strip_prefix("desktop ")
        .and_then(|r| r.split_whitespace().next())
        .unwrap_or("");
    let reads = match tool {
        "filesystem.read" => true,
        "terminal" => crate::autonomy::only_reads(exact),
        "desktop" => risk_table::DESKTOP_SAFE.contains(&verb),
        _ => false,
    };
    if reads {
        0.1
    } else if crate::autonomy::has_inverse_or_reads(tool, exact) {
        0.5
    } else {
        1.0
    }
}

/// How unsure: no signal 0.1, one 0.5, two or more 1.0.
fn uncertainty(signals: usize) -> f64 {
    match signals {
        0 => 0.1,
        1 => 0.5,
        _ => 1.0,
    }
}

/// The score of a step with these `signals`.
pub fn score(tool: &str, exact: &str, signals: usize) -> f64 {
    risk(tool, exact) * uncertainty(signals) * irreversibility(tool, exact)
}

/// Whether this step is held, and why. `None` is "nothing changes".
pub fn judge(tool: &str, exact: &str, doubts: &Doubts) -> Option<Held> {
    let signals = doubts.signals();
    let score = score(tool, exact, signals.len());
    (score > THRESHOLD).then_some(Held { score, signals })
}

/// `friday autonomy why`: the last step the gate held, from the action log
/// in `state_dir`.
pub fn why_in(state_dir: &std::path::Path) -> String {
    why_last_held(&crate::ledger::tail_of(
        &state_dir.join(crate::action_log::FILE),
    ))
}

fn why_last_held(tail: &str) -> String {
    let last = tail
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .find(|v| v["verb"] == "asked" && v["why"] == "not sure");
    let Some(v) = last else {
        return "The confidence gate has not held any step lately. (friday feature confidence-gate on turns it on; it is off by default.)".into();
    };
    let signals = v["signals"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    format!(
        "The last step it held: {}\nWhen: {}\nScore: {:.2} (it asks above {THRESHOLD})\nWhy: {}\nSignals: {}",
        v["action"].as_str().unwrap_or("(unknown)"),
        v["ts"].as_str().unwrap_or("(unknown)"),
        v["score"].as_f64().unwrap_or(0.0),
        v["reason"].as_str().unwrap_or(""),
        if signals.is_empty() { "none" } else { &signals },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(fuzzy: bool, guessed: bool, late: bool, failed: u32) -> Doubts {
        Doubts {
            fuzzy,
            guessed,
            late,
            failed,
        }
    }

    #[test]
    fn each_signal_is_read_from_its_own_fact_and_the_strongest_comes_first() {
        assert!(Doubts::default().signals().is_empty());
        assert_eq!(d(true, false, false, 0).signals(), [Signal::FuzzyTarget]);
        assert_eq!(d(false, true, false, 0).signals(), [Signal::GuessedTarget]);
        assert_eq!(d(false, false, false, 1).signals(), [Signal::FailedBefore]);
        assert_eq!(d(false, false, false, 5).signals(), [Signal::FailedBefore]);
        assert_eq!(d(false, false, true, 0).signals(), [Signal::LateInBudget]);
        assert_eq!(
            d(true, true, true, 2).signals(),
            [
                Signal::FuzzyTarget,
                Signal::GuessedTarget,
                Signal::FailedBefore,
                Signal::LateInBudget
            ]
        );
    }

    #[test]
    fn uncertainty_is_a_step_not_a_count() {
        assert_eq!(uncertainty(0), 0.1);
        assert_eq!(uncertainty(1), 0.5);
        assert_eq!(uncertainty(2), 1.0);
        assert_eq!(uncertainty(4), 1.0);
    }

    #[test]
    fn the_risk_and_irreversibility_come_from_the_existing_tables() {
        assert_eq!(risk("terminal", "git add x"), 0.8);
        assert_eq!(risk("filesystem.write", "write /tmp/new.txt"), 0.8);
        assert_eq!(risk("filesystem.read", "read a.txt"), 0.4);
        assert_eq!(risk("windows.open", "firefox"), 0.8);
        assert_eq!(risk("desktop", "desktop focus_window {}"), 0.4);
        assert_eq!(risk("desktop", "desktop windows {}"), 0.1);
        assert_eq!(risk("something-new", "x"), 0.8, "unknown is the top row");
        assert_eq!(irreversibility("terminal", "ls -la"), 0.1);
        assert_eq!(irreversibility("terminal", "mkdir out"), 0.5);
        assert_eq!(irreversibility("terminal", "rm x"), 1.0);
        assert_eq!(irreversibility("desktop", "desktop move_window {}"), 0.5);
        assert_eq!(irreversibility("desktop", "desktop focus_window {}"), 1.0);
        assert_eq!(irreversibility("desktop", "desktop windows {}"), 0.1);
    }

    #[test]
    fn the_worked_examples_of_the_design_note() {
        // Reversible, so irreversibility 0.5 (a new folder).
        let mk = "mkdir out";
        // Safe read, one signal: 0.1 x 0.5 x 0.1 = 0.005, runs.
        assert!(judge("desktop", "desktop windows {}", &d(true, false, false, 0)).is_none());
        // Watched move, one signal: 0.4 x 0.5 x 0.5 = 0.10, runs.
        let mv = "desktop move_window {}";
        assert!((score("desktop", mv, 1) - 0.10).abs() < 1e-9);
        assert!(judge("desktop", mv, &d(true, false, false, 0)).is_none());
        // Watched move, two signals: 0.4 x 1.0 x 0.5 = 0.20, runs.
        assert!((score("desktop", mv, 2) - 0.20).abs() < 1e-9);
        assert!(judge("desktop", mv, &d(true, false, false, 1)).is_none());
        // Ask-level, one signal: 0.8 x 0.5 x 0.5 = 0.20, runs.
        assert!((score("terminal", mk, 1) - 0.20).abs() < 1e-9);
        assert!(judge("terminal", mk, &d(false, true, false, 0)).is_none());
        // Ask-level, two signals: 0.8 x 1.0 x 0.5 = 0.40, asks.
        assert!((score("terminal", mk, 2) - 0.40).abs() < 1e-9);
        let held = judge("terminal", mk, &d(false, true, false, 1)).expect("held");
        assert_eq!(held.signals, [Signal::GuessedTarget, Signal::FailedBefore]);
        assert_eq!(held.reason(), Signal::GuessedTarget.reason());
    }

    #[test]
    fn no_signal_never_asks_and_a_plain_read_never_asks() {
        for (tool, exact) in [
            ("terminal", "ls"),
            ("terminal", "mkdir out"),
            ("terminal", "rm x"),
            ("windows.open", "firefox"),
            ("filesystem.write", "write /tmp/new.txt"),
            ("desktop", "desktop focus_window {}"),
            ("desktop", "desktop move_window {}"),
            ("anything", "else"),
        ] {
            assert!(judge(tool, exact, &Doubts::default()).is_none(), "{tool}");
        }
        // Reads stay under the threshold with every signal at once.
        let all = d(true, true, true, 3);
        for (tool, exact) in [
            ("terminal", "git status"),
            ("filesystem.read", "read a.txt"),
            ("desktop", "desktop windows {}"),
        ] {
            assert!(judge(tool, exact, &all).is_none(), "{tool} {exact}");
        }
    }

    #[test]
    fn every_risk_row_crossed_with_the_signals() {
        for risk in [0.1, 0.4, 0.8] {
            for irr in [0.1, 0.5, 1.0] {
                let asks = |signals| risk * uncertainty(signals) * irr > THRESHOLD;
                // Nothing to doubt: never, whatever the step.
                assert!(!asks(0), "{risk} x {irr}");
                // Only looking: never, however unsure.
                if irr == 0.1 {
                    assert!(!(0..=4).any(asks), "{risk} x {irr}");
                }
                // A step with an inverse needs two reasons and a risky kind.
                if irr == 0.5 {
                    assert!(!asks(1), "{risk} x {irr}");
                    assert_eq!(asks(2), risk == 0.8, "{risk} x {irr}");
                }
                // A safe-kind step (a look) never asks.
                if risk == 0.1 {
                    assert!(!(0..=4).any(asks), "{risk} x {irr}");
                }
            }
        }
    }

    #[test]
    fn why_reads_the_last_held_step_from_the_log() {
        let none = why_last_held("{\"verb\":\"asked\",\"why\":\"it cannot be undone\"}\n");
        assert!(none.contains("has not held any step"), "{none}");
        let log = [
            r#"{"verb":"asked","why":"not sure","action":"desktop focus_window {\"target\":\"old\"}","score":0.4,"ts":"2031-01-01T00:00:00+00:00","reason":"x","signals":["fuzzy-target"]}"#,
            r#"{"verb":"asked","why":"not sure","action":"desktop focus_window {\"target\":\"web\"}","score":0.4,"ts":"2031-01-02T00:00:00+00:00","reason":"I'm not sure this is the right window.","signals":["fuzzy-target","failed-before"]}"#,
            r#"{"verb":"did_without_asking","action":"ls"}"#,
        ]
        .join("\n");
        let text = why_last_held(&log);
        assert!(
            text.contains("\"web\"") && !text.contains("\"old\""),
            "{text}"
        );
        assert!(text.contains("Score: 0.40"));
        assert!(text.contains("right window"));
        assert!(text.contains("fuzzy-target, failed-before"));
    }
}
