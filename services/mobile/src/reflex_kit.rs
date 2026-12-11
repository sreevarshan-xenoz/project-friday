//! The reflex starter kit (`docs/roadmap/proactive.md`, the roundtable's list: the
//! first ten): built-in templates the person adds by name,
//! `friday reflex kit list | add <name> | remove <name>`. Each one makes an ordinary
//! rule (created by the person, origin `starter kit`) that starts in shadow for 7
//! days unless `--now` is given, so stats, the landfill review, `friday reflex why`
//! and backoff all apply. None needs a model or a new integration, and none sends,
//! spends or deletes. Adding needs a person at a terminal.
//!
//! 1. `space-hogs`: when the disk is nearly full, list what takes room, ranked,
//!    with the exact command for each. It only lists; the commands are yours.
//! 2. `backup-freshness`: each morning, tell once when FRIDAY's own backup (or a
//!    folder or file you name) is older than its limit; the same line is in the
//!    morning digest. It never runs a backup.
//! 3. `canary`: decoy files with random names, placed in a folder you name (never
//!    your home folder itself), watched by the files source. Any change, rename or
//!    removal is a critical tell; with `--freeze` reflexes, goals and standing tasks
//!    are also paused until you turn them on. Nothing is deleted or restored.
//! 4. `guard-explainer`: when a `friday guard` check starts failing, a card with the
//!    last 40 lines of its output (secrets masked, capped) and the `git diff --stat`
//!    of the folder if it is a repository.
//! 5. `downloads-tidy`: the first new file in Downloads shows the `friday tidy`
//!    preview as a card; after your yes each new file is moved into its kind's
//!    folder (a taken name gets a number) and you are told; `friday tidy undo` puts
//!    them back. Partial downloads are never touched.
//!
//! 6. `waiting-on`: mail you sent that got no reply in N days (3 by default), one
//!    line each in the morning digest and nothing else (`reflex_kit/waiting.rs`).
//! 7. `meeting-prep`: half an hour before a calendar event a short pack (title,
//!    attendee domains, the last three mail subjects from them, open forge items
//!    that mention the title), shown as one card ten minutes before
//!    (`reflex_kit/meeting.rs`).
//! 8. `open-loops`: a "finish or drop" list in the morning digest of what was
//!    started and not finished; nothing is closed (`reflex_kit/loops.rs`).
//! 9. `bill-dates`: a bill the sorter read a date from, in the digest from 3 days
//!    before and as one card on the day; never pays (`reflex_kit/bills.rs`).
//! 10. `ci-red-triage`: a separate git worktree at the commit of a failing PR in a
//!     repo you listed, with a note on the failing check and the command to start
//!     an agent there; removed when the check passes or after 7 days, and only if
//!     nothing in it changed (`reflex_kit/ci.rs`).
//!
//! A template's work is a registered local hook of the `prepare` reaction
//! ([`run`]): no model, no network. `friday guard` publishes the `guard failed`
//! event the fourth one waits for.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::reflex::{
    self, name_of, Env, Event, HookOut, Level, Rule, State, Test, Then, Value, When, ORIGIN_KIT,
};
use crate::reflex_run::CliEnv;

const KIT_FILE: &str = "reflex-kit.json";
const NOTES: &str = "reflex-notes";
const GUARD_DIR: &str = "guard-fails";
const DAY: i64 = 86_400;
/// A place has to hold this much to be listed by `space-hogs`.
const MIN_HOG: u64 = 50_000_000;
const HOGS_SHOWN: usize = 8;
const OLD_DAYS: i64 = 30;
/// The longest a hook's one-line answer in a notice may be.
const LINE_MAX: usize = 300;
const TAIL_LINES: usize = 40;
const TAIL_LINE_MAX: usize = 200;
/// `meeting-prep` makes its pack this long before the meeting.
pub const PREP_MINUTES: i64 = 30;
/// How many lines of a failing CI log `ci-red-triage` keeps.
pub const CI_LINES: usize = 5;

mod bills;
mod ci;
mod loops;
mod meeting;
mod waiting;

pub use ci::{keep_ci_details, sweep_ci};
pub use meeting::{prep_wanted, prepare_meetings};

// ---- the table ----------------------------------------------------------------

pub struct Template {
    pub name: &'static str,
    /// What the rule does, in a sentence.
    pub description: &'static str,
    /// One line on why it is worth having.
    pub why: &'static str,
    /// What it never does.
    pub never: &'static str,
    pub source: &'static str,
    pub kind: &'static str,
    /// The `prepare` hook it runs; none means a plain `tell`.
    pub hook: Option<&'static str>,
    pub cooldown_secs: i64,
    pub daily_cap: u32,
    /// How old an event may be before the rule leaves it alone (0: the source's default).
    pub max_age_secs: i64,
}

