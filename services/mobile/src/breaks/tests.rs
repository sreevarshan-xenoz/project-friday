use std::cell::RefCell;
use std::path::PathBuf;

use chrono::{Local, TimeZone};

use super::*;

fn dirs(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("friday-breaks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (s, c) = (root.join("state"), root.join("config"));
    std::fs::create_dir_all(&s).unwrap();
    std::fs::create_dir_all(&c).unwrap();
    crate::features::enable_in(&c, FEATURE).unwrap();
    (s, c)
}

/// A local time on 2026-12-03.
fn at(h: u32, m: u32) -> i64 {
    Local
        .with_ymd_and_hms(2026, 12, 3, h, m, 0)
        .earliest()
        .unwrap()
        .timestamp()
}

#[derive(Default)]
struct Rec {
    ran: RefCell<Vec<Command>>,
}

impl Effects for Rec {
    fn run(&self, c: &Command) {
        self.ran.borrow_mut().push(c.clone());
    }
}

impl Rec {
    fn count(&self) -> usize {
        self.ran.borrow().len()
    }
}

fn env<'a>(s: &'a Path, c: &'a Path, now: i64) -> Env<'a> {
    Env {
        state_dir: s,
        config_dir: c,
        now,
        on: crate::features::opt_in_on_dir(c, FEATURE),
        private: false,
    }
}

/// One presence report as the shell sends it, with the person at work.
fn report(s: &Path, now: i64, away: bool, mic: bool, holds: Option<&[&str]>) {
    let holds = holds.map(|h| h.iter().map(|x| x.to_string()).collect());
    let p = presence::report_with(s, "kitty", away, mic, holds, now).unwrap();
    observe(s, true, &p, now);
}

fn working(s: &Path, now: i64) {
    report(s, now, false, false, Some(&[]));
}

/// Reports every five minutes from `from` to `to` (both included).
fn work_between(s: &Path, from: i64, to: i64) {
    let mut t = from;
    while t <= to {
        working(s, t);
        t += 300;
    }
}

#[test]
fn it_fires_once_after_ninety_minutes_unbroken() {
    let (s, c) = dirs("once");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 25));
    // Not yet: the answer is the one moment it can be due, not a poll.
    assert_eq!(tick(&env(&s, &c, at(9, 25)), &fx), Some(at(9, 30)));
    assert_eq!(fx.count(), 0);
    working(&s, at(9, 30));
    let next = tick(&env(&s, &c, at(9, 30)), &fx);
    assert_eq!(fx.count(), 1);
    let text = fx.ran.borrow()[0].args.last().cloned().unwrap();
    assert_eq!(text, "You've been at it for 90 minutes. A short break?");
    assert_eq!(next, Some(at(11, 0)));
    // The notice is still up, then it runs out: still the one nudge.
    working(&s, at(9, 35));
    tick(&env(&s, &c, at(9, 35)), &fx);
    assert_eq!(answer(&s, &c, Answer::Ignored, at(9, 35)), None);
    work_between(&s, at(9, 40), at(10, 55));
    for t in [at(9, 40), at(10, 0), at(10, 55)] {
        assert_eq!(tick(&env(&s, &c, t), &fx), Some(at(11, 0)));
    }
    assert_eq!(
        fx.count(),
        1,
        "not again until another stretch of 90 minutes"
    );
}

#[test]
fn a_five_minute_gap_starts_the_count_over() {
    let (s, c) = dirs("gap");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 0));
    // Five minutes without input: the shell says away.
    report(&s, at(9, 5), true, false, Some(&[]));
    assert_eq!(load(&s).streak_start, None);
    assert_eq!(
        tick(&env(&s, &c, at(9, 5)), &fx),
        None,
        "away: nothing counted"
    );
    work_between(&s, at(9, 10), at(9, 30));
    assert_eq!(tick(&env(&s, &c, at(9, 30)), &fx), Some(at(10, 40)));
    assert_eq!(
        fx.count(),
        0,
        "90 minutes since 08:00, but not since the break"
    );
    work_between(&s, at(9, 35), at(10, 40));
    tick(&env(&s, &c, at(10, 40)), &fx);
    assert_eq!(fx.count(), 1);
}

