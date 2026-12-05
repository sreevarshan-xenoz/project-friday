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
/// A give-up is forgotten after this long without a failure.
const GIVE_UP_FOR: i64 = 6 * 3600;
/// Restarts running at once, over all services.
#[cfg(target_os = "linux")]
const MAX_RUNNING: usize = 3;
/// How long to wait before looking again.
#[cfg(target_os = "linux")]
const VERIFY_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

/// User services that are harmless to restart: these exact names...
const SAFE_EXACT: [&str; 10] = [
    "pipewire.service",
    "pipewire-pulse.service",
    "wireplumber.service",
    "xdg-document-portal.service",
    "xdg-permission-store.service",
    "dunst.service",
    "mako.service",
    "swaync.service",
    "waybar.service",
    "hyprpolkitagent.service",
];
/// ...and these families (the portal for each desktop, gvfs's helpers).
const SAFE_FAMILY: [&str; 3] = ["xdg-desktop-portal", "gvfs-", "at-spi-dbus-bus"];

/// These change the sound, so not in the middle of a call.
const SOUND: [&str; 3] = [
    "pipewire.service",
    "pipewire-pulse.service",
    "wireplumber.service",
];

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
    /// Restarts that did not help, and when the last one was.
    unhelped: HashMap<String, (usize, i64)>,
    working: HashSet<String>,
}

/// Plain unit names only: letters, digits and `_ . @ -`, no leading dash.
fn plain(unit: &str) -> bool {
    !unit.is_empty()
        && unit.len() <= 100
        && !unit.starts_with('-')
        && unit
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '-'))
}

fn safe(unit: &str) -> bool {
    plain(unit)
        && unit.ends_with(".service")
        && (SAFE_EXACT.contains(&unit) || SAFE_FAMILY.iter().any(|p| unit.starts_with(p)))
}

impl Log {
    /// What to do about a failed `unit` (`system`: the system manager's), and,
    /// for a fix, the start of it, in one step: two threads can never both
    /// be told to restart the same service.
    pub fn decide_and_begin(
        &mut self,
        unit: &str,
        system: bool,
        on_call: bool,
        now: i64,
    ) -> Decision {
        let d = self.decide(unit, system, on_call, now);
        if d == Decision::FixAlone {
            self.begin(unit, now);
        }
        d
    }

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
                "I only restart a few harmless services on my own; to restart this one: systemctl --user restart {unit}"
            ));
        }
        if let Some((n, at)) = self.unhelped.get(unit).copied() {
            if n >= GIVE_UP_AFTER && now - at < GIVE_UP_FOR {
                return Decision::Propose(format!(
                    "I restarted {unit} twice and it is still failing, so I stopped. See why: friday why"
                ));
            }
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
        if on_call && SOUND.contains(&unit) {
            return Decision::Propose(format!(
                "It would cut the sound while you are on a call, so I waited. Restart it after: systemctl --user restart {unit}"
            ));
        }
        Decision::FixAlone
    }

    fn begin(&mut self, unit: &str, now: i64) {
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
        if self.unhelped.len() > 200 {
            self.unhelped.retain(|_, (_, at)| now - *at < GIVE_UP_FOR);
        }
    }

    /// The restart is over: whether it helped.
    pub fn finish(&mut self, unit: &str, helped: bool, now: i64) {
        self.working.remove(unit);
        if helped {
            self.unhelped.remove(unit);
        } else {
            let e = self.unhelped.entry(unit.to_string()).or_insert((0, now));
            // A give-up that has expired starts the count again.
            if now - e.1 >= GIVE_UP_FOR {
                e.0 = 0;
            }
            *e = (e.0 + 1, now);
        }
    }

    pub fn is_working(&self, unit: &str) -> bool {
        self.working.contains(unit)
    }
}

/// Whether the person turned this on (a flag file, so off is the default),
/// and this is not root.
pub fn enabled() -> bool {
    #[cfg(unix)]
    if unsafe { libc::geteuid() } == 0 {
        return false;
    }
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

/// What the failure watcher should do after `on_failure`.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Self-fix is off (or nothing applies): the usual notice.
    Usual,
    /// A restart is running; it will tell the person itself, so no usual notice.
    Fixing,
    /// Not fixed on its own; add this sentence to the usual notice.
    Propose(String),
    /// Our own restart is making it fail again: not news.
    Ignore,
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

/// Puts a service back to not-busy even if the thread dies.
#[cfg(target_os = "linux")]
struct Release<'a>(&'a str, bool);

#[cfg(target_os = "linux")]
impl Drop for Release<'_> {
    fn drop(&mut self) {
        log().lock().unwrap_or_else(|e| e.into_inner()).finish(
            self.0,
            self.1,
            chrono::Utc::now().timestamp(),
        );
    }
}

