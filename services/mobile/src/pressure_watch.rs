//! Knowing when the computer is struggling, and who is to blame (switch:
//! `pressure-watch`).
//!
//! The kernel measures how long programs wait for memory or the disk
//! (pressure stall information, `/proc/pressure/*`). It can also wake a
//! program when the waiting passes a limit: that is all this does. It sleeps
//! until the kernel says a real stall happened (no polling, no wakeups at
//! rest), then reads which of the user's programs waited most (each cgroup
//! has its own pressure file) and says so once in a while. Read only.

use std::path::{Path, PathBuf};

/// What a stall is: the kernel wakes this when programs together waited at
/// least `stall_us` microseconds inside a two-second window (an unprivileged
/// trigger must use a window that is a multiple of two seconds).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Resource {
    name: &'static str,
    file: &'static str,
    stall_us: u32,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const WINDOW_US: u32 = 2_000_000;
/// Memory: about a quarter of the time somebody waits for memory. Disk: half.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const RESOURCES: [Resource; 2] = [
    Resource {
        name: "memory",
        file: "/proc/pressure/memory",
        stall_us: 500_000,
    },
    Resource {
        name: "disk",
        file: "/proc/pressure/io",
        stall_us: 1_000_000,
    },
];

/// The trigger line the kernel takes.
pub fn trigger_line(stall_us: u32) -> String {
    format!("some {stall_us} {WINDOW_US}")
}

/// A short name for a cgroup directory: `app-hyprland-firefox-1234.scope`
/// is `firefox`, `pipewire.service` is `pipewire`, systemd's escapes undone.
pub fn friendly(dir_name: &str) -> String {
    let unescaped = unescape(dir_name);
    let base = unescaped
        .strip_suffix(".scope")
        .or_else(|| unescaped.strip_suffix(".service"))
        .or_else(|| unescaped.strip_suffix(".slice"))
        .unwrap_or(&unescaped);
    let mut parts: Vec<&str> = base.split('-').collect();
    if parts.first() == Some(&"app") && parts.len() >= 3 {
        // app-<launcher>-<name>-<pid>: the name; app-<name>-<pid>: the name.
        if parts
            .last()
            .is_some_and(|p| p.chars().all(|c| c.is_ascii_digit()))
        {
            parts.pop();
        }
        parts.remove(0);
        if parts.len() >= 2 {
            parts.remove(0);
        }
        let name = parts.join("-");
        if !name.is_empty() {
            return name.rsplit('.').next().unwrap_or(&name).to_string();
        }
    }
    base.to_string()
}

/// systemd writes `\x2d` for `-` and so on in cgroup names.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1) == Some(&b'x') {
            if let Some(h) = s
                .get(i + 2..i + 4)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(h as char);
                i += 4;
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

/// `some avg10` from a pressure file's text.
pub fn some_avg10(text: &str) -> Option<f32> {
    let line = text.lines().find(|l| l.starts_with("some "))?;
    line.split_whitespace()
        .find_map(|w| w.strip_prefix("avg10="))?
        .parse()
        .ok()
}

/// The user's app slice: where their programs live in the cgroup tree.
#[cfg(target_os = "linux")]
fn app_slice() -> Option<PathBuf> {
    let uid = unsafe { libc::getuid() };
    let p = PathBuf::from(format!(
        "/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"
    ));
    p.is_dir().then_some(p)
}

/// Who waited most for `kind` ("memory" or "io"): the friendliest name of the
/// user's program whose cgroup shows the highest recent pressure, with the
/// figure, if any is above a trace.
pub fn culprit(slice: &Path, kind: &str) -> Option<(String, f32)> {
    let file = if kind == "memory" {
        "memory.pressure"
    } else {
        "io.pressure"
    };
    let mut best: Option<(String, f32)> = None;
    for entry in std::fs::read_dir(slice).ok()?.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(avg) = std::fs::read_to_string(path.join(file))
            .ok()
            .and_then(|t| some_avg10(&t))
        else {
            continue;
        };
        let name = friendly(&entry.file_name().to_string_lossy());
        if avg > best.as_ref().map_or(1.0, |b| b.1) {
            best = Some((name, avg));
        }
    }
    best
}

/// The words of the notice.
pub fn notice_text(resource: &str, who: Option<&(String, f32)>) -> (String, String) {
    let what = if resource == "memory" {
        "waiting for memory"
    } else {
        "waiting for the disk"
    };
    let body = match who {
        Some((name, _)) => format!("Things were {what}. {name} was waiting the most."),
        None => format!("Things were {what}."),
    };
    (
        "The computer is struggling".to_string(),
        format!("{body}\nAll of them: friday incidents"),
    )
}

/// Told on each stall: the resource's name and the program that waited most.
#[cfg(target_os = "linux")]
type OnStall = std::sync::Arc<dyn Fn(&'static str, Option<(String, f32)>) + Send + Sync>;

/// Registers one trigger and returns the open file to wait on.
#[cfg(target_os = "linux")]
fn arm(res: &Resource) -> Option<std::fs::File> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(res.file)
        .ok()?;
    // The kernel wants the line and a closing NUL in one write.
    let mut line = trigger_line(res.stall_us).into_bytes();
    line.push(0);
    f.write_all(&line).ok()?;
    Some(f)
}

