//! Desktop notices that say whether they were shown. A notice that cannot be
//! shown (no `notify-send`, no session bus) is kept in `undelivered.jsonl`
//! and mentioned once in the next brief, so "told you" is never silently false.

use std::io::Write;
use std::path::{Path, PathBuf};

const FILE: &str = "undelivered.jsonl";
const KEEP: usize = 20;

fn state_dir() -> PathBuf {
    crate::standing::store_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Shows a notice with `notify-send <args> <title> <body>`; true if it was shown.
pub fn send(args: &[&str], title: &str, body: &str) -> bool {
    send_with("notify-send", &state_dir(), args, title, body)
}

pub(crate) fn send_with(
    cmd: impl AsRef<std::ffi::OsStr>,
    dir: &Path,
    args: &[&str],
    title: &str,
    body: &str,
) -> bool {
    let shown = std::process::Command::new(cmd)
        .args(args)
        .arg(title)
        .arg(body)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    // Windows has no notify-send (its tray shows its own notices), so a failure
    // there is expected, not a notice that was lost.
    if !shown && cfg!(unix) {
        record(dir, title, body);
    }
    shown
}

fn record(dir: &Path, title: &str, body: &str) {
    let path = dir.join(FILE);
    let line = serde_json::json!({
        "ts": chrono::Utc::now().timestamp(),
        "title": friday_goal_execution::mask_secrets(title).0,
        "body": friday_goal_execution::mask_secrets(body).0,
    })
    .to_string();
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    lines.push(line);
    let skip = lines.len().saturating_sub(KEEP);
    let text = lines[skip..].join("\n") + "\n";
    let _ = std::fs::create_dir_all(dir);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    if let Ok(mut f) = opts.open(&path) {
        let _ = f.write_all(text.as_bytes());
    }
}

/// One quiet brief line when notices could not be shown; clears the file.
pub fn brief_line(dir: &Path) -> Option<String> {
    let path = dir.join(FILE);
    let text = std::fs::read_to_string(&path).ok()?;
    let titles: Vec<String> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v["title"].as_str().map(String::from))
        .collect();
    let first = titles.first()?;
    let _ = std::fs::remove_file(&path);
    Some(format!(
        "{} notice(s) could not be shown on screen: {first}…",
        titles.len()
    ))
}

// Unix only: the tests drive true/false/a missing command, and failures are recorded on unix only.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-notify-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn lines(d: &Path) -> usize {
        std::fs::read_to_string(d.join(FILE)).map_or(0, |t| t.lines().count())
    }

    #[test]
    fn failure_appends_one_line() {
        let d = tmp("fail");
        assert!(!send_with("false", &d, &[], "T", "B"));
        assert_eq!(lines(&d), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_command_counts_as_failure() {
        let d = tmp("missing");
        assert!(!send_with("friday-no-such-notifier", &d, &[], "T", "B"));
        assert_eq!(lines(&d), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn success_appends_none() {
        let d = tmp("ok");
        assert!(send_with("true", &d, &[], "T", "B"));
        assert_eq!(lines(&d), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn capped_at_twenty() {
        let d = tmp("cap");
        for i in 0..25 {
            send_with("false", &d, &[], &format!("t{i}"), "b");
        }
        assert_eq!(lines(&d), 20);
        let text = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(text.contains("\"t24\"") && !text.contains("\"t4\""));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn secrets_are_masked() {
        let d = tmp("mask");
        let secret = "sk-abcdefghijklmnopqrstuvwxyz0123456789ABCD";
        send_with("false", &d, &[], "T", &format!("key {secret}"));
        let text = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(!text.contains(secret), "{text}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("mode");
        send_with("false", &d, &[], "T", "B");
        let m = std::fs::metadata(d.join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(m & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn brief_line_text_and_clears() {
        let d = tmp("brief");
        assert_eq!(brief_line(&d), None);
        send_with("false", &d, &[], "Meeting in 10 minutes", "b");
        send_with("false", &d, &[], "Other", "b");
        assert_eq!(
            brief_line(&d).unwrap(),
            "2 notice(s) could not be shown on screen: Meeting in 10 minutes…"
        );
        assert_eq!(brief_line(&d), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
