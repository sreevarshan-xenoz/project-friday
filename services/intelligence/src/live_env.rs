//! What the daemon reads live from `friday.env` (the person's settings file, which can also hold API
//! keys): the private marker, and on Windows the list of switched-off features. ONE reader, one cache,
//! one parser, so private mode and every switch (in this crate's providers and in friday-mobile's
//! `features`) see the same file the same way.
//!
//! Why: on Windows the tray's Settings and presets write `FRIDAY_FEATURES_OFF` into `friday.env`
//! (a new file renamed over the old one) and mostly do not restart the daemon, so the daemon must look
//! at the file, not only at the environment it started with ([`off_var`]). On Linux nothing changes:
//! the switches come from the environment and the `features-off` file.
//!
//! What is kept: only what is asked of the file, taken out in one pass ([`Answers`]: the private
//! answer and the `FRIDAY_FEATURES_OFF` value); the text, which can hold keys, is dropped at once.
//! Cost: an open and an `fstat` per call; the file is read again only when its stamp (modified time,
//! size, inode) changed, and a file changed within the last 2 s is read every time (a timestamp has a
//! granularity). No lock is held across any file access: the lock is taken for a moment to look at or
//! store an answer, so a slow read never delays another caller.
//!
//! Reading rules (one list of cases, `tests/fixtures/friday-env-cases.json`, runs here and in the
//! tray's tests):
//! - A UTF-8 byte order mark at the start is ignored (PowerShell 5.1 and some editors write one).
//! - Private mode (`FRIDAY_PRIVATE`) keeps its lenient, fail-closed reading: `export`, quotes up to the
//!   closing one, a trailing `# comment`; a file that cannot be read counts as private.
//! - The switch list (`FRIDAY_FEATURES_OFF`) is read exactly as the tray's `EnvFile.Parse` reads it (the
//!   tray writes it and shows it): a line starting with `#` is a comment, a `#` inside a value is part of
//!   it, quotes are removed only when the value starts and ends with the same one, no `export`. The tray is
//!   the writer, so what Settings shows and what the daemon obeys cannot differ.
//! - The last line that sets a key wins. A valid file without the switch line means every switch is on.
//!   A file that is empty (zero bytes: the tray never writes one) or cannot be read (a lock, a bad mode,
//!   invalid text) is no answer for the switches: the last list it had stays, so a switch that was off
//!   never turns on by itself; with no earlier list, the environment the daemon started with.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// What was taken from one read of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
    /// A line turns private mode on (`FRIDAY_PRIVATE` is `1` or `true`).
    pub private: bool,
    /// The value of the last `FRIDAY_FEATURES_OFF` line; none when there is no such line.
    pub features_off: Option<String>,
    /// The file has no content at all (zero bytes, or only a byte order mark).
    pub empty: bool,
}

/// What `friday.env` is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Missing,
    /// There, but it could not be opened or read (a lock, a bad mode, a folder, text that is not UTF-8).
    Unreadable,
    Read(Answers),
}

/// What a file looked like when it was last read: if none of it changed, nor did its text (the CLI and
/// the tray write `friday.env` by renaming a new file over it, which changes the inode).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
    #[cfg(unix)]
    inode: u64,
}

impl Stamp {
    fn of(m: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            modified: m.modified().ok(),
            len: m.len(),
            #[cfg(unix)]
            inode: m.ino(),
        }
    }
}

#[derive(Default)]
struct State {
    seen: HashMap<PathBuf, (Stamp, Answers)>,
    /// The last switch list a readable, non-empty file had.
    last_off: HashMap<PathBuf, String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

/// Looks at `env_file`: the answers it gave when last read if it has not changed since, else read now.
/// The file is opened, read and closed with no lock held.
pub fn probe(env_file: &Path) -> Probe {
    use std::io::Read;
    // One open: the stamp and the text both come from the same file, so a file replaced between a look
    // and a read can never leave one file's stamp on another's text.
    let mut file = match std::fs::File::open(env_file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            with_state(|s| {
                s.seen.remove(env_file);
                s.last_off.remove(env_file);
            });
            return Probe::Missing;
        }
        // Present but cannot be opened: nothing is remembered.
        Err(_) => return Probe::Unreadable,
    };
    let Ok(meta) = file.metadata() else {
        return Probe::Unreadable;
    };
    let stamp = Stamp::of(&meta);
    // A file changed within the last couple of seconds is read every time (a timestamp has a
    // granularity, coarse on Windows, so a rewrite of the same size inside one tick would look
    // unchanged). Once it is older than that, the stamp is trusted again.
    let settled = meta
        .modified()
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age >= Duration::from_secs(2));
    if settled {
        let hit = with_state(|s| match s.seen.get(env_file) {
            Some((at, answers)) if *at == stamp => Some(answers.clone()),
            _ => None,
        });
        if let Some(answers) = hit {
            return Probe::Read(answers);
        }
    }
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return Probe::Unreadable;
    }
    let answers = answers_of(&text);
    drop(text);
    with_state(|s| {
        s.seen
            .insert(env_file.to_path_buf(), (stamp, answers.clone()));
        if !answers.empty {
            s.last_off.insert(
                env_file.to_path_buf(),
                answers.features_off.clone().unwrap_or_default(),
            );
        }
    });
    Probe::Read(answers)
}

