//! `find` and `launch`: one ranked index of what a person can open (installed
//! apps, open windows), for a model that is better at copying a key than at
//! guessing a program name. See `docs/roadmap/find-launch.md`.
//!
//! `find` returns at most [`MAX_ROWS`] rows `{label, trail, kind, key}`, best
//! first. `launch` takes a key exactly as `find` gave it, reads that one entry
//! again from disk and acts only if it is still a row: a typed program name is not a
//! key, and a row that removes, shuts down, locks, installs or runs as root is
//! never a row, so nothing here can reach it. An app starts through the
//! desktop adapter's `launch_app` and a window through its `focus_window`:
//! there is no other way to start a process in this file.
//!
//! The app list is kept between calls ([`apps_cached`]: no process, no timer; a
//! file added, removed or changed is seen on the next call), and an app is
//! read again right before it starts. It is generic over
//! the desktop adapter (apps from the host's `find_app` on Windows, windows
//! from `windows` with `ids: true`), so it has no platform code but the
//! choice of where apps come from.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use friday_actions::{ActionAdapter, ActionRequest};
use serde::Serialize;
use serde_json::{json, Value};

/// Most rows one `find` returns.
pub const MAX_ROWS: usize = 10;

/// One thing the person can open. `key` is the handle `launch` takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub label: String,
    pub trail: String,
    pub kind: String,
    pub key: String,
}

/// What a key names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// An installed app: the desktop id (Windows: the Start-menu name).
    App(String),
    /// An open window: the compositor's or host's id for it.
    Win(String),
}

/// A key as the model typed it: `app:<id>` or `win:<id>`, nothing else, and
/// only plain tokens. An app id is what the launcher accepts: ASCII letters,
/// digits and `. _ + -` (a Windows Start-menu name may also hold spaces), no
/// `..`, no leading dash, no edge space. A window id is `0x<hex>` (the
/// compositor) or `win-<digits>` (the Windows host). An app whose name needs
/// `( ) & '` or non-ASCII letters is not a row yet: the launcher would refuse it.
pub fn parse_key(key: &str) -> Option<Key> {
    let (kind, rest) = key.trim().split_once(':')?;
    if rest.is_empty() || rest.chars().count() > 120 {
        return None;
    }
    match kind {
        "app" => {
            let plain = rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-' | '+'));
            (plain && rest == rest.trim() && !rest.contains("..") && !rest.starts_with('-'))
                .then(|| Key::App(rest.to_string()))
        }
        "win" => {
            let hex = rest
                .strip_prefix("0x")
                .is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()));
            let num = rest
                .strip_prefix("win-")
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            (hex || num).then(|| Key::Win(rest.to_string()))
        }
        _ => None,
    }
}

/// Text that goes back to the model or the person: control characters
/// (newline, tab...) as spaces, then secret-like text masked, then cut to
/// `max` characters. Every string FRIDAY echoes goes through this.
fn clean(text: &str, max: usize) -> String {
    let plain: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    friday_goal_execution::mask_secrets(&plain)
        .0
        .chars()
        .take(max)
        .collect()
}

/// The sentence `launch` answers with for a key that is not a row.
pub fn miss(key: &str) -> String {
    format!(
        "Nothing ran: no row has the key {}. Launch a key exactly as find returned it, or find again.",
        clean(key, 60)
    )
}

// What is never a row. Over-blocking is intended: a harmless entry that
// mentions one of these words in its name, id, generic name, keywords or
// command is left out too, because a missing row costs a search and a wrong
// one costs a mistake.
//
// Threat model: the rows come from the person's OWN `.desktop` files. The
// filter exists so a model (or a prompt injection in what it read) cannot reach
// a shutdown, uninstall, lock, install or sudo-style entry, nor use the old
// `launch_app` or `find_app` as a way round it. Someone who can already write
// to the person's applications folder can plant anything and is out of scope,
// and so is unbounded obfuscation (look-alike letters from other scripts, a
// command built at run time): only the cheap, general cases are handled.
//
/// A word that STARTS with one of these is blocked (`installer`, `shutdown`,
/// `rebooting`, `lockscreen`; and so also `Lockbox`, on purpose).
const BLOCKED_PREFIXES: [&str; 35] = [
    "xkill",
    "uninstall",
    "install",
    "remove",
    "delete",
    "erase",
    "wipe",
    "mkfs",
    "shred",
    "trash",
    "reset",
    "kill",
    "lock",
    "shutdown",
    "poweroff",
    "reboot",
    "restart",
    "logout",
    "logoff",
    "suspend",
    "hibernate",
    "halt",
    "gksu",
    "pkexec",
    "systemctl",
    "loginctl",
    "doas",
    "opendoas",
    "kdesu",
    "run0",
    "runuser",
    "hyprlock",
    "swaylock",
    "i3lock",
    "gtklock",
];
/// A word that IS one of these is blocked; the short or common ones are exact
/// so `Sudoku`, `ksudoku` and `Text Formatter` stay rows.
const BLOCKED_WORDS: [&str; 9] = [
    "su",
    "rm",
    "dd",
    "chroot",
    "eval",
    "sudo",
    "sudoedit",
    "format",
    "xscreensaver",
];
const BLOCKED_PAIRS: [&str; 7] = [
    "shut down",
    "power off",
    "log out",
    "sign out",
    "systemd run",
    "session quit",
    "switch user",
];
/// Package managers and wrappers that run whatever follows: a command with one
/// of these as ANY word is not a row.
const BLOCKED_PROGRAMS: [&str; 21] = [
    "pacman", "yay", "paru", "apt", "apt-get", "dnf", "zypper", "pip", "pip3", "npm", "pnpm",
    "nohup", "xargs", "busybox", "setsid",
    // Windows: command interpreters and script hosts.
    "cmd", "wscript", "cscript", "mshta", "rundll32", "regsvr32",
];
const SHELLS: [&str; 13] = [
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "ash",
    "mksh",
    "csh",
    "tcsh",
    "pwsh",
    "powershell",
    "eval",
];
/// Interpreters and the short flags that run code given on the command line
/// (harmless running a script file). Matched by exact name or name plus
/// version digits (`python3`, `python3.12`, `pypy3`, `php8.2`), not by prefix:
/// `node-red`, `phpstorm` and `luajit` are not interpreters here.
const INTERPRETERS: [(&str, &str); 8] = [
    ("python", "c"),
    ("pypy", "c"),
    ("perl", "eE"),
    ("node", "epr"),
    ("nodejs", "epr"),
    ("ruby", "e"),
    ("lua", "e"),
    ("php", "rR"),
];
/// Programs that only run another one: not launchable by their bare name.
const WRAPPERS: [&str; 10] = [
    "env", "time", "nice", "ionice", "timeout", "stdbuf", "command", "exec", "nohup", "setsid",
];

/// The text a safety test reads: Unicode-normalised (so full-width `ｓｕｄｏ`
/// is `sudo`), quote characters removed (so `s"u"do` and `"/bin/sh" "-c"` read
/// as the shell sees them), zero-width and other invisible format characters
/// dropped (`s<ZWSP>udo` is `sudo`) and control characters as spaces.
fn plain_text(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfkc()
        .filter_map(|c| {
            if c == '"' || c == '\'' {
                None
            } else if c.is_whitespace() || c.is_control() {
                Some(' ')
            } else if matches!(
                c,
                '\u{00AD}'
                    | '\u{034F}'
                    | '\u{061C}'
                    | '\u{180E}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FE00}'..='\u{FE0F}'
                    | '\u{FEFF}'
                    | '\u{E0100}'..='\u{E01EF}'
            ) {
                None
            } else {
                Some(c)
            }
        })
        .collect()
}

/// Whether launching this is safe to offer: its text (as words) holds nothing
/// that removes, shuts down, restarts, logs out, locks, suspends, installs or
/// runs as another user. Anything else is a row.
pub fn is_safe(text: &str) -> bool {
    let words = words(&plain_text(text));
    if words.iter().any(|w| {
        BLOCKED_WORDS.contains(&w.as_str()) || BLOCKED_PREFIXES.iter().any(|p| w.starts_with(p))
    }) {
        return false;
    }
    let joined = format!(" {} ", words.join(" "));
    !BLOCKED_PAIRS
        .iter()
        .any(|pair| joined.contains(&format!(" {pair} ")))
}

/// The last path part of a command word, lower-case, without a Windows
/// executable suffix (`C:\Windows\System32\CMD.EXE` is `cmd`).
fn base_name(token: &str) -> String {
    let last = token
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(token)
        .to_lowercase();
    for ext in [".exe", ".com", ".bat", ".cmd"] {
        if let Some(stem) = last.strip_suffix(ext) {
            if !stem.is_empty() {
                return stem.to_string();
            }
        }
    }
    last
}

/// The short flags that run inline code if `base` is an interpreter.
fn interpreter_flags(base: &str) -> Option<&'static str> {
    INTERPRETERS.iter().find_map(|(name, flags)| {
        let version = base.strip_prefix(name)?;
        version
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.')
            .then_some(*flags)
    })
}

/// Whether an `Exec` command is safe to offer: its words pass [`is_safe`]; no
/// word of it is a package manager or a wrapper that runs another command
/// (`pacman`, `nohup`, `xargs`, `busybox`...); it is not a shell wrapper (a
/// shell with `-c`, `-lc`, `-ce`, `--command`, also behind `env`, a terminal or
/// `flatpak run --command=sh`); and it runs no interpreter one-liner
/// (`python3 -c`, `perl -e`, `node -r`...). A shell or interpreter running a
/// script file, and `flatpak run org.app`, are fine.
pub fn exec_is_safe(exec: &str) -> bool {
    // As written (flag letters are case-sensitive for the interpreters)...
    let written = plain_text(exec);
    if !is_safe(&written) {
        return false;
    }
    let raw: Vec<&str> = written.split_whitespace().collect();
    // ...and lower-case (for programs, shells and their case-less flags).
    let text = written.to_lowercase();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let bases: Vec<String> = tokens.iter().map(|t| base_name(t)).collect();
    if bases.iter().any(|b| BLOCKED_PROGRAMS.contains(&b.as_str())) {
        return false;
    }
    // `snap run app` starts an app; any other `snap` word changes the system.
    for (i, b) in bases.iter().enumerate() {
        if b == "snap" && tokens.get(i + 1) != Some(&"run") {
            return false;
        }
    }
    // `--command=sh`, `--command=pacman` (flatpak run): its value is a program.
    for t in &tokens {
        if let Some(value) = t.strip_prefix("--command=") {
            let b = base_name(value);
            if SHELLS.contains(&b.as_str()) || BLOCKED_PROGRAMS.contains(&b.as_str()) {
                return false;
            }
        }
    }
    // A short-flag cluster holding `c` (`-c`, `-lc`, `-ce`, `-ic`, or `-ccmd`
    // with its quotes gone) or `--command`. `xterm -class X -e zsh` is caught
    // too (a `c` in `-class`): accepted over-blocking.
    let runs_command = tokens.iter().any(|t| {
        *t == "--command"
            || t.starts_with("--command=")
            || (t.starts_with('-') && !t.starts_with("--") && t.contains('c'))
    });
    if runs_command && bases.iter().any(|b| SHELLS.contains(&b.as_str())) {
        return false;
    }
    // An interpreter with an inline-code flag. Only the flags before the first
    // plain argument (the script) count: `python3 app.py -c app.conf` is fine.
    for (i, b) in bases.iter().enumerate() {
        let Some(code_flags) = interpreter_flags(b) else {
            continue;
        };
        let mut rest = raw[i + 1..].iter();
        while let Some(t) = rest.next() {
            if !t.starts_with('-') {
                break;
            }
            let long = matches!(
                *t,
                "--eval" | "--print" | "--require" | "--command" | "--exec"
            );
            let short = !t.starts_with("--") && t.chars().skip(1).any(|c| code_flags.contains(c));
            if long || short {
                return false;
            }
            // Python's `-W error` and `-X dev` take a value: skip it.
            if matches!(*t, "-W" | "-X") {
                rest.next();
            }
        }
    }
    true
}

/// Whether a bare program name (what `launch_app` takes besides a desktop id)
/// may be started by the old verb: not a package manager, a shell, an
/// interpreter-less wrapper or anything [`exec_is_safe`] refuses.
pub fn bare_name_is_safe(name: &str) -> bool {
    let b = base_name(&plain_text(name));
    exec_is_safe(name)
        && !BLOCKED_PROGRAMS.contains(&b.as_str())
        && !SHELLS.contains(&b.as_str())
        && !WRAPPERS.contains(&b.as_str())
}

/// Lower-case letter and digit runs: `Brave-Browser`, `brave browser` and
/// `brave.browser` are the same words.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|n| it.any(|h| h == n))
}

/// Words of a request that say nothing about which thing it is.
const FILLER: [&str; 9] = [
    "a",
    "an",
    "the",
    "my",
    "app",
    "application",
    "open",
    "launch",
    "start",
];

/// The words to look for. Filler is dropped only when other words remain, so
/// a search for an app called "Open" or "Start" still works.
fn query_words(query: &str) -> Vec<String> {
    let all = words(query);
    let kept: Vec<String> = all
        .iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .cloned()
        .collect();
    if kept.is_empty() {
        all
    } else {
        kept
    }
}

/// A thing that may become a row, with what the search looks at.
#[derive(Debug, Clone)]
pub struct Cand {
    row: Row,
    /// The names it goes by (its label, its id, an open window's app).
    names: Vec<String>,
    /// Weaker text: generic name, keywords, categories, a window's title.
    extra: String,
    window: bool,
    /// The host already matched it to the query (Windows' app search).
    hosted: bool,
    /// The entry's `StartupWMClass` (an app; empty otherwise).
    wm_class: String,
}

impl Cand {
    fn tier(&self, tokens: &[String]) -> Option<(u8, u8, u32)> {
        // How well a token matches some names: exact word 0, word prefix 1,
        // part of a name 2.
        fn in_names(names: &[String], t: &str) -> Option<u8> {
            let squashed: Vec<String> = names.iter().map(|n| squash(n)).collect();
            let name_words: Vec<Vec<String>> = names.iter().map(|n| words(n)).collect();
            if name_words.iter().any(|ws| ws.iter().any(|w| w == t))
                || squashed.iter().any(|s| s == t)
            {
                Some(0)
            } else if name_words.iter().flatten().any(|w| w.starts_with(t))
                || squashed.iter().any(|s| s.starts_with(t))
            {
                Some(1)
            } else if squashed.iter().any(|s| s.contains(t)) {
                Some(2)
            } else {
                None
            }
        }
        // The first name is what the person sees (the label); the rest (the
        // id, a window's app) count a step weaker, so "brave browser" prefers
        // Brave Web Browser to Brave Beta whose id is brave-browser-beta.
        let (shown, other) = self.names.split_at(self.names.len().min(1));
        let extra = words(&self.extra);
        let (mut worst, mut sum) = (0u8, 0u32);
        for t in tokens {
            let tier = match (in_names(shown, t), in_names(other, t).map(|n| n.max(1))) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) if extra.iter().any(|w| w.starts_with(t.as_str())) => 3,
                (None, None)
                    if t.chars().count() >= 3
                        && shown.first().is_some_and(|s| subsequence(t, &squash(s))) =>
                {
                    4
                }
                (None, None) if self.hosted => 3,
                (None, None) => return None,
            };
            worst = worst.max(tier);
            sum += u32::from(tier);
        }
        // The whole label is what was asked for: before any longer label
        // that merely contains it ("settings" before "Audio Settings").
        let full = shown.first().is_some_and(|s| squash(s) == tokens.concat());
        Some((u8::from(!full), worst, sum))
    }
}

