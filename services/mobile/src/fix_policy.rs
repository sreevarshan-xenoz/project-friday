//! What FRIDAY may fix on its own, and what it only proposes (switch:
//! `self-fix`, OFF until you turn it on: `friday self-fix on`).
//!
//! The whole policy is this table, and it is small on purpose:
//!   * a USER service from a short list that is harmless to restart (sound,
//!     portals, notification daemons) that has just failed: restart it, wait
//!     twenty seconds, look again, and say which way it went;
//!   * at most twice an hour for one service, and never again once two
//!     restarts have not helped;
//!   * a sound service while you are on a call: wait, say so;
//!   * everything else (a system service, any other program): a sentence
//!     saying what to run, never run by FRIDAY. Nothing here uses root.
//!
//! Every restart is a line in the ledger (`friday ledger`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

/// Restarts per service in an hour, and restarts that did not help before it stops trying.
const MAX_PER_HOUR: usize = 2;
const GIVE_UP_AFTER: usize = 2;
/// How long to wait before looking again.
#[cfg(target_os = "linux")]
const VERIFY_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

/// User services that are harmless to restart by name (the start of the name).
const SAFE: [&str; 12] = [
    "pipewire",
    "wireplumber",
    "xdg-desktop-portal",
    "xdg-document-portal",
    "xdg-permission-store",
    "gvfs-",
    "at-spi",
    "dunst",
    "mako",
    "swaync",
    "waybar",
    "hyprpolkitagent",
];

/// These change the sound, so not in the middle of a call.
const SOUND: [&str; 2] = ["pipewire", "wireplumber"];

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    /// Restart it now.
    FixAlone,
    /// Do nothing but say this.
    Propose(String),
    /// Already being looked after.
    Busy,
}

/// What was done lately, per service.
#[derive(Default)]
pub struct Log {
    restarts: HashMap<String, VecDeque<i64>>,
    unhelped: HashMap<String, usize>,
    working: HashSet<String>,
}

fn safe(unit: &str) -> bool {
    unit.ends_with(".service") && SAFE.iter().any(|p| unit.starts_with(p))
}

impl Log {
    /// What to do about a failed `unit` (`system`: the system manager's).
    pub fn decide(&self, unit: &str, system: bool, on_call: bool, now: i64) -> Decision {
        if self.working.contains(unit) {
            return Decision::Busy;
        }
        if system {
            return Decision::Propose(format!(
                "{unit} (a system service) failed. Restarting it needs your OK: systemctl restart {unit}"
            ));
        }
        if !safe(unit) {
            return Decision::Propose(format!(
                "{unit} failed. I only restart a few harmless ones on my own; to restart this one: systemctl --user restart {unit}"
            ));
        }
        if self.unhelped.get(unit).copied().unwrap_or(0) >= GIVE_UP_AFTER {
            return Decision::Propose(format!(
                "I restarted {unit} twice and it is still failing, so I stopped. See why: friday why"
            ));
        }
        let lately = self
            .restarts
            .get(unit)
            .map_or(0, |t| t.iter().filter(|t| now - **t < 3600).count());
        if lately >= MAX_PER_HOUR {
            return Decision::Propose(format!(
                "I already restarted {unit} twice in the last hour; not a third time. See why: friday why"
            ));
        }
        if on_call && SOUND.iter().any(|p| unit.starts_with(p)) {
            return Decision::Propose(format!(
                "{unit} failed, and restarting it would cut the sound while you are on a call, so I waited. Restart it after: systemctl --user restart {unit}"
            ));
        }
        Decision::FixAlone
    }

    pub fn begin(&mut self, unit: &str, now: i64) {
        self.working.insert(unit.to_string());
        let t = self.restarts.entry(unit.to_string()).or_default();
        t.push_back(now);
        while t.front().is_some_and(|f| now - f >= 3600) || t.len() > 20 {
            t.pop_front();
        }
        if self.restarts.len() > 200 {
            self.restarts
                .retain(|_, t| t.back().is_some_and(|b| now - b < 3600));
        }
    }

    /// The restart is over: whether it helped.
    pub fn finish(&mut self, unit: &str, helped: bool) {
        self.working.remove(unit);
        if helped {
            self.unhelped.remove(unit);
        } else {
            *self.unhelped.entry(unit.to_string()).or_default() += 1;
        }
    }
}

/// Whether the person turned this on (a flag file, so off is the default).
pub fn enabled() -> bool {
    crate::features::on("self-fix") && flag_file().is_file()
}

/// `self-fix` in FRIDAY's config folder.
pub fn flag_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("friday").join("self-fix")
}

