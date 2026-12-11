//! Earned trust per action class (switch: `earned-trust`, on by default; it
//! only suggests). After 5 clean runs in a row of a kind of step that asks
//! first, FRIDAY offers once, quietly, to do that kind without asking. Yes
//! writes the class to `earned-trust.conf` in the config folder (one
//! `<class> <unix time>` per line; edit or delete a line to change it); an
//! undo or a failure of that kind drops it again. Nothing is ever promoted by
//! itself, and the four hard stops (spending, sending as you, deleting or
//! overwriting, installing or admin) have no class: `classify` gives them
//! nothing, so they are never counted, offered or listed.
//!
//! Nothing here is bookkeeping of its own beyond the snooze/never list: a clean
//! run is an `approved_run` line in the action log, a failure a
//! `did_not_complete` line, an undo a record in `undo.jsonl` or `lessons.jsonl`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FEATURE: &str = "earned-trust";
pub const BUDGET_KIND: &str = "earned-trust";
/// Clean runs in a row before a class is offered.
pub const STREAK: usize = 5;
/// "Not now" (and an unanswered card) is quiet for a week.
pub const SNOOZE_SECS: i64 = 7 * 86_400;
/// At most one card an hour across classes.
pub const COOLDOWN_SECS: i64 = 3600;
const MAX_SESSIONS: usize = 32;

const CONF: &str = "earned-trust.conf";
const STATE: &str = "earned-trust.json";

/// The classes: reversible steps that ask first at `act` (they have no
/// recorded inverse). Steps that only look, or whose inverse is recorded,
/// already run without asking; the four hard stops are not here.
pub const CLASSES: [(&str, &str); 4] = [
    ("open-app", "open apps"),
    ("windows", "move and focus windows"),
    ("sound-display", "adjust volume, brightness and media"),
    ("new-file", "write new files"),
];

fn desktop_class(verb: &str) -> Option<&'static str> {
    match verb {
        "launch_app" => Some("open-app"),
        "focus_window" | "move_window" | "place_window" | "switch_workspace" => Some("windows"),
        "volume" | "brightness" | "media" => Some("sound-display"),
        _ => None,
    }
}

/// The class of a step the gate was given, or `None` for a hard stop or
/// anything that is not one of the reversible classes.
pub fn classify(tool: &str, exact: &str) -> Option<&'static str> {
    if crate::trust::touches_hard_stop(tool, exact) {
        return None;
    }
    match tool {
        "windows.open" => Some("open-app"),
        "filesystem.write" => Some("new-file"),
        "desktop" => desktop_class(&crate::trust::verb_of(tool, exact)),
        _ => None,
    }
}

fn class_of_undo(u: &crate::trust::Undo) -> Option<&'static str> {
    let (tool, verb) = crate::trust::undo_class(u)?;
    match tool.as_str() {
        "windows.open" => Some("open-app"),
        "filesystem.write" => (verb == "write").then_some("new-file"),
        "desktop" => desktop_class(&verb),
        _ => None,
    }
}

pub fn label(class: &str) -> &'static str {
    CLASSES
        .iter()
        .find(|(c, _)| *c == class)
        .map_or("", |(_, l)| l)
}

/// One thing that happened to a class: a clean run, or an undo or failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub at: i64,
    pub class: &'static str,
    pub clean: bool,
}

/// Clean runs, failures and undos of every class, oldest first, from the
/// action log and the undo records.
pub fn events(state_dir: &Path) -> Vec<Event> {
    let mut out = Vec::new();
    let text = crate::ledger::tail_of(&state_dir.join(crate::action_log::FILE));
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        let clean = match v["verb"].as_str() {
            Some("approved_run") => true,
            Some("did_not_complete") => false,
            _ => continue,
        };
        let Some(at) = v["ts"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp())
        else {
            continue;
        };
        let class = classify(
            v["tool"].as_str().unwrap_or(""),
            v["action"].as_str().unwrap_or(""),
        );
        if let Some(class) = class {
            out.push(Event { at, class, clean });
        }
    }
    for u in crate::trust::load_undos(state_dir, 0) {
        if let Some(class) = class_of_undo(&u) {
            out.push(Event {
                at: u.at,
                class,
                clean: false,
            });
        }
    }
    out.sort_by_key(|e| e.at); // stable: an undo at the same second comes after the run
    out
}

