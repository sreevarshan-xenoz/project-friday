//! What FRIDAY may do without asking, at the level the person set
//! (`friday autonomy`): `ask-all` and `ask-risky` leave every ask as it is;
//! `act`, the default (do and tell), runs what can be taken back and logs it. Four things always
//! ask, at every level: spending money, sending as the person, deleting or
//! overwriting, and installing or running as another user. A tool or command
//! this module does not know is asked about too: unknown is never "fine".

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    AskAll,
    AskRisky,
    Act,
}

pub fn level_from(value: Option<&str>) -> Level {
    match value.map(str::trim) {
        Some("ask-all") => Level::AskAll,
        Some("ask-risky") => Level::AskRisky,
        // Do and tell is the default (owner, 2026-12-01).
        _ => Level::Act,
    }
}

pub fn level() -> Level {
    let set = std::env::var("FRIDAY_AUTONOMY").ok();
    // The existing tests exercise the asking paths; they ask unless a test
    // says otherwise (the default itself is pinned by `level_from`'s test).
    #[cfg(test)]
    if set.is_none() {
        return Level::AskRisky;
    }
    level_from(set.as_deref())
}

/// A short notice that FRIDAY just did something without asking (switch:
/// tell-as-it-happens), so do and tell tells at the time too; the ledger and
/// the brief keep the record. Never while quiet is on or you are on a call,
/// at most one every few seconds (a task of many steps is one notice) and
/// within the shared [`crate::interrupt_budget`]; the ledger keeps every one.
pub fn tell(state_dir: &Path, action: &str) {
    use std::sync::Mutex;
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if !cfg!(target_os = "linux") || !crate::features::on("tell-as-it-happens") {
        return;
    }
    let ts = chrono::Local::now().timestamp();
    if crate::presence::hold_reason(state_dir, ts).is_some() {
        return;
    }
    let now = std::time::Instant::now();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if !tell_due(*last, now) {
            return;
        }
        if !crate::interrupt_budget::allow(state_dir, "tell", ts) {
            return;
        }
        *last = Some(now);
    }
    crate::notify::send(
        &["--app-name=FRIDAY", "--expire-time=6000", "--"],
        "FRIDAY did this",
        &tell_text(action),
    );
}

/// Whether a notice is due, given when the last one was shown: 8 seconds
/// since the last (hourly and daily caps are checked in `interrupt_budget`).
fn tell_due(last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    last.is_none_or(|l| now.duration_since(l) >= std::time::Duration::from_secs(8))
}

fn tell_text(action: &str) -> String {
    let short: String = action.chars().take(120).collect();
    format!("{short}\nSee all: friday ledger. To be asked first: friday autonomy ask-risky")
}

/// Which hard stop an action is, if it is one (the word is for the person).
/// `tool` and `exact` are what the confirmation gate was given.
pub fn hard_stop(tool: &str, exact: &str) -> Option<&'static str> {
    // Sending mail is judged by what the step does, by any route.
    if crate::mail_caps::mail_send_intent(tool, exact) {
        return Some("it would send mail as you");
    }
    // Posting, replying, reacting, editing or deleting in a chat is judged the same way.
    if crate::chat_caps::chat_post_intent(tool, exact) {
        return Some("it would post in a chat channel as you or as a bot");
    }
    // So is an invitation, or deleting an event, by any route.
    if let Some(why) = crate::caldav_caps::calendar_stop(tool, exact) {
        return Some(why);
    }
    match tool {
        "terminal" => terminal_stop(exact, crate::forge::read_ok),
        "filesystem.write" => {
            let path = exact.strip_prefix("write ").unwrap_or(exact).trim();
            if Path::new(path).exists() {
                Some("it would overwrite a file that is there")
            } else if runs_at_login(path) {
                Some("it would make something run by itself at login or startup")
            } else {
                // A notes vault's hidden or private folders, new files too.
                crate::notes::load_vaults(&crate::features::config_dir())
                    .ok()
                    .and_then(|v| crate::notes::write_stop(&v, Path::new(path)))
            }
        }
        // Moving a window, opening an app, the volume: nothing is lost.
        // Everything else on the desktop (closing a window, clicking a
        // button inside an app, which may delete, send or pay) asks.
        "desktop" => {
            let verb = exact.strip_prefix("desktop ").unwrap_or(exact);
            let verb = verb.split_whitespace().next().unwrap_or("");
            (!REVERSIBLE_DESKTOP.contains(&verb))
                .then_some("it may close or change something that can't be put back")
        }
        "filesystem.read" => is_secret_path(Path::new(
            exact.strip_prefix("read ").unwrap_or(exact).trim(),
        )),
        "windows.open" => None,
        // An MCP tool is judged by what it is (a read, a write, a delete, an act
        // as you), the person's grant for its server and the tool list they
        // reviewed; anything it cannot classify asks (`mcp_guard`).
        "mcp" => crate::mcp_guard::hard_stop(exact),
        // System changes and other tools' calls can install, send or spend.
        _ => Some("it is not something FRIDAY can take back"),
    }
}

/// Whether an action can run without asking at `act`: it only looks, or its
/// inverse is recorded for `friday undo` (a new file, a moved window). No
/// inverse, no autonomy for that step. Hard stops are judged separately.
pub fn has_inverse_or_reads(tool: &str, exact: &str) -> bool {
    match tool {
        "terminal" => {
            only_reads(exact) || harmless_create(exact) || crate::caldav_caps::own_write_ok(exact)
        }
        // Opening an app is harmless: closing it puts things back.
        "windows.open" => true,
        "filesystem.read" => true,
        // A granted MCP read, or a granted write that is done and told.
        "mcp" => crate::mcp_guard::runs_without_asking(exact),
        "filesystem.write" => crate::features::on("undo-file-writes"),
        "desktop" => {
            let verb = exact.strip_prefix("desktop ").unwrap_or(exact);
            verb.split_whitespace().next() == Some("move_window")
        }
        _ => false,
    }
}