/// Both answers out of the text in one pass.
pub fn answers_of(text: &str) -> Answers {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut answers = Answers {
        private: false,
        features_off: None,
        empty: text.is_empty(),
    };
    for line in text.split('\n') {
        answers.private |= line_says_private(line);
        if let Some(value) = features_off_value(line) {
            answers.features_off = Some(value);
        }
    }
    answers
}

/// Whether one `friday.env` line turns private mode on: `FRIDAY_PRIVATE=1` or `=true` in any case, with
/// `export`, quotes or a trailing comment.
pub fn line_says_private(line: &str) -> bool {
    let line = line.trim().trim_start_matches('\u{feff}');
    let line = line
        .strip_prefix("export ")
        .map(str::trim_start)
        .unwrap_or(line);
    let Some((key, value)) = line.split_once('=') else {
        return false;
    };
    if key.trim() != "FRIDAY_PRIVATE" {
        return false;
    }
    let value = value.trim();
    let value = match value.chars().next() {
        Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
        _ => value.split('#').next().unwrap_or("").trim(),
    };
    value == "1" || value.eq_ignore_ascii_case("true")
}

/// The value of a `FRIDAY_FEATURES_OFF` line, as the tray's `EnvFile.Parse` reads a line.
fn features_off_value(line: &str) -> Option<String> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let eq = line.find('=').filter(|&i| i > 0)?;
    if line[..eq].trim() != "FRIDAY_FEATURES_OFF" {
        return None;
    }
    let value = line[eq + 1..].trim();
    let bytes = value.as_bytes();
    let value = if bytes.len() >= 2
        && (bytes[0] == b'"' || bytes[0] == b'\'')
        && bytes[bytes.len() - 1] == bytes[0]
    {
        &value[1..value.len() - 1]
    } else {
        value
    };
    Some(value.to_string())
}

/// Private mode as `friday.env` says it, failing closed: a file that exists but cannot be read counts as
/// private. (The environment's `FRIDAY_PRIVATE` is the caller's.)
pub fn private_in_file(env_file: &Path) -> bool {
    match probe(env_file) {
        Probe::Missing => false,
        Probe::Unreadable => true,
        Probe::Read(a) => a.private,
    }
}

/// The switches that are off in `FRIDAY_FEATURES_OFF` (comma-separated). On Windows what `friday.env` in
/// `config_dir` says now (see the module note); elsewhere the environment the process started with.
pub fn off_var(config_dir: &Path) -> String {
    let start = std::env::var("FRIDAY_FEATURES_OFF").unwrap_or_default();
    if cfg!(windows) {
        features_off_in_file(&config_dir.join("friday.env"), &start)
    } else {
        start
    }
}

