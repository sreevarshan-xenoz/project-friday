//! Knowing a program crashed, and what it belongs to (switch: `crash-watch`).
//!
//! systemd-coredump writes one journal entry per crash. This follows the
//! journal for those entries only (a blocking read, no polling), and for each
//! one says once which program crashed, the package it belongs to and whether
//! a package update came shortly before (likely, not proof). Read only.

use std::collections::HashMap;

/// systemd-coredump's message id.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const MESSAGE_ID: &str = "fc2e22bc6ee647b6b90729ab34a250b1";
/// An update this soon before a crash is worth mentioning.
const NEAR: i64 = 30 * 60;
/// A program is announced once an hour.
const PER_PROGRAM: i64 = 3600;
/// Most programs remembered.
const MAX_PROGRAMS: usize = 200;

/// One crash from the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crash {
    pub exe: String,
    pub name: String,
    pub signal: String,
    pub ts: i64,
}

/// A name without anything but what a program name holds.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
        .take(60)
        .collect()
}

/// One line of `journalctl -o json`: the program, its signal and the time.
pub fn parse_line(line: &str) -> Option<Crash> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let exe = v["COREDUMP_EXE"].as_str().unwrap_or("");
    let comm = v["COREDUMP_COMM"].as_str().unwrap_or("");
    let base = exe.rsplit('/').next().unwrap_or("");
    let name = clean(if base.is_empty() { comm } else { base });
    if name.is_empty() {
        return None;
    }
    let signal = clean(v["COREDUMP_SIGNAL_NAME"].as_str().unwrap_or(""));
    let micros: i64 = v["__REALTIME_TIMESTAMP"].as_str()?.parse().ok()?;
    Some(Crash {
        exe: exe.to_string(),
        name,
        signal,
        ts: micros / 1_000_000,
    })
}

/// `pacman -Qo` output (`/usr/bin/x is owned by x 1.2-1`) as (name, version).
pub fn parse_owner(text: &str) -> Option<(String, String)> {
    let rest = text.lines().next()?.split(" is owned by ").nth(1)?;
    let mut w = rest.split_whitespace();
    let (name, ver) = (w.next()?, w.next()?);
    Some((clean(name), clean(ver))).filter(|(n, _)| !n.is_empty())
}

/// The latest update (any package; the crashed package's own wins) in the 30
/// minutes before the crash: (package, seconds before).
pub fn update_before(
    pacman_log: &str,
    crash_ts: i64,
    package: Option<&str>,
) -> Option<(String, i64)> {
    let events = crate::why::parse_pacman_log(pacman_log, crash_ts - NEAR);
    let mut best: Option<(String, i64, bool)> = None;
    for e in events.iter().filter(|e| e.ts <= crash_ts) {
        let Some(rest) = e.text.strip_prefix("package: upgraded ") else {
            continue;
        };
        let Some(pkg) = rest.split_whitespace().next() else {
            continue;
        };
        let own = package == Some(pkg);
        let better = match &best {
            None => true,
            Some((_, ts, b)) => (own, e.ts) > (*b, *ts),
        };
        if better {
            best = Some((clean(pkg), e.ts, own));
        }
    }
    best.map(|(p, ts, _)| (p, crash_ts - ts))
}

/// The one sentence of the notice.
pub fn sentence(
    package: Option<&(String, String)>,
    update: Option<&(String, i64)>,
    signal: &str,
) -> String {
    let mut s = String::new();
    if !signal.is_empty() {
        s.push_str(&format!("It stopped with {signal}. "));
    }
    if let Some((p, v)) = package {
        s.push_str(&format!("It belongs to {p} {v}"));
        if update.is_some() {
            s.push_str(", ");
        } else {
            s.push('.');
        }
    }
    if let Some((p, secs)) = update {
        let mins = (secs / 60).max(1);
        let unit = if mins == 1 { "minute" } else { "minutes" };
        if package.is_some() {
            s.push_str(&format!(
                "after an update of {p} {mins} {unit} earlier (likely, not proof)."
            ));
        } else {
            s.push_str(&format!(
                "It came after an update of {p} {mins} {unit} earlier (likely, not proof)."
            ));
        }
    }
    s.trim().to_string()
}

/// One notice per program an hour.
#[derive(Default)]
pub struct Limiter {
    last: HashMap<String, i64>,
}

