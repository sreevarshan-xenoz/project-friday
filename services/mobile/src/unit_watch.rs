//! Knowing a service failed the moment it does (switch: `failure-watch`).
//!
//! systemd announces every unit state change on D-Bus, to clients that
//! subscribe; this listens on the user's bus and (where the system bus lets
//! an ordinary user) the system bus, and does nothing until one arrives: no
//! polling, no extra wakeups at rest. A unit going to `failed` is an incident:
//! kept in `incidents.jsonl` (`friday incidents`), told once, and told again
//! only if it keeps failing (three times in ten minutes). Reading only: this
//! never restarts or changes anything.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// Failures in [`LOOP_WINDOW`] that make it a crash loop.
const LOOP_AT: usize = 3;
const LOOP_WINDOW: i64 = 600;
/// A unit that failed is not announced again for this long (a loop is).
const QUIET_FOR: i64 = 6 * 3600;
/// Lines kept in the incident file.
const KEEP_LINES: usize = 300;

/// What a failure means for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Seen lately and not worth another notice.
    Quiet,
    /// Not seen lately: tell.
    First,
    /// Keeps failing (the number of failures in the window): tell once more.
    Loop(usize),
}

/// Remembers recent failures per unit.
#[derive(Default)]
pub struct Tracker {
    seen: HashMap<String, VecDeque<i64>>,
    told_loop: HashMap<String, i64>,
}

/// Most units remembered, and most failures remembered per unit.
const MAX_UNITS: usize = 500;
const MAX_TIMES: usize = 50;

impl Tracker {
    pub fn record(&mut self, unit: &str, now: i64) -> Verdict {
        if self.seen.len() >= MAX_UNITS && !self.seen.contains_key(unit) {
            // Forget what is old before taking a new unit (then the oldest).
            self.seen
                .retain(|_, t| t.back().is_some_and(|b| now - b <= QUIET_FOR));
            self.told_loop.retain(|u, _| self.seen.contains_key(u));
            if self.seen.len() >= MAX_UNITS {
                self.seen.clear();
                self.told_loop.clear();
            }
        }
        let times = self.seen.entry(unit.to_string()).or_default();
        let before = times.back().copied();
        times.push_back(now);
        while times.front().is_some_and(|t| now - t > QUIET_FOR) || times.len() > MAX_TIMES {
            times.pop_front();
        }
        let recent = times.iter().filter(|t| now - **t <= LOOP_WINDOW).count();
        if recent >= LOOP_AT {
            let last = self.told_loop.get(unit).copied().unwrap_or(0);
            if now - last > LOOP_WINDOW {
                self.told_loop.insert(unit.to_string(), now);
                return Verdict::Loop(recent);
            }
            return Verdict::Quiet;
        }
        match before {
            Some(b) if now - b <= QUIET_FOR => Verdict::Quiet,
            _ => Verdict::First,
        }
    }
}

/// The unit a D-Bus object path names: `/org/freedesktop/systemd1/unit/`
/// then the name with every other character as `_` and two hex digits
/// (`foo_2eservice` is `foo.service`).
pub fn unit_from_path(path: &str) -> Option<String> {
    let escaped = path.strip_prefix("/org/freedesktop/systemd1/unit/")?;
    let bytes = escaped.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'_' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().filter(|n| !n.is_empty())
}

/// Units that fail all the time or by design; not worth a notice.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn ignored(unit: &str) -> bool {
    unit.len() > 200
        || [
            ".scope",
            ".mount",
            ".swap",
            ".device",
            ".slice",
            ".automount",
        ]
        .iter()
        .any(|e| unit.ends_with(e))
}

fn incidents_file(dir: &Path) -> PathBuf {
    dir.join("incidents.jsonl")
}