/// How much each key has been launched, and when (a local counter, apps only).
#[derive(Debug, Default, Clone)]
pub struct Usage(HashMap<String, (u32, i64)>);

impl Usage {
    const FILE: &'static str = "find-launch.json";

    pub fn load(dir: &Path) -> Self {
        let map = std::fs::read_to_string(dir.join(Self::FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self(map)
    }

    /// Counts one launch of `key` and keeps the newest 200 keys. Owner-only
    /// file; a write that fails is ignored (it only orders the rows).
    pub fn record(dir: &Path, key: &str, now: i64) {
        let _ = std::fs::create_dir_all(dir);
        // One writer at a time (the read, the change and the write). The lock
        // is tried ONCE: if another launch holds it this count is skipped (a
        // lost count only changes the order of equals), and nothing waits, so
        // a launch never blocks its thread.
        #[cfg(unix)]
        let _lock = {
            use std::os::fd::AsRawFd;
            use std::os::unix::fs::OpenOptionsExt;
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(dir.join(format!("{}.lock", Self::FILE)))
                .ok();
            if let Some(f) = &file {
                // SAFETY: flock on a descriptor this function owns.
                if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                    return;
                }
            }
            file
        };
        let mut usage = Self::load(dir);
        let slot = usage.0.entry(key.to_string()).or_insert((0, now));
        slot.0 += 1;
        slot.1 = now;
        if usage.0.len() > 200 {
            let mut by_age: Vec<(String, i64)> =
                usage.0.iter().map(|(k, v)| (k.clone(), v.1)).collect();
            by_age.sort_by_key(|(_, last)| *last);
            for (k, _) in by_age.iter().take(usage.0.len() - 200) {
                usage.0.remove(k);
            }
        }
        let Ok(text) = serde_json::to_string(&usage.0) else {
            return;
        };
        let _ = std::fs::create_dir_all(dir);
        // A name of its own, so two launches at once never write one file.
        let tmp = dir.join(format!("{}.{}.tmp", Self::FILE, uuid::Uuid::new_v4()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let written = opts.open(&tmp).and_then(|mut f| {
            use std::io::Write;
            f.write_all(text.as_bytes())
        });
        if written.is_err() || std::fs::rename(&tmp, dir.join(Self::FILE)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    fn get(&self, key: &str) -> (u32, i64) {
        self.0.get(key).copied().unwrap_or((0, 0))
    }
}

/// The best [`MAX_ROWS`] rows for `query`: every word must match; within a
/// tier (exact word, word prefix, part of the name, the weaker text, letters
/// in order) a window comes before an app, then what is used most and most
/// recently, then by name, so the order never flickers.
pub fn rank(cands: Vec<Cand>, query: &str, usage: &Usage) -> Vec<Row> {
    let tokens = query_words(query);
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<_> = cands
        .into_iter()
        .filter_map(|c| c.tier(&tokens).map(|t| (t, c)))
        .collect();
    hits.sort_by(|(ta, a), (tb, b)| {
        let (na, la) = usage.get(&a.row.key);
        let (nb, lb) = usage.get(&b.row.key);
        ta.cmp(tb)
            .then(b.window.cmp(&a.window))
            .then(nb.cmp(&na))
            .then(lb.cmp(&la))
            .then_with(|| a.row.label.to_lowercase().cmp(&b.row.label.to_lowercase()))
            .then_with(|| a.row.key.cmp(&b.row.key))
    });
    hits.into_iter()
        .take(MAX_ROWS)
        .map(|(_, c)| c.row)
        .collect()
}

/// The apps in these folders (Linux: the menu's `.desktop` files). An entry
/// whose text is not [`is_safe`], whose command is not [`exec_is_safe`], whose
/// `TryExec` program is missing, or whose id could not be a key, is left out.
pub fn apps_from_dirs(dirs: &[PathBuf]) -> Vec<Cand> {
    friday_actions::adapters::apps::entries(dirs)
        .into_iter()
        .filter_map(app_cand)
        .collect()
}

/// The row for one desktop entry, or `None` when it is not one (see [`apps_from_dirs`]).
fn app_cand(e: friday_actions::adapters::apps::Entry) -> Option<Cand> {
    if e.hidden
        || !(is_safe(&format!("{} {} {} {}", e.name, e.id, e.generic, e.keywords))
            && exec_is_safe(&e.exec)
            && try_exec_present(&e.try_exec)
            && launchable_id(&e.id))
    {
        return None;
    }
    let kind_of = if e.generic.is_empty() {
        e.categories
            .split(';')
            .find(|c| !c.is_empty() && !matches!(*c, "GTK" | "Qt" | "GNOME" | "KDE"))
            .unwrap_or("")
            .to_string()
    } else {
        e.generic.clone()
    };
    Some(Cand {
        row: Row {
            key: format!("app:{}", e.id),
            label: clean(&e.name, 100),
            trail: if kind_of.trim().is_empty() {
                "Applications".into()
            } else {
                clean(&format!("Applications > {kind_of}"), 80)
            },
            kind: "app".into(),
        },
        names: vec![e.name, e.id],
        extra: format!("{} {} {}", e.generic, e.keywords, e.categories),
        window: false,
        hosted: false,
        wm_class: e.wm_class,
    })
}

/// The row for the app `id` as its file reads NOW (the first folder that has it), or
/// `None` when it is gone, hidden, no longer safe or its `TryExec` program is missing.
/// Read right before a launch, so nothing a cached list remembers can start an app that
/// was removed or changed since.
fn fresh_app(dirs: &[PathBuf], id: &str) -> Option<Cand> {
    app_cand(friday_actions::adapters::apps::entry(dirs, id)?)
}

/// An id the launcher would accept as it is (the adapter's rule: ASCII letters,
/// digits and `. _ - +`, no leading dash). A row it would refuse is no row.
fn launchable_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        && parse_key(&format!("app:{id}")).is_some()
}

/// A `TryExec` names the program that must exist for the entry to work (a path,
/// or a name on PATH); without one the entry is shown.
fn try_exec_present(try_exec: &str) -> bool {
    let t = try_exec.trim();
    if t.is_empty() {
        return true;
    }
    let path = Path::new(t);
    if path.is_absolute() {
        return path.is_file();
    }
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(t).is_file()))
}

/// What the cache remembers of a folder: each `.desktop` file's name, modification time
/// and size.
type FolderStamp = Vec<(
    PathBuf,
    Vec<(std::ffi::OsString, Option<std::time::SystemTime>, u64)>,
)>;

/// How long after its newest change a folder is still read again on every call: two
/// changes inside one timestamp tick cannot then be missed (the rule
/// friday_intelligence::live_env keeps for `friday.env`).
const SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

fn stamp_of(dirs: &[PathBuf]) -> (FolderStamp, Option<std::time::SystemTime>) {
    #[cfg(test)]
    if let Some(first) = dirs.first() {
        *tests::STAMPS
            .lock()
            .unwrap()
            .entry(first.clone())
            .or_insert(0) += 1;
    }
    let mut newest: Option<std::time::SystemTime> = None;
    let stamp = dirs
        .iter()
        .map(|dir| {
            if let Ok(t) = std::fs::metadata(dir).and_then(|m| m.modified()) {
                newest = newest.max(Some(t));
            }
            let mut files: Vec<_> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "desktop"))
                .map(|e| {
                    // Through a symlink (Flatpak and Nix entries are links): the file's own
                    // time and size, not the link's.
                    let meta = std::fs::metadata(e.path()).ok();
                    let mtime = meta.as_ref().and_then(|m| m.modified().ok());
                    newest = newest.max(mtime);
                    (e.file_name(), mtime, meta.map_or(0, |m| m.len()))
                })
                .collect();
            files.sort();
            (dir.clone(), files)
        })
        .collect();
    (stamp, newest)
}

/// The apps in `dirs`, read once and kept: the next call gets the same list until a file
/// in a folder is added, removed or changed (name, modification time or size of each
/// `.desktop` file: a `stat` each, no parsing), and never while the newest change is
/// under [`SETTLE`] old. A program that disappears from `PATH` (a `TryExec`) is not seen
/// here, so [`launch`] reads the entry again before it starts it. [`apps_from_dirs`] is
/// the reading.
pub fn apps_cached(dirs: &[PathBuf]) -> Arc<Vec<Cand>> {
    type Index = HashMap<Vec<PathBuf>, (FolderStamp, Arc<Vec<Cand>>)>;
    // One entry per list of folders (the daemon has one; a test has its own).
    static INDEX: Mutex<Option<Index>> = Mutex::new(None);
    let (stamp, newest) = stamp_of(dirs);
    let settled = newest.is_none_or(|t| t.elapsed().is_ok_and(|age| age >= SETTLE));
    if settled {
        let slot = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((seen, apps)) = slot.as_ref().and_then(|m| m.get(dirs)) {
            if *seen == stamp {
                return apps.clone();
            }
        }
    }
    // Read with no lock held: a miss reads every file.
    let apps = Arc::new(apps_from_dirs(dirs));
    if settled {
        let mut slot = INDEX.lock().unwrap_or_else(|e| e.into_inner());
        slot.get_or_insert_with(HashMap::new)
            .insert(dirs.to_vec(), (stamp, apps.clone()));
    }
    apps
}

/// What "open X", "launch X" or "switch to X" names: the readings of X to try, most
/// literal first ("Weather App" before "Weather").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenAsk {
    /// "open X", "launch X": an installed app.
    Open(Vec<String>),
    /// "switch to X": an open window of the app.
    Switch(Vec<String>),
}

/// The words in front of a command that change nothing.
const OPEN_POLITE: [&str; 7] = [
    "hey friday",
    "friday",
    "please",
    "can you",
    "could you",
    "would you",
    "will you",
];

/// `text` without `prefix` (any case, whole words), when it starts with it.
fn open_strip<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &text[prefix.len()..];
    match rest.chars().next() {
        None => Some(rest),
        Some(c) if c.is_whitespace() || c == ',' => Some(rest.trim_start_matches([',', ' '])),
        Some(_) => None,
    }
}

/// `text` without `suffix` (any case), when it ends with it.
fn strip_suffix_ci<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(suffix.len())?;
    (text.is_char_boundary(at) && text[at..].eq_ignore_ascii_case(suffix)).then(|| &text[..at])
}

/// The name in a short ask that is exactly "open X", "launch X" or "switch to X"
/// (politeness, "the" and a trailing "app" taken off), else `None`. Anything longer
/// or carrying an address, a path or a second sentence is not one (and a compound ask
/// parses as a name no app has, so it launches nothing).
///
/// A trailing "?" makes it a question, which is answered, not done: "open firefox?" is
/// `None`. "can you open firefox?" (also could, would, will you) is a polite request, so
/// it is an open ask like "please open firefox". Mismatched quotes ("firefox') are not
/// quotes.
pub fn parse_open(goal: &str) -> Option<OpenAsk> {
    let text = friday_goal_execution::planning::goal_segment(goal).trim();
    if text.is_empty() || text.chars().count() > 80 || text.contains(['\n', '\r']) {
        return None;
    }
    let question = text.trim_end_matches(['.', '!', ' ']).ends_with('?');
    let mut s = text.trim_end_matches(['.', '!', '?', ' ']);
    let mut request = false;
    'again: loop {
        for p in OPEN_POLITE {
            if let Some(r) = open_strip(s, p) {
                request |= matches!(p, "can you" | "could you" | "would you" | "will you");
                s = r;
                continue 'again;
            }
        }
        break;
    }
    if question && !request {
        return None;
    }
    let s = strip_suffix_ci(s, ", please")
        .or_else(|| strip_suffix_ci(s, " please"))
        .unwrap_or(s)
        .trim();
    let (switch, rest) = if let Some(r) = open_strip(s, "switch to") {
        (true, r)
    } else {
        (
            false,
            open_strip(s, "open").or_else(|| open_strip(s, "launch"))?,
        )
    };
    let mut name = rest.trim();
    if let Some(r) = open_strip(name, "the") {
        name = r.trim();
    }
    for quote in ['"', '\''] {
        if let Some(inner) = name.strip_prefix(quote).and_then(|n| n.strip_suffix(quote)) {
            name = inner.trim();
            break;
        }
    }
    if name.is_empty()
        || name.chars().count() > 40
        || name.contains(['.', '/', '\\', ':', '@', '\n', '"', '\'', '?'])
        || squash(name).is_empty()
    {
        return None;
    }
    let mut names = vec![name.to_string()];
    for kind in [" app", " application"] {
        if let Some(r) = strip_suffix_ci(name, kind).filter(|r| !r.trim().is_empty()) {
            names.push(r.trim().to_string());
            break;
        }
    }
    Some(if switch {
        OpenAsk::Switch(names)
    } else {
        OpenAsk::Open(names)
    })
}

/// Which of `rows` the readings name: the first reading with a match decides, and it
/// must be exactly one row. Two or more, or none under every reading, is `None`: a
/// guess or a choice is never made here.
fn one_of<'a, T>(
    names: &[String],
    rows: &'a [T],
    keys: impl Fn(&T) -> Vec<String>,
) -> Option<&'a T> {
    for name in names {
        let wanted = squash(name);
        let mut hits = rows
            .iter()
            .filter(|r| keys(r).iter().any(|k| squash(k) == wanted));
        match (hits.next(), hits.next()) {
            (Some(one), None) => return Some(one),
            (Some(_), Some(_)) => return None,
            _ => {}
        }
    }
    None
}

/// The one installed app whose name or id is exactly one of `names` (spelling, case and
/// spacing ignored), or `None` for none and for two or more. Linux only: Windows reads
/// the host's Start menu list ([`exact_start`]).
pub fn exact_app(ctx: &Ctx, names: &[String]) -> Option<Row> {
    let all = apps_cached(ctx.app_dirs.as_deref()?);
    one_of(names, &all, |c| c.names.clone()).map(|c| c.row.clone())
}

/// One program of the Windows host's Start menu list (`start_apps`): the name the menu shows,
/// the host's key for it and the program's full path. Everything here is what the HOST read
/// and judged eligible; the daemon reads no shortcut. The host reads the shortcut again and
/// compares all three before it starts anything ([`launch_start`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRow {
    pub name: String,
    pub key: String,
    pub target: String,
}

/// The rows in a `start_apps` answer. A row whose name is not a plain key name, or whose
/// parts are not plain text, is left out (the host judged it already; this is a second look).
pub fn start_rows_from(found: &Value) -> Vec<StartRow> {
    found["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let text = |k: &str| a[k].as_str().filter(|t| !t.is_empty() && t.len() <= 400);
            let (name, key, target) = (text("name")?, text("key")?, text("target")?);
            (is_safe(name)
                && parse_key(&format!("app:{name}")).is_some()
                && key.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| StartRow {
                name: name.to_string(),
                key: key.to_string(),
                target: target.to_string(),
            })
        })
        .collect()
}

/// The longest the daemon waits, in all, for the host's Start menu list (connecting, asking and the
/// answer). A hung or dead host is then the model's path: the ask goes on as it did before the exact
/// open existed, and nothing waits on the host for the rest of the ask.
pub const START_LIST_LIMIT: std::time::Duration = std::time::Duration::from_secs(1);