#[cfg(target_os = "linux")]
fn systemctl_user(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("timeout")
        .args(["-k", "2", "20", "systemctl", "--user"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(target_os = "linux")]
fn log() -> &'static std::sync::Mutex<Log> {
    static LOG: std::sync::OnceLock<std::sync::Mutex<Log>> = std::sync::OnceLock::new();
    LOG.get_or_init(|| std::sync::Mutex::new(Log::default()))
}

/// A user service failed: decide, and (if it is on the list) restart and
/// check, on a thread of its own so nothing waits. Does nothing unless the
/// person turned `self-fix` on.
#[cfg(target_os = "linux")]
pub fn on_failure(state_dir: PathBuf, unit: String, system: bool) {
    if !enabled() {
        return;
    }
    std::thread::spawn(move || handle(&state_dir, &unit, system));
}

#[cfg(not(target_os = "linux"))]
pub fn on_failure(_state_dir: PathBuf, _unit: String, _system: bool) {}

#[cfg(target_os = "linux")]
fn handle(state_dir: &std::path::Path, unit: &str, system: bool) {
    let now = chrono::Utc::now().timestamp();
    let on_call = crate::presence::hold_reason(state_dir, now) == Some("on a call");
    let decision = log()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .decide(unit, system, on_call, now);
    match decision {
        Decision::Busy => {}
        Decision::Propose(text) => {
            crate::unit_watch::notice(state_dir, "FRIDAY did not fix it on its own", &text, now);
        }
        Decision::FixAlone => {
            log()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .begin(unit, now);
            let restarted = systemctl_user(&["restart", unit]).is_some();
            std::thread::sleep(VERIFY_AFTER);
            let state = systemctl_user(&["show", "-p", "ActiveState", "--value", unit])
                .unwrap_or_else(|| "unknown".to_string());
            let helped = restarted && state == "active";
            log()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .finish(unit, helped);
            let action =
                format!("restarted {unit} (it had failed); 20 seconds later it was {state}");
            if let Some(dir) = crate::desktop_tool::audit_dir() {
                crate::desktop_tool::append_audit(
                    &dir,
                    &serde_json::json!({
                        "ts": chrono::Local::now().to_rfc3339(),
                        "verb": "did_without_asking",
                        "tool": "systemd",
                        "action": action,
                        "ok": helped,
                    }),
                );
            }
            let (title, body) = if helped {
                (
                    "FRIDAY fixed it",
                    format!("{unit} had failed; I restarted it and it is running again."),
                )
            } else {
                (
                    "FRIDAY could not fix it",
                    format!(
                        "{unit} had failed; I restarted it but it is {state}. See why: friday why"
                    ),
                )
            };
            crate::unit_watch::notice(state_dir, title, &body, chrono::Utc::now().timestamp());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    #[test]
    fn only_harmless_user_services_are_restarted_alone() {
        let log = Log::default();
        assert_eq!(
            log.decide("pipewire.service", false, false, T),
            Decision::FixAlone
        );
        assert_eq!(
            log.decide("xdg-document-portal.service", false, false, T),
            Decision::FixAlone
        );
        // Anything else is a sentence, never an action.
        for (unit, system) in [
            ("postgresql.service", false),
            ("nginx.service", true),
            ("pipewire.service", true),
            ("pipewire.timer", false),
        ] {
            match log.decide(unit, system, false, T) {
                Decision::Propose(t) => assert!(t.contains("systemctl"), "{unit}: {t}"),
                other => panic!("{unit}: {other:?}"),
            }
        }
    }

    #[test]
    fn at_most_twice_an_hour_and_never_again_after_two_that_did_not_help() {
        let mut log = Log::default();
        let u = "wireplumber.service";
        log.begin(u, T);
        assert_eq!(log.decide(u, false, false, T + 5), Decision::Busy);
        log.finish(u, true);
        log.begin(u, T + 100);
        log.finish(u, true);
        match log.decide(u, false, false, T + 200) {
            Decision::Propose(t) => assert!(t.contains("twice in the last hour")),
            other => panic!("{other:?}"),
        }
        // An hour later it may again.
        assert_eq!(log.decide(u, false, false, T + 4000), Decision::FixAlone);
        // Two restarts that did not help: it stops for good.
        let mut log = Log::default();
        for i in 0..2 {
            log.begin("dunst.service", T + i * 4000);
            log.finish("dunst.service", false);
        }
        match log.decide("dunst.service", false, false, T + 20_000) {
            Decision::Propose(t) => assert!(t.contains("still failing, so I stopped")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_sound_waits_for_the_end_of_a_call_but_a_notification_daemon_does_not() {
        let log = Log::default();
        match log.decide("pipewire.service", false, true, T) {
            Decision::Propose(t) => assert!(t.contains("on a call")),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            log.decide("dunst.service", false, true, T),
            Decision::FixAlone
        );
    }

    #[test]
    fn it_is_off_until_the_flag_file_exists() {
        let d = std::env::temp_dir().join(format!("friday-selffix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("XDG_CONFIG_HOME", &d);
        assert!(!enabled());
        std::fs::create_dir_all(d.join("friday")).unwrap();
        std::fs::write(flag_file(), "").unwrap();
        assert!(enabled());
        std::env::remove_var("XDG_CONFIG_HOME");
        let _ = std::fs::remove_dir_all(&d);
    }
}