/// Waits for the kernel to say a resource stalled, for ever.
#[cfg(target_os = "linux")]
async fn watch(res: &'static Resource, state_dir: PathBuf, on_stall: OnStall) {
    use tokio::io::unix::AsyncFd;
    use tokio::io::Interest;
    let Some(file) = arm(res) else {
        tracing::info!(
            "[pressure-watch] {} pressure is not available to this user",
            res.name
        );
        return;
    };
    let Ok(fd) = AsyncFd::with_interest(file, Interest::PRIORITY) else {
        return;
    };
    let _ = &state_dir;
    let kind = if res.name == "memory" { "memory" } else { "io" };
    loop {
        match fd.ready(Interest::PRIORITY).await {
            Ok(mut guard) => {
                guard.clear_ready();
                let who = app_slice().and_then(|s| culprit(&s, kind));
                tracing::info!(
                    "[pressure-watch] {} stall; most waiting: {:?}",
                    res.name,
                    who
                );
                on_stall(res.name, who);
            }
            Err(_) => return,
        }
    }
}

/// A stall of the same kind is told at most this often.
const TOLD_EVERY: i64 = 1800;

/// Whether to record and tell a stall, given the last one of its kind (when,
/// and whether a program was named). A stall that names who waited is news
/// even soon after one that could not.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn worth_telling(last: Option<(i64, bool)>, now: i64, names_someone: bool) -> bool {
    match last {
        None => true,
        Some((at, named)) => now - at >= TOLD_EVERY || (names_someone && !named),
    }
}

/// Starts both watchers (switch: `pressure-watch`): each stall is kept in the
/// incident file and told once in a while, with the program that waited most.
#[cfg(target_os = "linux")]
pub fn start(state_dir: PathBuf) {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    if !crate::features::on("pressure-watch") {
        return;
    }
    let last: Arc<Mutex<HashMap<&'static str, (i64, bool)>>> = Arc::new(Mutex::new(HashMap::new()));
    let dir = state_dir.clone();
    let on_stall: OnStall = Arc::new(move |res, who| {
        let now = chrono::Utc::now().timestamp();
        {
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if !worth_telling(l.get(res).copied(), now, who.is_some()) {
                return;
            }
            l.insert(res, (now, who.is_some()));
        }
        crate::unit_watch::append_pressure(&dir, res, who.as_ref().map(|w| w.0.as_str()), now);
        let (title, body) = notice_text(res, who.as_ref());
        crate::unit_watch::notice(&dir, &title, &body, now);
    });
    for res in RESOURCES.iter() {
        tokio::spawn(watch(res, state_dir.clone(), on_stall.clone()));
    }
}

#[cfg(not(target_os = "linux"))]
pub fn start(_state_dir: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_that_names_someone_is_news_even_after_one_that_did_not() {
        assert!(worth_telling(None, 1000, false));
        // The same kind again within half an hour: quiet.
        assert!(!worth_telling(Some((1000, false)), 1100, false));
        assert!(!worth_telling(Some((1000, true)), 1100, true));
        // ...unless this one says who and the last did not.
        assert!(worth_telling(Some((1000, false)), 1100, true));
        // Half an hour later it is news again.
        assert!(worth_telling(Some((1000, true)), 1000 + TOLD_EVERY, false));
    }

    #[test]
    fn the_trigger_is_a_two_second_window() {
        assert_eq!(trigger_line(500_000), "some 500000 2000000");
    }

    #[test]
    fn cgroup_names_become_the_programs_people_know() {
        assert_eq!(
            friendly("app-org.chromium.Chromium-983273.scope"),
            "Chromium"
        );
        assert_eq!(friendly("app-hyprland-firefox-4242.scope"), "firefox");
        assert_eq!(friendly("pipewire.service"), "pipewire");
        assert_eq!(
            friendly(r"app-dbus\x2d:1.20\x2dorg.a11y.atspi.Registry.slice"),
            "Registry"
        );
        assert_eq!(friendly("odd"), "odd");
    }

    #[test]
    fn a_pressure_file_gives_its_recent_average() {
        let t = "some avg10=12.50 avg60=1.00 avg300=0.00 total=5\nfull avg10=3.00 avg60=0.00 avg300=0.00 total=2\n";
        assert_eq!(some_avg10(t), Some(12.5));
        assert_eq!(some_avg10("nothing"), None);
    }

    #[test]
    fn the_busiest_program_is_named_and_a_quiet_system_names_nobody() {
        let d = std::env::temp_dir().join(format!("friday-psi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (name, avg) in [
            ("app-hyprland-firefox-1.scope", "40.0"),
            ("app-hyprland-kitty-2.scope", "2.0"),
            ("quiet.service", "0.2"),
        ] {
            std::fs::create_dir_all(d.join(name)).unwrap();
            std::fs::write(
                d.join(name).join("memory.pressure"),
                format!("some avg10={avg} avg60=0 avg300=0 total=1\nfull avg10=0 avg60=0 avg300=0 total=0\n"),
            )
            .unwrap();
        }
        assert_eq!(culprit(&d, "memory"), Some(("firefox".into(), 40.0)));
        assert_eq!(culprit(&d, "io"), None);
        let (title, body) = notice_text("memory", Some(&("firefox".into(), 40.0)));
        assert_eq!(title, "The computer is struggling");
        assert!(
            body.contains("firefox")
                && body.contains("memory")
                && body.contains("friday incidents")
        );
        assert!(!notice_text("disk", None).1.contains("waiting the most"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
