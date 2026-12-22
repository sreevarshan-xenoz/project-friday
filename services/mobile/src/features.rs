//! Features the person switched off (`friday feature <name> off`, the
//! Features page). The list is read each time, so a switch counts from the
//! next ask without a restart.
//!
//! On Windows the tray's Settings and the presets (simple mode, quiet) write the list into
//! `FRIDAY_FEATURES_OFF` in `friday.env`, not into a `features-off` file, and do not restart the
//! daemon for most switches. So there the daemon reads that value live from `friday.env`
//! ([`off_var`]), through the same cached reader as private mode, and a value in the file wins
//! over the environment the daemon was started with: a switch turned back on works too.
//! Linux is unchanged: the environment, and the `features-off` file.

use std::path::PathBuf;

pub fn config_dir() -> PathBuf {
    // A test never reads or writes the person's own settings.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("friday-test-config-{}", std::process::id()));
    }
    // The tray's own override (`Paths.FromEnvironment`, isolated smoke and preflight runs)
    // names the folder itself; the daemon it starts reads `friday.env` and the switches from
    // the same place, or the private marker it writes would be one the daemon never reads.
    // Linux has no such override: the `friday` command and the daemon both use XDG.
    #[cfg(windows)]
    if let Some(dir) = std::env::var("FRIDAY_CONFIG_DIR")
        .ok()
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty())
    {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("friday")
}

/// `features-off` in FRIDAY's config folder (`$XDG_CONFIG_HOME/friday`), one
/// name per line. On Windows the tray lists them in `FRIDAY_FEATURES_OFF`,
/// comma-separated, instead.
fn off_file() -> PathBuf {
    config_dir().join("features-off")
}

/// The switches that are off in `FRIDAY_FEATURES_OFF` (comma-separated): on Windows what
/// `friday.env` in `config_dir` says now, else the environment the process started with.
pub fn off_var(config_dir: &std::path::Path) -> String {
    let start = std::env::var("FRIDAY_FEATURES_OFF").unwrap_or_default();
    if cfg!(windows) {
        live_off_var(&config_dir.join("friday.env"), &start)
    } else {
        start
    }
}

/// What `friday.env` says is off, read now (see the module note). `start` is the variable the
/// process started with. No file: `start` (nothing was ever written). A file without the key: all
/// on, whatever `start` says (the last switch was turned back on). A file that cannot be read:
/// the last value it had, else `start`, so a switch that was off never turns on by itself.
pub(crate) fn live_off_var(env_file: &std::path::Path, start: &str) -> String {
    use crate::find_launch::{env_file_text_cached, env_text_value, EnvText};
    static LAST: std::sync::Mutex<Option<std::collections::HashMap<PathBuf, String>>> =
        std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match env_file_text_cached(env_file) {
        EnvText::Text(text) => {
            let value = env_text_value(&text, "FRIDAY_FEATURES_OFF").unwrap_or_default();
            last.get_or_insert_with(Default::default)
                .insert(env_file.to_path_buf(), value.clone());
            value
        }
        EnvText::Missing => {
            if let Some(known) = last.as_mut() {
                known.remove(env_file);
            }
            start.to_string()
        }
        EnvText::Unreadable => last
            .as_ref()
            .and_then(|known| known.get(env_file))
            .cloned()
            .unwrap_or_else(|| start.to_string()),
    }
}

/// Whether `name` is on: not a line of the file, nor in the variable.
pub fn on(name: &str) -> bool {
    let file = std::fs::read_to_string(off_file()).unwrap_or_default();
    let var = off_var(&config_dir());
    on_in(&file, &var, name)
}

/// Whether an opt-in feature `name` is on (default OFF): its flag file exists
/// in FRIDAY's config folder (`$XDG_CONFIG_HOME/friday/<name>`) and it is not
/// switched off in `features-off` or `FRIDAY_FEATURES_OFF`.
pub fn opt_in_on(name: &str) -> bool {
    let dir = config_dir();
    let file = std::fs::read_to_string(dir.join("features-off")).unwrap_or_default();
    let var = off_var(&dir);
    opt_in_on_in(&dir, &file, &var, name)
}

fn opt_in_on_in(config_dir: &std::path::Path, file: &str, var: &str, name: &str) -> bool {
    on_in(file, var, name) && config_dir.join(name).is_file()
}

fn on_in(file: &str, var: &str, name: &str) -> bool {
    !file.lines().any(|l| l.trim() == name) && !var.split(',').any(|v| v.trim() == name)
}

/// Like [`opt_in_on`] for a given config folder (a test, or a caller that was handed one).
pub(crate) fn opt_in_on_dir(config_dir: &std::path::Path, name: &str) -> bool {
    let file = std::fs::read_to_string(config_dir.join("features-off")).unwrap_or_default();
    let var = off_var(config_dir);
    opt_in_on_in(config_dir, &file, &var, name)
}