/// Clean runs in a row for `class` since its last undo or failure, ignoring
/// anything at or before `after` (a reset).
pub fn streak(events: &[Event], class: &str, after: i64) -> usize {
    events
        .iter()
        .filter(|e| e.class == class && e.at > after)
        .fold(0, |n, e| if e.clean { n + 1 } else { 0 })
}

// ---- the earned levels (config) -------------------------------------------

/// `class -> unix time it was earned`. A line without a time counts from the
/// file's own modification time, so a hand-written line is not dropped for
/// something that happened before it.
pub fn load_earned(config_dir: &Path) -> BTreeMap<String, i64> {
    let path = config_dir.join(CONF);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mtime = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut words = line.split_whitespace();
        let Some(class) = words.next() else { continue };
        // Only a known class counts: a hard stop written here does nothing.
        if let Some((c, _)) = CLASSES.iter().find(|(c, _)| *c == class) {
            let at = words.next().and_then(|w| w.parse().ok()).unwrap_or(mtime);
            out.insert((*c).to_string(), at);
        }
    }
    out
}

fn save_earned(config_dir: &Path, earned: &BTreeMap<String, i64>) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let mut text = String::from(
        "# Kinds of step FRIDAY does without asking because they went well (friday autonomy classes).\n# One `<class> <unix time>` per line; delete a line to ask first again.\n",
    );
    for (c, at) in earned {
        text.push_str(&format!("{c} {at}\n"));
    }
    std::fs::write(config_dir.join(CONF), text)
}

/// Whether `class` is earned and nothing has gone wrong since. An undo or a
/// failure after it was earned drops it (and the line is removed).
pub fn active(state_dir: &Path, config_dir: &Path, class: &str) -> bool {
    let mut earned = load_earned(config_dir);
    let Some(&since) = earned.get(class) else {
        return false;
    };
    let bad = events(state_dir)
        .iter()
        .any(|e| e.class == class && !e.clean && e.at > since);
    if bad {
        earned.remove(class);
        let _ = save_earned(config_dir, &earned);
    }
    !bad
}

// ---- snooze, never, reset (state) -----------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ClassState {
    #[serde(default)]
    snoozed_until: i64,
    #[serde(default)]
    never: bool,
    /// Runs at or before this do not count (`reset`).
    #[serde(default)]
    reset_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    classes: BTreeMap<String, ClassState>,
    #[serde(default)]
    last_shown: Option<i64>,
    #[serde(default)]
    shown_sessions: Vec<String>,
}

fn load_state(state_dir: &Path) -> State {
    std::fs::read(state_dir.join(STATE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_state(state_dir: &Path, state: &State) {
    if std::fs::create_dir_all(state_dir).is_err() {
        return;
    }
    let path = state_dir.join(STATE);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec(state).unwrap_or_default();
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let ok = opts
        .open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, &data))
        .and_then(|_| std::fs::rename(&tmp, &path));
    if ok.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

// ---- the card ---------------------------------------------------------------

/// What to ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub class: &'static str,
    pub text: String,
}

/// A class FRIDAY may offer right now, and marks it offered (quiet for a
/// week even if nobody answers). `None` when the switch is off, private mode
/// or quiet is on, the interrupt budget is spent, a card was shown this
/// session or within the hour, or no class has [`STREAK`] clean runs that is
/// not earned, snoozed or set to never. `act` is whether the level is
/// `friday autonomy act` (at the other levels a promotion would do nothing).
#[allow(clippy::too_many_arguments)]
pub fn offer(
    state_dir: &Path,
    config_dir: &Path,
    session_id: &str,
    private_mode: bool,
    act: bool,
    enabled: bool,
    now: i64,
) -> Option<Offer> {
    if !enabled || !act || private_mode {
        return None;
    }
    if crate::presence::hold_reason(state_dir, now).is_some()
        || !crate::interrupt_budget::can_allow(state_dir, BUDGET_KIND, now)
    {
        return None;
    }
    let mut state = load_state(state_dir);
    if !session_id.is_empty() && state.shown_sessions.iter().any(|s| s == session_id) {
        return None;
    }
    if state
        .last_shown
        .is_some_and(|l| l.abs_diff(now) < COOLDOWN_SECS as u64)
    {
        return None;
    }
    let earned = load_earned(config_dir);
    let evs = events(state_dir);
    let (class, text) = CLASSES.iter().find_map(|(c, l)| {
        let st = state.classes.get(*c).cloned().unwrap_or_default();
        let ready = !earned.contains_key(*c)
            && !st.never
            && st.snoozed_until <= now
            && streak(&evs, c, st.reset_at) >= STREAK;
        ready.then(|| {
            (
                *c,
                format!(
                    "FRIDAY has done {} {STREAK} times without a problem. Let it do these without asking?",
                    l
                ),
            )
        })
    })?;
    if !crate::interrupt_budget::allow(state_dir, BUDGET_KIND, now) {
        return None;
    }
    state
        .classes
        .entry(class.to_string())
        .or_default()
        .snoozed_until = now + SNOOZE_SECS;
    state.last_shown = Some(now);
    if !session_id.is_empty() {
        state.shown_sessions.push(session_id.to_string());
        let excess = state.shown_sessions.len().saturating_sub(MAX_SESSIONS);
        state.shown_sessions.drain(..excess);
    }
    save_state(state_dir, &state);
    Some(Offer { class, text })
}

/// The answer to a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    NotNow,
    Never,
}

