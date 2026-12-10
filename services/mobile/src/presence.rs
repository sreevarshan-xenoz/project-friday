//! What the person is doing right now, in three coarse states: working,
//! on a call, or away. The shell reports facts when they change (the focused
//! app's class, whether input has been idle, whether a microphone stream is
//! open); this module turns them into one small file the daemon and the CLI
//! read. Never a window title or any content; no polling, no pixels, nothing
//! sent anywhere (`friday presence`, switch: presence).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A report older than this is unknown, not true (the shell repeats it).
const STALE: i64 = 15 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// `active`, `in-call` or `away`.
    pub state: String,
    /// The focused app's class, lower-cased; empty while away.
    pub app: String,
    /// `browser`, `terminal`, `editor`, `chat`, `media` or `other`.
    pub kind: String,
    /// When the state last changed (unix seconds).
    pub since: i64,
    /// When the shell last reported (unix seconds).
    pub updated: i64,
    /// What the shell sees that says "do not interrupt": `video` (a screen
    /// share or a camera), `full` (a full screen window), `dnd` (do not
    /// disturb), `busy` (input in the last seconds). `None`: this report did not
    /// say (an older shell), which is not the same as nothing.
    #[serde(default)]
    pub holds: Option<Vec<String>>,
}

pub fn file(state_dir: &Path) -> PathBuf {
    state_dir.join("presence.json")
}

/// The state from the three facts: away wins, then an open microphone.
pub fn classify(away: bool, mic: bool) -> &'static str {
    if away {
        "away"
    } else if mic {
        "in-call"
    } else {
        "active"
    }
}

/// A coarse kind from the app class; the class itself is all that is read.
pub fn kind(app: &str) -> &'static str {
    let a = app.to_lowercase();
    let has = |names: &[&str]| names.iter().any(|n| a.contains(n));
    if has(&["firefox", "brave", "chrom", "zen", "vivaldi", "librewolf"]) {
        "browser"
    } else if has(&[
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "konsole",
        "terminal",
    ]) {
        "terminal"
    } else if has(&[
        "code",
        "zed",
        "nvim",
        "vim",
        "emacs",
        "jetbrains",
        "idea",
        "helix",
    ]) {
        "editor"
    } else if has(&[
        "discord", "slack", "telegram", "signal", "element", "teams", "zoom",
    ]) {
        "chat"
    } else if has(&["mpv", "vlc", "spotify", "celluloid"]) {
        "media"
    } else {
        "other"
    }
}

/// Record a report. The state's `since` only moves when the state changes.
pub fn report(
    state_dir: &Path,
    app: &str,
    away: bool,
    mic: bool,
    now: i64,
) -> std::io::Result<Presence> {
    report_with(state_dir, app, away, mic, None, now)
}

/// [`report`] with the shell's list of reasons not to interrupt (`None`: not said).
pub fn report_with(
    state_dir: &Path,
    app: &str,
    away: bool,
    mic: bool,
    holds: Option<Vec<String>>,
    now: i64,
) -> std::io::Result<Presence> {
    let state = classify(away, mic).to_string();
    let app = if away {
        String::new()
    } else {
        app.trim().to_lowercase()
    };
    let since = match read_raw(state_dir) {
        Some(old) if old.state == state => old.since,
        _ => now,
    };
    let p = Presence {
        kind: kind(&app).to_string(),
        state,
        app,
        since,
        updated: now,
        holds,
    };
    std::fs::create_dir_all(state_dir)?;
    let tmp = file(state_dir).with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&p).unwrap_or_default())?;
    std::fs::rename(tmp, file(state_dir))?;
    Ok(p)
}

fn read_raw(state_dir: &Path) -> Option<Presence> {
    serde_json::from_slice(&std::fs::read(file(state_dir)).ok()?).ok()
}

/// What the person is doing, or `None` when nothing recent says.
pub fn current(state_dir: &Path, now: i64) -> Option<Presence> {
    read_raw(state_dir).filter(|p| now - p.updated <= STALE)
}