/// Turns an opt-in feature on: its flag file, and no line of `features-off`.
pub(crate) fn enable_in(config_dir: &std::path::Path, name: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    std::fs::write(config_dir.join(name), "")?;
    let off = config_dir.join("features-off");
    if let Ok(text) = std::fs::read_to_string(&off) {
        let kept: Vec<&str> = text.lines().filter(|l| l.trim() != name).collect();
        std::fs::write(
            &off,
            kept.join("\n") + if kept.is_empty() { "" } else { "\n" },
        )?;
    }
    Ok(())
}

/// [`opt_in_on`] for a named config folder (the flag file is in it).
pub(crate) fn opt_in_on_in_dir(config_dir: &std::path::Path, name: &str) -> bool {
    on_in_dir(config_dir, name) && config_dir.join(name).is_file()
}

pub(crate) fn on_in_dir(config_dir: &std::path::Path, name: &str) -> bool {
    let file = std::fs::read_to_string(config_dir.join("features-off")).unwrap_or_default();
    let var = off_var(config_dir);
    on_in(&file, &var, name)
}

/// Write `name` to `features-off` in `config_dir` (same as `friday feature <name> off`),
/// and remove any opt-in flag file so the feature is cleanly switched off.
pub(crate) fn disable_in(config_dir: &std::path::Path, name: &str) -> std::io::Result<()> {
    use std::io::Write;
    if matches!(
        name,
        "self-fix"
            | "power-profile"
            | "plain-language"
            | "thinking-filler"
            | "voice-progress-notes"
            | "ai-companion"
            | "free-training-ok"
            | "agent-firewall-strict"
            | "mail-integration"
            | "forge-integration"
            | "calendar-write"
            | "calendar-google"
            | "calendar-microsoft"
            | "contacts"
            | "spending-allowance"
            | "confidence-gate"
            | "wake-prefilter"
            | "notes-integration"
            | "slack-reads"
            | "discord-reads"
            | "meeting-speakers"
            | "reflexes"
            | "morning-digest"
            | "reflex-proposals"
            | "subscription-list"
            | "break-nudge"
            | "modes"
            | "telegram-bridge"
            | "recall-meaning"
            | "pet-etiquette"
            | "pet-approvals"
            | "pet-drop"
            | "pet-living"
            | "pet-progress"
            | "pet-ring"
            | "pet-bubble"
            | "pet-gaze"
            | "web-fetch-gateway"
            | "private-blocks-installs"
            | "agent-control"
            | "panic-pauses-music"
    ) {
        let _ = std::fs::remove_file(config_dir.join(name));
    }
    let off = config_dir.join("features-off");
    let existing = std::fs::read_to_string(&off).unwrap_or_default();
    if existing.lines().any(|l| l.trim() == name) {
        return Ok(());
    }
    std::fs::create_dir_all(config_dir)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&off)?;
    if !existing.is_empty() && !existing.ends_with('\n') {
        writeln!(f)?;
    }
    writeln!(f, "{name}")
}

#[cfg(test)]
mod tests {
    use super::{disable_in, live_off_var, on_in, on_in_dir, opt_in_on_in};