pub fn answer(state_dir: &Path, config_dir: &Path, class: &str, a: Answer, now: i64) {
    let Some((class, _)) = CLASSES.iter().find(|(c, _)| *c == class) else {
        return;
    };
    match a {
        Answer::Yes => {
            let mut earned = load_earned(config_dir);
            earned.insert((*class).to_string(), now);
            let _ = save_earned(config_dir, &earned);
        }
        Answer::NotNow => {
            let mut state = load_state(state_dir);
            state
                .classes
                .entry((*class).to_string())
                .or_default()
                .snoozed_until = now + SNOOZE_SECS;
            save_state(state_dir, &state);
        }
        Answer::Never => {
            let mut state = load_state(state_dir);
            state.classes.entry((*class).to_string()).or_default().never = true;
            save_state(state_dir, &state);
        }
    }
}

/// Offers a card after a goal when one is due (Linux notification with
/// Yes / Not now / Never).
pub fn maybe_deliver_for_goal(state_dir: &Path, session_id: &str, private_mode: bool, now: i64) {
    let private_now = private_mode || crate::decision_cards::is_private_mode(state_dir);
    let config_dir = crate::features::config_dir();
    let Some(o) = offer(
        state_dir,
        &config_dir,
        session_id,
        private_now,
        crate::autonomy::level() == crate::autonomy::Level::Act,
        crate::features::on(FEATURE),
        now,
    ) else {
        return;
    };
    deliver_notice(state_dir, &config_dir, &o);
}

#[cfg(all(target_os = "linux", not(test)))]
fn deliver_notice(state_dir: &Path, config_dir: &Path, o: &Offer) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (sd, cd, class, body) = (
        state_dir.to_path_buf(),
        config_dir.to_path_buf(),
        o.class,
        o.text.clone(),
    );
    handle.spawn(async move {
        let out = tokio::process::Command::new("notify-send")
            .args([
                "--app-name=FRIDAY",
                // Never held back by do-not-disturb or a fullscreen window, and stays until answered.
                "--urgency=critical",
                "--category=friday.trust",
                "--wait",
                "--expire-time=20000",
                "--action=yes=Yes",
                "--action=later=Not now",
                "--action=never=Never for this",
                "--",
                "FRIDAY",
            ])
            .arg(&body)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await;
        if let Some(o) = out.ok().filter(|o| o.status.success()) {
            let now = chrono::Local::now().timestamp();
            match String::from_utf8_lossy(&o.stdout).trim() {
                "yes" => answer(&sd, &cd, class, Answer::Yes, now),
                "later" => answer(&sd, &cd, class, Answer::NotNow, now),
                "never" => answer(&sd, &cd, class, Answer::Never, now),
                _ => {}
            }
        }
    });
}

#[cfg(not(all(target_os = "linux", not(test))))]
fn deliver_notice(_state_dir: &Path, _config_dir: &Path, _o: &Offer) {}