/// A single plain command that only makes something new and harmless:
/// `mkdir`, `touch`, `git add`, `git branch <name>`, `git switch`. No pipes,
/// redirects, chaining or force/delete flags: anything else asks at `act`.
fn harmless_create(cmd: &str) -> bool {
    if cmd.contains(['|', ';', '&', '\n', '>', '<', '`', '$']) {
        return false;
    }
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let forced = |w: &&str| {
        matches!(
            *w,
            "-f" | "--force"
                | "-d"
                | "-D"
                | "-m"
                | "-M"
                | "-c"
                | "-C"
                | "--delete"
                | "--discard-changes"
                | "--move"
                | "--copy"
        )
    };
    if words.iter().skip(1).any(forced) {
        return false;
    }
    match words.first().map(|w| w.rsplit('/').next().unwrap_or(w)) {
        Some("mkdir" | "touch") => true,
        Some("git") => matches!(words.get(1), Some(&("add" | "branch" | "switch"))),
        _ => false,
    }
}

/// What a cheap local look found after a harmless create ran.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Post {
    /// The effect is there; the short proof goes in the action log.
    Proof(String),
    /// The command was reported done but its effect is not there.
    Failed(String),
    /// Not a command or form that can be checked cheaply: it stays "reported
    /// done, nothing checked it".
    Unchecked,
}

/// Looks, right after a [`harmless_create`] command ran in `cwd`, whether
/// its effect is there: the folder after `mkdir`, the file after `touch`,
/// the branch after `git switch` or `git branch <name>`. `git` runs a git
/// query in a folder and returns its trimmed output (injected by tests).
/// Quotes, globs, `~`, flags other than `-p`, and `git add` are not checked.
pub(crate) fn postcondition(
    cmd: &str,
    cwd: Option<&Path>,
    git: &dyn Fn(&Path, &[&str]) -> Option<String>,
) -> Post {
    if !harmless_create(cmd) || cmd.contains(['\'', '"', '*', '?', '[', '~']) {
        return Post::Unchecked;
    }
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let at = |w: &str| match cwd {
        Some(c) => Some(c.join(w)),
        None => Path::new(w)
            .is_absolute()
            .then(|| Path::new(w).to_path_buf()),
    };
    let first = words[0].rsplit('/').next().unwrap_or(words[0]);
    match first {
        "mkdir" | "touch" => {
            let is_dir = first == "mkdir";
            let kind = if is_dir { "folder" } else { "file" };
            let mut targets = Vec::new();
            for w in &words[1..] {
                if *w == "-p" || (is_dir && *w == "-v") {
                    continue;
                }
                if w.starts_with('-') {
                    return Post::Unchecked;
                }
                targets.push(*w);
            }
            if targets.is_empty() {
                return Post::Unchecked;
            }
            for w in &targets {
                let Some(p) = at(w) else {
                    return Post::Unchecked;
                };
                if !(if is_dir { p.is_dir() } else { p.is_file() }) {
                    return Post::Failed(format!("I ran {first} but the {kind} is not there"));
                }
            }
            Post::Proof(format!("the {kind} exists after {first}"))
        }
        "git" => {
            let (sub, rest) = (words[1], &words[2..]);
            let [name] = rest else {
                return Post::Unchecked;
            };
            let Some(c) = cwd else {
                return Post::Unchecked;
            };
            if name.starts_with('-') || !matches!(sub, "switch" | "branch") {
                return Post::Unchecked;
            }
            let switch = sub == "switch";
            let found = if switch {
                git(c, &["rev-parse", "--abbrev-ref", "HEAD"]).is_some_and(|b| b == *name)
            } else {
                git(
                    c,
                    &[
                        "rev-parse",
                        "--verify",
                        "--quiet",
                        &format!("refs/heads/{name}"),
                    ],
                )
                .is_some()
            };
            let what = if switch {
                "the current branch is the target"
            } else {
                "the branch exists"
            };
            if found {
                Post::Proof(format!("git {sub}: {what}"))
            } else {
                Post::Failed(format!(
                    "I ran git {sub} but {}",
                    if switch {
                        "the current branch is not the target"
                    } else {
                        "the branch is not there"
                    }
                ))
            }
        }
        _ => Post::Unchecked,
    }
}

/// A command whose every part only looks (`ls`, `cat`, `git status`...).
pub(crate) fn only_reads(cmd: &str) -> bool {
    // A redirect or a substitution can write or run something: not a read.
    if cmd.contains(['>', '<', '`', '$']) {
        return false;
    }
    let lower = cmd.to_ascii_lowercase();
    lower.split(['|', ';', '&', '\n']).all(|seg| {
        let words: Vec<&str> = seg.split_whitespace().collect();
        let Some(first) = words.first() else {
            return true;
        };
        match first.rsplit('/').next().unwrap_or(first) {
            "ls" | "cat" | "head" | "tail" | "grep" | "wc" | "du" | "df" | "stat" | "pwd"
            | "date" | "echo" => true,
            "git" => matches!(words.get(1), Some(&("status" | "log" | "diff" | "show"))),
            _ => false,
        }
    })
}

