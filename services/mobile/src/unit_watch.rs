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
/// Notices an hour, whatever fails (the ledger of incidents keeps everything).
const NOTICES_PER_HOUR: usize = 4;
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

impl Tracker {
    pub fn record(&mut self, unit: &str, now: i64) -> Verdict {
        let times = self.seen.entry(unit.to_string()).or_default();
        let before = times.back().copied();
        times.push_back(now);
        while times.front().is_some_and(|t| now - t > QUIET_FOR) {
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
fn ignored(unit: &str) -> bool {
    unit.ends_with(".scope") || unit.ends_with(".mount") || unit.ends_with(".swap")
}

fn incidents_file(dir: &Path) -> PathBuf {
    dir.join("incidents.jsonl")
}

/// Adds one incident to the file, keeping the last [`KEEP_LINES`].
pub fn append(dir: &Path, unit: &str, system: bool, verdict: Verdict, now: i64) {
    let kind = match verdict {
        Verdict::Loop(_) => "crash-loop",
        _ => "failed",
    };
    let line = serde_json::json!({"ts": now, "unit": unit, "scope": if system {"system"} else {"user"}, "kind": kind});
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
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&file, lines.join("\n") + "\n");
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
        let what = if v["kind"] == "crash-loop" {
            "keeps failing"
        } else {
            "failed"
        };
        out.push(format!(
            "{when}  {} ({}) {what}",
            v["unit"].as_str().unwrap_or("?"),
            v["scope"].as_str().unwrap_or("?")
        ));
    }
    if out.is_empty() {
        "No service failed in that time.".to_string()
    } else {
        out.join("\n")
    }
}

/// The last log line of a unit, masked and short, best effort.
fn last_line(unit: &str, system: bool) -> Option<String> {
    let mut cmd = std::process::Command::new("timeout");
    cmd.args(["3", "journalctl"]);
    if !system {
        cmd.arg("--user");
    }
    let out = cmd
        .args(["-u", unit, "-n", "1", "--no-pager", "-o", "cat"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next_back()?
        .trim()
        .to_string();
    let (masked, _) = friday_goal_execution::mask_secrets(&line);
    (!masked.is_empty()).then(|| masked.chars().take(140).collect())
}

/// The words of the notice.
pub fn notice_text(unit: &str, verdict: Verdict, last: Option<&str>) -> (String, String) {
    let title = match verdict {
        Verdict::Loop(_) => "A service keeps failing",
        _ => "A service failed",
    };
    let mut body = match verdict {
        Verdict::Loop(n) => format!("{unit} failed {n} times in ten minutes."),
        _ => format!("{unit} stopped with an error."),
    };
    if let Some(l) = last {
        body.push_str(&format!("\nLast line: {l}"));
    }
    body.push_str("\nAll of them: friday incidents");
    (title.to_string(), body)
}

fn notify(state_dir: &Path, unit: &str, system: bool, verdict: Verdict, now: i64) {
    static SHOWN: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
    if !cfg!(target_os = "linux") {
        return;
    }
    if crate::presence::hold_reason(state_dir, now).is_some() {
        return;
    }
    {
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        shown.retain(|t| now - t < 3600);
        if shown.len() >= NOTICES_PER_HOUR {
            return;
        }
        shown.push(now);
    }
    let (title, body) = notice_text(unit, verdict, last_line(unit, system).as_deref());
    let _ = std::process::Command::new("notify-send")
        .args(["--app-name=FRIDAY", "--expire-time=10000", "--"])
        .arg(title)
        .arg(body)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Listens on one bus for ever (until the connection closes).
#[cfg(target_os = "linux")]
async fn watch_bus(
    system: bool,
    state_dir: PathBuf,
    tracker: std::sync::Arc<std::sync::Mutex<Tracker>>,
) {
    use futures::StreamExt;
    use zbus::zvariant::OwnedValue;
    let conn = if system {
        zbus::Connection::system().await
    } else {
        zbus::Connection::session().await
    };
    let Ok(conn) = conn else {
        tracing::info!(
            "[unit-watch] no {} bus",
            if system { "system" } else { "user" }
        );
        return;
    };
    // systemd only sends unit changes to clients that ask for them.
    if let Ok(manager) = zbus::Proxy::new(
        &conn,
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
    )
    .await
    {
        if manager.call_method("Subscribe", &()).await.is_err() {
            tracing::info!(
                "[unit-watch] systemd would not take a subscription ({})",
                if system { "system" } else { "user" }
            );
        }
    }
    let rule = match zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")
        .and_then(|b| b.member("PropertiesChanged"))
        .and_then(|b| b.path_namespace("/org/freedesktop/systemd1/unit"))
        .and_then(|b| b.add_arg("org.freedesktop.systemd1.Unit"))
    {
        Ok(b) => b.build(),
        Err(_) => return,
    };
    let Ok(mut stream) = zbus::MessageStream::for_match_rule(rule, &conn, None).await else {
        return;
    };
    while let Some(Ok(msg)) = stream.next().await {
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
        let failed = changed
            .get("ActiveState")
            .and_then(|v| <&str>::try_from(v).ok())
            .is_some_and(|s| s == "failed");
        let Some(unit) = unit_from_path(&path).filter(|_| failed) else {
            continue;
        };
        if ignored(&unit) {
            continue;
        }
        let now = chrono::Utc::now().timestamp();
        let verdict = tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record(&unit, now);
        append(&state_dir, &unit, system, verdict, now);
        tracing::info!("[unit-watch] {unit} failed ({verdict:?})");
        if verdict != Verdict::Quiet {
            let dir = state_dir.clone();
            let _ = tokio::task::spawn_blocking(move || notify(&dir, &unit, system, verdict, now))
                .await;
        }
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
        let said = report(&d, 0);
        assert!(said.contains("a.service (user) failed"));
        assert!(said.contains("b.service (system) keeps failing"));
        assert_eq!(report(&d, 1_900_000_000), "No service failed in that time.");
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
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_notice_says_what_happened_and_where_to_look() {
        let (title, body) = notice_text("x.service", Verdict::Loop(4), Some("exit 1"));
        assert_eq!(title, "A service keeps failing");
        assert!(
            body.contains("4 times")
                && body.contains("exit 1")
                && body.contains("friday incidents")
        );
        assert!(!ignored("x.service") && ignored("app-x.scope"));
    }
}