// ---- `friday autonomy classes` ----------------------------------------------

/// The list: each class with its streak and earned level. The hard stops are
/// not classes and are never listed here.
pub fn report(state_dir: &Path, config_dir: &Path, now: i64) -> String {
    let state = load_state(state_dir);
    let evs = events(state_dir);
    let mut lines = vec![
        "Kinds of step FRIDAY may do without asking (nothing is earned unless you said yes):"
            .to_string(),
    ];
    for (c, l) in CLASSES {
        let st = state.classes.get(c).cloned().unwrap_or_default();
        let n = streak(&evs, c, st.reset_at);
        let level = if active(state_dir, config_dir, c) {
            "earned: does it without asking".to_string()
        } else if st.never {
            "asks first (you said never to suggest it)".to_string()
        } else if st.snoozed_until > now {
            "asks first (suggestion snoozed)".to_string()
        } else {
            "asks first".to_string()
        };
        lines.push(format!("  {c}: {l}; {n} clean in a row; {level}"));
    }
    lines.push(
        "Spending money, sending as you, deleting or overwriting and installing always ask."
            .to_string(),
    );
    lines.push("Undo it with: friday autonomy classes reset <class>|all".to_string());
    lines.join("\n")
}

/// `friday autonomy classes reset <class>|all`: drops the earned level, the
/// streak, the snooze and the never for one class or all of them.
pub fn reset(state_dir: &Path, config_dir: &Path, what: &str, now: i64) -> Result<String, String> {
    let names: Vec<&str> = if what == "all" {
        CLASSES.iter().map(|(c, _)| *c).collect()
    } else if let Some((c, _)) = CLASSES.iter().find(|(c, _)| *c == what) {
        vec![*c]
    } else {
        return Err(format!(
            "No such class: {what}. Classes: {}, or all.",
            CLASSES.map(|(c, _)| c).join(", ")
        ));
    };
    let mut earned = load_earned(config_dir);
    let mut state = load_state(state_dir);
    for c in &names {
        earned.remove(*c);
        state.classes.insert(
            (*c).to_string(),
            ClassState {
                reset_at: now,
                ..Default::default()
            },
        );
    }
    save_earned(config_dir, &earned).map_err(|e| e.to_string())?;
    save_state(state_dir, &state);
    Ok(format!(
        "Reset: {}. They ask first again.",
        names.join(", ")
    ))
}