#[test]
fn a_silence_is_not_counted_as_work() {
    let (s, c) = dirs("silent");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(8, 30));
    // The computer slept: no report for over an hour.
    working(&s, at(9, 45));
    assert_eq!(load(&s).streak_start, Some(at(9, 45)));
    assert_eq!(tick(&env(&s, &c, at(9, 45)), &fx), Some(at(11, 15)));
    assert_eq!(fx.count(), 0);
}

#[test]
fn an_old_report_is_unknown_and_shows_nothing() {
    let (s, c) = dirs("stale");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 30));
    // The shell stopped reporting: nothing is shown on a guess.
    assert_eq!(tick(&env(&s, &c, at(10, 30)), &fx), None);
    assert_eq!(fx.count(), 0);
}

/// Long work with the last report carrying `last`; the nudge is held, and the
/// next clear report lets it through.
fn held_then_free(name: &str, last: impl Fn(&Path, i64), prepare: impl Fn(&Path)) {
    let (s, c) = dirs(name);
    prepare(&s);
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 25));
    last(&s, at(9, 30));
    tick(&env(&s, &c, at(9, 30)), &fx);
    assert_eq!(fx.count(), 0, "{name}: held");
    working(&s, at(9, 35));
    tick(&env(&s, &c, at(9, 35)), &fx);
    assert_eq!(fx.count(), 1, "{name}: free again");
}

#[test]
fn it_never_shows_during_a_call_a_screen_share_full_screen_focus_or_typing() {
    held_then_free("call", |s, t| report(s, t, false, true, Some(&[])), |_| {});
    held_then_free(
        "share",
        |s, t| report(s, t, false, false, Some(&["video"])),
        |_| {},
    );
    held_then_free(
        "full",
        |s, t| report(s, t, false, false, Some(&["full"])),
        |_| {},
    );
    held_then_free(
        "dnd",
        |s, t| report(s, t, false, false, Some(&["dnd"])),
        |_| {},
    );
    held_then_free(
        "busy",
        |s, t| report(s, t, false, false, Some(&["busy"])),
        |_| {},
    );
    // A shell that does not say what is on screen holds it too.
    held_then_free("unsaid", |s, t| report(s, t, false, false, None), |_| {});
    held_then_free(
        "unknown",
        |s, t| report(s, t, false, false, Some(&["something-new"])),
        |_| {},
    );
}

#[test]
fn quiet_and_quiet_hours_hold_it() {
    // The quiet contract.
    let (s, c) = dirs("quiet");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 30));
    std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
    tick(&env(&s, &c, at(9, 30)), &fx);
    assert_eq!(fx.count(), 0);
    std::fs::remove_file(crate::shell_state::quiet_flag_in(&s)).unwrap();
    working(&s, at(9, 35));
    tick(&env(&s, &c, at(9, 35)), &fx);
    assert_eq!(fx.count(), 1);

    // A quiet lease with an end: the timer goes to the end.
    let (s, c) = dirs("lease");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 30));
    std::fs::write(crate::shell_state::quiet_flag_in(&s), at(9, 50).to_string()).unwrap();
    assert_eq!(tick(&env(&s, &c, at(9, 30)), &fx), Some(at(9, 50)));
    assert_eq!(fx.count(), 0);

    // Quiet hours 09:00-10:00.
    let (s, c) = dirs("hours");
    let fx = Rec::default();
    crate::quiet_hours::set(&s, Some((9 * 60, 10 * 60))).unwrap();
    work_between(&s, at(8, 0), at(9, 55));
    tick(&env(&s, &c, at(9, 55)), &fx);
    assert_eq!(fx.count(), 0, "inside the quiet hours");
    working(&s, at(10, 5));
    tick(&env(&s, &c, at(10, 5)), &fx);
    assert_eq!(fx.count(), 1, "after them");
}

#[test]
fn private_mode_panic_and_a_muted_kind_hold_it() {
    let (s, c) = dirs("private");
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(9, 30));
    let mut e = env(&s, &c, at(9, 30));
    e.private = true;
    assert_eq!(tick(&e, &fx), None);
    std::fs::write(s.join("panic"), "").unwrap();
    assert_eq!(tick(&env(&s, &c, at(9, 30)), &fx), None);
    std::fs::remove_file(s.join("panic")).unwrap();
    assert!(crate::interrupt_budget::is_known_kind(BUDGET_KIND));
    crate::interrupt_budget::mute_in(&s, BUDGET_KIND).unwrap();
    assert_eq!(tick(&env(&s, &c, at(9, 30)), &fx), None);
    assert_eq!(fx.count(), 0);
    crate::interrupt_budget::unmute_in(&s, BUDGET_KIND).unwrap();
    tick(&env(&s, &c, at(9, 30)), &fx);
    assert_eq!(fx.count(), 1);
}