impl Limiter {
    pub fn allow(&mut self, program: &str, now: i64) -> bool {
        if self.last.len() >= MAX_PROGRAMS {
            self.last.retain(|_, t| now - *t < PER_PROGRAM);
            if self.last.len() >= MAX_PROGRAMS {
                self.last.clear();
            }
        }
        match self.last.get(program) {
            Some(t) if now - t < PER_PROGRAM => false,
            _ => {
                self.last.insert(program.to_string(), now);
                true
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn owner(exe: &str) -> Option<(String, String)> {
    if !exe.starts_with('/') || exe.chars().any(|c| c.is_control()) {
        return None;
    }
    let out = std::process::Command::new("timeout")
        .args(["-k", "1", "3", "pacman", "-Qo", "--", exe])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_owner(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "linux")]
fn handle(dir: &std::path::Path, limiter: &mut Limiter, c: Crash) {
    use std::path::Path;
    let now = chrono::Utc::now().timestamp();
    let package = owner(&c.exe);
    let log = std::fs::read_to_string("/var/log/pacman.log").unwrap_or_default();
    let update = update_before(&log, c.ts, package.as_ref().map(|p| p.0.as_str()));
    crate::unit_watch::append_crash(
        Path::new(dir),
        &c.name,
        &c.signal,
        package.as_ref().map(|p| p.0.as_str()),
        c.ts,
    );
    tracing::info!("[crash-watch] {} crashed", c.name);
    if !limiter.allow(&c.name, now) {
        return;
    }
    let body = sentence(package.as_ref(), update.as_ref(), &c.signal);
    crate::unit_watch::notice_kind(
        dir,
        "crash-watch",
        &format!("{} crashed", c.name),
        &body,
        now,
    );
}

/// Follows the journal until it ends; true if it ever ran.
#[cfg(target_os = "linux")]
fn follow_once(dir: &std::path::Path, limiter: &mut Limiter) -> bool {
    use std::io::BufRead;
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new("journalctl");
    cmd.args(["-f", "-n", "0", "-o", "json"])
        .arg(format!("MESSAGE_ID={MESSAGE_ID}"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    // The follower ends with the daemon.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let Some(out) = child.stdout.take() else {
        return false;
    };
    for line in std::io::BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        if !crate::features::on("crash-watch") {
            continue;
        }
        if let Some(c) = parse_line(&line) {
            handle(dir, limiter, c);
        }
    }
    let _ = child.wait();
    true
}

#[cfg(target_os = "linux")]
pub fn start(state_dir: std::path::PathBuf) {
    if !crate::features::on("crash-watch") {
        return;
    }
    std::thread::spawn(move || {
        let mut limiter = Limiter::default();
        let mut wait = 5u64;
        let mut failed = 0;
        loop {
            let started = std::time::Instant::now();
            if follow_once(&state_dir, &mut limiter) && started.elapsed().as_secs() > 60 {
                wait = 5;
                failed = 0;
            } else {
                failed += 1;
                if failed >= 6 {
                    tracing::info!("[crash-watch] the journal is not readable; not watching");
                    return;
                }
                wait = (wait * 2).min(300);
            }
            std::thread::sleep(std::time::Duration::from_secs(wait));
        }
    });
}

#[cfg(not(target_os = "linux"))]
pub fn start(_state_dir: std::path::PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_line_gives_program_signal_and_time() {
        let l = r#"{"COREDUMP_EXE":"/usr/bin/firefox","COREDUMP_COMM":"Web Content","COREDUMP_SIGNAL_NAME":"SIGSEGV","__REALTIME_TIMESTAMP":"1700000000123456","MESSAGE":"secret text"}"#;
        let c = parse_line(l).unwrap();
        assert_eq!(c.name, "firefox");
        assert_eq!(c.signal, "SIGSEGV");
        assert_eq!(c.ts, 1_700_000_000);
        assert!(parse_line("not json").is_none());
        assert!(parse_line(r#"{"__REALTIME_TIMESTAMP":"1"}"#).is_none());
    }

    #[test]
    fn the_comm_is_used_when_there_is_no_exe() {
        let l = r#"{"COREDUMP_COMM":"foo","__REALTIME_TIMESTAMP":"2000000"}"#;
        assert_eq!(parse_line(l).unwrap().name, "foo");
    }

    #[test]
    fn pacman_owner_is_read() {
        let o = parse_owner("/usr/bin/foo is owned by foo 1.2-3\n").unwrap();
        assert_eq!(o, ("foo".to_string(), "1.2-3".to_string()));
        assert!(parse_owner("error: No package owns /x").is_none());
    }

    const LOG: &str = "[2023-11-14T22:00:00+0000] [ALPM] upgraded bar (1 -> 2)\n\
[2023-11-14T22:05:00+0000] [ALPM] upgraded foo (1 -> 2)\n\
[2023-11-14T20:00:00+0000] [ALPM] upgraded old (1 -> 2)\n";

    #[test]
    fn an_update_in_the_half_hour_before_is_found() {
        // 22:17:00 UTC.
        let ts = 1_700_000_220;
        let (p, secs) = update_before(LOG, ts, Some("foo")).unwrap();
        assert_eq!((p.as_str(), secs), ("foo", 720));
        let (p, _) = update_before(LOG, ts, None).unwrap();
        assert_eq!(p, "foo");
        let (p, _) = update_before(LOG, ts, Some("bar")).unwrap();
        assert_eq!(p, "bar");
        assert!(update_before(LOG, ts + 7200, None).is_none());
    }

    #[test]
    fn the_sentence_is_careful() {
        let pkg = ("foo".to_string(), "1-2".to_string());
        let upd = ("foo".to_string(), 720);
        let s = sentence(Some(&pkg), Some(&upd), "SIGSEGV");
        assert!(s.contains("belongs to foo 1-2"));
        assert!(s.contains("after an update of foo 12 minutes earlier (likely, not proof)"));
        assert_eq!(sentence(Some(&pkg), None, ""), "It belongs to foo 1-2.");
        assert!(sentence(None, Some(&upd), "").starts_with("It came after an update"));
        assert_eq!(sentence(None, None, ""), "");
    }

    #[test]
    fn a_program_is_announced_once_an_hour() {
        let mut l = Limiter::default();
        assert!(l.allow("foo", 0));
        assert!(!l.allow("foo", 100));
        assert!(l.allow("bar", 100));
        assert!(l.allow("foo", 3601));
    }
}