/// A service failed: decide once, here, and (if it is on the list) restart
/// and check on a thread of its own. Does nothing unless the person turned
/// `self-fix` on.
#[cfg(target_os = "linux")]
pub fn on_failure(state_dir: PathBuf, unit: String, system: bool) -> Outcome {
    static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    use std::sync::atomic::Ordering;
    if !enabled() {
        return Outcome::Usual;
    }
    let now = chrono::Utc::now().timestamp();
    if log()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_working(&unit)
    {
        return Outcome::Ignore;
    }
    let on_call = crate::presence::hold_reason(&state_dir, now) == Some("on a call");
    let decision = log()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .decide_and_begin(&unit, system, on_call, now);
    match decision {
        Decision::Busy => Outcome::Ignore,
        Decision::Propose(text) => Outcome::Propose(text),
        Decision::FixAlone => {
            if RUNNING.fetch_add(1, Ordering::SeqCst) >= MAX_RUNNING {
                RUNNING.fetch_sub(1, Ordering::SeqCst);
                log()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .finish(&unit, true, now);
                return Outcome::Usual;
            }
            std::thread::spawn(move || {
                restart_and_check(&state_dir, &unit);
                RUNNING.fetch_sub(1, Ordering::SeqCst);
            });
            Outcome::Fixing
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn on_failure(_state_dir: PathBuf, _unit: String, _system: bool) -> Outcome {
    Outcome::Usual
}

/// Whether a restart of `unit` is running (its failures are not news).
#[cfg(target_os = "linux")]
pub fn is_working(unit: &str) -> bool {
    log()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_working(unit)
}

#[cfg(not(target_os = "linux"))]
pub fn is_working(_unit: &str) -> bool {
    false
}

#[cfg(target_os = "linux")]
fn restart_and_check(state_dir: &std::path::Path, unit: &str) {
    // `--`: whatever the name is, it is a name and not an option.
    let mut release = Release(unit, false);
    let restarted = systemctl_user(&["restart", "--", unit]).is_some();
    std::thread::sleep(VERIFY_AFTER);
    let state = systemctl_user(&["show", "-p", "ActiveState", "--value", "--", unit])
        .unwrap_or_else(|| "unknown".to_string());
    let helped = restarted && state == "active";
    release.1 = helped;
    drop(release);
    let action = if restarted {
        format!("restarted {unit} (it had failed); 20 seconds later it was {state}")
    } else {
        format!("tried to restart {unit} (it had failed) but systemctl could not; it is {state}")
    };
    if let Some(dir) = crate::desktop_tool::audit_dir() {
        crate::desktop_tool::append_audit(
            &dir,
            &serde_json::json!({
                "ts": chrono::Local::now().to_rfc3339(),
                "verb": "did_without_asking",
                "tool": "systemd",
                "action": action,
                "by": "unit watch",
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
                "{unit} had failed; I tried restarting it but it is {state}. See why: friday why"
            ),
        )
    };
    crate::unit_watch::notice(state_dir, title, &body, chrono::Utc::now().timestamp());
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
        log.finish(u, true, T + 1);
        log.begin(u, T + 100);
        log.finish(u, true, T + 101);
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
            log.finish("dunst.service", false, T + i * 4000 + 1);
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
    fn the_list_is_exact_names_and_a_few_families_never_a_lookalike() {
        let log = Log::default();
        for ok in [
            "pipewire.service",
            "pipewire-pulse.service",
            "xdg-desktop-portal-hyprland.service",
            "gvfs-daemon.service",
        ] {
            assert_eq!(log.decide(ok, false, false, T), Decision::FixAlone, "{ok}");
        }
        for no in [
            "pipewire-evil.service",
            "dunst-custom.service",
            "--user",
            "pipewire.service --now",
            "pipewire*.service",
            "gvfs-x.timer",
            "../pipewire.service",
        ] {
            assert!(
                matches!(log.decide(no, false, false, T), Decision::Propose(_)),
                "{no}"
            );
        }
    }

    #[test]
    fn two_threads_can_never_both_be_told_to_restart_the_same_service() {
        let mut log = Log::default();
        assert_eq!(
            log.decide_and_begin("dunst.service", false, false, T),
            Decision::FixAlone
        );
        assert_eq!(
            log.decide_and_begin("dunst.service", false, false, T),
            Decision::Busy
        );
        assert!(log.is_working("dunst.service"));
    }

    #[test]
    fn a_give_up_is_forgotten_after_six_hours() {
        let mut log = Log::default();
        for i in 0..2 {
            log.begin("mako.service", T + i * 4000);
            log.finish("mako.service", false, T + i * 4000 + 1);
        }
        assert!(matches!(
            log.decide("mako.service", false, false, T + 9000),
            Decision::Propose(_)
        ));
        assert_eq!(
            log.decide("mako.service", false, false, T + 8001 + GIVE_UP_FOR),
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