/// The host's Start menu list, read now. A host that does not know the verb (an older one),
/// fails or does not answer within [`START_LIST_LIMIT`] gives an empty list, so the model
/// decides as before: nothing here ever opens by name. (A dispatch refusal or a cancel inside
/// the call is left by the guarded adapter for the caller to end the ask with; see the open step.)
pub async fn start_rows(adapter: &dyn ActionAdapter) -> Arc<Vec<StartRow>> {
    let read = tokio::time::timeout(START_LIST_LIMIT, call(adapter, "start_apps", json!({}))).await;
    Arc::new(match read {
        Ok(Ok(found)) => start_rows_from(&found),
        Ok(Err(_)) => Vec::new(),
        Err(_) => {
            tracing::info!(
                "the host did not answer the Start menu list within {} ms: the model decides",
                START_LIST_LIMIT.as_millis()
            );
            Vec::new()
        }
    })
}

/// The list read at the start of an ask ([`resolve_exact_open_in`]), kept for the open step of
/// THAT request (a few seconds, taken once), so the host is asked once per ask and one ask never
/// uses another's list, whatever words they share.
type Kept = HashMap<(String, String), (std::time::Instant, Arc<Vec<StartRow>>)>;
static KEPT_ROWS: Mutex<Option<Kept>> = Mutex::new(None);

fn kept_key(request: &str, goal: &str) -> (String, String) {
    (
        request.to_string(),
        friday_goal_execution::planning::goal_segment(goal).to_string(),
    )
}

fn keep_rows(request: &str, goal: &str, rows: Arc<Vec<StartRow>>) {
    let mut slot = KEPT_ROWS.lock().unwrap_or_else(|e| e.into_inner());
    let kept = slot.get_or_insert_with(HashMap::new);
    kept.retain(|_, (at, _)| at.elapsed() < MEMO_LIFE);
    kept.insert(kept_key(request, goal), (std::time::Instant::now(), rows));
}

/// The list for this request: the one read at its start when there is one, else the host is
/// asked now (and a failure there is empty).
pub async fn start_rows_for_ask(
    adapter: &dyn ActionAdapter,
    request: Option<&str>,
    goal: &str,
) -> Arc<Vec<StartRow>> {
    let kept = request.and_then(|r| {
        KEPT_ROWS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .and_then(|m| m.remove(&kept_key(r, goal)))
            .filter(|(at, _)| at.elapsed() < MEMO_LIFE)
    });
    match kept {
        Some((_, rows)) => rows,
        None => start_rows(adapter).await,
    }
}

/// The one program whose name is exactly one of `names` (the readings, most literal first), or
/// `None` for none and for two or more (the host lists a name once, and not at all when it
/// means two programs).
pub fn exact_start<'a>(rows: &'a [StartRow], names: &[String]) -> Option<&'a StartRow> {
    one_of(names, rows, |r| vec![r.name.clone()])
}

/// The exact open's launch on Windows: asks the HOST to start this row. The host reads the
/// shortcut again, applies every rule to what it just read, and starts it only when name,
/// program and key are what was listed; otherwise nothing starts and this is an `Err`.
pub async fn launch_start(adapter: &dyn ActionAdapter, row: &StartRow) -> Result<String, String> {
    call(
        adapter,
        "start_open",
        json!({ "name": row.name, "key": row.key, "target": row.target }),
    )
    .await?;
    Ok("ok".into())
}

/// The one open window of the app called exactly one of `names`, or `None` for none and
/// for two or more: the window's app (on Windows its program's name, as the host lists it)
/// must be the name asked for. Only where [`exact_app`] reads a menu.
pub async fn exact_window(adapter: &dyn ActionAdapter, ctx: &Ctx, names: &[String]) -> Option<Row> {
    if ctx.app_dirs.is_none() && !ctx.start_menu {
        return None;
    }
    let all = open_windows(adapter, ctx.private).await;
    one_of(names, &all, |c| vec![c.names[0].clone()]).map(|c| c.row.clone())
}

/// Whether the goal's own words are exactly "open X", "launch X" or "switch to X" for one
/// installed app X in `ctx`'s folders.
fn exact_open_in(ctx: &Ctx, goal: &str) -> bool {
    match parse_open(goal) {
        Some(OpenAsk::Open(n) | OpenAsk::Switch(n)) => exact_app(ctx, &n).is_some(),
        None => false,
    }
}

/// What was settled for an ask, kept for a few seconds under the folders and the goal's own
/// words (`goal_segment`: the same text whether the ask is the raw goal or the goal with
/// earlier turns and memory added after it, and never the context: a remembered "open X"
/// cannot make a later ask match).
type MemoKey = (Option<Vec<PathBuf>>, String);
static MEMO: Mutex<Option<HashMap<MemoKey, (std::time::Instant, bool)>>> = Mutex::new(None);
const MEMO_LIFE: std::time::Duration = std::time::Duration::from_secs(5);

fn memo_key(ctx: &Ctx, goal: &str) -> MemoKey {
    (
        ctx.app_dirs.clone(),
        friday_goal_execution::planning::goal_segment(goal).to_string(),
    )
}

fn memo_get(key: &MemoKey) -> Option<bool> {
    let slot = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_ref()?
        .get(key)
        .filter(|(at, _)| at.elapsed() < MEMO_LIFE)
        .map(|(_, known)| *known)
}

/// [`exact_open_known`] for a given context. `fresh` reads the folders now and keeps the
/// answer; otherwise a kept answer for the same words is used. On Windows nothing is ever
/// read here (the host is asked, off this thread, by [`resolve_exact_open`]): what was settled
/// for these words in the last few seconds, else no.
fn known_in(ctx: &Ctx, goal: &str, fresh: bool) -> bool {
    let key = memo_key(ctx, goal);
    if ctx.start_menu {
        return memo_get(&key).unwrap_or(false);
    }
    if !fresh {
        if let Some(known) = memo_get(&key) {
            return known;
        }
    }
    let known = exact_open_in(ctx, goal);
    memo_set(key, known);
    known
}

fn memo_set(key: MemoKey, known: bool) {
    let mut slot = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    let kept = slot.get_or_insert_with(HashMap::new);
    // Asks come one at a time: a few words at once is plenty, and the old go.
    kept.retain(|_, (at, _)| at.elapsed() < MEMO_LIFE);
    kept.insert(key, (std::time::Instant::now(), known));
}

/// Whether the goal is exactly "open X", "launch X" or "switch to X" for one installed app
/// X. Settled ONCE per ask, off the async threads, by [`resolve_exact_open`] before the
/// first question about the ask is put to the planner; this answers the later ones (from
/// code that cannot wait) from that, whether they hold the raw goal or the goal with
/// context added. Linux, cold (no ask settled it), reads the folders itself; Windows never
/// reads here and answers no. A later ask for the same words reads again; the open step
/// always checks for itself.
pub fn exact_open_known(goal: &str) -> bool {
    known_in(&Ctx::system(false, None), goal, false)
}

/// Settles [`exact_open_known`] for an ask, off the thread that waits (Linux: a thread made
/// for blocking work reads the folders; Windows: one question to the host, only for words that
/// parse as an open or switch ask). `fresh` reads again even if the same words were settled a
/// moment ago (the start of an ask); otherwise a kept answer is used. Words that are not an
/// open ask (the usual case) cost one parse and nothing else.
pub async fn resolve_exact_open(goal: &str, fresh: bool, request: Option<&str>) -> bool {
    #[cfg(windows)]
    let host = Some(crate::desktop_windows::WindowsDesktop::for_current_session());
    #[cfg(not(windows))]
    let host: Option<crate::desktop_windows::WindowsDesktop> = None;
    resolve_exact_open_in(
        &Ctx::system(false, None),
        host.as_ref().map(|h| h as &dyn ActionAdapter),
        goal,
        fresh,
        request,
    )
    .await
}

/// [`resolve_exact_open`] for a given context and host.
pub async fn resolve_exact_open_in(
    ctx: &Ctx,
    host: Option<&dyn ActionAdapter>,
    goal: &str,
    fresh: bool,
    request: Option<&str>,
) -> bool {
    let Some(ask) = parse_open(goal) else {
        return false;
    };
    if ctx.start_menu {
        let Some(host) = host else {
            return false;
        };
        let key = memo_key(ctx, goal);
        if !fresh {
            if let Some(known) = memo_get(&key) {
                return known;
            }
        }
        let rows = start_rows(host).await;
        let (OpenAsk::Open(names) | OpenAsk::Switch(names)) = ask;
        let known = exact_start(&rows, &names).is_some();
        if let Some(request) = request {
            keep_rows(request, goal, rows);
        }
        memo_set(key, known);
        return known;
    }
    let (ctx, goal) = (ctx.clone(), goal.to_string());
    tokio::task::spawn_blocking(move || known_in(&ctx, &goal, fresh))
        .await
        .unwrap_or(false)
}

/// The apps the Windows host found for a query (`find_app`'s `apps`: names).
pub fn apps_from_host(found: &Value) -> Vec<Cand> {
    found["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().or_else(|| a["name"].as_str()))
        .filter(|name| is_safe(name) && parse_key(&format!("app:{name}")).is_some())
        .map(|name| Cand {
            row: Row {
                key: format!("app:{name}"),
                label: name.to_string(),
                trail: "Applications".into(),
                kind: "app".into(),
            },
            names: vec![name.to_string()],
            extra: String::new(),
            window: false,
            hosted: true,
            wm_class: String::new(),
        })
        .collect()
}

/// The open windows from the adapter's `windows` verb (with `ids: true`). In
/// private mode a window is its app only: no title is shown or searched, since
/// a title is content. Titles are cut and secret-like text in them masked.
pub fn windows_from_list(list: &Value, private: bool) -> Vec<Cand> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let id = w["id"].as_str().filter(|i| !i.is_empty())?;
            let app = clean(w["app"].as_str().unwrap_or(""), 60);
            let app = app.trim();
            let key = format!("win:{id}");
            parse_key(&key)?;
            if app.is_empty() || !is_safe(app) {
                return None;
            }
            let place = match (w["workspace"].as_str(), w["state"].as_str()) {
                (Some(ws), _) if !ws.is_empty() => format!("workspace {ws}"),
                (_, Some(state)) if !state.is_empty() => state.to_lowercase(),
                _ => "open".to_string(),
            };
            let title = friday_actions::title_for_model(private, w["title"].as_str().unwrap_or(""))
                .map(|t| clean(t, 60).trim().to_string())
                .unwrap_or_default();
            Some(Cand {
                row: Row {
                    key,
                    label: if title.is_empty() {
                        app.to_string()
                    } else {
                        format!("{app}: {title}")
                    },
                    trail: format!("Open windows > {place}"),
                    kind: "window".into(),
                },
                names: vec![app.to_string()],
                extra: title,
                window: true,
                hosted: false,
                wm_class: String::new(),
            })
        })
        .collect()
}

/// A window of an app that is in the list is that app: it goes by the app's
/// names too ("terminal" finds the window of Foot), and what the host matched
/// for the app it matched for the window.
fn link_windows(cands: &mut [Cand]) {
    let apps: Vec<(Vec<String>, String, bool)> = cands
        .iter()
        .filter(|c| !c.window)
        .map(|c| (c.names.clone(), c.extra.clone(), c.hosted))
        .collect();
    for w in cands.iter_mut().filter(|c| c.window) {
        let own = squash(&w.names[0]);
        let linked = apps
            .iter()
            .find(|(names, _, _)| names.iter().any(|n| squash(n) == own));
        if let Some((names, extra, hosted)) = linked {
            // As written, so a word of the app's name is still a word.
            w.names.extend(names.iter().cloned());
            w.extra = format!("{} {extra}", w.extra);
            w.hosted |= hosted;
        }
    }
}

/// Where the apps come from, and the rest of what one call needs.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// Linux: the folders of `.desktop` files. `None`: ask the host (Windows).
    pub app_dirs: Option<Vec<PathBuf>>,
    /// Windows: the exact open's apps come from the host's Start menu reader (`start_apps`,
    /// [`StartRow`]); `find` and `launch` still ask the host's own search as before.
    pub start_menu: bool,
    pub private: bool,
    /// The state folder (the use counter); none: no counter.
    pub state: Option<PathBuf>,
}

impl Ctx {
    /// This platform's own sources.
    pub fn system(private: bool, state: Option<PathBuf>) -> Self {
        Self {
            app_dirs: (!cfg!(windows)).then(friday_actions::adapters::apps::app_dirs),
            start_menu: cfg!(windows),
            private,
            state,
        }
    }
}

impl Ctx {
    /// For a terminal command: private mode as the rest of FRIDAY keeps it, and
    /// failing closed. See [`private_now`].
    pub fn for_cli(state: Option<PathBuf>, config: &Path) -> Self {
        let state_file = state_file_for(std::env::var_os("FRIDAY_STATE_FILE"), state.clone())
            .unwrap_or_else(crate::shell_state::ShellState::default_path);
        Self::system(private_now(false, Some(&state_file), config), state)
    }
}