pub const TEMPLATES: [Template; 10] = [
    Template {
        name: "space-hogs",
        description: "When the home disk is nearly full, list what takes the room, largest first: package caches, cargo target folders, node_modules untouched for 30 days, old ISOs and VM disks in Downloads, the trash and the journal, each with its size and the exact command you could run.",
        why: "The full-disk alarm says the disk is full; this says what to do about it.",
        never: "deletes anything: the list is read-only and every command is yours to run",
        source: "system",
        kind: "disk-low",
        hook: Some("space-hogs"),
        cooldown_secs: 12 * 3600,
        daily_cap: 1,
        max_age_secs: 0,
    },
    Template {
        name: "backup-freshness",
        description: "Each morning, tell once when FRIDAY's own backup (friday backup, friday backup github) or a folder or file you name (--path <folder-or-file> --max-age 7d) is older than its limit, with the last good time; the same line is in the morning digest.",
        why: "A backup that quietly stopped is found when you need it, unless something looks.",
        never: "runs a backup by itself, and never says it twice for the same stale backup",
        source: "clock",
        kind: "day-part",
        hook: Some("backup-freshness"),
        cooldown_secs: 20 * 3600,
        daily_cap: 1,
        max_age_secs: 12 * 3600,
    },
    Template {
        name: "canary",
        description: "Plants small decoy files with random names in a folder you name (--in <folder>, never your home folder itself) and tells you at once, as critical, when one is changed, renamed or removed; --freeze also pauses reflexes, goals and standing tasks until you turn them back on.",
        why: "Something that rewrites or wipes files shows up in a decoy before it reaches the files you care about.",
        never: "deletes or restores a file, and never touches anything but its own decoys",
        source: "files",
        kind: "canary-changed",
        hook: None,
        cooldown_secs: 0,
        daily_cap: 10,
        max_age_secs: DAY,
    },
    Template {
        name: "guard-explainer",
        description: "When a friday guard check starts failing, prepares a card with the last 40 lines of the check's output (secrets masked, capped) and the git diff --stat of its folder if that is a repository, and tells you where it is.",
        why: "A failing build comes with what it said and what changed, not just the fact that it failed.",
        never: "uses a model, changes any file of yours or runs anything but the check you already set",
        source: "guard",
        kind: "failed",
        hook: Some("guard-explainer"),
        cooldown_secs: 600,
        daily_cap: 10,
        max_age_secs: 6 * 3600,
    },
    Template {
        name: "downloads-tidy",
        description: "A new file in Downloads (or --folder <folder>): the first time one card shows what friday tidy would move and asks (yes, not now, never); after a yes each new finished file is moved into the folder for its kind and you are told. friday tidy undo puts them back.",
        why: "Downloads stays usable without you sorting it.",
        never: "deletes or overwrites (a taken name gets a number), touches a download that is not finished, or moves a file of a kind it does not know",
        source: "files",
        kind: "new-file",
        hook: Some("downloads-tidy"),
        cooldown_secs: 0,
        daily_cap: 50,
        max_age_secs: 0,
    },
    Template {
        name: "waiting-on",
        description: "Each morning, adds one line to the morning digest for each mail you sent that has had no reply for 3 days (--days 3): \"no reply in 4 days from <domain>: <subject>\". It reads only the headers of your Sent folder (the folder has to be one you granted with friday mail connect) and shows only in the digest.",
        why: "A question you sent that nobody answered is easy to forget.",
        never: "reads a mail body, shows a card or notice of its own, or writes a nudge for you (you can ask for a draft: friday mail draft)",
        source: "clock",
        kind: "day-part",
        hook: Some("waiting-on"),
        cooldown_secs: 20 * 3600,
        daily_cap: 1,
        max_age_secs: 12 * 3600,
    },
    Template {
        name: "meeting-prep",
        description: "Half an hour before a meeting from your calendar files, prepares a short pack: its title and time, the company domains of the attendees (never their addresses), the last three mail subjects from those domains, and open GitHub or GitLab items that mention the title's words; ten minutes before, one card shows it.",
        why: "You walk into the meeting with the last mail and the open review in front of you.",
        never: "joins, accepts, declines or replies to anything, shows an address, or uses a model",
        source: "calendar",
        kind: "starts-soon",
        hook: Some("meeting-prep"),
        cooldown_secs: 0,
        daily_cap: 10,
        max_age_secs: 0,
    },
    Template {
        name: "open-loops",
        description: "Each morning, adds a \"finish or drop\" list to the morning digest of what was started and not finished: steps held at a hard stop, missions waiting, steps that did not complete, coding agents waiting for you, and reply drafts saved over 3 days ago, each with the command to finish it and the one to drop it.",
        why: "Things you started stay in sight until you finish them or say you will not.",
        never: "closes, answers, sends or deletes any of them: dropping one is a command you run",
        source: "clock",
        kind: "day-part",
        hook: Some("open-loops"),
        cooldown_secs: 20 * 3600,
        daily_cap: 1,
        max_age_secs: 12 * 3600,
    },
    Template {
        name: "bill-dates",
        description: "From the mail the sorter called a bill with a due date: a line in the morning digest from 3 days before it is due, and one card on the due day, each saying \"as read from the mail from <domain>\".",
        why: "A due date that was only read from a mail is easy to miss.",
        never: "pays anything (spending always asks), opens a link or replies",
        source: "clock",
        kind: "day-part",
        hook: Some("bill-dates"),
        cooldown_secs: 20 * 3600,
        daily_cap: 1,
        max_age_secs: 12 * 3600,
    },
    Template {
        name: "ci-red-triage",
        description: "When a check fails on a PR of yours in a repo you listed (--repo <path>), makes a separate git worktree at that PR's commit in FRIDAY's own folder and leaves a note with the failing check, the first lines of its log (secrets masked) and the command to start an agent there; told once per failing check per commit. The worktree is removed when the check passes or after 7 days, and only if nothing in it changed.",
        why: "The fix starts from the commit that failed, in a clean place.",
        never: "touches your working checkout, starts an agent by itself, or removes a worktree that has changes",
        source: "forge",
        kind: "ci-failed",
        hook: Some("ci-red-triage"),
        cooldown_secs: 0,
        daily_cap: 10,
        max_age_secs: 0,
    },
];

fn template(name: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.name == name)
}

// ---- the kit's settings -------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupSpec {
    /// A folder or file the person named; none means FRIDAY's own backups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub max_age_secs: i64,
}

/// A repo the person listed for `ci-red-triage`: the folder, and the
/// `owner/repo` the forge calls it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CiRepo {
    pub path: String,
    pub slug: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kit {
    #[serde(default)]
    backup: Option<BackupSpec>,
    /// `waiting-on`: days without a reply before a mail is listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waiting_days: Option<i64>,
    /// `ci-red-triage`: the repos it may make a worktree for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ci_repos: Vec<CiRepo>,
}