    /// `friday.env` written the way the tray does (a new file renamed over the old one).
    fn write_env(dir: &std::path::Path, text: &str) {
        let tmp = dir.join("friday.env.tmp");
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, dir.join("friday.env")).unwrap();
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("friday-live-sw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // Windows: Settings writes the list into friday.env under a daemon that is running.
    #[test]
    fn a_switch_turned_off_in_friday_env_counts_at_once_and_on_again_too() {
        let dir = temp("offon");
        let env = dir.join("friday.env");
        // No file: the environment the daemon started with.
        assert_eq!(live_off_var(&env, "ask-timings"), "ask-timings");
        assert_eq!(live_off_var(&env, ""), "");
        write_env(
            &dir,
            "OPENAI_API_KEY=x\nFRIDAY_FEATURES_OFF=ask-timings,trace\n",
        );
        let var = live_off_var(&env, "");
        assert!(!on_in("", &var, "ask-timings") && !on_in("", &var, "trace"));
        assert!(on_in("", &var, "brief"));
        // Turned back on: the line is gone (the last switch), the others stay as they were.
        write_env(&dir, "OPENAI_API_KEY=x\nFRIDAY_FEATURES_OFF=trace\n");
        let var = live_off_var(&env, "");
        assert!(on_in("", &var, "ask-timings") && !on_in("", &var, "trace"));
        write_env(&dir, "OPENAI_API_KEY=x\n");
        assert_eq!(live_off_var(&env, ""), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_beats_the_environment_the_daemon_started_with() {
        let dir = temp("beats");
        let env = dir.join("friday.env");
        // Started with `ask-timings` off; the person has since turned everything back on.
        write_env(&dir, "OPENAI_API_KEY=x\n");
        assert_eq!(live_off_var(&env, "ask-timings"), "");
        // Started with nothing off; the file turns a switch off.
        write_env(&dir, "FRIDAY_FEATURES_OFF=\"ask-timings\"\n");
        assert_eq!(live_off_var(&env, ""), "ask-timings");
        // And the file wins over a different start list (not merged with it).
        write_env(&dir, "FRIDAY_FEATURES_OFF=trace\n");
        assert_eq!(live_off_var(&env, "ask-timings"), "trace");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn simple_mode_s_long_list_is_read_whole() {
        // What the tray's simple mode and quiet preset write: many names, one line.
        let dir = temp("preset");
        write_env(
            &dir,
            "FRIDAY_FEATURES_OFF=trace,ask-timings,usage-page,research,ledger\n",
        );
        let var = live_off_var(&dir.join("friday.env"), "");
        for name in ["trace", "ask-timings", "usage-page", "research", "ledger"] {
            assert!(!on_in("", &var, name), "{name}");
        }
        assert!(on_in("", &var, "brief"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // A file that cannot be read keeps the last value: a switch that was off never turns on by itself.
    #[test]
    fn an_unreadable_friday_env_keeps_the_last_known_list() {
        let dir = temp("unreadable");
        let env = dir.join("friday.env");
        write_env(&dir, "FRIDAY_FEATURES_OFF=ask-timings\n");
        assert_eq!(live_off_var(&env, ""), "ask-timings");
        // A folder where the file was: present, not readable.
        std::fs::remove_file(&env).unwrap();
        std::fs::create_dir(&env).unwrap();
        assert_eq!(live_off_var(&env, ""), "ask-timings", "kept");
        // Never read before (a different file): the start environment, so a switch off at start stays off.
        let other = temp("unreadable-new");
        std::fs::create_dir(other.join("friday.env")).unwrap();
        assert_eq!(live_off_var(&other.join("friday.env"), "trace"), "trace");
        // Readable again: its text.
        std::fs::remove_dir(&env).unwrap();
        write_env(&dir, "OPENAI_API_KEY=x\n");
        assert_eq!(live_off_var(&env, ""), "");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_feature_is_on_unless_listed() {
        assert!(on_in("", "", "area-text"));
        assert!(on_in("", "", "auto-disable-features"));
        assert!(on_in("", "", "input-while-away"));
        assert!(on_in("", "", "rehearse-preview"));
        assert!(!on_in("input-while-away\n", "", "input-while-away"));
        assert!(!on_in("", "input-while-away", "input-while-away"));
        assert!(!on_in("mentions\narea-text\n", "", "area-text"));
        assert!(!on_in("", "update-check, couldnt-check", "couldnt-check"));
        // Whole names only.
        assert!(on_in("area-text-old\n", "area", "area-text"));
    }

    #[test]
    fn disable_in_writes_once_and_turns_feature_off() {
        let dir = std::env::temp_dir().join(format!("friday-disable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(on_in_dir(&dir, "obscura-reader"));
        disable_in(&dir, "obscura-reader").unwrap();
        disable_in(&dir, "obscura-reader").unwrap();
        assert!(!on_in_dir(&dir, "obscura-reader"));
        assert_eq!(
            std::fs::read_to_string(dir.join("features-off")).unwrap(),
            "obscura-reader\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hedged_first_answer_is_on_without_a_flag_and_off_when_listed() {
        let dir = std::env::temp_dir().join(format!("friday-hedge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(on_in_dir(&dir, "hedged-first-answer"));
        assert!(on_in("", "", "hedged-first-answer"));
        assert!(!on_in("hedged-first-answer\n", "", "hedged-first-answer"));
        assert!(!on_in("", "x,hedged-first-answer", "hedged-first-answer"));
        disable_in(&dir, "hedged-first-answer").unwrap();
        assert!(!on_in_dir(&dir, "hedged-first-answer"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fast_fail_chain_is_on_by_default_and_off_when_listed() {
        assert!(on_in("", "", "fast-fail-chain"));
        assert!(!on_in("fast-fail-chain\n", "", "fast-fail-chain"));
        assert!(!on_in("", "x,fast-fail-chain", "fast-fail-chain"));
    }

    #[test]
    fn an_opt_in_feature_is_off_until_flagged() {
        let dir = std::env::temp_dir().join(format!("friday-optin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!opt_in_on_in(&dir, "", "", "plain-language"));
        std::fs::write(dir.join("plain-language"), "").unwrap();
        assert!(opt_in_on_in(&dir, "", "", "plain-language"));
        assert!(!opt_in_on_in(
            &dir,
            "plain-language\n",
            "",
            "plain-language"
        ));
        assert!(!opt_in_on_in(&dir, "", "plain-language", "plain-language"));
        assert!(!opt_in_on_in(&dir, "", "", "simple-mode"));
        std::fs::write(dir.join("simple-mode"), "plain-language=off\n").unwrap();
        assert!(opt_in_on_in(&dir, "", "", "simple-mode"));
        assert!(!opt_in_on_in(&dir, "simple-mode\n", "", "simple-mode"));
        assert!(!opt_in_on_in(&dir, "", "simple-mode", "simple-mode"));
        assert!(!opt_in_on_in(&dir, "", "", "free-training-ok"));
        std::fs::write(dir.join("free-training-ok"), "").unwrap();
        assert!(opt_in_on_in(&dir, "", "", "free-training-ok"));
        disable_in(&dir, "free-training-ok").unwrap();
        assert!(!opt_in_on_in(&dir, "", "", "free-training-ok"));
        assert!(!dir.join("free-training-ok").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