/// Adds one incident to the file, keeping the last [`KEEP_LINES`]. One at a
/// time (two buses report), written whole and in one step, for the owner only.
pub fn append(dir: &Path, unit: &str, system: bool, verdict: Verdict, now: i64) {
    let kind = match verdict {
        Verdict::Loop(_) => "crash-loop",
        _ => "failed",
    };
    let scope = if system { "system" } else { "user" };
    append_line(
        dir,
        serde_json::json!({"ts": now, "unit": unit, "scope": scope, "kind": kind}),
    );
    // The reflex bus hears of it when it is news: the same moments the notice is.
    if verdict != Verdict::Quiet {
        crate::reflex_run::publish(
            dir,
            crate::reflex_sources::unit_failed_event(
                unit,
                scope,
                matches!(verdict, Verdict::Loop(_)),
                now,
            ),
        );
    }
}

/// A stall of the computer's memory or disk: which resource, and the program
/// that waited most, if one stood out.
pub fn append_pressure(dir: &Path, resource: &str, culprit: Option<&str>, now: i64) {
    append_line(
        dir,
        serde_json::json!({"ts": now, "kind": "pressure", "resource": resource, "culprit": culprit}),
    );
    crate::reflex_run::publish(
        dir,
        crate::reflex_sources::pressure_event(resource, culprit, now),
    );
}

/// A program that crashed (systemd-coredump): its name, signal and package.
#[cfg(target_os = "linux")]
pub fn append_crash(dir: &Path, program: &str, signal: &str, package: Option<&str>, ts: i64) {
    append_line(
        dir,
        serde_json::json!({"ts": ts, "kind": "crash", "program": program, "signal": signal, "package": package}),
    );
    crate::reflex_run::publish(
        dir,
        crate::reflex_sources::crashed_event(program, signal, ts),
    );
}

/// An incident from the Windows event log (`crash` or `failed`; scope `app` or `system`).
pub fn append_event(dir: &Path, name: &str, scope: &str, kind: &str, ts: i64) {
    append_line(
        dir,
        serde_json::json!({"ts": ts, "unit": name, "scope": scope, "kind": kind}),
    );
    crate::reflex_run::publish(
        dir,
        if kind == "crash" {
            crate::reflex_sources::crashed_event(name, "", ts)
        } else {
            crate::reflex_sources::unit_failed_event(name, scope, false, ts)
        },
    );
}