#[test]
fn it_is_at_most_twice_a_day() {
    let (s, c) = dirs("twice");
    let fx = Rec::default();
    let mut t = at(8, 0);
    let end = at(16, 0);
    let mut last = None;
    while t <= end {
        working(&s, t);
        last = tick(&env(&s, &c, t), &fx);
        // Each notice runs out unanswered.
        answer(&s, &c, Answer::Ignored, t);
        t += 300;
    }
    assert_eq!(fx.count(), 2, "09:30 and 11:00, not 12:30");
    let midnight = Local
        .with_ymd_and_hms(2026, 12, 4, 0, 0, 0)
        .earliest()
        .unwrap()
        .timestamp();
    assert_eq!(last, Some(midnight), "the timer waits for tomorrow");
}

#[test]
fn three_dismissals_switch_it_off_and_say_so_once() {
    let (s, c) = dirs("dismiss");
    assert!(crate::features::opt_in_on_dir(&c, FEATURE));
    assert_eq!(answer(&s, &c, Answer::NotNow, at(9, 0)), None);
    assert_eq!(
        answer(&s, &c, Answer::Ignored, at(9, 1)),
        None,
        "running out counts for nothing"
    );
    assert_eq!(answer(&s, &c, Answer::Closed, at(10, 0)), None);
    assert!(crate::features::opt_in_on_dir(&c, FEATURE));
    let notice = answer(&s, &c, Answer::NotNow, at(11, 0)).expect("the one notice");
    assert!(notice.args.last().unwrap().contains("friday breaks on"));
    assert!(!crate::features::opt_in_on_dir(&c, FEATURE));
    assert!(std::fs::read_to_string(c.join("features-off"))
        .unwrap()
        .contains(FEATURE));
    // Off: nothing runs, and nothing is counted.
    let fx = Rec::default();
    work_between(&s, at(12, 0), at(14, 0));
    assert_eq!(tick(&env(&s, &c, at(14, 0)), &fx), None);
    assert_eq!(fx.count(), 0);
    assert!(
        load(&s).streak_start.is_some(),
        "it was counted before it went off"
    );
}

#[test]
fn never_switches_it_off_at_once() {
    let (s, c) = dirs("never");
    assert_eq!(answer(&s, &c, Answer::Never, at(9, 0)), None);
    assert!(!crate::features::opt_in_on_dir(&c, FEATURE));
}

#[test]
fn a_switch_that_is_off_counts_nothing() {
    let (s, c) = dirs("off");
    let p = presence::report_with(&s, "kitty", false, false, Some(vec![]), at(8, 0)).unwrap();
    observe(&s, false, &p, at(8, 0));
    assert!(!s.join(STATE).exists());
    let _ = std::fs::remove_file(c.join(FEATURE));
    let fx = Rec::default();
    assert_eq!(tick(&env(&s, &c, at(9, 30)), &fx), None);
}

#[test]
fn the_answer_comes_from_the_notice_tool_and_the_clock() {
    assert_eq!(classify("later\n", 3000, true), Answer::NotNow);
    assert_eq!(classify("never\n", 3000, true), Answer::Never);
    // Closed by hand before it ran out.
    assert_eq!(classify("", 4_000, true), Answer::Closed);
    // Ran out.
    assert_eq!(classify("", 20_100, true), Answer::Ignored);
    // The tool failed: no notice daemon, not an answer.
    assert_eq!(classify("", 50, false), Answer::Ignored);
}