/// Why the person should not be interrupted with a question right now: on a
/// call, or the quiet contract is on. The word is for a log line.
pub fn hold_reason(state_dir: &Path, now: i64) -> Option<&'static str> {
    if crate::shell_state::quiet_active_in(state_dir, now) {
        return Some("quiet is on");
    }
    if chrono::DateTime::from_timestamp(now, 0).is_some_and(|t| {
        crate::quiet_hours::holding(state_dir, t.with_timezone(&chrono::Local).naive_local())
    }) {
        return Some("it is your quiet hours");
    }
    current(state_dir, now)
        .filter(|p| p.state == "in-call")
        .map(|_| "on a call")
}

/// One plain line for `friday presence`.
pub fn describe(p: Option<&Presence>, now: i64) -> String {
    let Some(p) = p else {
        return "Presence: unknown (the shell has not reported lately).".into();
    };
    let mins = ((now - p.since).max(0)) / 60;
    let for_ = if mins < 1 {
        "just now".to_string()
    } else {
        format!("for {mins} min")
    };
    match p.state.as_str() {
        "away" => format!("Away, {for_}."),
        "in-call" => format!("On a call, {for_} (in {}).", p.app),
        _ => format!("Working in {} ({}), {for_}.", p.app, p.kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("presence-{n}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        d
    }

    #[test]
    fn away_wins_then_the_microphone() {
        assert_eq!(classify(true, true), "away");
        assert_eq!(classify(false, true), "in-call");
        assert_eq!(classify(false, false), "active");
    }

    #[test]
    fn kinds_come_from_the_class_only() {
        assert_eq!(kind("Firefox"), "browser");
        assert_eq!(kind("kitty"), "terminal");
        assert_eq!(kind("code-oss"), "editor");
        assert_eq!(kind("org.telegram.desktop"), "chat");
        assert_eq!(kind("gimp"), "other");
    }

    #[test]
    fn since_moves_only_when_the_state_changes() {
        let d = dir("since");
        let a = report(&d, "kitty", false, false, 1000).unwrap();
        assert_eq!((a.state.as_str(), a.since), ("active", 1000));
        let b = report(&d, "firefox", false, false, 1100).unwrap();
        assert_eq!((b.app.as_str(), b.since), ("firefox", 1000));
        let c = report(&d, "firefox", false, true, 1200).unwrap();
        assert_eq!((c.state.as_str(), c.since), ("in-call", 1200));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn away_forgets_the_app() {
        let d = dir("away");
        let p = report(&d, "kitty", true, false, 50).unwrap();
        assert_eq!(
            (p.state.as_str(), p.app.as_str(), p.kind.as_str()),
            ("away", "", "other")
        );
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn an_old_report_is_unknown() {
        let d = dir("stale");
        report(&d, "kitty", false, false, 1000).unwrap();
        assert!(current(&d, 1000 + STALE).is_some());
        assert!(current(&d, 1000 + STALE + 1).is_none());
        assert!(current(&dir("none"), 5).is_none());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_call_or_quiet_holds_a_question_back() {
        let d = dir("hold");
        assert_eq!(hold_reason(&d, 100), None);
        report(&d, "kitty", false, true, 100).unwrap();
        assert_eq!(hold_reason(&d, 100), Some("on a call"));
        report(&d, "kitty", false, false, 110).unwrap();
        assert_eq!(hold_reason(&d, 110), None);
        std::fs::write(crate::shell_state::quiet_flag_in(&d), "").unwrap();
        assert_eq!(hold_reason(&d, 110), Some("quiet is on"));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn the_line_is_plain() {
        let p = Presence {
            state: "active".into(),
            app: "kitty".into(),
            kind: "terminal".into(),
            since: 0,
            updated: 0,
            holds: None,
        };
        assert_eq!(
            describe(Some(&p), 600),
            "Working in kitty (terminal), for 10 min."
        );
        assert!(describe(None, 0).contains("unknown"));
    }
}
