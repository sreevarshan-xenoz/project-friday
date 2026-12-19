//! The two switches that always win, as plain files, for a computer where
//! the `friday` shell command is not there (Windows): `friday-ctl panic
//! on|off|status` and `friday-ctl private on|off|status`.
//!
//! Panic is the `panic` marker in the state folder, which the daemon and
//! everything that goes out check; the Windows tray stops the daemon while
//! it is there. Private mode is `FRIDAY_PRIVATE=1` in `friday.env`, the line
//! the daemon, the tray and `friday` all read the same way.

use std::io;
use std::path::{Path, PathBuf};

fn marker(state_dir: &Path) -> PathBuf {
    state_dir.join("panic")
}

/// Whether the panic switch is on.
pub fn panic_on(state_dir: &Path) -> bool {
    marker(state_dir).exists()
}

/// What to tell someone who tried to reach FRIDAY while the panic switch is on
/// (the daemon is stopped on purpose, so "start FRIDAY" would not help).
pub fn stopped_by_panic_text() -> &'static str {
    if cfg!(windows) {
        "FRIDAY is stopped by the panic switch; turn it back on with: friday-ctl panic off"
    } else {
        "FRIDAY is stopped by the panic switch; turn it back on with: friday panic off"
    }
}

/// Turns panic on: the marker, reflexes left off until the person turns them
/// on again, and the spending allowance revoked (as `friday panic on` does).
/// Returns whether it was already on.
pub fn panic_start(state_dir: &Path, config_dir: &Path) -> io::Result<bool> {
    let was = panic_on(state_dir);
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(marker(state_dir), "")?;
    std::fs::write(state_dir.join("reflexes-stopped"), "")?;
    match std::fs::remove_file(config_dir.join("spending-allowance")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    Ok(was)
}

/// Turns panic off. Returns whether it was on.
pub fn panic_end(state_dir: &Path) -> io::Result<bool> {
    match std::fs::remove_file(marker(state_dir)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether a `friday.env` line sets FRIDAY_PRIVATE (any value, `export` or not).
fn sets_private(line: &str) -> bool {
    let line = line.trim();
    let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
    line.split_once('=')
        .is_some_and(|(k, _)| k.trim() == "FRIDAY_PRIVATE")
}

/// `friday.env`'s text with private mode on or off: every other line stays.
pub fn with_private(env: &str, on: bool) -> String {
    let mut lines: Vec<&str> = env.lines().filter(|l| !sets_private(l)).collect::<Vec<_>>();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut out = lines.join("\n");
    if on {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("FRIDAY_PRIVATE=1");
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Turns private mode on or off in `friday.env` of `config_dir`.
pub fn set_private(config_dir: &Path, on: bool) -> io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let file = config_dir.join("friday.env");
    let old = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let tmp = config_dir.join("friday.env.tmp");
    std::fs::write(&tmp, with_private(&old, on))?;
    std::fs::rename(&tmp, &file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-hard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn panic_writes_the_marker_the_daemon_checks_and_revokes_spending() {
        let (state, cfg) = (dir("ps"), dir("pc"));
        std::fs::write(cfg.join("spending-allowance"), "x").unwrap();
        assert!(!panic_on(&state));
        assert!(!panic_start(&state, &cfg).unwrap());
        assert!(state.join("panic").exists());
        assert!(state.join("reflexes-stopped").exists());
        assert!(!cfg.join("spending-allowance").exists());
        // The daemon's own check sees it.
        assert!(crate::goal_runner::outbound_refusal_in("x", false, &state, &cfg).is_some());
        assert!(panic_start(&state, &cfg).unwrap(), "already on is said");
        assert!(panic_end(&state).unwrap());
        assert!(!panic_on(&state));
        assert!(!panic_end(&state).unwrap(), "off when off is not an error");
    }

    #[test]
    fn private_mode_is_the_friday_env_line_every_reader_agrees_on() {
        let cfg = dir("pm");
        let state = cfg.join("state.json");
        std::fs::write(
            cfg.join("friday.env"),
            "# keys\nOPENAI_API_KEY=abc\nexport FRIDAY_PRIVATE = false # no\n\n",
        )
        .unwrap();
        set_private(&cfg, true).unwrap();
        let text = std::fs::read_to_string(cfg.join("friday.env")).unwrap();
        assert_eq!(text, "# keys\nOPENAI_API_KEY=abc\nFRIDAY_PRIVATE=1\n");
        assert!(crate::find_launch::private_in(
            &state,
            &cfg.join("friday.env")
        ));
        set_private(&cfg, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(cfg.join("friday.env"))
                .unwrap()
                .matches("FRIDAY_PRIVATE")
                .count(),
            1,
            "on twice keeps one line"
        );
        set_private(&cfg, false).unwrap();
        let text = std::fs::read_to_string(cfg.join("friday.env")).unwrap();
        assert_eq!(text, "# keys\nOPENAI_API_KEY=abc\n");
        assert!(!crate::find_launch::private_in(
            &state,
            &cfg.join("friday.env")
        ));
    }

    #[test]
    fn private_mode_on_a_fresh_install_makes_the_file() {
        let cfg = dir("pf").join("new");
        set_private(&cfg, true).unwrap();
        assert_eq!(
            std::fs::read_to_string(cfg.join("friday.env")).unwrap(),
            "FRIDAY_PRIVATE=1\n"
        );
        set_private(&cfg, false).unwrap();
        assert_eq!(std::fs::read_to_string(cfg.join("friday.env")).unwrap(), "");
    }
}