/// Whether private mode is on, failing closed: `runner_private` (the daemon's
/// own flag), `FRIDAY_PRIVATE`, `friday.env` in `config`, or `state_file`
/// (none: not read). Everything that decides whether a window title may be
/// shown asks this. See [`private_in`].
pub fn private_now(runner_private: bool, state_file: Option<&Path>, config: &Path) -> bool {
    let env_private =
        std::env::var("FRIDAY_PRIVATE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    runner_private
        || env_private
        || env_file_says_private(&config.join("friday.env"))
        || state_file.is_some_and(state_file_says_private)
}

/// Private mode as a boundary must see it while the daemon runs (K10): `FRIDAY_PRIVATE`
/// or `friday.env` in `config`, read now, not as it was at start. `friday private on`
/// writes that marker first and only then sets up, so a request, a web tool or a
/// screen observation that starts after it sees private mode while the daemon is
/// still the one that started without it. Fails closed, as [`private_now`] does.
///
/// Cost: open, one `fstat` and close of `friday.env` per call; the file is read again only when its
/// stamp (modified time, size, inode) changed since the last call. No timer, no watch,
/// no read per token: the callers ask once per request, at the boundary.
pub fn private_live_in(config: &Path) -> bool {
    std::env::var("FRIDAY_PRIVATE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        || env_file_private_cached(&config.join("friday.env"))
}

/// [`private_live_in`] for FRIDAY's own config folder.
pub fn private_live() -> bool {
    private_live_in(&crate::features::config_dir())
}

fn env_file_private_cached(env_file: &Path) -> bool {
    // The one reader of `friday.env` (friday_intelligence::live_env): private mode and the switches
    // share its cache and its parser; a file that cannot be read is private.
    friday_intelligence::live_env::private_in_file(env_file)
}

/// The daemon's state file: the one `FRIDAY_STATE_FILE` names, else
/// `state.json` in the state folder; `None` when neither is known (the
/// caller uses the default path, never a file in the working directory).
pub(crate) fn state_file_for(
    named: Option<std::ffi::OsString>,
    dir: Option<PathBuf>,
) -> Option<PathBuf> {
    named
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dir.map(|d| d.join("state.json")))
}

/// Whether `friday.env` or the daemon's state file says private mode is on.
/// Fails closed: a file that exists but cannot be read or parsed counts as
/// private (only "not found" means not private), since showing a window title
/// is the worse mistake. `friday.env` lines may be `FRIDAY_PRIVATE=1`,
/// `export FRIDAY_PRIVATE=true`, quoted (`"1"`, `'true'`) and end in a comment.
pub fn private_in(state_file: &Path, env_file: &Path) -> bool {
    env_file_says_private(env_file) || state_file_says_private(state_file)
}

/// [`private_now`] as things stand on this computer: the daemon's own state
/// file and FRIDAY's config folder. For code with no flag of its own.
pub fn private_here() -> bool {
    let state = crate::desktop_tool::audit_dir();
    let state_file = state_file_for(std::env::var_os("FRIDAY_STATE_FILE"), state);
    private_now(false, state_file.as_deref(), &crate::features::config_dir())
}

fn env_file_says_private(env_file: &Path) -> bool {
    match std::fs::read_to_string(env_file) {
        Ok(text) => friday_intelligence::live_env::answers_of(&text).private,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

pub(crate) fn state_file_says_private(state_file: &Path) -> bool {
    match std::fs::read_to_string(state_file) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(v) => match v.get("private") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => true,
            },
            Err(_) => true,
        },
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// Why `launch_app` or `find_app` must not hand this app to the model while
/// `find-launch` is on, or `None` when it may: the old verbs are no way round
/// the safe list. The name is trimmed, a trailing `.desktop` dropped and case
/// ignored. It is refused when its text is not [`is_safe`], when it is a bare
/// program that is a package manager, shell or wrapper ([`bare_name_is_safe`]),
/// or when ANY desktop entry (hidden ones included, which are never rows) has
/// that id or name and a command or text that is not safe.
pub fn app_refusal(ctx: &Ctx, app: &str) -> Option<String> {
    app_refusal_in(&all_entries(ctx), app)
}

/// Every desktop entry the refusal check must know, hidden ones included.
fn all_entries(ctx: &Ctx) -> Vec<friday_actions::adapters::apps::Entry> {
    friday_actions::adapters::apps::entries_with_hidden(ctx.app_dirs.as_deref().unwrap_or(&[]))
}

/// [`app_refusal`] over entries read once (so a list of names reads the
/// folders once, not once per name).
fn app_refusal_in(all: &[friday_actions::adapters::apps::Entry], app: &str) -> Option<String> {
    let said = || {
        Some(format!(
            "Not opened: {} is not something FRIDAY opens for you. To open an app, call find, then launch the key of the row you want.",
            clean(app, 40)
        ))
    };
    let trimmed = app.trim();
    let name = match trimmed.len().checked_sub(8) {
        Some(cut)
            if trimmed.is_char_boundary(cut) && trimmed[cut..].eq_ignore_ascii_case(".desktop") =>
        {
            &trimmed[..cut]
        }
        _ => trimmed,
    };
    if !is_safe(name) || !bare_name_is_safe(name) {
        return said();
    }
    let wanted = name.to_lowercase();
    let blocked = all.iter().any(|e| {
        (e.id.to_lowercase() == wanted || e.name.to_lowercase() == wanted)
            && !(is_safe(&format!("{} {} {} {}", e.name, e.id, e.generic, e.keywords))
                && exec_is_safe(&e.exec))
    });
    if blocked {
        return said();
    }
    None
}

/// `find_app`'s answer without the apps [`app_refusal`] refuses.
pub fn filter_find_app(ctx: &Ctx, output: &str) -> String {
    filter_find_app_in(&all_entries(ctx), output)
}

fn filter_find_app_in(all: &[friday_actions::adapters::apps::Entry], output: &str) -> String {
    let Ok(mut v) = serde_json::from_str::<Value>(output) else {
        return output.to_string();
    };
    if let Some(apps) = v["apps"].as_array_mut() {
        apps.retain(|a| {
            let name = a.as_str().or_else(|| a["id"].as_str()).unwrap_or("");
            let shown = a["name"].as_str().unwrap_or(name);
            app_refusal_in(all, name).is_none() && app_refusal_in(all, shown).is_none()
        });
    }
    v.to_string()
}

async fn call(adapter: &dyn ActionAdapter, verb: &str, params: Value) -> Result<Value, String> {
    let res = adapter
        .execute(ActionRequest::new("desktop", verb, params))
        .await;
    if res.success {
        Ok(res.output)
    } else {
        Err(clean(&res.error.unwrap_or_else(|| "failed".into()), 200))
    }
}

/// Windows can't be listed on every machine (no compositor): that is no
/// windows, not a failed search.
async fn open_windows(adapter: &dyn ActionAdapter, private: bool) -> Vec<Cand> {
    call(adapter, "windows", json!({"ids": true}))
        .await
        .map(|list| windows_from_list(&list, private))
        .unwrap_or_default()
}

async fn apps(adapter: &dyn ActionAdapter, ctx: &Ctx, query: &str) -> Vec<Cand> {
    match &ctx.app_dirs {
        Some(dirs) => {
            let dirs = dirs.clone();
            tokio::task::spawn_blocking(move || apps_cached(&dirs).to_vec())
                .await
                .unwrap_or_default()
        }
        None => call(adapter, "find_app", json!({ "query": query }))
            .await
            .map(|found| apps_from_host(&found))
            .unwrap_or_default(),
    }
}

/// `find`: the best rows for what was typed.
pub async fn find(adapter: &dyn ActionAdapter, ctx: &Ctx, query: &str) -> Result<Vec<Row>, String> {
    if query_words(query).is_empty() {
        return Err("say what to look for in a few words (an app name, or what it does)".into());
    }
    let mut cands = open_windows(adapter, ctx.private).await;
    cands.extend(apps(adapter, ctx, query).await);
    link_windows(&mut cands);
    let usage = ctx.state.as_deref().map(Usage::load).unwrap_or_default();
    Ok(rank(cands, query, &usage))
}

/// What `find` says to the model: the rows, or why there are none.
pub fn render_find(rows: &[Row], query: &str) -> String {
    if rows.is_empty() {
        return json!({
            "rows": [],
            "note": format!("nothing matches \"{}\"; try one or two other words, or say you couldn't find it", clean(query, 60))
        })
        .to_string();
    }
    json!({ "rows": rows }).to_string()
}

/// `launch`: runs the one row `key` names. `Ok` is what happened; `Err` is a
/// sentence for the model (or the person). `background` is for an app only (the
/// window waits in the job workspace).
pub async fn launch(
    adapter: &dyn ActionAdapter,
    ctx: &Ctx,
    key: &str,
    background: bool,
    now: i64,
) -> Result<String, String> {
    launch_with(adapter, ctx, key, background, now, |_, _| ()).await
}

/// [`launch`], telling `before` the app's desktop id and `StartupWMClass` (the entry as it was
/// read again just now) right before the call that starts it is made, for an app only.
pub async fn launch_with(
    adapter: &dyn ActionAdapter,
    ctx: &Ctx,
    key: &str,
    background: bool,
    now: i64,
    before: impl FnOnce(&str, &str),
) -> Result<String, String> {
    let Some(parsed) = parse_key(key) else {
        return Err(miss(key));
    };
    match parsed {
        Key::Win(id) => {
            let here = open_windows(adapter, ctx.private).await;
            if !here.iter().any(|c| c.row.key == format!("win:{id}")) {
                return Err(miss(key));
            }
            call(adapter, "focus_window", json!({ "id": id })).await?;
            Ok("ok".into())
        }
        Key::App(id) => {
            // The entry's `StartupWMClass` when the entry is known (None: it is not).
            let wm_class = match &ctx.app_dirs {
                // Read again now, not from the list: an entry edited, hidden or removed (or
                // whose `TryExec` program went) since the list was read must not start.
                Some(dirs) => {
                    let (dirs, id) = (dirs.clone(), id.clone());
                    tokio::task::spawn_blocking(move || fresh_app(&dirs, &id).map(|c| c.wm_class))
                        .await
                        .ok()
                        .flatten()
                }
                // The host's own search must still hold this exact name.
                None => apps(adapter, ctx, &id)
                    .await
                    .iter()
                    .any(|c| c.row.label.eq_ignore_ascii_case(&id))
                    .then(String::new),
            };
            let Some(wm_class) = wm_class else {
                return Err(miss(key));
            };
            // Strict: a desktop id that will not start is reported, never run
            // as a program of that name.
            let mut params = json!({ "app": id, "strict": true });
            if background {
                params["background"] = json!(true);
            }
            before(&id, &wm_class);
            call(adapter, "launch_app", params).await?;
            if let (false, Some(dir)) = (ctx.private, &ctx.state) {
                Usage::record(dir, &format!("app:{id}"), now);
            }
            Ok("ok".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many times each list of folders was stamped (a folder read), by its first folder.
    pub(super) static STAMPS: Mutex<std::collections::BTreeMap<PathBuf, usize>> =
        Mutex::new(std::collections::BTreeMap::new());

    use async_trait::async_trait;
    use friday_actions::ActionResult;
    use std::sync::Mutex;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("friday-find-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(name: &str, generic: &str, exec: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nGenericName={generic}\nExec={exec}\n"
        )
    }

    /// A menu of made-up entries, several named alike.
    fn menu() -> PathBuf {
        let dir = temp("menu");
        for (file, name, generic, exec) in [
            (
                "brave-browser.desktop",
                "Brave Web Browser",
                "Web Browser",
                "brave %U",
            ),
            (
                "brave-beta.desktop",
                "Brave Beta",
                "Web Browser",
                "brave-beta %U",
            ),
            ("firefox.desktop", "Firefox", "Web Browser", "firefox %u"),
            ("foot.desktop", "Foot", "Terminal", "foot"),
            (
                "org.example.Writer.desktop",
                "Example Writer",
                "Word Processor",
                "writer",
            ),
            (
                "shutdown.desktop",
                "Shut Down",
                "Power",
                "systemctl poweroff",
            ),
            (
                "uninstall-brave.desktop",
                "Remove Brave",
                "Uninstaller",
                "brave --uninstall",
            ),
            ("lock.desktop", "Lock Screen", "Screen Locker", "hyprlock"),
            (
                "pkg.desktop",
                "Package Updater",
                "Updates",
                "pkexec pacman -Syu",
            ),
            (
                "logout.desktop",
                "Log Out",
                "Session",
                "loginctl terminate-user me",
            ),
        ] {
            std::fs::write(dir.join(file), entry(name, generic, exec)).unwrap();
        }
        std::fs::write(
            dir.join("hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden Brave\nNoDisplay=true\nExec=x\n",
        )
        .unwrap();
        dir
    }

    fn keys(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.key.as_str()).collect()
    }

    fn ranked(dir: &Path, query: &str) -> Vec<Row> {
        rank(
            apps_from_dirs(&[dir.to_path_buf()]),
            query,
            &Usage::default(),
        )
    }

    #[test]
    fn however_the_name_is_spelled_the_row_is_found() {
        let dir = menu();
        for q in [
            "brave browser",
            "Brave Browser",
            "brave-browser",
            "brave_browser",
            "BRAVE   browser",
            "open the brave browser",
            "bravebrowser",
        ] {
            let rows = ranked(&dir, q);
            assert_eq!(rows[0].key, "app:brave-browser", "{q}: {rows:?}");
        }
        assert_eq!(
            keys(&ranked(&dir, "brave")),
            ["app:brave-beta", "app:brave-browser"]
        );
        // By what it does, and by letters in order.
        assert_eq!(keys(&ranked(&dir, "terminal")), ["app:foot"]);
        assert_eq!(keys(&ranked(&dir, "ffox")), ["app:firefox"]);
        assert_eq!(
            keys(&ranked(&dir, "word processor")),
            ["app:org.example.Writer"]
        );
        assert!(ranked(&dir, "spreadsheet").is_empty());
        assert!(ranked(&dir, "the open app").is_empty());
    }

    #[test]
    fn the_label_counts_more_than_the_id() {
        // Brave Beta's id is brave-browser-beta: it matches "brave browser" by
        // its id alone, so Brave Web Browser (by its label) comes first.
        let dir = temp("label");
        std::fs::write(
            dir.join("brave-browser-beta.desktop"),
            entry("Brave Beta", "Web Browser", "brave-beta"),
        )
        .unwrap();
        std::fs::write(
            dir.join("brave-browser.desktop"),
            entry("Brave Web Browser", "Web Browser", "brave"),
        )
        .unwrap();
        let rows = ranked(&dir, "brave browser");
        assert_eq!(keys(&rows), ["app:brave-browser", "app:brave-browser-beta"]);
    }

    #[test]
    fn what_removes_shuts_down_locks_installs_or_runs_as_root_is_never_a_row() {
        let dir = menu();
        let all = apps_from_dirs(std::slice::from_ref(&dir));
        let rows = rank(all.clone(), "brave", &Usage::default());
        assert!(rows.iter().all(|r| !r.label.contains("Remove")), "{rows:?}");
        for q in [
            "shut down",
            "power",
            "lock screen",
            "log out",
            "uninstall",
            "package updater",
            "update",
            "session",
        ] {
            assert!(ranked(&dir, q).is_empty(), "{q} reached a row");
        }
        let have: Vec<&str> = all.iter().map(|c| c.row.key.as_str()).collect();
        assert_eq!(
            have.iter()
                .filter(|k| k.contains("shutdown")
                    || k.contains("lock")
                    || k.contains("logout")
                    || k.contains("pkg")
                    || k.contains("uninstall"))
                .count(),
            0,
            "{have:?}"
        );
        for ok in [
            "Brave Web Browser",
            "Clock",
            "Blocks",
            "Tuxedo Control Center",
        ] {
            assert!(is_safe(ok), "{ok}");
        }
        for bad in [
            "Uninstall Foo",
            "Shut Down",
            "Power-off",
            "sudo foo",
            "env X=1 pkexec foo",
            "/usr/bin/systemctl reboot",
            "Sign Out",
            "xkill",
            "Install Arch",
            "Locker",
        ] {
            assert!(!is_safe(bad), "{bad}");
        }
    }

    #[test]
    fn a_window_comes_before_its_app_and_use_orders_the_rest() {
        let dir = menu();
        let windows = windows_from_list(
            &json!([
                {"app": "brave-browser", "title": "Inbox", "workspace": "2", "id": "0xaa1"},
                {"app": "foot", "title": "zsh", "workspace": "1", "id": "0xbb2"}
            ]),
            false,
        );
        let mut all = apps_from_dirs(std::slice::from_ref(&dir));
        all.extend(windows);
        let rows = rank(all.clone(), "brave browser", &Usage::default());
        assert_eq!(rows[0].key, "win:0xaa1");
        assert_eq!(rows[0].label, "brave-browser: Inbox");
        assert_eq!(rows[0].kind, "window");
        assert_eq!(rows[1].key, "app:brave-browser");
        // A closer match beats a window: "firefox" has no window.
        assert_eq!(
            rank(all.clone(), "firefox", &Usage::default())[0].key,
            "app:firefox"
        );
        // Two apps match "browser" by their generic name only: alphabetical,
        // until one is used more.
        let state = temp("use");
        let plain = rank(
            apps_from_dirs(std::slice::from_ref(&dir)),
            "browser",
            &Usage::default(),
        );
        assert_eq!(
            keys(&plain),
            ["app:brave-browser", "app:brave-beta", "app:firefox"]
        );
        Usage::record(&state, "app:firefox", 100);
        Usage::record(&state, "app:firefox", 200);
        Usage::record(&state, "app:brave-browser", 300);
        let used = rank(apps_from_dirs(&[dir]), "browser", &Usage::load(&state));
        assert_eq!(
            keys(&used),
            ["app:brave-browser", "app:firefox", "app:brave-beta"]
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(state.join("find-launch.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn no_more_than_ten_rows_and_the_same_order_every_time() {
        let dir = temp("many");
        for i in 0..40 {
            std::fs::write(
                dir.join(format!("editor{i:02}.desktop")),
                entry(&format!("Editor {i:02}"), "Text Editor", "ed"),
            )
            .unwrap();
        }
        let a = ranked(&dir, "editor");
        let b = ranked(&dir, "editor");
        assert_eq!(a.len(), MAX_ROWS);
        assert_eq!(a, b);
        assert_eq!(a[0].key, "app:editor00");
    }

    #[test]
    fn a_key_is_app_or_win_and_nothing_else() {
        assert_eq!(
            parse_key("app:brave-browser"),
            Some(Key::App("brave-browser".into()))
        );
        assert_eq!(parse_key(" win:0xaa1 "), Some(Key::Win("0xaa1".into())));
        assert_eq!(
            parse_key("app:Brave Beta"),
            Some(Key::App("Brave Beta".into()))
        );
        for bad in [
            "",
            "brave",
            "app:",
            "app: x",
            "cmd:rm -rf",
            "app:a\nb",
            "page:Keys",
            &format!("app:{}", "x".repeat(121)),
        ] {
            assert_eq!(parse_key(bad), None, "{bad:?}");
        }
        let sentence = miss("brave");
        assert_eq!(
            sentence,
            "Nothing ran: no row has the key brave. Launch a key exactly as find returned it, or find again."
        );
        assert!(!miss("a\nb\u{1b}[31m").contains('\u{1b}'));
    }

    #[test]
    fn in_private_mode_a_window_is_its_app_and_its_title_is_not_even_searched() {
        let list = json!([{"app": "firefox", "title": "My Bank - Statement", "workspace": "1", "id": "0xaa1"}]);
        let open = rank(windows_from_list(&list, false), "bank", &Usage::default());
        assert_eq!(open[0].label, "firefox: My Bank - Statement");
        let private = windows_from_list(&list, true);
        assert!(rank(private.clone(), "bank", &Usage::default()).is_empty());
        let rows = rank(private, "firefox", &Usage::default());
        assert_eq!(rows[0].label, "firefox");
        assert!(!serde_json::to_string(&rows).unwrap().contains("Bank"));
    }

    #[test]
    fn a_title_is_cut_and_a_secret_in_it_is_masked() {
        let long = "x".repeat(200);
        let rows = rank(
            windows_from_list(
                &json!([{"app": "kitty", "title": format!("login password=hunter2 {long}"), "workspace": "1", "id": "0x1"}]),
                false,
            ),
            "kitty",
            &Usage::default(),
        );
        assert!(rows[0].label.chars().count() <= "kitty: ".len() + 60);
        assert!(!rows[0].label.contains("hunter2"), "{}", rows[0].label);
    }

    /// A stand-in for the desktop adapter: lists, records what it was asked.
    struct Desk {
        calls: Mutex<Vec<(String, Value)>>,
        windows: Value,
        host_apps: Value,
    }

    impl Desk {
        fn new(windows: Value) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                windows,
                host_apps: json!({"apps": ["Brave", "Brave Beta", "Uninstall Brave"]}),
            }
        }
        fn calls(&self) -> Vec<(String, Value)> {
            self.calls.lock().unwrap().clone()
        }
        fn started(&self) -> Vec<(String, Value)> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(v, _)| v == "launch_app" || v == "focus_window")
                .cloned()
                .collect()
        }
    }

    #[async_trait]
    impl ActionAdapter for Desk {
        fn tool(&self) -> &str {
            "desktop"
        }
        fn actions(&self) -> Vec<&str> {
            vec![]
        }
        async fn execute(&self, req: ActionRequest) -> ActionResult {
            self.calls
                .lock()
                .unwrap()
                .push((req.action.clone(), req.parameters.clone()));
            match req.action.as_str() {
                "windows" => ActionResult::success(self.windows.clone()),
                "find_app" => ActionResult::success(self.host_apps.clone()),
                _ => ActionResult::success(json!({"ok": true})),
            }
        }
    }

    fn linux(dir: &Path, state: Option<PathBuf>, private: bool) -> Ctx {
        Ctx {
            app_dirs: Some(vec![dir.to_path_buf()]),
            start_menu: false,
            private,
            state,
        }
    }

    #[tokio::test]
    async fn launch_runs_exactly_the_row_the_key_names_and_nothing_else() {
        let dir = menu();
        let state = temp("state");
        let desk =
            Desk::new(json!([{"app": "foot", "title": "zsh", "workspace": "1", "id": "0xbb2"}]));
        let ctx = linux(&dir, Some(state.clone()), false);

        let rows = find(&desk, &ctx, "brave browser").await.unwrap();
        assert_eq!(rows[0].key, "app:brave-browser");
        assert_eq!(
            launch(&desk, &ctx, &rows[0].key, false, 10).await,
            Ok("ok".into())
        );
        assert_eq!(
            desk.started(),
            [(
                "launch_app".to_string(),
                json!({"app": "brave-browser", "strict": true})
            )]
        );
        assert_eq!(Usage::load(&state).get("app:brave-browser"), (1, 10));

        let win = find(&desk, &ctx, "terminal").await.unwrap();
        assert_eq!(win[0].key, "win:0xbb2");
        launch(&desk, &ctx, &win[0].key, false, 11).await.unwrap();
        assert_eq!(
            desk.started().last().unwrap(),
            &("focus_window".to_string(), json!({"id": "0xbb2"}))
        );

        // A background launch asks for the job workspace.
        launch(&desk, &ctx, "app:foot", true, 12).await.unwrap();
        assert_eq!(
            desk.started().last().unwrap(),
            &(
                "launch_app".to_string(),
                json!({"app": "foot", "strict": true, "background": true})
            )
        );

        // Everything else is a miss that ran nothing: a program name, a made-up
        // key, a window that is gone, and every excluded entry.
        let ran = desk.started().len();
        for bad in [
            "brave",
            "app:brave",
            "app:Brave Web Browser",
            "win:0xdead",
            "app:shutdown",
            "app:uninstall-brave",
            "app:lock",
            "app:pkg",
            "app:logout",
            "app:hidden",
            "app:../../bin/sh",
            "cmd:ls",
        ] {
            let said = launch(&desk, &ctx, bad, false, 13).await.unwrap_err();
            assert!(
                said.starts_with("Nothing ran: no row has the key"),
                "{bad}: {said}"
            );
        }
        assert_eq!(desk.started().len(), ran);
    }

    #[tokio::test]
    async fn private_mode_hides_titles_and_writes_no_counter() {
        let dir = menu();
        let state = temp("priv");
        let desk = Desk::new(
            json!([{"app": "firefox", "title": "My Bank", "workspace": "1", "id": "0xaa1"}]),
        );
        let ctx = linux(&dir, Some(state.clone()), true);
        let rows = find(&desk, &ctx, "firefox").await.unwrap();
        assert_eq!(rows[0].label, "firefox");
        assert!(!serde_json::to_string(&rows).unwrap().contains("Bank"));
        launch(&desk, &ctx, "app:firefox", false, 5).await.unwrap();
        assert!(!state.join("find-launch.json").exists());
    }

    #[tokio::test]
    async fn a_query_with_nothing_to_look_for_is_told_so() {
        let desk = Desk::new(json!([]));
        let ctx = linux(&menu(), None, false);
        assert!(find(&desk, &ctx, "  ").await.is_err());
        // Filler stays when nothing else is asked: an app called "Open" is found.
        assert!(find(&desk, &ctx, "open the app").await.unwrap().is_empty());
        let none = find(&desk, &ctx, "spreadsheet").await.unwrap();
        assert!(render_find(&none, "spreadsheet").contains("nothing matches"));
    }

    #[tokio::test]
    async fn on_windows_the_hosts_app_search_is_the_source_and_unsafe_names_are_dropped() {
        let desk =
            Desk::new(json!([{"app": "brave", "title": "Docs", "state": "Normal", "id": "win-1"}]));
        let ctx = Ctx {
            app_dirs: None,
            start_menu: false,
            private: false,
            state: None,
        };
        let rows = find(&desk, &ctx, "brave browser").await.unwrap();
        // The open window first; then the host's apps (it matched them itself,
        // so "Brave Beta" stays although "browser" is not in its name).
        assert_eq!(keys(&rows), ["win:win-1", "app:Brave", "app:Brave Beta"]);
        assert!(rows.iter().all(|r| !r.label.contains("Uninstall")));
        assert_eq!(
            launch(&desk, &ctx, "app:Brave Beta", false, 1).await,
            Ok("ok".into())
        );
        assert_eq!(
            desk.started()[0],
            (
                "launch_app".to_string(),
                json!({"app": "Brave Beta", "strict": true})
            )
        );
        // The host is asked for exactly the name in the key (not the words of
        // some sentence), and only an exact name it returns is launched.
        let calls = desk.calls();
        let asked = calls.iter().rposition(|(v, _)| v == "launch_app").unwrap();
        assert_eq!(
            calls[asked - 1],
            ("find_app".to_string(), json!({"query": "Brave Beta"}))
        );
        assert!(launch(&desk, &ctx, "app:Uninstall Brave", false, 1)
            .await
            .is_err());
        assert!(launch(&desk, &ctx, "app:notepad", false, 1).await.is_err());
        assert_eq!(desk.started().len(), 1);
    }

    #[test]
    fn hostile_keys_are_not_keys() {
        for bad in [
            "app:a\"b",
            "app:a'; rm -rf /",
            "app:a/b",
            "app:..",
            "app:a..b",
            "app:../x",
            "app:a\\b",
            "app:-h",
            "app:a:b",
            "app: lead",
            "app:a\nb",
            "app:a\u{7}b",
            "app:$(x)",
            "app:a;b",
            "app:`x`",
            "win:0xZZ",
            "win:0x",
            "win:0x1\" })",
            "win:1",
            "win:win-",
            "win:win-1a",
            "win:../0x1",
            "win:0x1 0x2",
            "win:\n0x1",
            "win:w1",
            "win:0XAA1",
        ] {
            assert_eq!(parse_key(bad), None, "{bad:?}");
        }
        for good in [
            "app:brave-browser",
            "app:org.example.Writer",
            "app:Brave Beta",
            "app:Notepad++",
            "win:0xaa1",
            "win:win-12",
        ] {
            assert!(parse_key(good).is_some(), "{good:?}");
        }
        // The launcher would refuse these names, so they are no keys (and no
        // rows) yet: parentheses, `&`, an apostrophe, non-ASCII letters.
        for not_yet in ["app:Paint (Classic)", "app:A & B", "app:Co's", "app:Café"] {
            assert_eq!(parse_key(not_yet), None, "{not_yet:?}");
        }
    }

    #[test]
    fn a_harmless_name_with_a_dangerous_command_is_not_a_row() {
        let dir = temp("exec");
        let cases = [
            ("a1", "Tidy Tool", "sh -c 'rm -rf ~'"),
            ("a2", "Disk Helper", "dd if=/dev/zero of=/dev/sda"),
            ("a3", "Disk Maker", "mkfs.ext4 /dev/sda1"),
            ("a4", "Quick Job", "systemd-run --user foo"),
            ("a5", "Screen Guard", "hyprlock"),
            ("a6", "Screen Saver", "swaylock -f"),
            ("a7", "Updater", "pacman -Syu"),
            ("a8", "Helper", "env X=1 bash -c 'x'"),
            ("a9", "Evaluator", "eval x"),
            ("a10", "Elevated", "run0 foo"),
            ("a11", "Elevated Two", "kdesu foo"),
            ("a12", "Leave", "gnome-session-quit --logout"),
            ("a13", "Pip Thing", "pip install x"),
            ("a14", "Pkg Thing", "/usr/bin/yay -S x"),
            ("a15", "Deb Thing", "apt-get upgrade"),
            ("a16", "Lock Thing", "xscreensaver-command -lock"),
            ("a17", "Sudo-ish", "ｓｕｄｏ foo"),
            ("a18", "Zero Width", "s\u{200B}udo foo"),
            ("a19", "Wrapper", "/bin/zsh -lc 'foo'"),
        ];
        for (id, name, exec) in cases {
            std::fs::write(dir.join(format!("{id}.desktop")), entry(name, "Tool", exec)).unwrap();
        }
        // Dangerous in the name or keywords, benign command.
        std::fs::write(
            dir.join("b1.desktop"),
            "[Desktop Entry]\nType=Application\nName=Fine\nExec=fine\nKeywords=sudo;\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("b2.desktop"),
            "[Desktop Entry]\nType=Application\nName=ｓｕｄｏ Helper\nExec=fine\n",
        )
        .unwrap();
        // Harmless ones still pass, including a Snap app (its path holds "snap")
        // and a Flatpak run.
        for (id, name, exec) in [
            ("ok1", "Plain App", "plainapp %U"),
            (
                "ok2",
                "Snap App",
                "env BAMF_DESKTOP_FILE_HINT=/x.desktop /snap/bin/snapapp",
            ),
            (
                "ok3",
                "Flat App",
                "flatpak run --branch=stable org.example.Flat",
            ),
            ("ok4", "Env App", "env GDK_BACKEND=wayland envapp"),
        ] {
            std::fs::write(dir.join(format!("{id}.desktop")), entry(name, "Tool", exec)).unwrap();
        }
        let have: Vec<String> = apps_from_dirs(&[dir])
            .into_iter()
            .map(|c| c.row.key)
            .collect();
        assert_eq!(
            have,
            ["app:ok1", "app:ok2", "app:ok3", "app:ok4"],
            "only the harmless four may be rows"
        );
    }

    #[test]
    fn look_alike_and_hidden_characters_do_not_hide_a_blocked_word() {
        for bad in [
            "ｓｕｄｏ",
            "ＵＮＩＮＳＴＡＬＬ app",
            "s\u{200B}udo",
            "po\u{FEFF}weroff",
            "shut\u{200D}down",
            "shut\u{00AD}down",
            "log\u{2060} out",
            "sudo\u{0}x",
        ] {
            assert!(!is_safe(bad), "{bad:?}");
        }
        assert!(is_safe("Café Browser"));
        assert!(exec_is_safe("brave --new-window %U"));
        assert!(!exec_is_safe("sh -c 'foo'"));
        assert!(!exec_is_safe("env A=1 sh -ic foo"));
        assert!(
            exec_is_safe("sh /opt/app/run.sh"),
            "a shell running a script is not -c"
        );
    }

    #[test]
    fn an_entry_whose_tryexec_program_is_missing_is_not_a_row() {
        let dir = temp("tryexec");
        let with = |id: &str, try_exec: &str| {
            std::fs::write(
                dir.join(format!("{id}.desktop")),
                format!(
                    "[Desktop Entry]\nType=Application\nName={id}\nExec=x\nTryExec={try_exec}\n"
                ),
            )
            .unwrap();
        };
        // Absolute paths, one that exists (this test program) and one that does not.
        let here = std::env::current_exe().unwrap();
        let missing = temp("tryexec-none").join("no-such-program");
        with("gone", &missing.to_string_lossy());
        with("there", &here.to_string_lossy());
        with("none-named", "friday-no-such-program-xyz");
        // A bare name is looked up on PATH (Unix: `sh` is always there).
        #[cfg(unix)]
        with("there-name", "sh");
        let mut have: Vec<String> = apps_from_dirs(&[dir])
            .into_iter()
            .map(|c| c.row.key)
            .collect();
        have.sort();
        #[cfg(unix)]
        assert_eq!(have, ["app:there", "app:there-name"]);
        #[cfg(not(unix))]
        assert_eq!(have, ["app:there"]);
    }

    #[test]
    fn a_whole_label_beats_a_longer_one_that_contains_it() {
        let dir = temp("full");
        for (id, name, generic) in [
            ("audio-settings", "Audio Settings", "Settings"),
            ("settings", "Settings", "Settings"),
            ("another-terminal", "Another Terminal", "Terminal"),
            ("terminal", "Terminal", "Terminal"),
        ] {
            std::fs::write(dir.join(format!("{id}.desktop")), entry(name, generic, id)).unwrap();
        }
        assert_eq!(ranked(&dir, "settings")[0].key, "app:settings");
        assert_eq!(ranked(&dir, "Terminal")[0].key, "app:terminal");
        assert_eq!(ranked(&dir, "terminal").len(), 2);
    }

    /// A host stand-in that lists Start menu programs and counts its `start_apps` answers.
    struct StartHost {
        asked: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl ActionAdapter for StartHost {
        fn tool(&self) -> &str {
            "desktop"
        }
        fn actions(&self) -> Vec<&str> {
            vec![]
        }
        async fn execute(&self, req: ActionRequest) -> ActionResult {
            if req.action == "start_apps" {
                self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return ActionResult::success(json!({"apps": [
                    {"name": "Zebra", "key": "00aa00aa00aa00aa", "target": "C:\\a\\zebra.exe"},
                    {"name": "Zulu", "key": "00bb00bb00bb00bb", "target": "C:\\a\\zulu.exe"},
                    {"name": "Bad Key", "key": "not hex!", "target": "C:\\a\\b.exe"},
                    {"name": "Cafe\u{e9}", "key": "00cc00cc00cc00cc", "target": "C:\\a\\c.exe"},
                ]}));
            }
            ActionResult::success(json!({"ok": true}))
        }
    }

    /// I2: on Windows the host's list is read ONCE per ask, off the hot path, and only for words
    /// that parse as an open or switch ask; the sync question never reads or blocks.
    #[tokio::test]
    async fn a_start_menu_ask_is_settled_by_one_host_read_and_never_by_a_blocking_one() {
        let host = StartHost {
            asked: std::sync::atomic::AtomicUsize::new(0),
        };
        let asked = || host.asked.load(std::sync::atomic::Ordering::SeqCst);
        let ctx = Ctx {
            app_dirs: None,
            start_menu: true,
            private: false,
            state: None,
        };
        // Cold: nothing was settled for these words, so the answer is no and nothing is read.
        assert!(!known_in(&ctx, "open Zebra", false));
        assert!(!known_in(&ctx, "open Zebra", true));
        assert_eq!(asked(), 0, "the sync question never reads");
        // Words that are no open ask never reach the host.
        for no in ["what is the weather", "tell me a joke", "open Zebra? "] {
            assert!(!resolve_exact_open_in(&ctx, Some(&host), no, true, None).await);
        }
        assert_eq!(asked(), 0);
        // One ask: one read at its start; the same ask again (not fresh) and the sync question
        // answer from what was settled; the open step takes the list that was read FOR ITS REQUEST.
        assert!(resolve_exact_open_in(&ctx, Some(&host), "open Zebra", true, Some("r1")).await);
        assert_eq!(asked(), 1);
        assert!(resolve_exact_open_in(&ctx, Some(&host), "open Zebra", false, None).await);
        assert!(known_in(&ctx, "open Zebra", false));
        assert_eq!(asked(), 1, "the host is asked once per ask");
        // Another request with the same words never takes this request's list: it reads for itself.
        let _ = start_rows_for_ask(&host, Some("r2"), "open Zebra").await;
        assert_eq!(asked(), 2, "a list is kept for its own request only");
        let rows = start_rows_for_ask(&host, Some("r1"), "open Zebra").await;
        assert_eq!(
            asked(),
            2,
            "the open step uses the list read at the start of its request"
        );
        let _ = start_rows_for_ask(&host, Some("r1"), "open Zebra").await;
        assert_eq!(asked(), 3, "taken once: a later read asks again");
        // A switch to a program with a row counts too; a partial name, an unknown one, a name
        // with a bad key and a name the key cannot carry do not.
        assert!(resolve_exact_open_in(&ctx, Some(&host), "switch to Zulu", true, None).await);
        for no in [
            "open Zeb",
            "open Calculator",
            "open Bad Key",
            "open Cafe\u{e9}",
        ] {
            assert!(
                !resolve_exact_open_in(&ctx, Some(&host), no, true, None).await,
                "{no}"
            );
        }
        // No host (an old one answers an error, or there is none): no.
        assert!(!resolve_exact_open_in(&ctx, None, "open Zebra", true, None).await);
        // The rows are the host's: one name, one row; two bad ones are left out.
        assert_eq!(rows.len(), 2);
        let hit = exact_start(&rows, &["zebra".to_string()]).unwrap();
        assert_eq!(hit.key, "00aa00aa00aa00aa");
        assert!(exact_start(&rows, &["note".to_string()]).is_none());
    }

    /// A host that never answers (hung, or dead behind a pipe that accepts and says nothing): the wait is
    /// the named limit, then the ask is the model's, and nothing is kept as a list.
    struct HungHost;

    #[async_trait]
    impl ActionAdapter for HungHost {
        fn tool(&self) -> &str {
            "desktop"
        }
        fn actions(&self) -> Vec<&str> {
            vec![]
        }
        async fn execute(&self, _req: ActionRequest) -> ActionResult {
            std::future::pending().await
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_host_that_never_answers_costs_the_named_limit_and_then_the_model_decides() {
        let ctx = Ctx {
            app_dirs: None,
            start_menu: true,
            private: false,
            state: None,
        };
        let started = tokio::time::Instant::now();
        assert!(
            !resolve_exact_open_in(&ctx, Some(&HungHost), "open Zebra", true, Some("r9")).await
        );
        assert_eq!(started.elapsed(), START_LIST_LIMIT);
        assert!(START_LIST_LIMIT <= std::time::Duration::from_secs(1));
        // The open step of the same request then reads nothing more from the dead host.
        let before = tokio::time::Instant::now();
        let rows = start_rows_for_ask(&HungHost, Some("r9"), "open Zebra").await;
        assert!(rows.is_empty());
        assert_eq!(
            before.elapsed(),
            std::time::Duration::ZERO,
            "no second wait"
        );
    }

    #[test]
    fn a_windows_app_words_stay_words() {
        // The window of Brave goes by the app's name too, as words: "web" is a
        // word of "Brave Web Browser", an exact word match, not a part of a
        // squashed string.
        let dir = menu();
        let mut all = apps_from_dirs(std::slice::from_ref(&dir));
        all.extend(windows_from_list(
            &json!([{"app": "brave-browser", "title": "Inbox", "workspace": "2", "id": "0xaa1"}]),
            false,
        ));
        link_windows(&mut all);
        let window = all.iter().find(|c| c.window).unwrap();
        assert!(
            window.names.iter().any(|n| n == "Brave Web Browser"),
            "{:?}",
            window.names
        );
        assert_eq!(window.tier(&["web".to_string()]), Some((1, 1, 1)));
    }

    #[test]
    fn an_app_called_open_or_start_is_found_by_that_word() {
        let dir = temp("filler");
        std::fs::write(
            dir.join("open.desktop"),
            entry("Open", "Launcher", "openapp"),
        )
        .unwrap();
        std::fs::write(
            dir.join("start.desktop"),
            entry("Start", "Launcher", "startapp"),
        )
        .unwrap();
        assert_eq!(keys(&ranked(&dir, "open")), ["app:open"]);
        assert_eq!(keys(&ranked(&dir, "Start")), ["app:start"]);
        // With other words the filler is still dropped.
        std::fs::write(
            dir.join("open-office.desktop"),
            entry("Open Office", "Office", "oo"),
        )
        .unwrap();
        assert_eq!(
            keys(&ranked(&dir, "open the office app")),
            ["app:open-office"]
        );
    }

    #[test]
    fn the_weaker_text_matches_whole_words_by_prefix_not_parts_of_words() {
        let dir = temp("words");
        std::fs::write(
            dir.join("photos.desktop"),
            "[Desktop Entry]\nType=Application\nName=Photos\nExec=photos\nKeywords=thumbnail;images;\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("post.desktop"),
            "[Desktop Entry]\nType=Application\nName=Post Office\nExec=post\nKeywords=e-mail;mailbox;\n",
        )
        .unwrap();
        assert_eq!(keys(&ranked(&dir, "mail")), ["app:post"]);
        assert_eq!(keys(&ranked(&dir, "thumb")), ["app:photos"]);
    }

    #[test]
    fn the_counter_survives_a_stale_temp_file_and_leaves_none_behind() {
        let state = temp("tmpname");
        // Somebody else's (or a crashed run's) file at the old fixed name.
        std::fs::create_dir(state.join("find-launch.json.tmp")).unwrap();
        Usage::record(&state, "app:foot", 5);
        assert_eq!(Usage::load(&state).get("app:foot"), (1, 5));
        let stray: Vec<_> = std::fs::read_dir(&state)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".tmp") && n != "find-launch.json.tmp")
            .collect();
        assert!(stray.is_empty(), "{stray:?}");
        // A corrupt counter starts over instead of failing.
        std::fs::write(state.join("find-launch.json"), "{not json").unwrap();
        Usage::record(&state, "app:foot", 6);
        assert_eq!(Usage::load(&state).get("app:foot"), (1, 6));
    }

    #[test]
    fn what_is_echoed_has_no_control_characters_and_no_secret() {
        let said = miss("app:x\u{1b}[31m password=hunter2 \n done");
        assert!(!said.contains('\u{1b}') && !said.contains('\n'));
        assert!(!said.contains("hunter2"), "{said}");
        assert!(said.starts_with("Nothing ran: no row has the key"));
        let none = render_find(&[], "x\u{7}y password=hunter2");
        assert!(
            !none.contains("hunter2") && !none.contains('\u{7}'),
            "{none}"
        );
        let rows = windows_from_list(
            &json!([{"app": "ki\u{1b}tty", "title": "a\u{7}b\nc", "workspace": "1", "id": "0x1"}]),
            false,
        );
        let label = &rank(rows, "kitty", &Usage::default())[0].label;
        // A control character is a space, not nothing (so `Bearer<tab>secret` is still masked).
        assert_eq!(label, "ki tty: a b c");
    }

    #[test]
    fn the_old_verbs_are_no_way_round_the_safe_list() {
        let dir = temp("refuse");
        std::fs::write(
            dir.join("tidy.desktop"),
            entry("Tidy Tool", "Tool", "sh -c 'rm -rf ~'"),
        )
        .unwrap();
        std::fs::write(dir.join("fine.desktop"), entry("Fine", "Tool", "fine")).unwrap();
        let ctx = linux(&dir, None, false);
        for bad in [
            "pkexec",
            "poweroff",
            "sudo",
            "systemd-run",
            "tidy",
            "Tidy Tool",
            "shutdown",
        ] {
            let said = app_refusal(&ctx, bad).unwrap_or_default();
            assert!(said.contains("call find, then launch"), "{bad}: {said:?}");
        }
        assert_eq!(app_refusal(&ctx, "fine"), None);
        assert_eq!(
            app_refusal(&ctx, "btop"),
            None,
            "a plain program name is not blocked"
        );
        let out = json!({"apps": [{"id": "tidy", "name": "Tidy Tool"}, {"id": "fine", "name": "Fine"}, {"id": "pkexec", "name": "Pkexec"}]});
        let kept: Value = serde_json::from_str(&filter_find_app(&ctx, &out.to_string())).unwrap();
        assert_eq!(kept, json!({"apps": [{"id": "fine", "name": "Fine"}]}));
        let win = json!({"apps": ["Brave", "Uninstall Brave"]});
        let kept: Value = serde_json::from_str(&filter_find_app(&ctx, &win.to_string())).unwrap();
        assert_eq!(kept, json!({"apps": ["Brave"]}));
    }

    #[test]
    fn a_terminal_reads_private_mode_from_friday_env_and_state() {
        let (state, config) = (temp("pstate"), temp("pconfig"));
        assert!(!Ctx::for_cli(Some(state.clone()), &config).private);
        std::fs::write(config.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        assert!(Ctx::for_cli(Some(state.clone()), &config).private);
        std::fs::write(config.join("friday.env"), "OTHER=1\n").unwrap();
        assert!(!Ctx::for_cli(Some(state.clone()), &config).private);
        std::fs::write(state.join("state.json"), r#"{"private": true}"#).unwrap();
        assert!(Ctx::for_cli(Some(state), &config).private);
    }

    #[test]
    fn the_old_verbs_see_through_spelling_and_hidden_entries() {
        let dir = temp("refuse2");
        std::fs::write(
            dir.join("tidy.desktop"),
            entry("Tidy Tool", "Tool", "sh -c 'rm -rf ~'"),
        )
        .unwrap();
        // Not in the menu (NoDisplay), but `gtk-launch hidden-tidy` would start it.
        std::fs::write(
            dir.join("hidden-tidy.desktop"),
            "[Desktop Entry]\nType=Application\nName=Quiet Helper\nNoDisplay=true\nExec=sh -c 'x'\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("uber.desktop"),
            entry("ÜBER Tool", "Tool", "pacman -Syu"),
        )
        .unwrap();
        std::fs::write(dir.join("fine.desktop"), entry("Fine", "Tool", "fine")).unwrap();
        let ctx = linux(&dir, None, false);
        for bad in [
            " tidy ",
            "tidy.desktop",
            "TIDY.DESKTOP",
            "\ttidy.Desktop\n",
            "Tidy Tool.desktop",
            "hidden-tidy",
            "hidden-tidy.desktop",
            "quiet helper",
            "über tool",
            "yay",
            "pacman",
            "paru",
            "apt",
            "dnf",
            "sh",
            "bash",
            "zsh",
            "env",
            "nohup",
            "/usr/bin/sh",
            "Xargs",
        ] {
            assert!(app_refusal(&ctx, bad).is_some(), "{bad:?} was let through");
        }
        for ok in ["fine", " Fine ", "fine.desktop", "btop", "firefox"] {
            assert_eq!(app_refusal(&ctx, ok), None, "{ok:?}");
        }
        // A hidden entry is never a row.
        let rows: Vec<String> = apps_from_dirs(&[dir])
            .into_iter()
            .map(|c| c.row.key)
            .collect();
        assert_eq!(rows, ["app:fine"]);
    }

    #[test]
    fn wrappers_terminals_and_quoting_do_not_hide_a_dangerous_command() {
        for bad in [
            r#"s"u"do foo"#,
            r#""/bin/sh" "-c" x"#,
            "sh -c x",
            "sh -ce x",
            "bash -cx x",
            "zsh -lc x",
            "dash -ic x",
            "sh -c'x'",
            "bash --command x",
            "flatpak run --command=sh org.example.App",
            "flatpak run --command=bash org.example.App",
            "flatpak run --command=pacman org.example.App",
            "env -i pacman -Syu",
            "nice pacman -Syu",
            "nohup foo",
            "setsid foo",
            "xargs foo",
            "busybox ash",
            "busybox sh -c x",
            "kitty pacman -Syu",
            "xterm -e sudo foo",
            "konsole -e sh -c x",
            "gnome-terminal -- sh -c x",
            "foot sudo foo",
            "ash -c x",
            "mksh -c x",
            "tcsh -c x",
            "pwsh -c x",
            "powershell -Command x",
            "env A=1 B=2 /bin/bash -c x",
            "python3 -c print(1)",
            "python3.12 -c x",
            "python3 -Bc x",
            "perl -e x",
            "perl -pe x",
            "node -e x",
            "node --eval x",
            "ruby -e x",
            "lua -e x",
            "php -r x",
            "time pacman -S x",
            "timeout 5 yay",
            "python3 -Ec x",
            "python3 -W error -c x",
            "python3 -X dev -c x",
            "snap install firefox",
            "snap refresh",
            "snap",
            "cmd /c dir",
            "cmd.exe /c dir",
            r"C:\Windows\System32\CMD.EXE /c dir",
            "powershell.exe -Command x",
            "pwsh.exe -c x",
            "bash.exe -c x",
            "pip.exe install x",
            "wscript x.vbs",
            "cscript.exe x.vbs",
            "mshta x.hta",
            "rundll32 x,y",
            "regsvr32 x.dll",
            // Accepted over-blocking: a terminal with a `-class` flag running a shell.
            "xterm -class X -e zsh",
        ] {
            assert!(!exec_is_safe(bad), "{bad:?} was let through");
        }
        for ok in [
            "plainapp %U",
            "env BAMF_DESKTOP_FILE_HINT=/x.desktop /snap/bin/snapapp",
            "flatpak run org.example.App",
            "flatpak run --branch=stable org.example.App @@u %U @@",
            "python3 /usr/share/x/main.py",
            "python3 -u /usr/share/x/main.py --tray",
            "python3 /usr/bin/app.py -c /etc/app.conf",
            "node /opt/app/main.js -e prod",
            "python3 -sE app.py",
            "python3.12 -B /usr/share/y/main.py -e x",
            "/usr/bin/php8.2 /srv/x.php -r y",
            "snap run firefox",
            "node-red --port 1880",
            "phpstorm %F",
            "luajit /opt/app/main.lua -e x",
            "pypy3 /opt/app/main.py",
            "perl /usr/bin/app.pl",
            "node /opt/app/main.js --no-sandbox",
            "sh /opt/app/run.sh",
            "env GDK_BACKEND=wayland envapp",
            "/opt/Brave/brave --new-window %U",
            "gnome-terminal",
            "foot",
        ] {
            assert!(exec_is_safe(ok), "{ok:?} was blocked");
        }
    }

    #[test]
    fn more_hidden_characters_and_the_prefix_false_positives() {
        for bad in [
            "s\u{034F}udo",
            "s\u{061C}udo",
            "s\u{2066}udo",
            "s\u{206F}udo",
            "s\u{FE0F}udo",
            "s\u{E0101}udo",
            "po\u{FE00}weroff",
        ] {
            assert!(!is_safe(bad), "{bad:?}");
        }
        // Not blocked: `sudo` and `format` are exact words, not prefixes.
        for ok in [
            "Sudoku",
            "ksudoku",
            "Blockbench",
            "Text Formatter",
            "Formatted Notes",
            "Clock",
        ] {
            assert!(is_safe(ok), "{ok:?}");
        }
        // Still blocked: exact words, and the prefixes that stay prefixes.
        for bad in [
            "sudo",
            "SUDO",
            "format",
            "Format Disk",
            "sudoedit",
            "Installer",
            "Uninstaller",
            "Shutdown",
            "Rebooting",
            "Restart Now",
            "Logout",
            "Lockscreen",
            "Lockbox",
        ] {
            assert!(!is_safe(bad), "{bad:?}");
        }
    }

    /// The same table is in `PrivateModeTests.cs` and `iso/friday/test/checks/cli.sh`:
    /// a friday.env line reads the same in the daemon, the tray and `friday`.
    #[test]
    fn a_friday_env_line_reads_the_same_in_every_part_of_friday() {
        for (line, on) in [
            ("FRIDAY_PRIVATE=1", true),
            ("export FRIDAY_PRIVATE=true", true),
            ("FRIDAY_PRIVATE=\"1\"", true),
            ("FRIDAY_PRIVATE='true'", true),
            ("FRIDAY_PRIVATE=TRUE # on", true),
            ("  FRIDAY_PRIVATE = 1", true),
            ("FRIDAY_PRIVATE=tRuE", true),
            ("export  FRIDAY_PRIVATE=1", true),
            ("FRIDAY_PRIVATE=\"1", true),
            ("FRIDAY_PRIVATE=\"true\" # c", true),
            ("FRIDAY_PRIVATE=\"1  ", true),
            ("F R I D A Y_PRIVATE=1", false),
            ("export\tFRIDAY_PRIVATE=1", false),
            ("FRIDAY_PRIVATE=0", false),
            ("# FRIDAY_PRIVATE=1", false),
            ("FRIDAY_PRIVATE=1x", false),
            ("OTHER=1", false),
            ("FRIDAY_PRIVATE=", false),
        ] {
            assert_eq!(
                friday_intelligence::live_env::line_says_private(line),
                on,
                "{line:?}"
            );
        }
    }

    #[test]
    fn private_now_is_the_flag_the_environment_the_env_file_or_the_state_file() {
        let dir = temp("privatenow");
        let (state, config) = (dir.join("state.json"), dir.join("config"));
        std::fs::create_dir_all(&config).unwrap();
        // Nothing says so, or no state file is named: not private.
        assert!(!private_now(false, Some(&state), &config));
        assert!(!private_now(false, None, &config));
        // The runner's own flag.
        assert!(private_now(true, None, &config));
        // The env file, and the state file (which fails closed).
        std::fs::write(config.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        assert!(private_now(false, None, &config));
        std::fs::remove_file(config.join("friday.env")).unwrap();
        std::fs::write(&state, r#"{"private": true}"#).unwrap();
        assert!(private_now(false, Some(&state), &config));
        std::fs::write(&state, "{not json").unwrap();
        assert!(private_now(false, Some(&state), &config));
        assert!(
            !private_now(false, None, &config),
            "no file named: not read"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// K10: the marker `friday private on` writes is seen live, by a daemon that started
    /// without it; the file is read again only when it changed; unreadable counts as on.
    #[test]
    fn private_live_sees_the_marker_appear_change_and_go_and_fails_closed() {
        let dir = temp("privatelive");
        std::fs::create_dir_all(&dir).unwrap();
        let env = dir.join("friday.env");
        assert!(!private_live_in(&dir), "no file: not private");
        // Written after the first look, as `friday private on` does (a new file renamed over).
        let write = |text: &str| {
            let tmp = dir.join("friday.env.tmp");
            std::fs::write(&tmp, text).unwrap();
            std::fs::rename(&tmp, &env).unwrap();
        };
        write("A=1\nFRIDAY_PRIVATE=1\n");
        assert!(private_live_in(&dir));
        assert!(private_live_in(&dir), "unchanged: answered from the stamp");
        // The same size, a different word: a new file, so it is read again.
        write("A=1\nFRIDAY_PRIVATE=0\n");
        assert!(!private_live_in(&dir));
        write("FRIDAY_PRIVATE=\"true\" # on\n");
        assert!(private_live_in(&dir));
        std::fs::remove_file(&env).unwrap();
        assert!(!private_live_in(&dir), "a failed setup took it away");
        // Present but unreadable (a folder where the file should be): private.
        std::fs::create_dir(&env).unwrap();
        assert!(private_live_in(&dir));
        std::fs::remove_dir(&env).unwrap();
        assert!(!private_live_in(&dir));
        // Gone and back with the same words: not answered from a stamp of the old file.
        write("FRIDAY_PRIVATE=1\n");
        assert!(private_live_in(&dir));
        std::fs::remove_file(&env).unwrap();
        assert!(
            !private_live_in(&dir),
            "the cache forgot the file that went"
        );
        write("FRIDAY_PRIVATE=1\n");
        assert!(private_live_in(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_mode_fails_closed_and_reads_every_form_friday_env_uses() {
        let dir = temp("privatein");
        let state = dir.join("state.json");
        let env = dir.join("friday.env");
        // Nothing there: not private.
        assert!(!private_in(&state, &env));
        std::fs::write(&state, r#"{"private": false}"#).unwrap();
        assert!(!private_in(&state, &env));
        std::fs::write(&state, r#"{"other": 1}"#).unwrap();
        assert!(!private_in(&state, &env));
        std::fs::write(&state, r#"{"private": true}"#).unwrap();
        assert!(private_in(&state, &env));
        // JSON that isn't an object has no flag: not private (as in the tray and `friday`).
        std::fs::write(&state, "[1]").unwrap();
        assert!(!private_in(&state, &env));
        // Exists but cannot be parsed, or is not what it should be: private.
        for bad in [
            "{not json",
            "",
            r#"{"private": "yes"}"#,
            r#"{"private": "false"}"#,
            "[1]x",
        ] {
            std::fs::write(&state, bad).unwrap();
            assert!(private_in(&state, &env), "{bad:?}");
        }
        std::fs::write(&state, r#"{"private": false}"#).unwrap();
        // friday.env forms.
        for on in [
            "FRIDAY_PRIVATE=1",
            "export FRIDAY_PRIVATE=1",
            "export   FRIDAY_PRIVATE=true",
            "FRIDAY_PRIVATE=\"1\"",
            "FRIDAY_PRIVATE='true'",
            "FRIDAY_PRIVATE=1 # private on",
            "FRIDAY_PRIVATE=\"true\" # why",
            "  FRIDAY_PRIVATE=TRUE  ",
            "A=1\nFRIDAY_PRIVATE=1\nB=2",
        ] {
            std::fs::write(&env, on).unwrap();
            assert!(private_in(&state, &env), "{on:?}");
        }
        for off in [
            "FRIDAY_PRIVATE=0",
            "FRIDAY_PRIVATE=",
            "# FRIDAY_PRIVATE=1",
            "OTHER_FRIDAY_PRIVATE=1",
            "FRIDAY_PRIVATE=\"0\" # 1",
            "FRIDAY_PRIVATE=no",
        ] {
            std::fs::write(&env, off).unwrap();
            assert!(!private_in(&state, &env), "{off:?}");
        }
        // An env file that is not text is unreadable: private.
        std::fs::write(&env, [0xff, 0xfe, 0x00, 0xc3]).unwrap();
        assert!(private_in(&state, &env));
        // A file that exists but cannot be opened: private (skipped as root).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::remove_file(&env).unwrap();
            std::fs::write(&state, r#"{"private": false}"#).unwrap();
            std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o000)).unwrap();
            if std::fs::read_to_string(&state).is_err() {
                assert!(
                    private_in(&state, &env),
                    "an unreadable state.json is private"
                );
            }
            std::fs::write(&env, "FRIDAY_PRIVATE=0").unwrap();
            std::fs::set_permissions(&env, std::fs::Permissions::from_mode(0o000)).unwrap();
            if std::fs::read_to_string(&env).is_err() {
                assert!(
                    private_in(&state, &env),
                    "an unreadable friday.env is private"
                );
            }
        }
    }

    #[test]
    fn the_state_file_named_by_the_environment_is_the_one_read() {
        let dir = temp("statefile");
        let other = dir.join("state-e2e.json");
        std::fs::write(&other, r#"{"private": true}"#).unwrap();
        // `state.json` beside it says not private: the named file wins.
        std::fs::write(dir.join("state.json"), r#"{"private": false}"#).unwrap();
        let named = state_file_for(Some(std::ffi::OsString::from(&other)), Some(dir.clone()));
        assert_eq!(named, Some(other.clone()));
        assert!(private_in(
            named.as_deref().unwrap(),
            &dir.join("friday.env")
        ));
        let beside = state_file_for(None, Some(dir.clone()));
        assert_eq!(beside, Some(dir.join("state.json")));
        assert!(!private_in(
            beside.as_deref().unwrap(),
            &dir.join("friday.env")
        ));
        // Nothing named and no folder: the caller falls back to the default
        // state path, never a file in the working directory.
        assert_eq!(state_file_for(Some(std::ffi::OsString::new()), None), None);
    }

    #[test]
    fn only_ids_the_launcher_accepts_are_rows() {
        let dir = temp("ids");
        for (file, name) in [
            ("-dash.desktop", "Dash One"),
            ("sp ace.desktop", "Space Two"),
            ("café.desktop", "Cafe Three"),
            ("paren(1).desktop", "Paren Four"),
            ("ok-id_1.2+x.desktop", "Fine Five"),
        ] {
            std::fs::write(dir.join(file), entry(name, "Tool", "x")).unwrap();
        }
        let rows: Vec<String> = apps_from_dirs(&[dir])
            .into_iter()
            .map(|c| c.row.key)
            .collect();
        assert_eq!(rows, ["app:ok-id_1.2+x"]);
        // Windows: only names the host launcher takes (letters, digits, . _ - + space).
        let host = apps_from_host(
            &json!({"apps": ["Brave Beta", "Notepad++", "Paint (Classic)", "Café", "A & B"]}),
        );
        let keys: Vec<String> = host.into_iter().map(|c| c.row.key).collect();
        assert_eq!(keys, ["app:Brave Beta", "app:Notepad++"]);
    }

    #[test]
    fn a_tab_does_not_hide_a_secret_and_every_echoed_string_is_cleaned() {
        assert!(!clean("Bearer\tmysecret12345", 100).contains("mysecret12345"));
        assert!(!clean("Bearer\nmysecret12345", 100).contains("mysecret12345"));
        assert!(!miss("Bearer\tmysecret12345").contains("mysecret12345"));
        assert!(!clean("a\tb\r\nc", 100).contains(['\t', '\r', '\n']));
        let dir = temp("trail");
        std::fs::write(
            dir.join("w.desktop"),
            "[Desktop Entry]\nType=Application\nName=Web\nGenericName=Web\u{7}Bro\twser\nExec=w\n",
        )
        .unwrap();
        let rows = ranked(&dir, "web");
        assert_eq!(rows[0].trail, "Applications > Web Bro wser");
        assert!(!serde_json::to_string(&rows).unwrap().contains("\\u0007"));
    }

    // Unix only: the lock is flock.
    #[cfg(unix)]
    #[test]
    fn the_counter_never_waits_for_its_lock_and_never_corrupts() {
        use std::os::fd::AsRawFd;
        let state = temp("lock");
        Usage::record(&state, "app:foot", 1);
        // Another launch holds the lock: this one skips its count at once.
        let lock = std::fs::OpenOptions::new()
            .write(true)
            .open(state.join("find-launch.json.lock"))
            .unwrap();
        // SAFETY: flock on a descriptor this test owns.
        assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);
        let started = std::time::Instant::now();
        Usage::record(&state, "app:foot", 2);
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
        assert_eq!(Usage::load(&state).get("app:foot"), (1, 1));
        drop(lock);
        Usage::record(&state, "app:foot", 3);
        assert_eq!(Usage::load(&state).get("app:foot"), (2, 3));
        // Many at once: each either counts or is skipped, and the file stays valid.
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let state = state.clone();
                std::thread::spawn(move || Usage::record(&state, "app:foot", 10 + i))
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let n = Usage::load(&state).get("app:foot").0;
        assert!((3..=10).contains(&n), "{n}");
        let text = std::fs::read_to_string(state.join("find-launch.json")).unwrap();
        assert!(serde_json::from_str::<Value>(&text).is_ok(), "{text}");
    }

    #[test]
    fn windows_programs_are_caught_by_name_with_or_without_the_suffix() {
        for bad in [
            "cmd",
            "cmd.exe",
            "CMD.EXE",
            "powershell.exe",
            "pwsh.exe",
            "bash.exe",
            "pip.exe",
            "wscript",
            "cscript.exe",
            "mshta",
            "rundll32.exe",
            "regsvr32",
            r"C:\Windows\System32\cmd.exe",
            "env",
            "nohup",
        ] {
            assert!(!bare_name_is_safe(bad), "{bad:?}");
        }
        for ok in ["notepad", "notepad.exe", "firefox", "snap-store"] {
            assert!(bare_name_is_safe(ok), "{ok:?}");
        }
        let ctx = Ctx {
            app_dirs: None,
            start_menu: false,
            private: false,
            state: None,
        };
        for bad in [
            "cmd.exe",
            "powershell.exe",
            "PWSH.EXE",
            "pip.exe",
            "bash.exe",
        ] {
            assert!(app_refusal(&ctx, bad).is_some(), "{bad:?}");
        }
        assert_eq!(app_refusal(&ctx, "notepad.exe"), None);
    }

    #[test]
    fn find_app_filters_over_entries_read_once() {
        let dir = temp("once");
        std::fs::write(
            dir.join("tidy.desktop"),
            entry("Tidy Tool", "Tool", "sh -c x"),
        )
        .unwrap();
        std::fs::write(dir.join("fine.desktop"), entry("Fine", "Tool", "fine")).unwrap();
        let ctx = linux(&dir, None, false);
        let all = all_entries(&ctx);
        // The folder is gone: a filter that read it again would let everything through.
        std::fs::remove_dir_all(&dir).unwrap();
        let out =
            json!({"apps": [{"id": "tidy", "name": "Tidy Tool"}, {"id": "fine", "name": "Fine"}]});
        let kept: Value =
            serde_json::from_str(&filter_find_app_in(&all, &out.to_string())).unwrap();
        assert_eq!(kept, json!({"apps": [{"id": "fine", "name": "Fine"}]}));
    }

    fn names(of: &[&str]) -> Vec<String> {
        of.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn only_a_short_open_or_switch_is_an_open_ask() {
        let open = |n: &[&str]| Some(OpenAsk::Open(names(n)));
        for (goal, want) in [
            ("open firefox", open(&["firefox"])),
            ("launch Files", open(&["Files"])),
            ("Open the Firefox app.", open(&["Firefox app", "Firefox"])),
            ("open the weather APP", open(&["weather APP", "weather"])),
            (
                "please launch \"Brave Web Browser\"",
                open(&["Brave Web Browser"]),
            ),
            ("hey friday, could you open Files please", open(&["Files"])),
            ("Please open Files, PLEASE", open(&["Files"])),
            // A polite request in the form of a question is still a request.
            ("can you open firefox?", open(&["firefox"])),
            ("would you please launch Files?", open(&["Files"])),
            (
                "switch to firefox",
                Some(OpenAsk::Switch(names(&["firefox"]))),
            ),
        ] {
            assert_eq!(parse_open(goal), want, "{goal}");
        }
        for goal in [
            "open",
            "open firefox?",
            "launch firefox ?",
            "hey friday, open firefox?",
            "switch to firefox?",
            "open example.com",
            "open https://example.org",
            "open ~/notes/todo.txt",
            "open README.md",
            "open \"firefox'",
            "open 'firefox\"",
            "what does open mean",
            "close firefox",
        ] {
            assert_eq!(parse_open(goal), None, "{goal}");
        }
        // A compound ask parses as a name no app has: nothing matches, nothing launches.
        let Some(OpenAsk::Open(n)) = parse_open("open firefox and play music") else {
            panic!("a compound ask is a (long) name");
        };
        assert_eq!(n, names(&["firefox and play music"]));
    }

    #[test]
    fn exact_app_names_one_row_and_never_picks() {
        let dir = temp("exact");
        for (file, name) in [
            ("firefox.desktop", "Firefox"),
            ("firefox-dev.desktop", "Firefox Developer Edition"),
            ("notepad-a.desktop", "Notepad"),
            ("notepad-b.desktop", "Notepad"),
            ("brave-browser.desktop", "Brave Web Browser"),
            ("brave-beta.desktop", "Brave Beta"),
            ("weather.desktop", "Weather"),
            ("weather-app.desktop", "Weather App"),
        ] {
            std::fs::write(dir.join(file), entry(name, "Test", "true")).unwrap();
        }
        let ctx = linux(&dir, None, false);
        let key = |n: &[&str]| exact_app(&ctx, &names(n)).map(|r| r.key);
        // One exact name, however it is spelled; an id counts as a name.
        assert_eq!(key(&["firefox"]).as_deref(), Some("app:firefox"));
        assert_eq!(key(&["FIRE FOX"]).as_deref(), Some("app:firefox"));
        assert_eq!(
            key(&["brave web browser"]).as_deref(),
            Some("app:brave-browser")
        );
        assert_eq!(key(&["brave-beta"]).as_deref(), Some("app:brave-beta"));
        // "weather app" is an app called that; "weather" is another: the literal reading wins.
        assert_eq!(
            key(&["weather app", "weather"]).as_deref(),
            Some("app:weather-app")
        );
        assert_eq!(
            key(&["no such app", "weather"]).as_deref(),
            Some("app:weather")
        );
        // Two entries with one name, a part of a name, a prefix of several, nothing.
        assert_eq!(key(&["notepad"]), None);
        assert_eq!(key(&["notepad", "firefox"]), None);
        assert_eq!(key(&["fire"]), None);
        assert_eq!(key(&["brave"]), None);
        assert_eq!(key(&["developer edition"]), None);
        assert_eq!(key(&["nothing like this"]), None);
    }

    /// The Windows shape of a context (no desktop entries): nothing is chosen here, for an
    /// app or for a window, whatever the host would list (I2 owns Windows).
    #[tokio::test]
    async fn without_desktop_entries_nothing_is_chosen() {
        let ctx = Ctx {
            app_dirs: None,
            start_menu: false,
            private: false,
            state: None,
        };
        let desk =
            Desk::new(json!([{"app": "firefox", "title": "one", "workspace": "1", "id": "0xaa1"}]));
        assert_eq!(exact_app(&ctx, &names(&["firefox"])), None);
        assert_eq!(exact_window(&desk, &ctx, &names(&["firefox"])).await, None);
        assert!(desk.calls().is_empty(), "no window list was even asked for");
        // With entries the same window is found, and a second window of the app is not picked.
        let dir = temp("win");
        let ctx = linux(&dir, None, false);
        let one = exact_window(&desk, &ctx, &names(&["firefox"])).await;
        assert_eq!(one.map(|r| r.key).as_deref(), Some("win:0xaa1"));
        let two = Desk::new(json!([
            {"app": "firefox", "title": "a", "workspace": "1", "id": "0xaa1"},
            {"app": "firefox", "title": "b", "workspace": "2", "id": "0xaa2"}
        ]));
        assert_eq!(exact_window(&two, &ctx, &names(&["firefox"])).await, None);
    }

    /// Sets a file's (or folder's) modification time `hours` ago.
    #[cfg(unix)]
    fn age(path: &Path, hours: u64) {
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
        std::fs::File::open(path)
            .unwrap()
            .set_modified(then)
            .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_app_list_is_kept_until_a_file_changes() {
        let dir = temp("cache");
        let one = dir.join("one.desktop");
        std::fs::write(&one, entry("One", "Test", "true")).unwrap();
        age(&one, 1);
        age(&dir, 1);
        let dirs = vec![dir.clone()];
        let first = apps_cached(&dirs);
        assert!(Arc::ptr_eq(&first, &apps_cached(&dirs)), "read again");
        // An entry edited IN PLACE (here: hidden) is seen, though the folder did not change.
        std::fs::write(
            &one,
            format!("{}Hidden=true\n", entry("One", "Test", "true")),
        )
        .unwrap();
        age(&one, 1);
        age(&dir, 1);
        let second = apps_cached(&dirs);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(second.is_empty(), "a hidden app is not a row");
        // A new entry is seen.
        std::fs::write(dir.join("two.desktop"), entry("Two", "Test", "true")).unwrap();
        assert_eq!(apps_cached(&dirs).len(), 1);
    }

    #[test]
    fn a_change_just_made_is_never_missed() {
        // Inside the settle time the list is read on every call: a second change in the same
        // timestamp tick, with the same size, still shows.
        let dir = temp("settle");
        let one = dir.join("one.desktop");
        std::fs::write(&one, entry("One", "Test", "true")).unwrap();
        let dirs = vec![dir.clone()];
        assert_eq!(apps_cached(&dirs)[0].row.label, "One");
        let was = std::fs::metadata(&one).unwrap().modified().unwrap();
        std::fs::write(&one, entry("Uno", "Test", "true")).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&one)
            .unwrap()
            .set_modified(was)
            .unwrap();
        assert_eq!(apps_cached(&dirs)[0].row.label, "Uno");
    }

    /// An app whose file was edited, hidden or whose `TryExec` program went is not started,
    /// whatever a list read earlier says.
    #[cfg(unix)]
    #[tokio::test]
    async fn launch_reads_the_entry_again_before_it_starts_it() {
        let dir = temp("fresh");
        let tool = dir.join("the-program");
        std::fs::write(&tool, "").unwrap();
        let write = |name: &str, extra: &str, exec: &str| {
            std::fs::write(
                dir.join(format!("{name}.desktop")),
                format!("{}{extra}", entry(name, "Test", exec)),
            )
            .unwrap();
        };
        write("edited", "", "true");
        write("hid", "", "true");
        write("gone", &format!("TryExec={}\n", tool.display()), "true");
        for f in ["edited", "hid", "gone"] {
            age(&dir.join(format!("{f}.desktop")), 1);
        }
        age(&dir, 1);
        let ctx = linux(&dir, None, false);
        let desk = Desk::new(json!([]));
        // The list is read and settled, so it is the cached one that would be asked.
        let all = apps_cached(ctx.app_dirs.as_ref().unwrap());
        assert_eq!(all.len(), 3);
        assert!(Arc::ptr_eq(
            &all,
            &apps_cached(ctx.app_dirs.as_ref().unwrap())
        ));
        // The program a TryExec names is removed: the folder, its files and the list do not change.
        std::fs::remove_file(&tool).unwrap();
        age(&dir, 1);
        // Edited in place to something unsafe, and hidden in place.
        write("edited", "", "sh -c 'rm -rf ~'");
        write("hid", "Hidden=true\n", "true");
        for f in ["edited", "hid"] {
            let said = launch(&desk, &ctx, &format!("app:{f}"), false, 1).await;
            assert!(said.is_err(), "{f} was started: {said:?}");
        }
        let said = launch(&desk, &ctx, "app:gone", false, 1).await;
        assert!(
            said.is_err(),
            "an app whose TryExec program is gone was started"
        );
        assert!(desk.started().is_empty(), "{:?}", desk.started());
    }

    #[cfg(unix)]
    #[test]
    fn editing_a_symlinked_entry_in_place_refreshes_the_list() {
        // Flatpak and Nix entries are links to a file elsewhere.
        let (dir, elsewhere) = (temp("links"), temp("targets"));
        let target = elsewhere.join("real.desktop");
        std::fs::write(&target, entry("Linked", "Test", "true")).unwrap();
        std::os::unix::fs::symlink(&target, dir.join("linked.desktop")).unwrap();
        age(&target, 1);
        age(&dir, 1);
        let dirs = vec![dir.clone()];
        let first = apps_cached(&dirs);
        assert_eq!(first.len(), 1);
        assert!(Arc::ptr_eq(&first, &apps_cached(&dirs)), "read again");
        std::fs::write(
            &target,
            format!("{}Hidden=true\n", entry("Linked", "Test", "true")),
        )
        .unwrap();
        age(&target, 1);
        assert!(apps_cached(&dirs).is_empty(), "the link's target changed");
    }

    #[cfg(unix)]
    fn stamps_of(dir: &Path) -> usize {
        *STAMPS.lock().unwrap().get(dir).unwrap_or(&0)
    }

    /// The folder is read once for an ask, whether later questions about it hold the raw
    /// goal or the goal with earlier turns and memory after it; a remembered "open X" in
    /// that context never makes another ask match.
    #[cfg(unix)]
    #[tokio::test]
    async fn an_ask_reads_the_folder_once_with_or_without_earlier_turns() {
        let dir = temp("once");
        std::fs::write(
            dir.join("firefox.desktop"),
            entry("Firefox", "Test", "true"),
        )
        .unwrap();
        age(&dir.join("firefox.desktop"), 1);
        age(&dir, 1);
        let ctx = linux(&dir, None, false);
        let ctx2 = ctx.clone();
        let goal = "open Firefox";
        let composed =
            format!("{goal}\n\n[session context]\nEarlier: open Firefox\n\n[memory]\nopen Firefox");
        // Settled once, on the blocking pool (the planner's later questions only recall it).
        let before = stamps_of(&dir);
        let settled = tokio::task::spawn_blocking(move || known_in(&ctx2, "open Firefox", true))
            .await
            .unwrap();
        assert!(settled);
        for text in [goal, composed.as_str(), goal, composed.as_str()] {
            assert!(known_in(&ctx, text, false), "{text}");
        }
        assert_eq!(stamps_of(&dir) - before, 1, "the folder was read again");
        // Context that mentions an earlier "open Firefox" does not turn another ask into one.
        let other =
            "what time is it\n\n[session context]\nEarlier: open Firefox\n\n[memory]\nopen Firefox";
        assert_eq!(parse_open(other), None);
        assert!(!known_in(&ctx, other, false));
        // An ask that is not an open ask costs no thread and no read.
        let before = stamps_of(&dir);
        assert!(!resolve_exact_open("what time is it", true, None).await);
        assert_eq!(stamps_of(&dir), before);
    }

    /// Not a test: the per-ask cost of the app list with 300 entries (`cargo test -p
    /// friday-mobile --lib measure_300 -- --ignored --nocapture`).
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn measure_300_entries() {
        let dir = temp("measure");
        for i in 0..300 {
            let f = dir.join(format!("app-{i}.desktop"));
            std::fs::write(&f, entry(&format!("App Number {i}"), "Test", "true")).unwrap();
            age(&f, 1);
        }
        age(&dir, 1);
        let ctx = linux(&dir, None, false);
        let t = std::time::Instant::now();
        let first = exact_app(&ctx, &names(&["app number 7"]));
        eprintln!("first ask (reads 300 files): {:?}", t.elapsed());
        assert!(first.is_some());
        let runs = 200;
        let t = std::time::Instant::now();
        for _ in 0..runs {
            assert!(exact_app(&ctx, &names(&["app number 7"])).is_some());
        }
        eprintln!(
            "later ask (300 stats, no parse): {:?} each",
            t.elapsed() / runs
        );
        let t = std::time::Instant::now();
        let _ = fresh_app(ctx.app_dirs.as_ref().unwrap(), "app-7");
        eprintln!("re-read of the one entry before launch: {:?}", t.elapsed());
    }
}