#[test]
fn the_only_command_it_ever_runs_is_the_desktop_notice() {
    let (s, c) = dirs("commands");
    let fx = Rec::default();
    // Three mornings, each dismissed: the third switches it off, with its notice.
    for day in 0..3 {
        let off = day * 86_400;
        work_between(&s, at(8, 0) + off, at(9, 30) + off);
        let before = fx.count();
        tick(&env(&s, &c, at(9, 30) + off), &fx);
        assert_eq!(fx.count(), before + 1);
        if let Some(n) = answer(&s, &c, Answer::NotNow, at(9, 31) + off) {
            fx.run(&n);
        }
    }
    assert!(!crate::features::opt_in_on_dir(&c, FEATURE));
    let ran = fx.ran.borrow();
    assert_eq!(ran.len(), 4, "{ran:?}");
    for cmd in ran.iter() {
        assert_eq!(cmd.program, "notify-send", "{cmd:?}");
        let words = cmd.args.join(" ").to_lowercase();
        for banned in [
            "lock",
            "mute",
            "dim",
            "brightness",
            "pactl",
            "wpctl",
            "amixer",
            "loginctl",
            "hyprlock",
            "dpms",
            "suspend",
            "idle",
            "volume",
            "xdotool",
            "ydotool",
        ] {
            assert!(!words.contains(banned), "{banned} in {cmd:?}");
        }
        // Only a title and one short line follow the notice's own options.
        let dash = cmd.args.iter().position(|a| a == "--").unwrap();
        assert_eq!(cmd.args.len() - dash, 3, "{cmd:?}");
        for opt in &cmd.args[..dash] {
            assert!(
                opt == "--wait"
                    || opt.starts_with("--app-name=")
                    || opt.starts_with("--expire-time=")
                    || opt.starts_with("--action="),
                "{opt}"
            );
        }
    }
}

#[test]
fn the_interval_is_a_setting_with_limits() {
    let (s, c) = dirs("every");
    assert_eq!(every_minutes(&c), 90);
    let out = cli(&s, &c, at(8, 0), &["every".into(), "45".into()], false).unwrap();
    assert!(out.contains("45 minutes"));
    assert_eq!(every_minutes(&c), 45);
    for bad in ["5", "9999", "soon", "-3"] {
        assert!(cli(&s, &c, at(8, 0), &["every".into(), bad.into()], false).is_err());
    }
    assert_eq!(every_minutes(&c), 45);
    let fx = Rec::default();
    work_between(&s, at(8, 0), at(8, 45));
    tick(&env(&s, &c, at(8, 45)), &fx);
    assert_eq!(fx.count(), 1);
    assert!(fx.ran.borrow()[0]
        .args
        .last()
        .unwrap()
        .contains("45 minutes"));
}

#[test]
fn turning_it_on_needs_a_person_and_starts_fresh() {
    let (s, c) = dirs("cli");
    let _ = std::fs::remove_file(c.join(FEATURE));
    assert!(cli(&s, &c, at(8, 0), &[], false)
        .unwrap()
        .contains("off (friday breaks on)"));
    let refused = cli(&s, &c, at(8, 0), &["on".into()], false).unwrap_err();
    assert!(refused.contains("needs you at a terminal"));
    assert!(!c.join(FEATURE).exists(), "and changed nothing");
    // A stale count from before is dropped.
    save(
        &s,
        &State {
            dismissals: 2,
            streak_start: Some(5),
            ..State::default()
        },
    );
    let on = cli(&s, &c, at(8, 0), &["on".into()], true).unwrap();
    assert!(on.contains("never uses a camera, a microphone or posture"));
    assert!(on.contains("never locks, mutes or dims"));
    assert!(c.join(FEATURE).exists());
    assert_eq!(load(&s), State::default());
    let status = cli(&s, &c, at(8, 0), &["status".into()], false).unwrap();
    assert!(status.contains("after 90 minutes"), "{status}");
    assert!(status.contains("Dismissed so far: 0 of 3"), "{status}");
    assert!(cli(&s, &c, at(8, 0), &["off".into()], false)
        .unwrap()
        .contains("off"));
    assert!(!c.join(FEATURE).exists());
    assert!(cli(&s, &c, at(8, 0), &["bogus".into()], false).is_err());
}

#[test]
fn a_report_wakes_the_daemon_only_when_a_nudge_could_be_due() {
    let (s, c) = dirs("wake");
    work_between(&s, at(8, 0), at(9, 25));
    assert!(!wants_nudge(&s, &c, true, at(9, 25)));
    assert!(wants_nudge(&s, &c, true, at(9, 30)));
    assert!(!wants_nudge(&s, &c, false, at(9, 30)));
}