/// The conf path, for the docs and the Settings page.
pub fn conf_file(config_dir: &Path) -> PathBuf {
    config_dir.join(CONF)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn dirs(tag: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("friday-earned-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (s, c) = (base.join("state"), base.join("config"));
        std::fs::create_dir_all(&s).unwrap();
        std::fs::create_dir_all(&c).unwrap();
        (s, c)
    }

    fn log(dir: &Path, verb: &str, tool: &str, action: &str, at: i64) {
        let ts = chrono::DateTime::from_timestamp(at, 0)
            .unwrap()
            .to_rfc3339();
        crate::action_log::append(
            dir,
            &serde_json::json!({"ts": ts, "verb": verb, "tool": tool, "action": action, "ok": true}),
        );
    }

    fn runs(dir: &Path, n: usize, start: i64) {
        for i in 0..n {
            log(
                dir,
                "approved_run",
                "desktop",
                "desktop volume {\"level\":30}",
                start + i as i64,
            );
        }
    }

    fn offer_at(s: &Path, c: &Path, now: i64) -> Option<Offer> {
        offer(s, c, "sess", false, true, true, now)
    }

    #[test]
    fn classes_exclude_every_hard_stop() {
        for (tool, act) in [
            ("terminal", "rm -rf /tmp/x"),
            ("terminal", "sudo pacman -S foo"),
            ("terminal", "pacman -S foo"),
            ("terminal", "curl https://example.com"),
            ("desktop", "desktop close_window {}"),
            ("desktop", "desktop ui_type_text {}"),
            ("filesystem.write", "overwrite /tmp/x"),
            ("windows.mail", "send"),
            ("pay", "buy"),
        ] {
            assert_eq!(classify(tool, act), None, "{tool} {act}");
        }
        assert_eq!(
            classify("desktop", "desktop volume {}"),
            Some("sound-display")
        );
        assert_eq!(classify("windows.open", "firefox"), Some("open-app"));
        // Every class id is a reversible one, none is a hard-stop word.
        for (c, _) in CLASSES {
            for bad in ["spend", "send", "delete", "install", "sudo", "pay"] {
                assert!(!c.contains(bad), "{c}");
            }
        }
    }

    #[test]
    fn a_hard_stop_written_into_the_config_does_nothing() {
        let (s, c) = dirs("conf");
        std::fs::write(conf_file(&c), "sudo 1\ndelete 1\nwindows 5\n").unwrap();
        let e = load_earned(&c);
        assert_eq!(e.keys().collect::<Vec<_>>(), vec!["windows"]);
        assert!(!active(&s, &c, "sudo"));
    }

    #[test]
    fn counts_clean_runs_in_a_row_and_offers_at_five() {
        let (s, c) = dirs("five");
        runs(&s, 4, NOW - 1000);
        assert_eq!(streak(&events(&s), "sound-display", 0), 4);
        assert!(offer_at(&s, &c, NOW).is_none());
        runs(&s, 1, NOW - 900);
        let o = offer_at(&s, &c, NOW).expect("offered at five");
        assert_eq!(o.class, "sound-display");
        assert!(o.text.contains("5 times without a problem"), "{}", o.text);
        assert!(o.text.contains("without asking"), "{}", o.text);
    }

    #[test]
    fn a_failure_or_an_undo_resets_the_streak() {
        let (s, _c) = dirs("reset");
        runs(&s, 4, NOW - 1000);
        log(
            &s,
            "did_not_complete",
            "desktop",
            "desktop volume {\"level\":30}",
            NOW - 500,
        );
        runs(&s, 2, NOW - 400);
        assert_eq!(streak(&events(&s), "sound-display", 0), 2);
        // An undo of that kind of step does the same.
        std::fs::write(
            s.join("undo.jsonl"),
            format!(
                "{{\"ts\":{},\"kind\":\"sound\",\"said\":\"setting the volume\"}}\n",
                NOW - 100
            ),
        )
        .unwrap();
        assert_eq!(streak(&events(&s), "sound-display", 0), 0);
        // Other classes are not touched.
        log(
            &s,
            "approved_run",
            "desktop",
            "desktop focus_window {}",
            NOW - 50,
        );
        assert_eq!(streak(&events(&s), "windows", 0), 1);
    }

    #[test]
    fn yes_earns_it_and_an_undo_or_failure_drops_it() {
        let (s, c) = dirs("demote");
        runs(&s, 5, NOW - 1000);
        answer(&s, &c, "sound-display", Answer::Yes, NOW);
        assert!(active(&s, &c, "sound-display"));
        // Earned means no more offers for it.
        assert!(offer_at(&s, &c, NOW + 10 * SNOOZE_SECS).is_none());
        // A failure after it was earned drops it and the line goes.
        log(
            &s,
            "did_not_complete",
            "desktop",
            "desktop volume {}",
            NOW + 5,
        );
        assert!(!active(&s, &c, "sound-display"));
        assert!(!load_earned(&c).contains_key("sound-display"));

        answer(&s, &c, "windows", Answer::Yes, NOW);
        assert!(active(&s, &c, "windows"));
        std::fs::write(
            s.join("undo.jsonl"),
            format!(
                "{{\"ts\":{},\"kind\":\"window\",\"said\":\"moving a window\"}}\n",
                NOW + 9
            ),
        )
        .unwrap();
        assert!(!active(&s, &c, "windows"));
    }

    #[test]
    fn an_old_failure_does_not_drop_a_new_level() {
        let (s, c) = dirs("old");
        log(
            &s,
            "did_not_complete",
            "desktop",
            "desktop volume {}",
            NOW - 5000,
        );
        answer(&s, &c, "sound-display", Answer::Yes, NOW);
        assert!(active(&s, &c, "sound-display"));
    }

    #[test]
    fn not_now_snoozes_a_week_and_never_stops_for_good() {
        let (s, c) = dirs("snooze");
        runs(&s, 5, NOW - 1000);
        assert!(offer_at(&s, &c, NOW).is_some());
        // Shown: not again this session or hour, and the class sleeps a week.
        assert!(offer(&s, &c, "other", false, true, true, NOW + 4000).is_none());
        answer(&s, &c, "sound-display", Answer::NotNow, NOW);
        assert!(offer(&s, &c, "other", false, true, true, NOW + SNOOZE_SECS - 1).is_none());
        assert!(offer(&s, &c, "other", false, true, true, NOW + SNOOZE_SECS + 1).is_some());
        answer(
            &s,
            &c,
            "sound-display",
            Answer::Never,
            NOW + SNOOZE_SECS + 2,
        );
        assert!(offer(&s, &c, "third", false, true, true, NOW + 90 * 86_400).is_none());
        assert!(report(&s, &c, NOW).contains("said never"));
    }

    #[test]
    fn one_card_per_session() {
        let (s, c) = dirs("session");
        runs(&s, 5, NOW - 1000);
        for i in 0..5 {
            log(
                &s,
                "approved_run",
                "desktop",
                "desktop focus_window {}",
                NOW - 900 + i,
            );
        }
        assert!(offer_at(&s, &c, NOW).is_some());
        assert!(offer_at(&s, &c, NOW + 2 * COOLDOWN_SECS).is_none());
        assert!(offer(&s, &c, "next", false, true, true, NOW + 2 * COOLDOWN_SECS).is_some());
    }

    #[test]
    fn silent_in_private_mode_off_switch_and_other_levels() {
        let (s, c) = dirs("quiet");
        runs(&s, 5, NOW - 1000);
        assert!(offer(&s, &c, "s", true, true, true, NOW).is_none());
        assert!(offer(&s, &c, "s", false, true, false, NOW).is_none());
        assert!(offer(&s, &c, "s", false, false, true, NOW).is_none());
        // Quiet mode too.
        std::fs::write(crate::shell_state::quiet_flag_in(&s), "").unwrap();
        assert!(offer_at(&s, &c, NOW).is_none());
        std::fs::remove_file(crate::shell_state::quiet_flag_in(&s)).unwrap();
        assert!(offer_at(&s, &c, NOW).is_some());
    }

    #[test]
    fn respects_the_interrupt_budget() {
        let (s, c) = dirs("budget");
        runs(&s, 5, NOW - 1000);
        for _ in 0..crate::interrupt_budget::HOUR_CAP {
            assert!(crate::interrupt_budget::allow(&s, "pet", NOW - 10));
        }
        assert!(offer_at(&s, &c, NOW).is_none());
        // Muted kind is silent too.
        let (s2, c2) = dirs("muted");
        runs(&s2, 5, NOW - 1000);
        crate::interrupt_budget::mute_in(&s2, BUDGET_KIND).unwrap();
        assert!(offer_at(&s2, &c2, NOW).is_none());
    }

    #[test]
    fn reset_clears_earned_streak_snooze_and_never() {
        let (s, c) = dirs("clear");
        runs(&s, 5, NOW - 1000);
        answer(&s, &c, "sound-display", Answer::Yes, NOW - 500);
        answer(&s, &c, "windows", Answer::Never, NOW - 500);
        let text = report(&s, &c, NOW);
        assert!(
            text.contains(
                "sound-display: adjust volume, brightness and media; 5 clean in a row; earned"
            ),
            "{text}"
        );
        let msg = reset(&s, &c, "all", NOW).unwrap();
        assert!(msg.contains("sound-display"), "{msg}");
        assert!(load_earned(&c).is_empty());
        let text = report(&s, &c, NOW);
        assert!(text.contains("0 clean in a row"), "{text}");
        assert!(!text.contains("earned: does"), "{text}");
        assert!(reset(&s, &c, "sudo", NOW).is_err());
        // Runs after the reset count again.
        runs(&s, 5, NOW + 10);
        assert!(offer_at(&s, &c, NOW + 20).is_some());
    }

    #[test]
    fn the_list_never_names_a_hard_stop_class() {
        let (s, c) = dirs("list");
        let text = report(&s, &c, NOW);
        for (cl, _) in CLASSES {
            assert!(text.contains(cl));
        }
        assert!(!text.contains("rm "), "{text}");
    }
}