fn load_kit(config_dir: &Path) -> Kit {
    std::fs::read_to_string(config_dir.join(KIT_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_kit(config_dir: &Path, kit: &Kit) -> Result<(), String> {
    let text = serde_json::to_string_pretty(kit).map_err(|e| e.to_string())?;
    reflex::write_atomic(&config_dir.join(KIT_FILE), text.as_bytes())
        .map_err(|e| format!("couldn't save {KIT_FILE}: {e}"))
}

// ---- where things are ---------------------------------------------------------

/// The places the hooks look. Real ones come from the environment; a test names
/// its own temporary folders.
#[derive(Debug, Clone)]
pub struct Roots {
    pub home: PathBuf,
    pub downloads: Option<PathBuf>,
    /// Where `friday backup` puts its folders.
    pub backup_parent: PathBuf,
    /// The encrypted file `friday backup github` makes, when that is set up.
    pub github_file: Option<PathBuf>,
    /// Package caches: what it is, where, the command that clears it.
    pub caches: Vec<(String, PathBuf, String)>,
    pub journal: Option<PathBuf>,
}

impl Roots {
    fn real(config_dir: &Path) -> Roots {
        let home = reflex_home().unwrap_or_default();
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        let cache = |what: &str, p: PathBuf, cmd: &str| (what.to_string(), p, cmd.to_string());
        Roots {
            downloads: crate::standing::downloads_dir(),
            backup_parent: crate::backup::default_parent(),
            github_file: config_dir
                .join("backup-github")
                .is_file()
                .then(|| data.join("friday/backup-github/friday-backup.tar.gz.age")),
            caches: vec![
                cache(
                    "pacman package cache",
                    "/var/cache/pacman/pkg".into(),
                    "sudo paccache -r",
                ),
                cache(
                    "apt package cache",
                    "/var/cache/apt/archives".into(),
                    "sudo apt clean",
                ),
                cache("yay build cache", home.join(".cache/yay"), "yay -Sc"),
                cache("paru build cache", home.join(".cache/paru"), "paru -Sc"),
                cache("pip cache", home.join(".cache/pip"), "pip cache purge"),
                cache(
                    "npm cache",
                    home.join(".npm/_cacache"),
                    "npm cache clean --force",
                ),
            ],
            journal: Some("/var/log/journal".into()),
            home,
        }
    }
}

fn reflex_home() -> Option<PathBuf> {
    crate::reflex_sources::home_dir()
}

#[cfg(test)]
pub(crate) static TEST_ROOTS: std::sync::Mutex<Option<Roots>> = std::sync::Mutex::new(None);

fn roots(config_dir: &Path) -> Roots {
    #[cfg(test)]
    if let Some(r) = TEST_ROOTS.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return r;
    }
    Roots::real(config_dir)
}

// ---- text helpers -------------------------------------------------------------

/// Whether the person added this kit reflex and it is on (not in shadow, off,
/// never or suggested): what the digest's lines wait for.
fn kit_rule_on(config_dir: &Path, id: &str) -> bool {
    reflex::load_rules(config_dir)
        .rules
        .iter()
        .any(|r| r.id == id && r.origin == ORIGIN_KIT && r.state == State::On)
}

/// A subject or a title as it may be shown: one masked line of at most `max`
/// characters, and a link in it is only the word "link" (nothing here opens one).
fn plain_text(raw: &str, max: usize) -> String {
    let words: Vec<&str> = raw
        .split_whitespace()
        .map(|w| {
            if w.contains("://") || w.to_ascii_lowercase().starts_with("www.") {
                "[link]"
            } else {
                w
            }
        })
        .collect();
    name_of(&words.join(" "), max)
}

/// The domain of an address, if it is a plain one; nothing else of it.
fn domain_only(addr: &str) -> Option<String> {
    let domain = addr
        .rsplit_once('@')?
        .1
        .trim()
        .trim_end_matches('>')
        .to_ascii_lowercase();
    let ok = domain.len() <= 60
        && domain.contains('.')
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    ok.then_some(domain)
}

/// "1 day" or "4 days".
fn days_text(n: i64) -> String {
    format!("{n} day{}", if n == 1 { "" } else { "s" })
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

fn when_text(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn span_text(secs: i64) -> String {
    match secs.max(0) {
        s if s >= DAY => format!("{} day{}", s / DAY, if s / DAY == 1 { "" } else { "s" }),
        s => format!(
            "{} hour{}",
            (s / 3600).max(1),
            if s / 3600 <= 1 { "" } else { "s" }
        ),
    }
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A path as it may be shown: `~` for the home folder, one masked line. `None`
/// for a name that has a control or hidden character in it (it is left out).
fn shown(p: &Path, home: &Path) -> Option<String> {
    let text = match p.strip_prefix(home) {
        Ok(rest) if !home.as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => p.display().to_string(),
    };
    let one = name_of(&text, 160);
    (one == text).then_some(one)
}

fn quoted(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "'\\''"))
}

/// Control sequences (colours) out of a command's output.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for n in it.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn new_note_path(state_dir: &Path, file: &str) -> PathBuf {
    state_dir.join(NOTES).join(file)
}

fn write_note(state_dir: &Path, file: &str, text: &str) -> Result<String, String> {
    let path = new_note_path(state_dir, file);
    reflex::write_atomic(&path, text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

// ---- hooks: what runs, no model, no network -----------------------------------

/// Whether a hook has something to do for this event. Asked before the
/// interruption budget is used or a card is shown, so a check that finds
/// nothing is silent and costs nothing.
pub fn wants(env: &Env, hook: &str, ev: &Event) -> bool {
    match hook {
        "backup-freshness" => {
            let roots = roots(env.config_dir);
            stale_now(env.config_dir, &roots, env.now)
                .is_some_and(|(s, _)| read_told(env.state_dir).as_deref() != Some(s.key().as_str()))
        }
        "downloads-tidy" => tidy_plan(env, ev).is_some(),
        "waiting-on" => waiting::wants(env),
        "meeting-prep" => meeting::wants(env, ev),
        "open-loops" => loops::wants(env),
        "bill-dates" => bills::wants(env),
        "ci-red-triage" => ci::wants(env, ev),
        _ => true,
    }
}

/// Hooks whose only result is lines in the morning digest: the reaction is
/// counted and written down, but no notice is shown and no interruption is used.
pub fn digest_only(hook: &str) -> bool {
    matches!(hook, "waiting-on" | "open-loops")
}

/// What a card for a rule with this hook adds to its words (the `friday tidy`
/// preview for `downloads-tidy`). Changes nothing.
pub fn preview(env: &Env, hook: &str, ev: &Event) -> Option<String> {
    if hook != "downloads-tidy" {
        return None;
    }
    let (_, dir) = tidy_plan(env, ev)?;
    let moves = crate::tidy::plan_skipping(&dir, env.now, &|n| canary_name(env.config_dir, n));
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for m in &moves {
        let k =
            m.to.parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        match kinds.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += 1,
            None => kinds.push((k, 1)),
        }
    }
    let what = if kinds.is_empty() {
        "Nothing older than a day is loose there now.".to_string()
    } else {
        format!(
            "friday tidy would move {} file(s) now: {}.",
            moves.len(),
            kinds
                .iter()
                .map(|(k, n)| format!("{n} into {k}/"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Some(format!(
        "Move N files by kind? {what} A yes means each new finished download is moved into the folder for its kind and you are told (a taken name gets a number, nothing is deleted or overwritten); friday tidy undo puts them back."
    ))
}

pub fn run(env: &Env, hook: &str, ev: &Event) -> Result<HookOut, String> {
    match hook {
        "space-hogs" => space_hogs(env),
        "backup-freshness" => backup_hook(env),
        "canary-freeze" => Ok(canary_freeze(env)),
        "guard-explainer" => guard_card(env, ev),
        "downloads-tidy" => tidy_hook(env, ev),
        "waiting-on" | "open-loops" => Ok(HookOut {
            quiet: true,
            ..HookOut::default()
        }),
        "meeting-prep" => meeting::hook(env, ev),
        "bill-dates" => bills::hook(env),
        "ci-red-triage" => ci::hook(env, ev),
        _ => Err(format!("no hook named {hook}")),
    }
}

// ---- 1. space-hogs ------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hog {
    pub size: u64,
    /// The scan stopped counting before the end: the real size is larger.
    pub more: bool,
    pub what: String,
    pub command: String,
}

/// Bytes under `path` (links are not followed), counting at most `budget` entries.
fn dir_size(path: &Path, budget: &mut u64) -> (u64, bool) {
    let mut total = 0u64;
    let Ok(rd) = std::fs::read_dir(path) else {
        return (0, false);
    };
    for e in rd.flatten() {
        if *budget == 0 {
            return (total, true);
        }
        *budget -= 1;
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            let (n, more) = dir_size(&e.path(), budget);
            total += n;
            if more {
                return (total, true);
            }
        } else if meta.is_file() {
            total += meta.len();
        }
    }
    (total, false)
}

const SIZE_BUDGET: u64 = 400_000;
const WALK_BUDGET: u64 = 60_000;
const WALK_DEPTH: usize = 6;
const OLD_ISO_EXT: [&str; 8] = ["iso", "qcow2", "img", "vdi", "vmdk", "vhd", "vhdx", "ova"];

fn mtime(p: &Path) -> i64 {
    std::fs::symlink_metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Cargo `target` and `node_modules` folders under `dir`, not going into either
/// (nor into a hidden folder), a bounded walk.
fn project_folders(dir: &Path, depth: usize, budget: &mut u64, out: &mut Vec<(PathBuf, bool)>) {
    if depth > WALK_DEPTH || *budget == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = e.path();
        if name == "node_modules" {
            out.push((path, false));
        } else if name == "target" {
            if dir.join("Cargo.toml").is_file() {
                out.push((path, true));
            }
        } else {
            project_folders(&path, depth + 1, budget, out);
        }
    }
}

/// What takes room and is safe to look at, largest first. Reads only; it never
/// changes a file.
pub fn scan_hogs(roots: &Roots, now: i64) -> Vec<Hog> {
    let mut hogs: Vec<Hog> = Vec::new();
    let mut add = |what: String, size: u64, more: bool, command: String| {
        if size >= MIN_HOG {
            hogs.push(Hog {
                size,
                more,
                what,
                command,
            });
        }
    };
    let home = &roots.home;
    for (what, path, command) in &roots.caches {
        let mut budget = SIZE_BUDGET;
        let (n, more) = dir_size(path, &mut budget);
        add(what.clone(), n, more, command.clone());
    }
    if let Some(j) = &roots.journal {
        let mut budget = SIZE_BUDGET;
        let (n, more) = dir_size(j, &mut budget);
        add(
            "systemd journal".into(),
            n,
            more,
            "sudo journalctl --vacuum-size=500M".into(),
        );
    }
    let trash = home.join(".local/share/Trash");
    let mut budget = SIZE_BUDGET;
    let (n, more) = dir_size(&trash, &mut budget);
    add("trash".into(), n, more, "gio trash --empty".into());

    let mut found = Vec::new();
    let mut walk = WALK_BUDGET;
    project_folders(home, 0, &mut walk, &mut found);
    for (path, is_target) in found {
        let Some(label) = shown(&path, home) else {
            continue;
        };
        if is_target {
            let Some(manifest) = path.parent().map(|p| p.join("Cargo.toml")) else {
                continue;
            };
            let mut budget = SIZE_BUDGET;
            let (n, more) = dir_size(&path, &mut budget);
            add(
                format!("cargo target folder: {label}"),
                n,
                more,
                format!("cargo clean --manifest-path {}", quoted(&manifest)),
            );
        } else {
            // Untouched: the folder, its install record and its project's package.json.
            let newest = [
                mtime(&path),
                mtime(&path.join(".package-lock.json")),
                path.parent().map_or(0, |p| mtime(&p.join("package.json"))),
            ]
            .into_iter()
            .max()
            .unwrap_or(0);
            if now - newest < OLD_DAYS * DAY {
                continue;
            }
            let mut budget = SIZE_BUDGET;
            let (n, more) = dir_size(&path, &mut budget);
            add(
                format!("node_modules untouched for {OLD_DAYS} days: {label}"),
                n,
                more,
                format!("rm -rf {}   (npm install brings it back)", quoted(&path)),
            );
        }
    }
    if let Some(dl) = &roots.downloads {
        for e in std::fs::read_dir(dl).into_iter().flatten().flatten() {
            let path = e.path();
            let ext = path
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file()
                || !OLD_ISO_EXT.contains(&ext.as_str())
                || now - mtime(&path) < OLD_DAYS * DAY
            {
                continue;
            }
            let Some(label) = shown(&path, home) else {
                continue;
            };
            add(
                format!("old disk image or VM disk: {label}"),
                meta.len(),
                false,
                format!(
                    "gio trash {}   (back until the trash is emptied)",
                    quoted(&path)
                ),
            );
        }
    }
    hogs.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.what.cmp(&b.what)));
    hogs
}

/// The card's text: the ranked list, with each command.
pub fn hogs_text(hogs: &[Hog]) -> String {
    let mut out = vec![
        "What takes room, largest first. FRIDAY only lists these: it never deletes anything, and every command below is yours to run (or not).".to_string(),
    ];
    if hogs.is_empty() {
        out.push(format!(
            "Nothing over {} stands out in the places it looks.",
            human(MIN_HOG)
        ));
    }
    for (i, h) in hogs.iter().take(HOGS_SHOWN).enumerate() {
        out.push(format!(
            "{}. {}{}  {}\n     {}",
            i + 1,
            if h.more { "at least " } else { "" },
            human(h.size),
            h.what,
            h.command
        ));
    }
    if hogs.len() > HOGS_SHOWN {
        out.push(format!("and {} smaller", hogs.len() - HOGS_SHOWN));
    }
    out.push(format!(
        "Looked at: package caches, cargo target folders, node_modules untouched for {OLD_DAYS} days, old ISOs and VM disks in Downloads, the trash, the journal. Anything under {} is not listed.",
        human(MIN_HOG)
    ));
    out.join("\n")
}

fn space_hogs(env: &Env) -> Result<HookOut, String> {
    let hogs = scan_hogs(&roots(env.config_dir), env.now);
    let path = write_note(env.state_dir, "space-hogs.txt", &(hogs_text(&hogs) + "\n"))?;
    let top: Vec<String> = hogs
        .iter()
        .take(3)
        .map(|h| {
            let w = h.what.split(':').next().unwrap_or(&h.what);
            format!("{w} {}", human(h.size))
        })
        .collect();
    let line = if top.is_empty() {
        format!("Nothing big stands out. Written to {path}.")
    } else {
        format!(
            "Largest: {}. Nothing was deleted; the list and the commands are in {path}.",
            top.join(", ")
        )
    };
    Ok(HookOut {
        made: Some(path),
        line: Some(clip(&line, LINE_MAX)),
        undo: None,
        plain: true,
        ..HookOut::default()
    })
}

// ---- 2. backup-freshness ------------------------------------------------------

/// Newest change of a file, or of what is directly inside a folder.
fn newest_time(path: &Path) -> Option<i64> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.is_file() {
        return Some(mtime(path));
    }
    if !meta.is_dir() {
        return None;
    }
    std::fs::read_dir(path)
        .ok()?
        .flatten()
        .map(|e| mtime(&e.path()))
        .max()
}

/// The time of FRIDAY's newest good backup: the newest of the folders
/// `friday backup` made that check out (the newest three are checked) and the
/// encrypted file `friday backup github` last made.
fn own_backup_time(roots: &Roots) -> Option<i64> {
    let mut folders: Vec<(i64, PathBuf)> = std::fs::read_dir(&roots.backup_parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("friday-backup-")
        })
        .map(|e| e.path())
        .filter(|p| p.join("manifest.json").is_file())
        .map(|p| (mtime(&p.join("manifest.json")), p))
        .collect();
    folders.sort_by(|a, b| b.cmp(a));
    let folder = folders
        .iter()
        .take(3)
        .find(|(_, p)| crate::backup::check(p).is_ok())
        .map(|(t, _)| *t);
    let github = roots
        .github_file
        .as_ref()
        .filter(|p| p.is_file())
        .map(|p| mtime(p));
    folder.into_iter().chain(github).max()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stale {
    /// What is checked, as it is said.
    pub label: String,
    pub custom: bool,
    pub last_good: Option<i64>,
    pub limit: i64,
    pub age: Option<i64>,
}

impl Stale {
    /// What is stale and since when: the same backup is one notice.
    fn key(&self) -> String {
        format!("{}|{}", self.label, self.last_good.unwrap_or(0))
    }

    pub fn text(&self) -> String {
        let limit = span_text(self.limit);
        match (self.last_good, self.age) {
            (Some(t), Some(a)) if self.custom => format!(
                "Nothing new in {} for {} (last change {}); your limit is {limit}.",
                self.label,
                span_text(a),
                when_text(t)
            ),
            (Some(t), Some(a)) => format!(
                "{} is {} old (last good {}); your limit is {limit}. Back up now: friday backup",
                self.label,
                span_text(a),
                when_text(t)
            ),
            _ if self.custom => {
                format!("No backup found at {} (your limit is {limit}).", self.label)
            }
            _ => format!(
                "No good FRIDAY backup found (your limit is {limit}). Back up now: friday backup"
            ),
        }
    }
}

/// The backup check, when the kit's rule asked for one: `Some` only when what is
/// checked is older than its limit (or not there).
fn stale_now(config_dir: &Path, roots: &Roots, now: i64) -> Option<(Stale, BackupSpec)> {
    let spec = load_kit(config_dir).backup?;
    let (label, custom, last) = match &spec.path {
        Some(p) => (
            name_of(&Path::new(p).display().to_string(), 80),
            true,
            newest_time(Path::new(p)),
        ),
        None => (
            "FRIDAY's own backup".to_string(),
            false,
            own_backup_time(roots),
        ),
    };
    let age = last.map(|t| now - t);
    if age.is_some_and(|a| a <= spec.max_age_secs) {
        return None;
    }
    Some((
        Stale {
            label,
            custom,
            last_good: last,
            limit: spec.max_age_secs,
            age,
        },
        spec,
    ))
}

fn told_path(state_dir: &Path) -> PathBuf {
    state_dir.join("reflex-kit").join("backup-told")
}

fn read_told(state_dir: &Path) -> Option<String> {
    std::fs::read_to_string(told_path(state_dir))
        .ok()
        .map(|t| t.trim().to_string())
}

fn backup_hook(env: &Env) -> Result<HookOut, String> {
    let roots = roots(env.config_dir);
    let Some((stale, _)) = stale_now(env.config_dir, &roots, env.now) else {
        // Fresh by now: nothing to say, and the next stale one is a new notice.
        let _ = std::fs::remove_file(told_path(env.state_dir));
        return Ok(HookOut::default());
    };
    reflex::write_atomic(&told_path(env.state_dir), stale.key().as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(HookOut {
        made: None,
        line: Some(clip(&stale.text(), LINE_MAX)),
        undo: None,
        plain: true,
        ..HookOut::default()
    })
}

/// The morning digest's line: only when the person added the rule and turned it
/// on, and only while the backup is older than its limit. Local files only.
pub fn digest_line(config_dir: &Path, now: i64) -> Option<String> {
    if !kit_rule_on(config_dir, "backup-freshness") {
        return None;
    }
    stale_now(config_dir, &roots(config_dir), now).map(|(s, _)| s.text())
}

/// The digest's lines for `waiting-on`, `open-loops` and `bill-dates`: each only
/// with its rule on, and only from FRIDAY's own records.
pub fn waiting_on_lines(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<String> {
    waiting::digest_lines(state_dir, config_dir, now)
}

pub fn open_loop_lines(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<String> {
    loops::digest_lines(state_dir, config_dir, now)
}

pub fn bill_date_lines(state_dir: &Path, config_dir: &Path, now: i64) -> Vec<String> {
    bills::digest_lines(state_dir, config_dir, now)
}

// ---- 3. canary ----------------------------------------------------------------

fn canary_name(config_dir: &Path, name: &str) -> bool {
    crate::reflex_sources::canary_names(config_dir)
        .iter()
        .any(|n| n == name)
}

const CANARY_STEMS: [&str; 6] = ["Invoice", "Notes", "Budget", "Report", "Scan", "Taxes"];
const CANARY_EXTS: [&str; 3] = ["txt", "csv", "md"];

/// Plants `count` decoys in `folder`, each a new file (never over one) with a
/// random name and random small content; returns what was written and its hash.
pub fn plant_canaries(
    folder: &Path,
    folder_id: &str,
    count: usize,
) -> Result<Vec<crate::reflex_sources::Canary>, String> {
    use std::io::Write as _;
    let mut out = Vec::new();
    for _ in 0..count {
        let mut made = None;
        for _ in 0..20 {
            let r: u64 = rand::random();
            let name = format!(
                "{}-{:06x}.{}",
                CANARY_STEMS[(r % 6) as usize],
                (r >> 8) & 0xff_ffff,
                CANARY_EXTS[((r >> 40) % 3) as usize]
            );
            let body: String = (0..(8 + (r >> 52) % 24))
                .map(|_| format!("{:016x}\n", rand::random::<u64>()))
                .collect();
            let path = folder.join(&name);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut f) => {
                    f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
                    made = Some(crate::reflex_sources::Canary {
                        folder: folder_id.to_string(),
                        name,
                        sha256: crate::reflex_sources::sha256_hex(body.as_bytes()),
                    });
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(format!(
                        "couldn't write a decoy in {}: {e}",
                        folder.display()
                    ))
                }
            }
        }
        out.push(made.ok_or("couldn't find a free name for a decoy")?);
    }
    Ok(out)
}

/// The `canary-freeze` hook: reflexes off, goals off and every standing task
/// paused, like a small panic. A step that fails is said in the notice; the
/// notice itself always goes. Nothing is deleted or restored.
fn canary_freeze(env: &Env) -> HookOut {
    let mut notes: Vec<String> = Vec::new();
    if let Err(e) = crate::features::disable_in(env.config_dir, reflex::FEATURE) {
        notes.push(format!("could not switch reflexes off ({e})"));
    }
    let _ = std::fs::remove_file(env.config_dir.join(reflex::GOALS_FLAG));
    let path = env.state_dir.join("standing.json");
    let mut store = crate::standing::Store::load(&path);
    let mut paused = 0;
    for t in store.tasks.iter_mut().filter(|t| !t.paused) {
        t.paused = true;
        paused += 1;
    }
    if paused > 0 {
        if let Err(e) = store.save(&path) {
            notes.push(format!("could not pause standing tasks ({e})"));
        }
    }
    reflex::ledger_note(
        env.state_dir,
        env.now,
        "canary",
        &format!("froze reflexes, goals and {paused} standing task(s): a canary file changed"),
    );
    let mut line = format!(
        "Reflexes and goals are paused and {paused} standing task(s) are paused until you say: friday reflex on, then friday tasks resume."
    );
    if !notes.is_empty() {
        line.push_str(&format!(" Not done: {}.", notes.join("; ")));
    }
    HookOut {
        made: None,
        line: Some(clip(&line, LINE_MAX)),
        undo: None,
        plain: true,
        ..HookOut::default()
    }
}

// ---- 4. guard-explainer -------------------------------------------------------

fn guard_hash(command: &str) -> String {
    crate::reflex_run::short_hash(command)
}

/// Where a guard's check writes its output while it runs: a file in the state
/// folder only this user can read. `guard_keep` reads it and removes it.
pub fn guard_output_file(state_dir: &Path) -> Option<(std::fs::File, PathBuf)> {
    let dir = state_dir.join(GUARD_DIR);
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("output.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&path).ok().map(|f| (f, path))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct GuardFail {
    code: i32,
    at: i64,
    /// The last lines of the output, masked and capped.
    tail: Vec<String>,
}

/// The last lines of a check's output: colours out, secrets masked, the last 40
/// lines at most 200 characters each.
pub fn tail_lines(raw: &[u8]) -> Vec<String> {
    let start = raw.len().saturating_sub(64 * 1024);
    let text = strip_ansi(&String::from_utf8_lossy(&raw[start..]));
    let masked = friday_goal_execution::mask_secrets(&text).0;
    let lines: Vec<String> = masked
        .lines()
        .map(|l| {
            let clean: String = l
                .chars()
                .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'))
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            clip(clean.trim_end(), TAIL_LINE_MAX)
        })
        .collect();
    let from = lines.len().saturating_sub(TAIL_LINES);
    lines[from..].to_vec()
}

/// After a check ran: if it failed (`code`), keeps the masked last lines of its
/// output for the explainer; if it passed, forgets the last failure. The raw
/// output file is always removed.
pub fn guard_keep(state_dir: &Path, command: &str, code: Option<i32>, raw: &Path) {
    let bytes = std::fs::read(raw).unwrap_or_default();
    let _ = std::fs::remove_file(raw);
    let file = state_dir
        .join(GUARD_DIR)
        .join(format!("{}.json", guard_hash(command)));
    match code {
        Some(code) => {
            let fail = GuardFail {
                code,
                at: chrono::Local::now().timestamp(),
                tail: tail_lines(&bytes),
            };
            let _ = reflex::write_atomic(
                &file,
                serde_json::to_string(&fail).unwrap_or_default().as_bytes(),
            );
        }
        None => {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Whether anything is to be kept of a guard's output: reflexes are on and the
/// person added `guard-explainer` (and has not turned it off).
pub fn guard_capture_wanted(config_dir: &Path) -> bool {
    crate::features::opt_in_on(reflex::FEATURE)
        && reflex::load_rules(config_dir).rules.iter().any(|r| {
            r.id == "guard-explainer"
                && r.origin == ORIGIN_KIT
                && !matches!(r.state, State::Off | State::Never)
        })
}

/// A guard's check started failing: the event for the reflex bus, and the
/// failure kept under the guard's id for the card.
pub fn publish_guard_failed(state_dir: &Path, id: &str, command: &str, now: i64) {
    crate::reflex_run::publish(state_dir, guard_event(state_dir, id, command, now));
}

fn guard_event(state_dir: &Path, id: &str, command: &str, now: i64) -> Option<Event> {
    let dir = state_dir.join(GUARD_DIR);
    let fail: GuardFail =
        std::fs::read_to_string(dir.join(format!("{}.json", guard_hash(command))))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(GuardFail {
                code: 1,
                at: now,
                tail: vec![],
            });
    let _ = reflex::write_atomic(
        &dir.join(format!("{id}.json")),
        serde_json::to_string(&fail).unwrap_or_default().as_bytes(),
    );
    let summary = reflex::summary_of(&format!(
        "guard {id} failed (exit {}): {command}",
        fail.code
    ));
    let mut fields = std::collections::BTreeMap::new();
    fields.insert("guard".to_string(), Value::Text(id.to_string()));
    fields.insert("code".to_string(), Value::Num(i64::from(fail.code.max(0))));
    fields.insert("command".to_string(), Value::Text(name_of(command, 120)));
    Event::new(
        "guard",
        "failed",
        &crate::reflex_run::short_hash(&format!("{id}|{}", fail.at)),
        &summary,
        now,
        fields,
    )
    .ok()
}

/// The folder a guard's check works in: a leading `cd <folder>` if the command
/// has one and it is a folder inside the home folder, else the home folder.
fn guard_folder(command: &str, home: &Path) -> PathBuf {
    let rest = command.trim_start().strip_prefix("cd ");
    let word = rest.and_then(|r| {
        let end = r.find(['&', ';', '\n', '|']).unwrap_or(r.len());
        let w = r[..end].trim().trim_matches(['"', '\'']);
        (!w.is_empty() && !w.contains(['$', '`', '*'])).then(|| w.to_string())
    });
    let Some(w) = word else {
        return home.to_path_buf();
    };
    let path = match w.strip_prefix("~/") {
        Some(r) => home.join(r),
        None if w == "~" => home.to_path_buf(),
        None => PathBuf::from(&w),
    };
    match std::fs::canonicalize(&path) {
        Ok(p) if p.is_dir() && !home.as_os_str().is_empty() && p.starts_with(home) => p,
        _ => home.to_path_buf(),
    }
}

/// `git diff --stat` of `folder`, if it is a repository: local only, no pager,
/// no external diff or file-system monitor, stopped after five seconds. At most
/// 15 lines, masked.
pub fn git_diff_stat(folder: &Path) -> Option<String> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("git")
        .args(["-c", "core.fsmonitor=false", "--no-pager", "-C"])
        .arg(folder)
        .args(["diff", "--stat", "--no-ext-diff", "--no-color"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut buf);
        let _ = tx.send(buf);
    });
    let bytes = match rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(b) => b,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    let status = child.wait().ok()?;
    if !status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<String> = text.lines().take(15).map(|l| name_of(l, 160)).collect();
    Some(if lines.is_empty() {
        "no uncommitted changes".to_string()
    } else {
        lines.join("\n")
    })
}

fn guard_card(env: &Env, ev: &Event) -> Result<HookOut, String> {
    let Some(Value::Text(id)) = ev.field("guard") else {
        return Err("the event has no guard".into());
    };
    let Some(Value::Text(command)) = ev.field("command") else {
        return Err("the event has no command".into());
    };
    let code = match ev.field("code") {
        Some(Value::Num(n)) => *n,
        _ => 1,
    };
    let fail: Option<GuardFail> =
        std::fs::read_to_string(env.state_dir.join(GUARD_DIR).join(format!("{id}.json")))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
    let home = roots(env.config_dir).home;
    // The folder comes from the command as the guard has it, not from the event
    // (whose command text is cut and masked).
    let real_command = crate::standing::Store::load(&env.state_dir.join("standing.json"))
        .tasks
        .into_iter()
        .find(|t| &t.id == id)
        .and_then(|t| match t.trigger {
            crate::standing::Trigger::CheckFails { command, .. } => Some(command),
            _ => None,
        })
        .unwrap_or_else(|| command.clone());
    let folder = guard_folder(&real_command, &home);
    let mut out = vec![format!(
        "Guard {id}: `{}` failed with exit code {code}.",
        clip(command, 120)
    )];
    match &fail {
        Some(f) if !f.tail.is_empty() => {
            out.push(format!(
                "The last {} line(s) of its output (secrets masked, long lines cut):",
                f.tail.len()
            ));
            out.extend(f.tail.iter().map(|l| format!("  {l}")));
        }
        _ => out.push("It printed nothing that was kept.".into()),
    }
    match git_diff_stat(&folder) {
        Some(stat) => {
            let at = shown(&folder, &home).unwrap_or_else(|| "its folder".into());
            out.push(format!("What changed in {at} (git diff --stat):"));
            out.extend(stat.lines().map(|l| format!("  {l}")));
        }
        None => out.push("Its folder is not a git repository, so there is no diff to show.".into()),
    }
    let text = friday_goal_execution::mask_secrets(&out.join("\n")).0;
    let path = write_note(env.state_dir, &format!("guard-{id}.txt"), &(text + "\n"))?;
    Ok(HookOut {
        made: Some(path.clone()),
        line: Some(clip(&format!("The card is in {path}."), LINE_MAX)),
        undo: None,
        plain: true,
        ..HookOut::default()
    })
}

// ---- 5. downloads-tidy --------------------------------------------------------

/// The one file a new-file event is about and the folder it is in: only when
/// the file is there under exactly that name (the event's name is masked and
/// cut), is a plain file and is not a canary. The move itself is
/// [`crate::tidy::plan_one`]'s.
fn tidy_plan(env: &Env, ev: &Event) -> Option<(crate::tidy::Move, PathBuf)> {
    if !crate::features::on_in_dir(env.config_dir, "downloads-tidy") {
        return None;
    }
    let (Some(Value::Text(folder)), Some(Value::Text(name))) =
        (ev.field("folder"), ev.field("name"))
    else {
        return None;
    };
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return None;
    }
    if canary_name(env.config_dir, name) {
        return None;
    }
    let dir = crate::reflex_sources::load(env.config_dir)
        .sources
        .folders
        .into_iter()
        .find(|f| &f.id == folder)
        .map(|f| PathBuf::from(f.path))?;
    let mv = crate::tidy::plan_one(&dir.join(name))?;
    Some((mv, dir))
}

fn tidy_hook(env: &Env, ev: &Event) -> Result<HookOut, String> {
    if !crate::features::on_in_dir(env.config_dir, "downloads-tidy") {
        return Err("friday tidy is turned off (friday feature downloads-tidy on)".into());
    }
    let Some((mv, _)) = tidy_plan(env, ev) else {
        return Ok(HookOut::default());
    };
    let name = mv
        .to
        .file_name()
        .map(|n| name_of(&n.to_string_lossy(), 60))
        .unwrap_or_default();
    let kind = mv
        .to
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !crate::tidy::apply_one(env.state_dir, &mv).map_err(|e| e.to_string())? {
        return Err("the file could not be moved (its name was taken or it is gone)".into());
    }
    Ok(HookOut {
        made: Some(mv.to.display().to_string()),
        line: Some(format!(
            "Moved {name} into {kind}/. Put it back: friday tidy undo"
        )),
        undo: Some("friday tidy undo".into()),
        plain: true,
        ..HookOut::default()
    })
}

// ---- the CLI: friday reflex kit ... -------------------------------------------

pub const USAGE: &str = "Usage: friday reflex kit list | add <name> [--now] [options] | remove <name> | drop <key>\nNames and options: space-hogs | backup-freshness [--path <folder-or-file>] [--max-age 7d] | canary --in <folder> [--files 2] [--freeze] | guard-explainer | downloads-tidy [--folder <folder>] | waiting-on [--days 3] | meeting-prep | open-loops | bill-dates | ci-red-triage --repo <path> [--repo <path>]\nEvery one starts in shadow for 7 days (it only records what it would have done) unless you pass --now. drop <key> stops listing one open loop (friday digest show).";

#[derive(Default)]
struct Opts {
    now: bool,
    freeze: bool,
    folder: Option<String>,
    path: Option<String>,
    files: Option<usize>,
    max_age: Option<i64>,
    days: Option<i64>,
    repos: Vec<String>,
}

fn parse_opts(name: &str, args: &[&str]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |what: &str| {
            it.next()
                .map(|s| s.to_string())
                .ok_or_else(|| format!("{what} needs a value.\n{USAGE}"))
        };
        let allowed = |ok: bool| {
            if ok {
                Ok(())
            } else {
                Err(format!("{a} is not an option of {name}.\n{USAGE}"))
            }
        };
        match *a {
            "--now" => o.now = true,
            "--freeze" => {
                allowed(name == "canary")?;
                o.freeze = true;
            }
            "--in" => {
                allowed(name == "canary")?;
                o.folder = Some(value("--in")?);
            }
            "--folder" => {
                allowed(name == "downloads-tidy")?;
                o.folder = Some(value("--folder")?);
            }
            "--files" => {
                allowed(name == "canary")?;
                let n: usize = value("--files")?
                    .parse()
                    .map_err(|_| "--files is a number from 1 to 3".to_string())?;
                if !(1..=3).contains(&n) {
                    return Err("--files is a number from 1 to 3".into());
                }
                o.files = Some(n);
            }
            "--path" => {
                allowed(name == "backup-freshness")?;
                o.path = Some(value("--path")?);
            }
            "--max-age" => {
                allowed(name == "backup-freshness")?;
                let v = value("--max-age")?;
                let secs = crate::standing::parse_span(&v)
                    .filter(|s| (3600..=365 * DAY).contains(s))
                    .ok_or("--max-age is a span from 1h to 365d, like 7d")?;
                o.max_age = Some(secs);
            }
            "--days" => {
                allowed(name == "waiting-on")?;
                let n: i64 = value("--days")?
                    .parse()
                    .map_err(|_| "--days is a number from 1 to 30".to_string())?;
                if !(1..=30).contains(&n) {
                    return Err("--days is a number from 1 to 30".into());
                }
                o.days = Some(n);
            }
            "--repo" => {
                allowed(name == "ci-red-triage")?;
                o.repos.push(value("--repo")?);
            }
            other => return Err(format!("Unexpected {other}.\n{USAGE}")),
        }
    }
    Ok(o)
}

fn existing(config_dir: &Path, id: &str) -> Option<Rule> {
    reflex::load_rules(config_dir)
        .rules
        .into_iter()
        .find(|r| r.id == id)
}

fn state_word(r: &Rule, now: i64) -> String {
    let base = match r.state {
        State::Shadow => format!(
            "added, in shadow until {}",
            when_text(r.shadow_until)
                .split(' ')
                .next()
                .unwrap_or_default()
        ),
        State::On => "added, on".into(),
        State::Suggested => "added, asks first".into(),
        State::Off => "added, off".into(),
        State::Never => "added, never".into(),
    };
    if r.paused_until > now && r.state != State::Shadow {
        base + " (paused)"
    } else {
        base
    }
}

fn list(env: &CliEnv) -> String {
    let mut out = vec![
        "Starter kit: reflexes you add by name. Each makes an ordinary rule (friday reflex list shows it) that starts in shadow for 7 days, uses no model, and cannot send, spend or install or delete anything of yours. friday reflex kit add <name>".to_string(),
    ];
    for t in &TEMPLATES {
        let state = existing(env.config_dir, t.name)
            .filter(|r| r.origin == ORIGIN_KIT)
            .map_or("not added".to_string(), |r| state_word(&r, env.now));
        out.push(format!(
            "{}  [{state}]\n    {}\n    why: {}\n    never: {}",
            t.name, t.description, t.why, t.never
        ));
    }
    out.join("\n")
}

fn morning_test() -> Test {
    Test {
        field: "part".into(),
        op: reflex::Op::Equals,
        value: "morning".into(),
    }
}

fn rule_for(t: &Template, tests: Vec<Test>, then: Then, now: i64) -> Rule {
    let mut r = Rule::new(
        t.name,
        When {
            source: t.source.into(),
            kind: t.kind.into(),
            tests,
        },
        then,
        t.cooldown_secs,
        t.daily_cap,
    );
    r.max_age_secs = t.max_age_secs;
    r.created_at = now;
    r.origin = ORIGIN_KIT.into();
    r
}

pub fn cli(env: &CliEnv, args: &[&str], person: bool) -> Result<String, String> {
    cli_in(
        env,
        args,
        person,
        crate::reflex_sources::home_dir().as_deref(),
    )
}

fn cli_in(
    env: &CliEnv,
    args: &[&str],
    person: bool,
    home: Option<&Path>,
) -> Result<String, String> {
    let need = |ok: bool| {
        if ok {
            Ok(())
        } else {
            Err(crate::reflex_run::NEEDS_PERSON.to_string())
        }
    };
    match args {
        [] | ["list"] => Ok(list(env)),
        ["add", name, rest @ ..] => {
            need(person)?;
            add(env, name, rest, home)
        }
        ["remove", name] => {
            need(person)?;
            remove(env, name)
        }
        ["drop", key] => {
            need(person)?;
            loops::drop_loop(env, key)
        }
        _ => Err(USAGE.to_string()),
    }
}

fn add(env: &CliEnv, name: &str, rest: &[&str], home: Option<&Path>) -> Result<String, String> {
    let t =
        template(name).ok_or_else(|| format!("There is no kit reflex called {name}.\n{USAGE}"))?;
    let o = parse_opts(name, rest)?;
    let loaded = reflex::load_rules(env.config_dir);
    if let Some(p) = loaded.problem {
        return Err(p);
    }
    let have = loaded.rules.iter().find(|r| r.id == name).cloned();
    if let Some(r) = &have {
        let more = (name == "canary" && o.folder.is_some())
            || (name == "ci-red-triage" && !o.repos.is_empty());
        if !(more && r.origin == ORIGIN_KIT) {
            return Err(format!(
                "{name} is already added{}: friday reflex kit remove {name} first to change it.",
                if r.origin == ORIGIN_KIT {
                    ""
                } else {
                    " (as a rule of your own)"
                }
            ));
        }
        if o.freeze && !matches!(&r.then, Then::Prepare { hook } if hook == "canary-freeze") {
            return Err("The canary rule was added without --freeze: friday reflex kit remove canary, then add it again with --freeze.".into());
        }
    }
    let mut extra = String::new();
    let mut tests: Vec<Test> = Vec::new();
    let mut then = match t.hook {
        Some(h) => Then::Prepare { hook: h.into() },
        None => Then::Tell,
    };
    match name {
        "backup-freshness" => {
            let path = match &o.path {
                Some(p) => Some(
                    std::fs::canonicalize(p)
                        .map_err(|_| format!("{p} is not a file or folder that exists."))?
                        .display()
                        .to_string(),
                ),
                None => None,
            };
            let spec = BackupSpec {
                path,
                max_age_secs: o.max_age.unwrap_or(7 * DAY),
            };
            let mut kit = load_kit(env.config_dir);
            kit.backup = Some(spec);
            save_kit(env.config_dir, &kit)?;
            tests.push(Test {
                field: "part".into(),
                op: reflex::Op::Equals,
                value: "morning".into(),
            });
            extra = "It looks each morning at about 09:00 (the clock source runs only while this rule waits for it).".into();
        }
        "canary" => {
            let folder = o
                .folder
                .clone()
                .ok_or("canary needs a folder: friday reflex kit add canary --in <folder>")?;
            if o.freeze {
                then = Then::Prepare {
                    hook: "canary-freeze".into(),
                };
            }
            let (id, real) = crate::reflex_sources::ensure_folder(env.config_dir, &folder, home)?;
            let planted = plant_canaries(&real, &id, o.files.unwrap_or(2))?;
            let names: Vec<String> = planted
                .iter()
                .map(|c| real.join(&c.name).display().to_string())
                .collect();
            crate::reflex_sources::add_canaries(env.config_dir, planted)?;
            let freeze = have
                .as_ref()
                .map_or(o.freeze, |r| matches!(&r.then, Then::Prepare { .. }));
            extra = format!(
                "Decoy file(s) planted and watched, with the hash of what was written (a change to the content, a rename or a removal is a critical notice):\n  {}\n{}",
                names.join("\n  "),
                if freeze {
                    "With --freeze, a change also pauses reflexes, goals and standing tasks until you turn them back on."
                } else {
                    "Without --freeze it only tells you."
                }
            );
            if have.is_some() {
                crate::reflex_run::nudge(env.state_dir);
                return Ok(format!(
                    "More decoys for the canary rule that is already there.\n{extra}"
                ));
            }
        }
        "downloads-tidy" => {
            let folder = match &o.folder {
                Some(f) => f.clone(),
                None => crate::standing::downloads_dir()
                    .map(|p| p.display().to_string())
                    .ok_or("No Downloads folder here: friday reflex kit add downloads-tidy --folder <folder>")?,
            };
            let (id, real) = crate::reflex_sources::ensure_folder(env.config_dir, &folder, home)?;
            tests.push(Test {
                field: "folder".into(),
                op: reflex::Op::Equals,
                value: id.clone(),
            });
            extra = format!(
                "It watches {} (as \"{id}\") and uses friday tidy's kinds. A file that is still downloading is never touched.",
                real.display()
            );
        }
        "waiting-on" => {
            let days = o.days.unwrap_or(waiting::DEFAULT_DAYS);
            let mut kit = load_kit(env.config_dir);
            kit.waiting_days = Some(days);
            save_kit(env.config_dir, &kit)?;
            tests.push(morning_test());
            let sent = crate::mail_accounts::load_in(env.config_dir)
                .map(|a| {
                    a.accounts.iter().any(|x| {
                        x.folders
                            .iter()
                            .any(|f| crate::mail_triage_run::is_sent_folder(f))
                    })
                })
                .unwrap_or(false);
            extra = format!(
                "It lists a mail you sent that has had no reply for {}, in the morning digest only (friday digest on). It reads only the headers of your Sent folder when you run friday mail triage, and only if that folder is one of the folders you granted.{}",
                days_text(days),
                if sent {
                    ""
                } else {
                    "\nNone of your connected mail folders is a Sent folder yet, so there is nothing to look at: friday mail connect again with the Sent folder added (the permission is per folder)."
                }
            );
        }
        "meeting-prep" => {
            extra = "It needs your calendar files (friday calendar). Half an hour before a meeting it writes the pack, once the rule is on (not while it is in shadow); ten minutes before, one card shows it.".into();
        }
        "open-loops" => {
            tests.push(morning_test());
            extra = "It adds the list to the morning digest (friday digest on). Nothing it lists is closed; friday reflex kit drop <key> only stops listing a held step, a failed step or a saved draft.".into();
        }
        "bill-dates" => {
            tests.push(morning_test());
            extra = "It reads the bills the mail sorter found (friday mail triage): a line in the morning digest (friday digest on) from 3 days before the due date, and one card on the day. It never pays and never opens a link.".into();
        }
        "ci-red-triage" => {
            if o.repos.is_empty() {
                return Err(
                    "ci-red-triage needs a repo: friday reflex kit add ci-red-triage --repo <path>"
                        .into(),
                );
            }
            let mut kit = load_kit(env.config_dir);
            let mut added = Vec::new();
            for p in &o.repos {
                let r = ci::resolve_repo(p)?;
                if !kit
                    .ci_repos
                    .iter()
                    .any(|x| x.slug.eq_ignore_ascii_case(&r.slug))
                {
                    added.push(format!("{} (as {})", r.path, r.slug));
                    kit.ci_repos.push(r);
                }
            }
            if kit.ci_repos.len() > 5 {
                return Err("At most 5 repos.".into());
            }
            save_kit(env.config_dir, &kit)?;
            extra = format!(
                "It watches {} for a failing check on a PR of yours (the forge source has to be on: friday reflex source forge every 15m, forge-integration, and a forge.read grant). Repos listed now: {}. FRIDAY makes its worktrees in its own folder, never in your checkout, and starts no agent.",
                if added.is_empty() { "the repos already listed".to_string() } else { added.join(", ") },
                kit.ci_repos.iter().map(|r| r.slug.as_str()).collect::<Vec<_>>().join(", ")
            );
            if have.is_some() {
                crate::reflex_run::nudge(env.state_dir);
                return Ok(format!(
                    "More repos for the ci-red-triage rule that is already there.\n{extra}"
                ));
            }
        }
        _ => {}
    }
    let mut rule = rule_for(t, tests, then, env.now);
    if o.now {
        // Asked for at once. The one that moves your files still asks the first time.
        if name != "downloads-tidy" {
            rule.level = Level::Auto;
            rule.state = State::On;
        }
    } else {
        rule.state = State::Shadow;
        rule.shadow_until = env.now + crate::reflex_trust::SHADOW_DAYS * DAY;
    }
    rule.validate()?;
    let why = rule.why_line();
    let shadow = rule.state == State::Shadow;
    reflex::add_rule(env.config_dir, rule)?;
    if shadow {
        crate::reflex_trust::start_shadow_log(env.state_dir, name, env.now);
    }
    crate::reflex_run::nudge(env.state_dir);
    let mode = if shadow {
        format!(
            "It starts in shadow for {} days: it never acts and never shows a card, it writes down what it would have done (friday reflex shadow-report {name}), and then one card asks whether to turn it on.",
            crate::reflex_trust::SHADOW_DAYS
        )
    } else if name == "downloads-tidy" {
        "It is on without the shadow week: the first time it matches, one card shows what it would move and asks.".to_string()
    } else {
        "It is on now, without the shadow week.".to_string()
    };
    let mut out = format!("Added {name} from the starter kit. {mode}\n{why}");
    if !extra.is_empty() {
        out.push('\n');
        out.push_str(&extra);
    }
    if !crate::features::opt_in_on(reflex::FEATURE) {
        out.push_str("\nReflexes are off, so nothing happens yet: friday reflex on");
    }
    Ok(out)
}

fn remove(env: &CliEnv, name: &str) -> Result<String, String> {
    template(name).ok_or_else(|| format!("There is no kit reflex called {name}.\n{USAGE}"))?;
    reflex::update_rules(env.config_dir, |rules| {
        let before = rules.len();
        rules.retain(|r| !(r.id == name && r.origin == ORIGIN_KIT));
        if rules.len() == before {
            return Err(format!("{name} is not added from the starter kit."));
        }
        Ok(())
    })?;
    crate::reflex_trust::forget_shadow(env.state_dir, name);
    let mut out = format!("Removed {name}.");
    match name {
        "canary" => {
            let left = crate::reflex_sources::drop_canaries(env.config_dir)?;
            if !left.is_empty() {
                out.push_str(" The decoy files are no longer watched. They are still there (FRIDAY never deletes a file); delete them yourself when you like:");
                for p in left {
                    out.push_str(&format!("\n  {}", p.display()));
                }
            }
        }
        "backup-freshness" => {
            let mut kit = load_kit(env.config_dir);
            kit.backup = None;
            save_kit(env.config_dir, &kit)?;
            let _ = std::fs::remove_file(told_path(env.state_dir));
        }
        "downloads-tidy" => out
            .push_str(" The folder is still watched (friday reflex source files remove <folder>)."),
        "waiting-on" => {
            let mut kit = load_kit(env.config_dir);
            kit.waiting_days = None;
            save_kit(env.config_dir, &kit)?;
        }
        "ci-red-triage" => {
            let mut kit = load_kit(env.config_dir);
            kit.ci_repos.clear();
            save_kit(env.config_dir, &kit)?;
            out.push_str(" The worktrees it already made stay until their check passes or 7 days pass (git worktree list shows them).");
        }
        _ => {}
    }
    crate::reflex_run::nudge(env.state_dir);
    Ok(out)
}

#[cfg(test)]
mod tests;