fn append_line(dir: &Path, line: serde_json::Value) {
    static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let file = incidents_file(dir);
    let mut lines: Vec<String> = std::fs::read_to_string(&file)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    lines.push(line.to_string());
    if lines.len() > KEEP_LINES {
        lines.drain(..lines.len() - KEEP_LINES);
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = file.with_extension("jsonl.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts
        .open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, (lines.join("\n") + "\n").as_bytes()));
    if written.is_ok() && std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// What `friday incidents` prints: the last days, newest last.
pub fn report(dir: &Path, since: i64) -> String {
    let text = std::fs::read_to_string(incidents_file(dir)).unwrap_or_default();
    let mut out = Vec::new();
    for v in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        let ts = v["ts"].as_i64().unwrap_or(0);
        if ts < since {
            continue;
        }
        let when = chrono::DateTime::from_timestamp(ts, 0)
            .map(|d| {
                d.with_timezone(&chrono::Local)
                    .format("%a %d %b %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        if v["kind"] == "pressure" {
            let r = v["resource"].as_str().unwrap_or("?");
            let who = v["culprit"]
                .as_str()
                .map_or(String::new(), |c| format!(" (most waiting: {c})"));
            out.push(format!("{when}  the computer waited for {r}{who}"));
            continue;
        }
        if v["kind"] == "crash" {
            let pkg = v["package"]
                .as_str()
                .map_or(String::new(), |p| format!(" (package {p})"));
            out.push(format!(
                "{when}  {} crashed{pkg}",
                v["program"].as_str().unwrap_or("?")
            ));
            continue;
        }
        let what = match v["kind"].as_str() {
            Some("crash-loop") => "keeps failing",
            Some("crash") => "crashed",
            _ => "failed",
        };
        out.push(format!(
            "{when}  {} ({}) {what}",
            v["unit"].as_str().unwrap_or("?"),
            v["scope"].as_str().unwrap_or("?")
        ));
    }
    if out.is_empty() {
        "Nothing failed or struggled in that time.".to_string()
    } else {
        out.join("\n")
    }
}

/// The words of the notice.
pub fn notice_text(unit: &str, verdict: Verdict) -> (String, String) {
    let title = match verdict {
        Verdict::Loop(_) => "A service keeps failing",
        _ => "A service failed",
    };
    // No log text here: a notice stays in the notification history, and logs
    // can hold secrets. The cause is for you to ask (friday why).
    let mut body = match verdict {
        Verdict::Loop(n) => format!("{unit} failed {n} times in ten minutes."),
        _ => format!("{unit} stopped with an error."),
    };
    body.push_str("\nAll of them: friday incidents");
    (title.to_string(), body)
}

/// Shows one notice, unless the person is on a call or quiet is on, or the
/// shared interruption budget refuses `kind` (the incident file keeps all of them).
#[cfg(target_os = "linux")]
pub fn notice_kind(state_dir: &Path, kind: &str, title: &str, body: &str, now: i64) {
    if crate::presence::hold_reason(state_dir, now).is_some() {
        return;
    }
    if !crate::interrupt_budget::allow(state_dir, kind, now) {
        return;
    }
    if let Ok(mut child) = std::process::Command::new("notify-send")
        .args(["--app-name=FRIDAY", "--expire-time=10000", "--"])
        .arg(title)
        .arg(body)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        // Reaped, so no zombie is left for each notice.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Shows one `unit-watch` notice under the shared interruption budget.
#[cfg(target_os = "linux")]
pub fn notice(state_dir: &Path, title: &str, body: &str, now: i64) {
    notice_kind(state_dir, "unit-watch", title, body, now);
}

#[cfg(target_os = "linux")]
fn notify(state_dir: &Path, unit: &str, verdict: Verdict, extra: Option<&str>, now: i64) {
    let (title, mut body) = notice_text(unit, verdict);
    if let Some(e) = extra {
        body.push('\n');
        body.push_str(e);
    }
    notice(state_dir, &title, &body, now);
}

/// Listens on one bus until it closes or errs; the caller starts it again.
/// Returns whether it ever heard systemd (so a refused bus is not retried hard).
#[cfg(target_os = "linux")]
async fn listen_once(
    system: bool,
    state_dir: &Path,
    tracker: &std::sync::Arc<std::sync::Mutex<Tracker>>,
    failed_now: &mut std::collections::HashSet<String>,
) -> bool {
    use futures::StreamExt;
    use zbus::zvariant::OwnedValue;
    let which = if system { "system" } else { "user" };
    let conn = if system {
        zbus::Connection::system().await
    } else {
        zbus::Connection::session().await
    };
    let Ok(conn) = conn else {
        tracing::info!("[unit-watch] no {which} bus");
        return false;
    };
    // systemd only sends unit changes to clients that ask for them.
    let subscribed = conn
        .call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "Subscribe",
            &(),
        )
        .await
        .is_ok();
    if !subscribed {
        tracing::info!("[unit-watch] systemd would not take a subscription ({which})");
        return false;
    }
    // Only systemd itself: another program on the bus cannot make an incident.
    let rule = match zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.systemd1")
        .and_then(|b| b.interface("org.freedesktop.DBus.Properties"))
        .and_then(|b| b.member("PropertiesChanged"))
        .and_then(|b| b.path_namespace("/org/freedesktop/systemd1/unit"))
        .and_then(|b| b.add_arg("org.freedesktop.systemd1.Unit"))
    {
        Ok(b) => b.build(),
        Err(_) => return false,
    };
    let Ok(mut stream) = zbus::MessageStream::for_match_rule(rule, &conn, None).await else {
        return false;
    };
    failed_now.clear();
    while let Some(next) = stream.next().await {
        let Ok(msg) = next else {
            tracing::info!("[unit-watch] the {which} bus stream broke; starting again");
            return true;
        };
        let header = msg.header();
        let Some(path) = header.path().map(|p| p.to_string()) else {
            continue;
        };
        let Ok((_iface, changed, _inv)) =
            msg.body()
                .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
        else {
            continue;
        };
        let Some(unit) = unit_from_path(&path) else {
            continue;
        };
        let Some(state) = changed
            .get("ActiveState")
            .and_then(|v| <&str>::try_from(v).ok())
        else {
            continue;
        };
        // Only the step into failed counts, not every later report of it.
        if state != "failed" {
            failed_now.remove(&unit);
            continue;
        }
        if ignored(&unit) || !failed_now.insert(unit.clone()) {
            continue;
        }
        if failed_now.len() > 2000 {
            failed_now.clear();
        }
        if !crate::features::on("failure-watch") {
            continue;
        }
        // A service that fails again because FRIDAY is restarting it is not news.
        if !system && crate::fix_policy::is_working(&unit) {
            continue;
        }
        let now = chrono::Utc::now().timestamp();
        let verdict = tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record(&unit, now);
        append(state_dir, &unit, system, verdict, now);
        tracing::info!("[unit-watch] {unit} failed ({verdict:?})");
        // Off unless the person turned `self-fix` on; then a few harmless
        // user services are restarted and checked (that tells the person
        // itself), and for the rest one sentence is added to the notice.
        let outcome = crate::fix_policy::on_failure(state_dir.to_path_buf(), unit.clone(), system);
        let extra = match outcome {
            crate::fix_policy::Outcome::Fixing | crate::fix_policy::Outcome::Ignore => continue,
            crate::fix_policy::Outcome::Propose(t) => Some(t),
            crate::fix_policy::Outcome::Usual => None,
        };
        if verdict != Verdict::Quiet {
            // Not awaited: the stream must keep being read.
            let dir = state_dir.to_path_buf();
            drop(tokio::task::spawn_blocking(move || {
                notify(&dir, &unit, verdict, extra.as_deref(), now)
            }));
        }
    }
    true
}

/// Watches one bus for ever: starts again after a break (the bus or systemd
/// restarting), waiting longer each time up to five minutes, and gives up
/// quietly on a bus that never lets an ordinary user subscribe.
#[cfg(target_os = "linux")]
async fn watch_bus(
    system: bool,
    state_dir: PathBuf,
    tracker: std::sync::Arc<std::sync::Mutex<Tracker>>,
) {
    let mut failed_now = std::collections::HashSet::new();
    let mut wait = 5u64;
    let mut refused = 0;
    loop {
        if listen_once(system, &state_dir, &tracker, &mut failed_now).await {
            wait = 5;
            refused = 0;
        } else {
            refused += 1;
            if system && refused >= 3 {
                tracing::info!("[unit-watch] the system bus is not open to this user; only the user's services are watched");
                return;
            }
            wait = (wait * 2).min(300);
        }
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
    }
}

/// Starts watching both buses (switch: `failure-watch`).
#[cfg(target_os = "linux")]
pub fn start(state_dir: PathBuf) {
    if !crate::features::on("failure-watch") {
        return;
    }
    let tracker = std::sync::Arc::new(std::sync::Mutex::new(Tracker::default()));
    for system in [false, true] {
        tokio::spawn(watch_bus(system, state_dir.clone(), tracker.clone()));
    }
}

#[cfg(not(target_os = "linux"))]
pub fn start(_state_dir: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unit_comes_out_of_its_object_path() {
        assert_eq!(
            unit_from_path("/org/freedesktop/systemd1/unit/foo_2eservice").as_deref(),
            Some("foo.service")
        );
        assert_eq!(
            unit_from_path("/org/freedesktop/systemd1/unit/app_2dfoo_2d1_2escope").as_deref(),
            Some("app-foo-1.scope")
        );
        assert_eq!(unit_from_path("/org/other/unit/x"), None);
        assert_eq!(unit_from_path("/org/freedesktop/systemd1/unit/bad_2"), None);
    }

    #[test]
    fn a_failure_is_told_once_and_a_crash_loop_once_more() {
        let mut t = Tracker::default();
        assert_eq!(t.record("a.service", 1000), Verdict::First);
        // The same unit again a minute later: quiet.
        assert_eq!(t.record("a.service", 1060), Verdict::Quiet);
        // The third inside ten minutes is a loop, told once.
        assert_eq!(t.record("a.service", 1120), Verdict::Loop(3));
        assert_eq!(t.record("a.service", 1180), Verdict::Quiet);
        // Another unit is its own story.
        assert_eq!(t.record("b.service", 1200), Verdict::First);
        // Much later it is news again.
        assert_eq!(
            t.record("a.service", 1000 + QUIET_FOR + 5000),
            Verdict::First
        );
    }

    #[test]
    fn incidents_are_kept_listed_and_capped() {
        let d = std::env::temp_dir().join(format!("friday-incidents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        append(&d, "a.service", false, Verdict::First, 1_800_000_000);
        append(&d, "b.service", true, Verdict::Loop(3), 1_800_000_100);
        // the reflex bus heard of the two that were news (no daemon: queued in the spool)
        let heard = crate::reflex_run::drain_spool(&d);
        assert_eq!(heard.len(), 2, "{heard:?}");
        assert_eq!(heard[0].kind(), "unit-failed");
        assert!(heard[0].summary().contains("a.service failed"));
        assert!(heard[1].summary().contains("b.service keeps failing"));
        let said = report(&d, 0);
        assert!(said.contains("a.service (user) failed"));
        assert!(said.contains("b.service (system) keeps failing"));
        assert_eq!(
            report(&d, 1_900_000_000),
            "Nothing failed or struggled in that time."
        );
        for i in 0..(KEEP_LINES + 20) {
            append(
                &d,
                "c.service",
                false,
                Verdict::Quiet,
                1_800_000_200 + i as i64,
            );
        }
        let n = std::fs::read_to_string(incidents_file(&d))
            .unwrap()
            .lines()
            .count();
        assert_eq!(n, KEEP_LINES);
        // a quiet repeat is not news: nothing more for the bus
        assert!(crate::reflex_run::drain_spool(&d).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_pressure_stall_a_crash_and_a_windows_event_reach_the_reflex_bus_too() {
        let d = std::env::temp_dir().join(format!("friday-incidents-bus-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        append_pressure(&d, "memory", Some("firefox"), 1_800_000_000);
        #[cfg(target_os = "linux")]
        append_crash(&d, "firefox", "SIGSEGV", Some("firefox"), 1_800_000_001);
        append_event(&d, "Spooler", "system", "failed", 1_800_000_002);
        append_event(&d, "app.exe", "app", "crash", 1_800_000_003);
        let heard = crate::reflex_run::drain_spool(&d);
        let kinds: Vec<&str> = heard.iter().map(|e| e.kind()).collect();
        #[cfg(target_os = "linux")]
        assert_eq!(kinds, ["pressure", "crashed", "unit-failed", "crashed"]);
        #[cfg(not(target_os = "linux"))]
        assert_eq!(kinds, ["pressure", "unit-failed", "crashed"]);
        assert!(heard[0].summary().contains("most waiting: firefox"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_tracker_stays_small_whatever_fails() {
        let mut t = Tracker::default();
        for i in 0..(MAX_UNITS * 3) {
            t.record(&format!("u{i}.service"), 1000 + i as i64);
        }
        assert!(t.seen.len() <= MAX_UNITS);
        for i in 0..200 {
            t.record("loop.service", 5000 + i);
        }
        assert!(t.seen["loop.service"].len() <= MAX_TIMES);
    }

    #[test]
    fn the_notice_says_what_happened_and_where_to_look() {
        let (title, body) = notice_text("x.service", Verdict::Loop(4));
        assert_eq!(title, "A service keeps failing");
        assert!(body.contains("4 times") && body.contains("friday incidents"));
        assert!(!body.contains("Last line"));
        assert!(!ignored("x.service") && ignored("app-x.scope"));
    }
}