/// Whether `path` is a place where a new file makes code run later by
/// itself: login and startup entries, user services, git hooks, shell and
/// session start files, programs on the PATH, the desktop's own config, SSH
/// keys. Judged on the path's words after `..` and `\\` are resolved, so a
/// new file there is a stop even though nothing is overwritten.
pub(crate) fn runs_at_login(path: &str) -> bool {
    let norm = path.replace('\\', "/").to_ascii_lowercase();
    let mut parts: Vec<&str> = Vec::new();
    for p in norm.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let joined = format!("/{}", parts.join("/"));
    const PLACES: [&str; 14] = [
        "/.config/autostart/",
        "/.config/systemd/",
        "/.config/environment.d/",
        "/.config/hypr/",
        "/.config/fish/",
        "/.local/bin/",
        "/.git/hooks/",
        "/.ssh/",
        "/etc/",
        "/start menu/programs/startup/",
        "/var/spool/cron/",
        "/.local/share/applications/",
        "/library/launchagents/",
        "/.config/nvim/",
    ];
    if PLACES.iter().any(|p| joined.contains(p)) {
        return true;
    }
    // Files the shell or the session reads at login.
    const FILES: [&str; 9] = [
        ".bashrc",
        ".bash_profile",
        ".zshrc",
        ".zprofile",
        ".zshenv",
        ".profile",
        ".xprofile",
        ".xinitrc",
        ".xsession",
    ];
    parts.last().is_some_and(|f| FILES.contains(f))
}

/// Desktop verbs that only move, open or adjust things.
const REVERSIBLE_DESKTOP: [&str; 8] = [
    "focus_window",
    "move_window",
    "place_window",
    "switch_workspace",
    "launch_app",
    "volume",
    "brightness",
    "media",
];

/// The stop for a terminal command: the blanket rules in [`command_stop`], except
/// that a `gh` or `glab` read the person has switched on and granted
/// (`forge-integration`, `forge.read`) is let through. Anything the forge
/// classifier is not sure is a read keeps the blanket stop exactly as it was.
fn terminal_stop(cmd: &str, forge_read_ok: impl Fn(&str) -> bool) -> Option<&'static str> {
    if forge_read_ok(cmd) {
        return None;
    }
    // A plain `friday calendar add|move` the person allowed for agents (the
    // `calendar-write` switch and a write grant): its undo is recorded.
    if crate::caldav_caps::own_write_ok(cmd) {
        return None;
    }
    command_stop(cmd)
}

/// The programs that install software: a package manager or a language's own
/// installer. The one list behind "it installs software" and the
/// `private-blocks-installs` switch.
fn is_package_manager(prog: &str) -> bool {
    matches!(
        prog,
        "pacman"
            | "yay"
            | "paru"
            | "apt"
            | "apt-get"
            | "dnf"
            | "zypper"
            | "flatpak"
            | "snap"
            | "brew"
            | "pip"
            | "pip3"
            | "pipx"
            | "gem"
            | "winget"
            | "choco"
            | "scoop"
            | "npm"
            | "cargo"
            | "pnpm"
            | "yarn"
            | "go"
    )
}

/// The package manager a shell command starts, if the command contacts a
/// package mirror: an install, an update, a download (a program in any
/// segment, with `sudo` and its flags in front allowed). Builds and runs
/// (`cargo build`, `go test`, `yarn build`, `npm run`) and read-only queries
/// (`pacman -Qs`, `pip list`) are not named. Best effort on the text: it is
/// not a sandbox. This is only for `private-blocks-installs`; what always
/// asks is [`is_package_manager`] in [`command_stop`].
pub fn package_manager_started(cmd: &str) -> Option<String> {
    cmd.split(['|', ';', '&', '\n']).find_map(|seg| {
        let words: Vec<&str> = seg.split_whitespace().collect();
        let at = words.iter().position(|w| {
            !w.starts_with('-') && !matches!(*w, "sudo" | "doas" | "pkexec" | "run0")
        })?;
        let prog = words[at].to_ascii_lowercase();
        let prog = prog.rsplit(['/', '\\']).next().unwrap_or(&prog);
        let prog = prog.strip_suffix(".exe").unwrap_or(prog);
        fetches_from_mirror(prog, &words[at + 1..]).then(|| prog.to_string())
    })
}

/// Whether `prog args` installs, updates or downloads packages from a mirror.
fn fetches_from_mirror(prog: &str, args: &[&str]) -> bool {
    // The first two words that are not flags: the subcommand, and what follows.
    let mut pos = args
        .iter()
        .filter(|w| !w.starts_with(['-', '+']))
        .map(|w| w.to_ascii_lowercase());
    let (a, b) = (
        pos.next().unwrap_or_default(),
        pos.next().unwrap_or_default(),
    );
    let (a, b) = (a.as_str(), b.as_str());
    match prog {
        "pacman" => pacman_fetches(args, false),
        "yay" | "paru" => pacman_fetches(args, true),
        "apt" | "apt-get" | "aptitude" => matches!(
            a,
            "install"
                | "reinstall"
                | "upgrade"
                | "dist-upgrade"
                | "full-upgrade"
                | "safe-upgrade"
                | "update"
                | "build-dep"
                | "download"
                | "source"
        ),
        "dnf" | "yum" => matches!(
            a,
            "install"
                | "reinstall"
                | "upgrade"
                | "update"
                | "distro-sync"
                | "downgrade"
                | "check-update"
                | "makecache"
                | "builddep"
        ),
        "zypper" => matches!(
            a,
            "install"
                | "in"
                | "update"
                | "up"
                | "dup"
                | "dist-upgrade"
                | "refresh"
                | "ref"
                | "patch"
        ),
        "apk" => matches!(a, "add" | "upgrade" | "update"),
        "winget" => matches!(a, "install" | "upgrade" | "update"),
        "choco" => matches!(a, "install" | "upgrade" | "update"),
        "scoop" => matches!(a, "install" | "update"),
        "brew" => matches!(a, "install" | "reinstall" | "upgrade" | "update" | "fetch"),
        "flatpak" => matches!(a, "install" | "update"),
        "snap" => matches!(a, "install" | "refresh" | "download"),
        "pip" | "pip3" => matches!(a, "install" | "download"),
        "pipx" => matches!(
            a,
            "install" | "upgrade" | "upgrade-all" | "inject" | "reinstall-all"
        ),
        "uv" => {
            (a == "pip" && matches!(b, "install" | "sync"))
                || matches!(a, "add" | "sync")
                || (a == "tool" && matches!(b, "install" | "upgrade"))
        }
        "npm" | "pnpm" | "bun" => matches!(
            a,
            "install" | "i" | "add" | "ci" | "update" | "up" | "upgrade"
        ),
        // A bare `yarn` installs.
        "yarn" => {
            matches!(a, "install" | "add" | "upgrade" | "up")
                || (a.is_empty()
                    && !args
                        .iter()
                        .any(|w| matches!(*w, "--version" | "-v" | "--help" | "-h")))
        }
        "cargo" => matches!(a, "install" | "binstall" | "add" | "fetch" | "update"),
        "go" => matches!(a, "get" | "install") || (a == "mod" && b == "download"),
        "gem" => matches!(a, "install" | "update" | "fetch"),
        "nix-env" => args.iter().any(|w| {
            matches!(*w, "--install" | "--upgrade")
                || w.strip_prefix('-')
                    .is_some_and(|c| !c.starts_with('-') && c.starts_with(['i', 'u']))
        }),
        "nix" => a == "profile" && matches!(b, "install" | "upgrade" | "add"),
        "conda" | "mamba" | "micromamba" => {
            matches!(a, "install" | "update" | "upgrade" | "create")
        }
        _ => false,
    }
}