/// The list `env_file` gives for the switches, with `start` (the variable the process started with) when
/// it gives none: no file is `start`; a valid file is its line (none: every switch on, whatever `start`
/// says); an empty or unreadable file keeps the last list it had, else `start`.
pub fn features_off_in_file(env_file: &Path, start: &str) -> String {
    match probe(env_file) {
        Probe::Missing => start.to_string(),
        Probe::Read(a) if !a.empty => a.features_off.unwrap_or_default(),
        Probe::Read(_) | Probe::Unreadable => {
            with_state(|s| s.last_off.get(env_file).cloned()).unwrap_or_else(|| start.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("friday-live-env-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Written the way the tray does (a new file renamed over the old one).
    fn write(dir: &Path, bytes: &[u8]) {
        let tmp = dir.join("friday.env.tmp");
        std::fs::write(&tmp, bytes).unwrap();
        std::fs::rename(&tmp, dir.join("friday.env")).unwrap();
    }

    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        text: String,
        #[serde(default)]
        bom: bool,
        features_off: Option<String>,
        private: bool,
    }

    /// The cases the tray's own tests run too (`tests/fixtures/friday-env-cases.json`).
    #[test]
    fn the_shared_cases_read_the_same_here_as_in_the_tray() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/friday-env-cases.json"
        ))
        .unwrap();
        assert!(cases.len() >= 12);
        for c in cases {
            let dir = temp(&format!("case-{}", c.name));
            let mut bytes = Vec::new();
            if c.bom {
                bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            bytes.extend_from_slice(c.text.as_bytes());
            write(&dir, &bytes);
            let Probe::Read(a) = probe(&dir.join("friday.env")) else {
                panic!("{}: not read", c.name)
            };
            assert_eq!(
                a.features_off, c.features_off,
                "{}: FRIDAY_FEATURES_OFF",
                c.name
            );
            assert_eq!(a.private, c.private, "{}: private", c.name);
            assert_eq!(
                private_in_file(&dir.join("friday.env")),
                c.private,
                "{}",
                c.name
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_byte_order_mark_does_not_hide_the_first_line() {
        let dir = temp("bom");
        write(
            &dir,
            b"\xEF\xBB\xBFFRIDAY_PRIVATE=1\nFRIDAY_FEATURES_OFF=trace\n",
        );
        let env = dir.join("friday.env");
        assert!(private_in_file(&env));
        write(&dir, b"\xEF\xBB\xBFFRIDAY_FEATURES_OFF=trace\n");
        assert_eq!(features_off_in_file(&env, ""), "trace");
        assert!(line_says_private("\u{feff}FRIDAY_PRIVATE=1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn off_then_on_again_and_the_file_beats_the_start_environment() {
        let dir = temp("offon");
        let env = dir.join("friday.env");
        // No file: the environment the daemon started with.
        assert_eq!(features_off_in_file(&env, "ask-timings"), "ask-timings");
        write(
            &dir,
            b"FRIDAY_NOTE=x\nFRIDAY_FEATURES_OFF=ask-timings,trace\n",
        );
        assert_eq!(features_off_in_file(&env, ""), "ask-timings,trace");
        write(&dir, b"FRIDAY_NOTE=x\nFRIDAY_FEATURES_OFF=trace\n");
        assert_eq!(features_off_in_file(&env, ""), "trace");
        // A valid file without the line: all on, even though the daemon started with one off.
        write(&dir, b"FRIDAY_NOTE=x\n");
        assert_eq!(features_off_in_file(&env, "ask-timings"), "");
        // A long simple-mode style list is read whole.
        write(
            &dir,
            b"FRIDAY_FEATURES_OFF=trace,ask-timings,usage-page,research,ledger\n",
        );
        assert_eq!(
            features_off_in_file(&env, ""),
            "trace,ask-timings,usage-page,research,ledger"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_or_unreadable_file_keeps_the_last_list_never_everything_on() {
        let dir = temp("keep");
        let env = dir.join("friday.env");
        write(&dir, b"FRIDAY_FEATURES_OFF=ask-timings\n");
        assert_eq!(features_off_in_file(&env, ""), "ask-timings");
        // Zero bytes (a cut-off write), then invalid text, then a folder: the list stays.
        write(&dir, b"");
        assert_eq!(features_off_in_file(&env, ""), "ask-timings", "empty");
        write(&dir, b"\xEF\xBB\xBF");
        assert_eq!(features_off_in_file(&env, ""), "ask-timings", "only a BOM");
        write(&dir, b"FRIDAY_FEATURES_OFF=ask\xFF\xFE");
        assert_eq!(features_off_in_file(&env, ""), "ask-timings", "not text");
        std::fs::remove_file(&env).unwrap();
        // (a missing file forgets the list: nothing was ever written, or it was removed on purpose)
        assert_eq!(features_off_in_file(&env, "trace"), "trace");
        // Never read before and unreadable: the start environment.
        std::fs::create_dir(&env).unwrap();
        assert_eq!(features_off_in_file(&env, "trace"), "trace");
        std::fs::remove_dir(&env).unwrap();
        // A valid file again: its own list ("\n" alone is a valid file: all on).
        write(&dir, b"\n");
        assert_eq!(features_off_in_file(&env, "trace"), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Private mode stays fail closed: an empty file is not private (as always), a file that cannot
    // be read is.
    #[test]
    fn private_mode_keeps_failing_closed() {
        let dir = temp("private");
        let env = dir.join("friday.env");
        assert!(!private_in_file(&env));
        write(&dir, b"");
        assert!(!private_in_file(&env), "empty: not private, as before");
        write(&dir, b"FRIDAY_PRIVATE=1\n");
        assert!(private_in_file(&env));
        write(&dir, b"FRIDAY_PRIVATE=\xFF\n");
        assert!(private_in_file(&env), "not text: private");
        std::fs::remove_file(&env).unwrap();
        std::fs::create_dir(&env).unwrap();
        assert!(private_in_file(&env), "a folder: private");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_keeps_answers_not_the_text() {
        // `Answers` holds two answers and a flag: a key in the file is nowhere in what is kept.
        let a = answers_of("OPENAI_API_KEY=sk-secret-value\nFRIDAY_FEATURES_OFF=trace\n");
        assert!(!format!("{a:?}").contains("secret"));
        assert_eq!(a.features_off.as_deref(), Some("trace"));
    }
}