/// `pacman`, or an AUR helper built on its flags (`yay`, `paru`): a sync
/// (`-S`, `-Sy`, `-Syu`), an upgrade from a file (`-U`) or a files-database
/// refresh (`-Fy`). Queries (`-Q`, `-Ss`, `-Si`, `-Sl`, `-Sg`, `-Sp`, `-Sc`)
/// and removals (`-R`) contact nothing. The flags are case sensitive. A helper
/// with no flags at all (`yay`, `yay htop`) updates or searches and installs.
fn pacman_fetches(args: &[&str], helper: bool) -> bool {
    let shorts: Vec<&str> = args
        .iter()
        .filter(|w| w.starts_with('-') && !w.starts_with("--"))
        .map(|w| &w[1..])
        .collect();
    let longs = |names: &[&str]| args.iter().any(|w| names.contains(w));
    let sync = shorts.iter().any(|s| s.starts_with('S')) || longs(&["--sync", "--sysupgrade"]);
    let query = shorts
        .iter()
        .any(|s| s.contains(['s', 'i', 'l', 'g', 'p', 'c']))
        || longs(&[
            "--search", "--info", "--list", "--groups", "--print", "--clean",
        ]);
    let upgrade = shorts.iter().any(|s| s.starts_with('U')) || longs(&["--upgrade"]);
    let files = shorts.iter().any(|s| s.starts_with('F') && s.contains('y'));
    if (sync && !query) || upgrade || files {
        return true;
    }
    let has_op = shorts
        .iter()
        .any(|s| s.starts_with(|c: char| c.is_ascii_uppercase()) || *s == "h")
        || longs(&[
            "--query",
            "--remove",
            "--database",
            "--files",
            "--version",
            "--help",
            "--show",
            "--getpkgbuild",
        ]);
    helper && !has_op
}

/// Why a shell command is one of the four stops, or not known to be safe.
/// Strict on purpose: the only commands that run without asking are a few
/// that read or make something new, with plain words and a short list of
/// flags each. A quote, a glob, a substitution, a redirect, a program or a
/// flag not listed here all ask. (It is not a sandbox: it decides only what
/// runs without a question, at the level the person chose.)
fn command_stop(cmd: &str) -> Option<&'static str> {
    let lower = cmd.to_ascii_lowercase();
    // A command that reads or copies a file likely to hold a secret.
    for seg in lower.split(['|', ';', '&', '\n']) {
        let mut words = seg.split_whitespace();
        let prog = words.next().map(|f| f.rsplit('/').next().unwrap_or(f));
        if prog.is_some_and(|p| READERS.contains(&p))
            && words.any(|w| !w.starts_with('-') && is_secret_path(Path::new(w)).is_some())
        {
            return Some(SECRET_REASON);
        }
    }
    // Programs whose name alone says what they do, for a clearer reason.
    for seg in lower.split(['|', ';', '&', '\n']) {
        let prog = seg
            .split_whitespace()
            .next()
            .map(|f| f.rsplit('/').next().unwrap_or(f))
            .unwrap_or("");
        let named = match prog {
            "sudo" | "su" | "doas" | "pkexec" | "run0" => Some("it runs as another user"),
            p if is_package_manager(p) => Some("it installs software"),
            "rm" | "rmdir" | "del" | "erase" | "shred" | "unlink" | "mv" | "cp" | "dd"
            | "truncate" | "tee" | "sed" | "ln" => Some("it can delete or overwrite files"),
            "mail" | "sendmail" | "msmtp" | "mutt" | "swaks" | "scp" | "rsync" | "ssh" | "curl"
            | "wget" | "gh" => Some("it sends something as you"),
            _ => None,
        };
        if named.is_some() {
            return named;
        }
    }
    if lower.contains([
        '>', '<', '`', '(', ')', '{', '}', '$', '"', '\'', '\\', '*', '?', '[', '!',
    ]) {
        return Some("it has a quote, redirect or substitution FRIDAY can't read safely");
    }
    for seg in lower.split(['|', ';', '&', '\n']) {
        let words: Vec<&str> = seg.split_whitespace().collect();
        let Some(first) = words.first() else { continue };
        let prog = first.rsplit('/').next().unwrap_or(first);
        let rest = &words[1..];
        if !rest.iter().all(|w| plain(w)) {
            return Some("it has characters FRIDAY can't read safely");
        }
        let ok = match prog {
            "ls" => flags_ok(rest, "lahtrsf1rfd"),
            "cat" => flags_ok(rest, "nbs"),
            "head" | "tail" => rest.iter().all(|w| {
                !w.starts_with('-') || w[1..].chars().all(|c| c.is_ascii_digit()) || *w == "-n"
            }),
            "grep" => flags_ok(rest, "rnilvwcohi"),
            "wc" => flags_ok(rest, "lwcm"),
            "du" => flags_ok(rest, "shcdk"),
            "df" => flags_ok(rest, "hti"),
            "stat" | "pwd" | "date" | "echo" | "touch" => flags_ok(rest, ""),
            "mkdir" => flags_ok(rest, "p"),
            "git" => git_ok(rest),
            _ => false,
        };
        if !ok {
            return Some("FRIDAY doesn't know this command to be safe");
        }
    }
    None
}

/// Programs that read, copy or send the files they are given.
const READERS: [&str; 14] = [
    "cat", "less", "more", "head", "tail", "cp", "scp", "curl", "rsync", "grep", "bat", "tac",
    "strings", "base64",
];

pub const SECRET_REASON: &str = "this file may hold a secret";

/// Whether `path` is a file likely to hold secrets (keys, tokens, saved
/// logins, history); the reason, or `None`. Judged on the path's words after
/// `..` and `\` are resolved and case is ignored. Reading one asks first.
pub fn is_secret_path(path: &Path) -> Option<&'static str> {
    let norm = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let mut parts: Vec<&str> = Vec::new();
    for p in norm.split('/') {
        match p {
            "" | "." | "~" => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let joined = format!("/{}", parts.join("/"));
    let name = *parts.last()?;
    const DIRS: [&str; 21] = [
        "/.ssh/",
        "/.gnupg/",
        "/.aws/",
        "/.config/gcloud/",
        "/.password-store/",
        "/.local/share/gopass/",
        "/.config/keepassxc/",
        "/.config/bitwarden/",
        "/.config/1password/",
        "/.mozilla/",
        "/.zen/",
        "/.config/google-chrome/",
        "/.config/chromium/",
        "/.config/bravesoftware/",
        "/.config/microsoft-edge/",
        "/appdata/local/google/chrome/user data/",
        "/appdata/local/microsoft/edge/user data/",
        "/appdata/local/bravesoftware/",
        "/appdata/roaming/mozilla/",
        "/appdata/roaming/gnupg/",
        "/appdata/roaming/bitwarden/",
    ];
    if DIRS.iter().any(|d| joined.contains(d)) || joined.ends_with("/.kube/config") {
        return Some(SECRET_REASON);
    }
    const NAMES: [&str; 17] = [
        ".netrc",
        "_netrc",
        ".git-credentials",
        ".env",
        "key4.db",
        "login data",
        "cookies",
        "cookies.sqlite",
        "logins.json",
        ".bash_history",
        ".zsh_history",
        ".python_history",
        "fish_history",
        ".psql_history",
        ".mysql_history",
        ".node_repl_history",
        "consolehost_history.txt",
    ];
    if NAMES.contains(&name) || name.starts_with(".env.") {
        return Some(SECRET_REASON);
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e);
    if matches!(ext, Some("pem" | "key" | "p12" | "pfx" | "kdbx")) {
        return Some(SECRET_REASON);
    }
    // FRIDAY's own key files.
    let own = joined.contains("/.config/friday/")
        || joined.contains("/appdata/local/friday/")
        || joined.contains("/appdata/roaming/friday/");
    if own
        && ["key", "token", "secret", "credential"]
            .iter()
            .any(|w| name.contains(w))
    {
        return Some(SECRET_REASON);
    }
    None
}

/// A word made only of characters that mean nothing special to a shell.
fn plain(w: &str) -> bool {
    w.chars()
        .all(|c| c.is_ascii_alphanumeric() || "._/~:@%+=,-".contains(c))
}

/// Every flag is a short bundle of letters from `allowed` (`-la`).
fn flags_ok(rest: &[&str], allowed: &str) -> bool {
    rest.iter().all(|w| {
        !w.starts_with('-')
            || (w.len() > 1 && !w.starts_with("--") && w[1..].chars().all(|c| allowed.contains(c)))
    })
}

/// A git command that only looks, stages, commits, makes a branch or switches
/// to one: no flag that writes elsewhere, runs a program, forces or rewrites.
fn git_ok(rest: &[&str]) -> bool {
    let Some((sub, args)) = rest.split_first() else {
        return false;
    };
    let safe_long = [
        "--stat",
        "--oneline",
        "--short",
        "--cached",
        "--staged",
        "--name-only",
        "--name-status",
        "--graph",
        "--decorate",
        "--all",
        "--porcelain",
    ];
    let flags_safe = |extra: &str| {
        args.iter().all(|w| {
            !w.starts_with('-')
                || safe_long.contains(w)
                || (w.len() > 1
                    && !w.starts_with("--")
                    && w[1..]
                        .chars()
                        .all(|c| extra.contains(c) || c.is_ascii_digit()))
        })
    };
    match *sub {
        "status" | "log" | "diff" | "show" => flags_safe("sbvn"),
        "add" => args
            .iter()
            .all(|w| !w.starts_with('-') || *w == "-a" || *w == "--all"),
        // A message needs quotes, which ask; `-m` alone is not enough here.
        "commit" => false,
        // A new branch or a plain listing; no flag at all.
        "branch" | "switch" => args.iter().all(|w| !w.starts_with('-')),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_and_harmless_creates_run_without_an_inverse() {
        for ok in [
            "ls -la | head -5",
            "git status",
            "mkdir -p out",
            "touch a.txt",
            "git add src",
            "git branch topic",
            "git switch topic",
        ] {
            assert!(has_inverse_or_reads("terminal", ok), "{ok}");
        }
        for no in [
            "echo hi > notes.txt",
            "cat a < b",
            "ls $(rm x)",
            "mkdir out && curl example.com",
            "git branch -D old",
            "git switch -f main",
            "touch a; rm a",
            "chmod 600 a.txt",
            "kill 1234",
        ] {
            assert!(!has_inverse_or_reads("terminal", no), "{no}");
        }
        assert!(has_inverse_or_reads("windows.open", "open notepad"));
        assert!(!has_inverse_or_reads("mcp", "anything"));
    }

    #[test]
    fn secret_paths_are_told_from_ordinary_ones() {
        for p in [
            "~/.ssh/id_ed25519",
            "/home/u/.gnupg/private-keys-v1.d/a.key",
            "/home/u/.aws/credentials",
            "/home/u/.config/gcloud/credentials.db",
            "~/.kube/config",
            "~/.netrc",
            "/home/u/.git-credentials",
            "/home/u/proj/.env",
            "/home/u/proj/.env.production",
            "/home/u/certs/server.PEM",
            "/home/u/a.key",
            "/home/u/a.p12",
            "/home/u/vault.kdbx",
            "/home/u/.mozilla/firefox/x.default/key4.db",
            "/home/u/.config/google-chrome/Default/Login Data",
            "/home/u/.password-store/mail.gpg",
            "/home/u/.config/friday/openrouter.key",
            "/home/u/.config/friday/api-token",
            "/home/u/.bash_history",
            "/home/u/.local/share/fish/fish_history",
            "/home/u/notes/../.ssh/config",
            "C:\\Users\\u\\.ssh\\id_rsa",
            "C:\\Users\\u\\AppData\\Local\\Google\\Chrome\\User Data\\Default\\Cookies",
        ] {
            assert!(is_secret_path(Path::new(p)).is_some(), "{p}");
        }
        for p in [
            "~/.config/fish/config.fish",
            "~/Documents/notes.txt",
            "/home/u/secret_santa.txt",
            "/home/u/proj/environment.md",
            "/home/u/.config/friday/settings.json",
            "/home/u/proj/src/main.rs",
            "/home/u/.ssh/../Documents/a.txt",
        ] {
            assert!(is_secret_path(Path::new(p)).is_none(), "{p}");
        }
    }

    #[test]
    fn reading_a_secret_is_a_stop_at_every_level_and_in_commands() {
        assert_eq!(
            hard_stop("filesystem.read", "read ~/.aws/credentials"),
            Some(SECRET_REASON)
        );
        assert_eq!(hard_stop("filesystem.read", "read ~/notes.txt"), None);
        for c in [
            "cat ~/.ssh/id_rsa",
            "head -5 .env",
            "tail /home/u/.bash_history",
            "less ~/.netrc",
        ] {
            assert_eq!(command_stop(c), Some(SECRET_REASON), "{c}");
        }
        assert_eq!(command_stop("cat notes.txt"), None);
    }

    #[test]
    fn a_package_manager_that_fetches_from_a_mirror_is_named_and_the_rest_are_not() {
        for (cmd, prog) in [
            ("pacman -S htop", "pacman"),
            ("pacman -Sy", "pacman"),
            ("sudo pacman -Syu", "pacman"),
            ("sudo pacman -Syyu --noconfirm", "pacman"),
            ("pacman --noconfirm -S htop", "pacman"),
            ("pacman --sync htop", "pacman"),
            ("pacman -U htop.pkg.tar.zst", "pacman"),
            ("pacman -Fy", "pacman"),
            ("sudo -n /usr/bin/apt install x", "apt"),
            ("PACMAN -S x", "pacman"),
            ("yay", "yay"),
            ("yay htop", "yay"),
            ("yay -S htop", "yay"),
            ("yay -Syu", "yay"),
            ("paru -Sua", "paru"),
            ("paru --sysupgrade", "paru"),
            ("apt install x", "apt"),
            ("apt-get update", "apt-get"),
            ("apt upgrade -y", "apt"),
            ("apt dist-upgrade", "apt"),
            ("aptitude install x", "aptitude"),
            ("dnf install x", "dnf"),
            ("yum update", "yum"),
            ("dnf upgrade", "dnf"),
            ("zypper install x", "zypper"),
            ("zypper update", "zypper"),
            ("zypper dup", "zypper"),
            ("apk add x", "apk"),
            ("apk update", "apk"),
            ("apk upgrade", "apk"),
            ("winget install foo", "winget"),
            ("winget upgrade --all", "winget"),
            ("C:\\Tools\\choco.exe install x", "choco"),
            ("choco upgrade all", "choco"),
            ("C:\\Tools\\scoop.exe install x", "scoop"),
            ("scoop update *", "scoop"),
            ("brew install x", "brew"),
            ("brew upgrade", "brew"),
            ("brew update", "brew"),
            ("flatpak install flathub x", "flatpak"),
            ("flatpak update", "flatpak"),
            ("snap install x", "snap"),
            ("snap refresh", "snap"),
            ("cd /tmp && pip install requests", "pip"),
            ("pip3 install requests", "pip3"),
            ("pipx install x", "pipx"),
            ("uv pip install x", "uv"),
            ("uv add x", "uv"),
            ("uv sync", "uv"),
            ("echo hi | npm i", "npm"),
            ("npm install", "npm"),
            ("npm add x", "npm"),
            ("pnpm install", "pnpm"),
            ("pnpm add x", "pnpm"),
            ("yarn install", "yarn"),
            ("yarn add x", "yarn"),
            ("yarn", "yarn"),
            ("bun install", "bun"),
            ("bun add x", "bun"),
            ("bun i", "bun"),
            ("cargo install ripgrep", "cargo"),
            ("cargo +nightly install ripgrep", "cargo"),
            ("cargo add serde", "cargo"),
            ("cargo fetch", "cargo"),
            ("cargo update", "cargo"),
            ("go get example.com/x", "go"),
            ("go install example.com/x@latest", "go"),
            ("go mod download", "go"),
            ("gem install x", "gem"),
            ("nix-env -i hello", "nix-env"),
            ("nix-env -iA nixpkgs.hello", "nix-env"),
            ("nix profile install nixpkgs#hello", "nix"),
            ("conda install x", "conda"),
            ("conda update x", "conda"),
            ("mamba install x", "mamba"),
        ] {
            assert_eq!(package_manager_started(cmd).as_deref(), Some(prog), "{cmd}");
        }
        for cmd in [
            "ls -la",
            "git status",
            "git clone https://example.com/x.git",
            "echo pacman",
            "echo pacman -S x",
            "cat pip.txt",
            "touch apt",
            // Builds and runs keep working.
            "cargo build",
            "cargo build --release",
            "cargo test -p x",
            "cargo check",
            "cargo run",
            "cargo clippy",
            "cargo fmt",
            "go build ./...",
            "go test ./...",
            "go run .",
            "go vet ./...",
            "yarn build",
            "yarn run dev",
            "yarn --version",
            "npm run build",
            "npm test",
            "npm ls",
            "npm uninstall x",
            "pnpm run build",
            "pnpm test",
            "bun run dev",
            "bun test",
            // Read-only queries and removals.
            "pacman -Q",
            "pacman -Qs foo",
            "pacman -Ss foo",
            "pacman -Si foo",
            "pacman -Sl",
            "pacman -Sc",
            "pacman -R foo",
            "pacman -Rns foo",
            "yay -Qs foo",
            "yay -Ss foo",
            "yay -Si foo",
            "yay -Q",
            "yay --version",
            "paru -Qi foo",
            "apt search x",
            "apt list --installed",
            "apt show x",
            "apt remove x",
            "dnf search x",
            "dnf list",
            "zypper search x",
            "apk search x",
            "apk info",
            "winget list",
            "winget search x",
            "choco list",
            "scoop list",
            "brew list",
            "brew info x",
            "flatpak list",
            "snap list",
            "pip list",
            "pip show x",
            "pip freeze",
            "pip uninstall x",
            "pipx list",
            "uv run x",
            "uv pip list",
            "cargo --version",
            "gem list",
            "nix-env -q",
            "nix-env -e hello",
            "nix build",
            "conda list",
            "mamba list",
        ] {
            assert_eq!(package_manager_started(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn a_confirmed_secret_read_is_allowed() {
        let mut gate = crate::goal_runner::ConfirmationGate {
            level: Some(Level::Act),
            ..Default::default()
        };
        assert!(gate
            .check_or_record("filesystem.read", "read ~/.aws/credentials")
            .is_err());
        assert!(gate.pending.is_some());
        gate.confirm = Some("read ~/.aws/credentials".into());
        assert!(gate
            .check_or_record("filesystem.read", "read ~/.aws/credentials")
            .is_ok());
    }

    #[test]
    fn a_new_file_where_code_runs_by_itself_is_a_stop_but_an_ordinary_one_is_not() {
        for p in [
            "/home/u/.config/autostart/x.desktop",
            "~/.config/systemd/user/x.service",
            "/home/u/proj/.git/hooks/pre-commit",
            "/home/u/.bashrc",
            "/home/u/.local/bin/ls",
            "/home/u/.config/hypr/extra.conf",
            "/home/u/notes/../.config/autostart/x.desktop",
            "C:\\Users\\u\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\x.bat",
            "/home/u/.ssh/authorized_keys",
        ] {
            assert!(
                hard_stop("filesystem.write", &format!("write {p}"))
                    .is_some_and(|r| r.contains("by itself")),
                "{p}"
            );
        }
        for p in [
            "/home/u/notes/todo.md",
            "/home/u/Documents/autostart-ideas.txt",
            "/home/u/.config/myapp/settings.json",
            "/tmp/friday-new-file",
        ] {
            assert!(
                hard_stop("filesystem.write", &format!("write {p}")).is_none(),
                "{p}"
            );
        }
    }

    #[test]
    fn the_notice_is_throttled_and_short() {
        let now = std::time::Instant::now();
        let secs = std::time::Duration::from_secs;
        assert!(tell_due(None, now));
        assert!(!tell_due(Some(now), now + secs(3)));
        assert!(tell_due(Some(now), now + secs(9)));
        let long = "x".repeat(500);
        assert!(tell_text(&long).len() < 250);
        assert!(tell_text("mkdir -p out").contains("mkdir -p out"));
    }

    #[test]
    fn levels_default_to_do_and_tell() {
        assert_eq!(level_from(None), Level::Act);
        assert_eq!(level_from(Some("ask-risky")), Level::AskRisky);
        assert_eq!(level_from(Some("act")), Level::Act);
        assert_eq!(level_from(Some("ask-all")), Level::AskAll);
        assert_eq!(level_from(Some("nonsense")), Level::Act);
    }

    #[test]
    fn the_four_stops_are_stops() {
        for cmd in [
            "sudo pacman -Syu",
            "pacman -S firefox",
            "pip install requests",
            "cargo install ripgrep",
            "rm -rf build",
            "mv a b",
            "git push origin main",
            "git reset --hard HEAD~1",
            "git branch -D old",
            "curl -X POST https://example.com -d x",
            "mail -s hi a@example.com",
            "echo hi > notes.txt",
            "ls && rm x",
            "find . -delete",
            "find . -fprint out.txt",
            "find . \"-delete\"",
            "cat <(rm x)",
            "git stash drop",
            "git branch -m old new",
            "git commit --amend",
            "git -c core.pager=sh log",
            "git diff --ext-cmd=sh",
            "git diff --output=notes.txt",
            "git switch -C topic",
            "git branch \"-d\" old",
            "git branch -dr origin/main",
            "rg --pre ./x foo .",
            "ls *",
            "echo $HOME",
            "date -s tomorrow",
        ] {
            assert!(command_stop(cmd).is_some(), "{cmd} should stop");
        }
    }

    #[test]
    fn a_granted_forge_read_is_the_only_thing_the_forge_gate_lets_past_the_blanket_stop() {
        use crate::forge::{read_ok_with, Class};
        let g = crate::forge_caps::Grants {
            version: 1,
            grants: vec![crate::forge_caps::Grant {
                cap: "forge.read".into(),
                by: "person".into(),
                host: "github.com".into(),
                repo: String::new(),
                created: 1,
                expires: 0,
            }],
        };
        let gate = |c: &str| terminal_stop(c, |x| read_ok_with(x, true, false, &g, 5));
        assert_eq!(gate("gh pr list"), None);
        assert_eq!(gate("gh pr view 3 --json title"), None);
        for c in [
            "gh pr merge 3",
            "gh pr list; rm -rf x",
            "gh api -X DELETE repos/example-org/demo",
            "gh pr checkout 3",
            "glab mr list",
            "gh frobnicate",
        ] {
            assert_eq!(gate(c), command_stop(c), "{c}");
            assert!(gate(c).is_some(), "{c}");
        }
        assert_eq!(crate::forge::classify_line("gh pr list"), Class::Read);
        // With nothing granted the answer is the old one.
        for c in ["gh pr list", "gh pr view 3"] {
            assert_eq!(terminal_stop(c, |_| false), command_stop(c));
        }
    }

    #[test]
    fn what_can_be_taken_back_runs() {
        for cmd in [
            "ls -la",
            "mkdir -p out",
            "touch a.txt",
            "git status",
            "git add -A",
            "git switch topic",
            "git branch topic",
            "git log --oneline -5",
            "git diff --stat",
            "grep -rn foo src | head -20",
            "cat README.md",
            "pwd && ls",
        ] {
            assert_eq!(command_stop(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn windows_delete_commands_are_named_as_deleting() {
        for cmd in [
            "del /f /q \"C:\\x\\a.txt\"",
            "rmdir /s /q C:/x",
            "erase C:/x/a.txt",
        ] {
            assert_eq!(
                command_stop(cmd),
                Some("it can delete or overwrite files"),
                "{cmd}"
            );
        }
    }

    #[test]
    fn an_unknown_program_or_tool_asks() {
        assert!(command_stop("./deploy.sh").is_some());
        assert!(command_stop("python3 x.py").is_some());
        assert!(hard_stop("system", "install firefox").is_some());
        assert!(hard_stop("mcp", "mail.send").is_some());
        assert!(hard_stop("never-heard-of-it", "x").is_some());
    }

    #[test]
    fn a_new_file_is_fine_and_an_existing_one_is_a_stop() {
        let d = std::env::temp_dir().join(format!("autonomy-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let there = d.join("a.txt");
        std::fs::write(&there, "x").unwrap();
        let new = d.join("b.txt");
        assert!(hard_stop("filesystem.write", &format!("write {}", there.display())).is_some());
        assert_eq!(
            hard_stop("filesystem.write", &format!("write {}", new.display())),
            None
        );
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn postcondition_checks_each_create_kind() {
        let d = std::env::temp_dir().join(format!("friday-post-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let nogit = |_: &Path, _: &[&str]| None;
        let p = |c: &str| postcondition(c, Some(&d), &nogit);
        // mkdir: there, then gone (removed between action and check).
        std::fs::create_dir(d.join("a")).unwrap();
        assert!(matches!(p("mkdir a"), Post::Proof(_)));
        assert!(matches!(p("mkdir -p a"), Post::Proof(_)));
        std::fs::remove_dir(d.join("a")).unwrap();
        assert_eq!(
            p("mkdir a"),
            Post::Failed("I ran mkdir but the folder is not there".into())
        );
        // touch: a file there, then gone.
        std::fs::write(d.join("f"), "").unwrap();
        assert!(matches!(p("touch f"), Post::Proof(_)));
        std::fs::remove_file(d.join("f")).unwrap();
        assert!(matches!(p("touch f"), Post::Failed(_)));
        // git switch / branch, with an injected git.
        let on = |b: &'static str| move |_: &Path, _: &[&str]| Some(b.to_string());
        assert!(matches!(
            postcondition("git switch dev", Some(&d), &on("dev")),
            Post::Proof(_)
        ));
        assert_eq!(
            postcondition("git switch dev", Some(&d), &on("main")),
            Post::Failed("I ran git switch but the current branch is not the target".into())
        );
        assert!(matches!(
            postcondition("git branch x", Some(&d), &on("sha")),
            Post::Proof(_)
        ));
        assert!(matches!(
            postcondition("git branch x", Some(&d), &nogit),
            Post::Failed(_)
        ));
        // Not checkable: stays unchecked.
        for c in [
            "git add .",
            "mkdir 'a b'",
            "mkdir -m 700 a",
            "ls",
            "mkdir a*",
            "touch ~/x",
        ] {
            assert_eq!(p(c), Post::Unchecked, "{c}");
        }
        // No folder known: a relative path is not guessed, an absolute one is.
        assert_eq!(postcondition("mkdir a", None, &nogit), Post::Unchecked);
        // An absolute path is a Unix form: the act level and its allowlist run on
        // Linux, and a Windows temp path (drive letter, backslashes) is not one.
        #[cfg(unix)]
        {
            std::fs::create_dir(d.join("abs")).unwrap();
            let abs = format!("mkdir {}", d.join("abs").display());
            assert!(matches!(postcondition(&abs, None, &nogit), Post::Proof(_)));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn closing_a_window_is_a_stop_moving_one_is_not() {
        assert!(hard_stop("desktop", "close_window {\"target\":\"kate\"}").is_some());
        assert!(hard_stop("desktop", "desktop ui_click {\"label\":\"Delete\"}").is_some());
        assert_eq!(
            hard_stop("desktop", "move_window {\"target\":\"kate\"}"),
            None
        );
        assert_eq!(hard_stop("windows.open", "open notepad"), None);
    }
}
