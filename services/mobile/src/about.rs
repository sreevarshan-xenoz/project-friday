//! What the person asked FRIDAY to remember about them, in one plain file
//! they can read and edit: `memory.md` in FRIDAY's config folder
//! (`~/.config/friday`, `%APPDATA%\friday`), a line `- <fact>` each. "Remember
//! that I use fish" adds one; every ask carries them (`about you:` in
//! `[memory]`); `friday memory forget` or an edit takes one out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const SOURCE_YOU_SAID: &str = "you said";
pub const SOURCE_IMPORTED: &str = "imported";
pub const SOURCE_TIDIED: &str = "tidied";
pub const SOURCE_EDITED_BY_HAND: &str = "edited by hand";

/// Provenance and optional expiry for one fact in `memory.md`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FactMeta {
    pub added: i64,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

pub type MetaMap = BTreeMap<String, FactMeta>;

/// The most of the file an ask carries.
/// The most of the memory file an ask carries.
pub const MAX_CHARS: usize = 1500;

pub fn path() -> PathBuf {
    // Tests never touch the person's own file.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("friday-test-memory-{}.md", std::process::id()));
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("friday").join("memory.md")
}

/// The facts in the file's text: its `- ` lines (anything else, such as a
/// heading or a note to self, is the person's own and skipped).
pub fn facts(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("- ").map(str::trim))
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

/// Path to `memory-meta.json` beside `memory.md`.
pub fn meta_path() -> PathBuf {
    meta_path_for(&path())
}

/// Sidecar path beside `memory_path` (`memory-meta.json` for `memory.md`).
pub fn meta_path_for(memory_path: &Path) -> PathBuf {
    if memory_path
        .file_name()
        .is_some_and(|n| n == std::ffi::OsStr::new("memory.md"))
    {
        memory_path.with_file_name("memory-meta.json")
    } else {
        memory_path.with_extension("meta.json")
    }
}

/// Loads `memory-meta.json`, returning an empty map if missing or unreadable.
pub fn load_meta(p: &Path) -> MetaMap {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Saves `memory-meta.json` atomically with `0600` permissions on Unix.
pub fn save_meta(p: &Path, meta: &MetaMap) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = p.with_extension("json.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    let body = serde_json::to_string_pretty(meta).map_err(std::io::Error::other)? + "\n";
    f.write_all(body.as_bytes())?;
    f.sync_all()?;
    drop(f);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, p)
}

fn file_mtime_secs(p: &Path) -> Option<i64> {
    std::fs::metadata(p)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

/// Provenance for `fact`: its sidecar entry, or `"edited by hand"` with
/// `memory_path`'s mtime when no entry exists.
pub fn provenance_for(memory_path: &Path, meta: &MetaMap, fact: &str) -> FactMeta {
    meta.get(fact).cloned().unwrap_or_else(|| FactMeta {
        added: file_mtime_secs(memory_path).unwrap_or(0),
        source: SOURCE_EDITED_BY_HAND.to_string(),
        until: None,
    })
}

/// Records `fact` as added from `source` right now (no-op when
/// `memory-provenance` is off).
pub fn note_added(fact: &str, source: &str) -> std::io::Result<()> {
    if !crate::features::on("memory-provenance") {
        return Ok(());
    }
    note_added_at(&meta_path(), fact, source, chrono::Utc::now().timestamp())
}

/// Records `fact` as added from `source` at `now` in `meta_path`.
pub fn note_added_at(meta_path: &Path, fact: &str, source: &str, now: i64) -> std::io::Result<()> {
    let key = fact.trim();
    if key.is_empty() {
        return Ok(());
    }
    let mut meta = load_meta(meta_path);
    meta.insert(
        key.to_string(),
        FactMeta {
            added: now,
            source: source.to_string(),
            until: None,
        },
    );
    save_meta(meta_path, &meta)
}

/// Updates the sidecar after `friday memory tidy apply`: drops facts no longer
/// in `new`, keeps existing entries for unchanged facts, and records new or
/// merged facts as `"tidied"` (no-op when `memory-provenance` is off).
pub fn note_tidied(have: &[String], new: &[String]) -> std::io::Result<()> {
    if !crate::features::on("memory-provenance") {
        return Ok(());
    }
    note_tidied_at(&meta_path(), have, new, chrono::Utc::now().timestamp())
}

/// Pure helper for [`note_tidied`] against `meta_path` at `now`.
pub fn note_tidied_at(
    meta_path: &Path,
    have: &[String],
    new: &[String],
    now: i64,
) -> std::io::Result<()> {
    let mut meta = load_meta(meta_path);
    let mut changed = false;
    for old in have {
        if !new.iter().any(|n| n == old) && meta.remove(old).is_some() {
            changed = true;
        }
    }
    for f in new {
        if !have.iter().any(|h| h == f) {
            meta.insert(
                f.clone(),
                FactMeta {
                    added: now,
                    source: SOURCE_TIDIED.to_string(),
                    until: None,
                },
            );
            changed = true;
        }
    }
    if changed {
        save_meta(meta_path, &meta)?;
    }
    Ok(())
}

/// The line an ask carries, at most `MAX_CHARS`, facts that hold a secret left out, or None
/// with nothing kept (or `memory-file` off). Facts whose `until` is past are
/// skipped (unless `memory-provenance` is off).
pub fn context_line() -> Option<String> {
    context_line_recording_at(
        &path(),
        &meta_path(),
        Some(&crate::memory_refusals::default_path()),
        chrono::Utc::now().timestamp(),
    )
}

/// [`context_line`] against explicit paths and timestamp.
pub fn context_line_at(mem_path: &Path, meta_path: &Path, now: i64) -> Option<String> {
    context_line_recording_at(
        mem_path,
        meta_path,
        Some(&crate::memory_refusals::default_path()),
        now,
    )
}

/// [`context_line_at`] recording switched-off or expired facts into `refusals_path`.
pub fn context_line_recording_at(
    mem_path: &Path,
    meta_path: &Path,
    refusals_path: Option<&Path>,
    now: i64,
) -> Option<String> {
    let text = std::fs::read_to_string(mem_path).ok()?;
    if !crate::features::on("memory-file") {
        if let Some(rp) = refusals_path.filter(|_| !facts(&text).is_empty()) {
            let _ = crate::memory_refusals::record_once_at(
                rp,
                now,
                crate::memory_refusals::RefusalKind::Fact,
                crate::memory_refusals::RefusalReason::SwitchedOff,
                Some("memory file is switched off (memory-file)"),
                None,
            );
        }
        return None;
    }
    let hide_expired = crate::features::on("memory-provenance");
    let meta = if hide_expired {
        load_meta(meta_path)
    } else {
        MetaMap::new()
    };
    if hide_expired {
        if let Some(rp) = refusals_path {
            for f in facts(&text) {
                if meta.get(&f).and_then(|m| m.until).is_some_and(|u| u <= now) {
                    let _ = crate::memory_refusals::record_once_at(
                        rp,
                        now,
                        crate::memory_refusals::RefusalKind::Fact,
                        crate::memory_refusals::RefusalReason::DeferredOrExpired,
                        Some("expired (past its until date)"),
                        Some(&f),
                    );
                }
            }
        }
    }
    context_line_from(&text, &meta, now, hide_expired)
}

/// Formats `context_line` from `text` and `meta` at `now`.
pub fn context_line_from(
    text: &str,
    meta: &MetaMap,
    now: i64,
    hide_expired: bool,
) -> Option<String> {
    let all = facts(text);
    let mut line = String::from("about you: ");
    for f in all {
        if hide_expired && meta.get(&f).and_then(|m| m.until).is_some_and(|u| u <= now) {
            continue;
        }
        // Written by hand, or kept before FRIDAY refused them: never sent.
        if holds_secret(&f) {
            continue;
        }
        if line.len() + f.len() + 2 > MAX_CHARS {
            continue;
        }
        if !line.ends_with(": ") {
            line.push_str("; ");
        }
        line.push_str(&f);
    }
    (!line.ends_with(": ")).then_some(line)
}

/// Whether a fact holds a secret, judged as what the person asked to keep
/// ("my password is sunflower" is one; "my password is in Bitwarden" isn't).
pub fn holds_secret(fact: &str) -> bool {
    fact.contains(friday_goal_execution::MASKED_PLACEHOLDER)
        || friday_goal_execution::mask_secrets(&format!("remember that {fact}")).1 > 0
}

/// The fact a "remember that …" request names, in the person's words.
pub fn fact_in(request: &str) -> Option<String> {
    let r = request.trim();
    let lower = r.to_lowercase();
    // Only "remember that …": "remember to buy milk" or "remember when we
    // fixed it?" aren't facts about the person.
    let rest = ["remember that ", "remember: "]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map(|p| r[p.len()..].trim())?;
    let fact = rest.trim_end_matches(['.', '!']).trim();
    (!fact.is_empty() && fact.len() <= 300 && !fact.ends_with('?')).then(|| fact.to_string())
}

/// The facts another assistant's notes hold (a CLAUDE.md, an exported memory
/// list): their list lines, or every plain line when there is no list. Not
/// headings, code, tables, long lines, anything holding a secret, nor what
/// `have` already says.
pub fn importable(notes: &str, have: &[String]) -> Vec<String> {
    importable_recording(notes, have, None, 0)
}

/// Like [`importable`], recording skipped secrets and duplicates to `refusals_path`.
pub fn importable_recording(
    notes: &str,
    have: &[String],
    refusals_path: Option<&Path>,
    now: i64,
) -> Vec<String> {
    let (mut listed, mut plain) = (Vec::new(), Vec::new());
    let (mut in_code, mut closed) = (false, false);
    // A file saved by Windows tools often starts with a BOM.
    for line in notes.trim_start_matches('\u{feff}').lines() {
        let l = line.trim();
        // A memory file's own past (a backup brought back) stays past.
        if l.starts_with('#') {
            closed = l == NO_LONGER;
        }
        if closed {
            continue;
        }
        if l.starts_with("```") || l.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || l.is_empty() || l.starts_with(['#', '|', '<', '>']) {
            continue;
        }
        let digits = l.len() - l.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let item = ["- ", "* ", "+ "]
            .iter()
            .find_map(|b| l.strip_prefix(b))
            .or_else(|| {
                // "1. x" is a list item; "1.5 GB is …" isn't.
                let rest = l[digits..].strip_prefix(['.', ')'])?;
                (digits > 0 && rest.starts_with(' ')).then_some(rest)
            });
        match item {
            Some(rest) => {
                let rest = rest.trim();
                let rest = ["[ ] ", "[x] ", "[X] "]
                    .iter()
                    .find_map(|c| rest.strip_prefix(c))
                    .unwrap_or(rest);
                listed.push(rest.trim().to_string())
            }
            None => plain.push(l.to_string()),
        }
    }
    let mut out: Vec<String> = Vec::new();
    for f in if listed.is_empty() { plain } else { listed } {
        // "**Style:**" heads a list of its own; one word (a rule like "---",
        // a line of a pasted key) isn't a fact; a key is never copied in.
        if f.len() < 3
            || f.len() > 300
            || f.trim_end_matches(['*', '_']).ends_with(':')
            || !f.contains(' ')
            || !f.chars().any(char::is_alphabetic)
        {
            continue;
        }
        if holds_secret(&f) {
            if let Some(rp) = refusals_path {
                let _ = crate::memory_refusals::record_at(
                    rp,
                    now,
                    crate::memory_refusals::RefusalKind::Fact,
                    crate::memory_refusals::RefusalReason::Secret,
                    Some("looked like a secret"),
                    None,
                );
            }
            continue;
        }
        if have.iter().chain(&out).any(|h| h.eq_ignore_ascii_case(&f)) {
            if let Some(rp) = refusals_path {
                let _ = crate::memory_refusals::record_at(
                    rp,
                    now,
                    crate::memory_refusals::RefusalKind::Fact,
                    crate::memory_refusals::RefusalReason::Duplicate,
                    Some("duplicate of an existing memory"),
                    Some(&f),
                );
            }
        } else {
            out.push(f);
        }
    }
    out
}

/// Adds the fact to the file (once), keeping everything else in it; the
/// facts it replaced ("I moved to Pune" ends "I live in Chennai").
pub fn remember(fact: &str) -> std::io::Result<Vec<String>> {
    remember_with_refusals(fact, Some(&crate::memory_refusals::default_path()))
}

/// Adds the fact to the default file, recording duplicate refusals to `refusals_path`.
pub fn remember_with_refusals(
    fact: &str,
    refusals_path: Option<&Path>,
) -> std::io::Result<Vec<String>> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    remember_recording_at(
        &path(),
        refusals_path,
        &[fact.to_string()],
        &today,
        SOURCE_YOU_SAID,
        chrono::Utc::now().timestamp(),
    )
    .map(|(_, closed)| closed)
}

/// The heading over facts that stopped being true; its lines (`* <fact>
/// (until <date>)`) are kept for the person, never sent with an ask.
const NO_LONGER: &str = "## No longer true";

/// What a fact is about, when a newer one can replace it: where the person
/// lives, where they work, or "my <thing> is …" (their editor, their name).
pub fn subject(fact: &str) -> Option<String> {
    let f = fact.trim().to_lowercase();
    let f = f.trim_start_matches("that ").trim();
    const LIVES: [&str; 7] = [
        "i live in ",
        "i moved to ",
        "i've moved to ",
        "i have moved to ",
        "i'm living in ",
        "i am living in ",
        "i'm based in ",
    ];
    if LIVES.iter().any(|p| f.starts_with(p)) || f.starts_with("i am based in ") {
        return Some("where I live".into());
    }
    // Not "I joined …": a gym or a choir isn't a job.
    const WORKS: [&str; 4] = [
        "i work at ",
        "i work for ",
        "i now work at ",
        "i now work for ",
    ];
    if WORKS.iter().any(|p| f.starts_with(p)) {
        return Some("where I work".into());
    }
    let rest = f.strip_prefix("my ")?;
    let (thing, value) = rest
        .split_once(" is ")
        .or_else(|| rest.split_once(" are "))?;
    // "my name is on the list" says where the name is, not what it is.
    const NOT_A_VALUE: [&str; 9] = [
        "on ", "in ", "at ", "not ", "also ", "still ", "too ", "very ", "being ",
    ];
    let thing = thing.trim();
    (!thing.is_empty()
        && thing.split_whitespace().count() <= 2
        && !NOT_A_VALUE
            .iter()
            .any(|p| value.trim_start().starts_with(p)))
    .then(|| format!("my {thing}"))
}

/// Adds each fact the file doesn't have yet; how many it added.
pub fn remember_all(new: &[String]) -> std::io::Result<usize> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    remember_recording_at(
        &path(),
        Some(&crate::memory_refusals::default_path()),
        new,
        &today,
        SOURCE_IMPORTED,
        chrono::Utc::now().timestamp(),
    )
    .map(|(n, _)| n)
}

/// What the file says now: empty when there's none yet, an error when it is
/// there but can't be read (so it is never written over).
pub fn read(p: &std::path::Path) -> std::io::Result<String> {
    match std::fs::read_to_string(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        r => r,
    }
}

/// The proposal `friday memory tidy` writes for the person to read, beside
/// the memory file; `tidy apply` puts exactly it in place.
pub fn tidy_path() -> PathBuf {
    path().with_file_name("memory-tidy.md")
}

/// What the model is asked to do with `facts` (sent as quoted text, so no
/// action can come of it).
pub fn tidy_prompt(facts: &[String]) -> String {
    format!(
        "Rewrite the list of facts about me below as a shorter list that keeps every fact: merge \
         facts about the same thing, drop exact repeats, keep my wording where you can, and \
         never add anything. The whole list must stay under {} characters. Reply with only the \
         list, one fact per line, each line starting with \"- \".\n\nUse this text as context:\n\"\"\"\n{}\n\"\"\"",
        MAX_CHARS - 100,
        facts.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n")
    )
}

/// The memory file with its current facts replaced by `new`, where the first
/// of them was; headings, notes and what's no longer true stay as they are.
pub fn with_facts(text: &str, new: &[String]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|l| l.trim_start().starts_with("- "));
    let mut out: Vec<String> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if Some(i) == first {
            out.extend(new.iter().map(|f| format!("- {f}")));
        }
        if !l.trim_start().starts_with("- ") {
            out.push(l.to_string());
        }
    }
    if first.is_none() {
        out.extend(new.iter().map(|f| format!("- {f}")));
    }
    out.join("\n") + "\n"
}

/// Whether these facts would no longer all fit in what an ask carries.
pub fn too_long(all: &[String]) -> bool {
    all.iter().map(|f| f.len() + 2).sum::<usize>() + "about you: ".len() > MAX_CHARS
}

/// The file's lines with `new` added: one with the same [`subject`] as a
/// fact already there moves that one under [`NO_LONGER`], dated `today`
/// (with `memory-changes` on). New facts go after the last current fact,
/// closed ones at the end of their own section: the person's notes and
/// headings stay where they are. Each fact added, with what it closed.
pub fn apply(text: &str, new: &[String], today: &str) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    let mut lines: Vec<String> = if text.trim().is_empty() {
        vec!["# What FRIDAY remembers about you. Edit freely: one \"- \" line each.".to_string()]
    } else {
        text.lines().map(str::to_string).collect()
    };
    let changes = crate::features::on("memory-changes");
    let mut done = Vec::new();
    for fact in new {
        if facts(&lines.join("\n"))
            .iter()
            .any(|f| f.eq_ignore_ascii_case(fact))
        {
            continue;
        }
        let mut closed = Vec::new();
        if let Some(key) = subject(fact).filter(|_| changes) {
            let mut i = 0;
            while i < lines.len() {
                let same = lines[i]
                    .trim()
                    .strip_prefix("- ")
                    .and_then(subject)
                    .is_some_and(|k| k == key);
                if !same {
                    i += 1;
                    continue;
                }
                let was = lines
                    .remove(i)
                    .trim()
                    .trim_start_matches("- ")
                    .trim()
                    .to_string();
                let head = match lines.iter().position(|l| l.trim() == NO_LONGER) {
                    Some(h) => h,
                    None => {
                        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                            lines.push(String::new());
                        }
                        lines.push(NO_LONGER.to_string());
                        lines.len() - 1
                    }
                };
                // The end of that section: the next heading, or the end.
                let mut end = head + 1;
                while end < lines.len() && !lines[end].trim_start().starts_with('#') {
                    end += 1;
                }
                while end > head + 1 && lines[end - 1].trim().is_empty() {
                    end -= 1;
                }
                lines.insert(end, format!("* {was} (until {today})"));
                closed.push(was);
            }
        }
        // After the last current fact; with none, after the first heading.
        let at = lines
            .iter()
            .rposition(|l| l.trim_start().starts_with("- "))
            .or_else(|| lines.iter().position(|l| l.trim_start().starts_with('#')))
            .map_or(lines.len(), |i| i + 1);
        lines.insert(at, format!("- {fact}"));
        done.push((fact.clone(), closed));
    }
    (lines, done)
}

pub fn remember_at(
    p: &std::path::Path,
    new: &[String],
    today: &str,
    source: &str,
) -> std::io::Result<(usize, Vec<String>)> {
    remember_recording_at(p, None, new, today, source, chrono::Utc::now().timestamp())
}

/// Like [`remember_at`], recording skipped duplicates to `refusals_path`.
pub fn remember_recording_at(
    p: &std::path::Path,
    refusals_path: Option<&Path>,
    new: &[String],
    today: &str,
    source: &str,
    now: i64,
) -> std::io::Result<(usize, Vec<String>)> {
    let text = read(p)?;
    let (lines, done) = apply(&text, new, today);
    if let Some(rp) = refusals_path {
        let mut remaining: Vec<&str> = done.iter().map(|(f, _)| f.as_str()).collect();
        for candidate in new {
            if let Some(pos) = remaining
                .iter()
                .position(|a| a.eq_ignore_ascii_case(candidate))
            {
                remaining.remove(pos);
            } else {
                let _ = crate::memory_refusals::record_at(
                    rp,
                    now,
                    crate::memory_refusals::RefusalKind::Fact,
                    crate::memory_refusals::RefusalReason::Duplicate,
                    Some("duplicate of an existing memory"),
                    Some(candidate),
                );
            }
        }
    }
    if done.is_empty() {
        return Ok((0, Vec::new()));
    }
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Whole or not at all: a crash leaves the old file or the new one, never
    // half of either (synced before the swap, so a power cut can't either).
    let tmp = p.with_extension("md.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    std::io::Write::write_all(&mut f, (lines.join("\n") + "\n").as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(tmp, p)?;
    let closed: Vec<String> = done.iter().flat_map(|(_, c)| c.clone()).collect();
    if crate::features::on("memory-provenance") {
        let mp = meta_path_for(p);
        let mut meta = load_meta(&mp);
        for c in &closed {
            meta.remove(c);
        }
        let now = chrono::Utc::now().timestamp();
        for (fact, _) in &done {
            meta.insert(
                fact.clone(),
                FactMeta {
                    added: now,
                    source: source.to_string(),
                    until: None,
                },
            );
        }
        let _ = save_meta(&mp, &meta);
    }
    Ok((done.len(), closed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_are_the_dash_lines_and_a_request_names_one() {
        assert_eq!(
            facts("# mine\n- I use fish\nnote to self\n-  my editor is Helix \n- \n"),
            vec!["I use fish".to_string(), "my editor is Helix".to_string()]
        );
        assert_eq!(
            fact_in("Remember that I use fish."),
            Some("I use fish".into())
        );
        assert_eq!(
            fact_in("remember: my name is Ada"),
            Some("my name is Ada".into())
        );
        assert_eq!(fact_in("what do you remember"), None);
        assert_eq!(fact_in("remember to buy milk"), None);
        assert_eq!(fact_in("remember that we fixed it?"), None);
    }

    #[test]
    fn notes_from_another_assistant_bring_in_their_list_lines_only() {
        let notes = "# CLAUDE.md\n\nSome intro prose.\n\n## Style\n- Use tabs, not spaces\n* I prefer short answers\n1. My editor is Helix\n- [x] Tests run with cargo nextest\n- Rules:\n  - Nested is fine too\n```\n- not this, it's code\n```\n| a | b |\n- I use fish\n- token: abcdefghijklmnopqrstuvwxyz0123456789ABCD\n- use tabs, NOT spaces\n- **Style:**\n---\n2) 3.11 is my Python\n";
        let have = vec!["I use fish".to_string()];
        assert_eq!(
            importable(notes, &have),
            vec![
                "Use tabs, not spaces",
                "I prefer short answers",
                "My editor is Helix",
                "Tests run with cargo nextest",
                "Nested is fine too",
                "3.11 is my Python",
            ]
        );
        // A plain export (one memory a line) has no list: each line is one.
        assert_eq!(
            importable(
                "\u{feff}Lives in Chennai.\n---\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA\n\nPrefers dark mode.\n",
                &[]
            ),
            vec!["Lives in Chennai.", "Prefers dark mode."]
        );
        assert!(importable("```\nfn main() {}\n```\n# Title\n", &[]).is_empty());
        assert_eq!(
            importable("\u{feff}- I live here\n", &[]),
            vec!["I live here"]
        );
        assert_eq!(
            importable("1.5 GB is all the RAM I have\n", &[]),
            vec!["1.5 GB is all the RAM I have"]
        );
    }

    /// Killed while saving: what's left is a half-written temp file beside
    /// memory.md. The saved facts are untouched and the next save works.
    #[test]
    fn a_save_cut_off_halfway_loses_no_fact() {
        let p = std::env::temp_dir().join(format!(
            "friday-test-crash-{}-{}.md",
            std::process::id(),
            rand::random::<u32>()
        ));
        remember_at(&p, &["I use fish".into()], "2026-11-23", SOURCE_YOU_SAID).unwrap();
        std::fs::write(p.with_extension("md.tmp"), "# What FRIDAY rem").unwrap();
        assert_eq!(facts(&read(&p).unwrap()), vec!["I use fish".to_string()]);
        remember_at(
            &p,
            &["I live in Lisbon".into()],
            "2026-11-23",
            SOURCE_YOU_SAID,
        )
        .unwrap();
        assert_eq!(
            facts(&read(&p).unwrap()),
            vec!["I use fish".to_string(), "I live in Lisbon".to_string()]
        );
        assert!(!p.with_extension("md.tmp").exists());
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(meta_path_for(&p));
    }

    #[test]
    fn a_tidied_list_replaces_the_facts_and_keeps_the_rest_of_the_file() {
        let text = "# What FRIDAY remembers\nmy notes\n- I use fish\n- I use the fish shell\n- I like tea\n\n## No longer true\n* I live in Chennai (until 2026-11-20)\n";
        let tidy = with_facts(text, &["I use the fish shell".into(), "I like tea".into()]);
        assert_eq!(
            tidy,
            "# What FRIDAY remembers\nmy notes\n- I use the fish shell\n- I like tea\n\n## No longer true\n* I live in Chennai (until 2026-11-20)\n"
        );
        assert_eq!(with_facts("", &["a".into()]), "- a\n");
        let p = tidy_prompt(&["I use fish".into()]);
        assert!(
            p.contains("\n\nUse this text as context:\n\"\"\"\n- I use fish\n\"\"\""),
            "{p}"
        );
        assert!(
            crate::goal_runner::carries_quoted_text(&p),
            "no action can come of it"
        );
    }

    #[test]
    fn remember_all_adds_only_what_is_new() {
        // Its own file: other tests write path() at the same time.
        let p = std::env::temp_dir().join(format!("friday-test-import-{}.md", std::process::id()));
        let _ = std::fs::remove_file(&p);
        assert_eq!(
            remember_at(
                &p,
                &["a fact".into(), "A FACT".into(), "two".into()],
                "2026-11-23",
                SOURCE_IMPORTED,
            )
            .unwrap()
            .0,
            2
        );
        assert_eq!(
            remember_at(&p, &["two".into()], "2026-11-23", SOURCE_IMPORTED)
                .unwrap()
                .0,
            0
        );
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(facts(&text), vec!["a fact".to_string(), "two".to_string()]);
        assert!(text.starts_with("# What FRIDAY remembers"));
        // A file that can't be read is never written over.
        let odd = [0xff, 0xfe, b'-', 0, b' ', 0];
        std::fs::write(&p, odd).unwrap();
        assert!(remember_at(&p, &["three".into()], "2026-11-23", SOURCE_IMPORTED).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), odd);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(meta_path_for(&p));
        assert!(!too_long(&["short".into()]));
        assert!(too_long(&vec!["x".repeat(100); 20]));
    }

    #[test]
    fn a_changed_fact_closes_the_old_one_with_a_date() {
        assert_eq!(subject("I moved to Pune"), subject("I live in Chennai"));
        assert_eq!(subject("my editor is Helix").as_deref(), Some("my editor"));
        assert_eq!(subject("I use fish"), None);
        assert_eq!(subject("I joined a gym"), None);
        assert_eq!(subject("my name is on the list"), None);
        assert_eq!(subject("my name is Ada").as_deref(), Some("my name"));
        assert_ne!(subject("my editor is Helix"), subject("my shell is fish"));
        let p = std::env::temp_dir().join(format!("friday-test-change-{}.md", std::process::id()));
        std::fs::write(
            &p,
            "# mine\n- I live in Chennai\n- my editor is Helix\n- I use fish\n",
        )
        .unwrap();
        let (n, closed) = remember_at(
            &p,
            &["I moved to Pune".into()],
            "2026-11-23",
            SOURCE_YOU_SAID,
        )
        .unwrap();
        assert_eq!((n, closed), (1, vec!["I live in Chennai".to_string()]));
        remember_at(
            &p,
            &["my editor is Zed".into()],
            "2026-12-01",
            SOURCE_YOU_SAID,
        )
        .unwrap();
        remember_at(&p, &["I have a cat".into()], "2026-12-02", SOURCE_YOU_SAID).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        // Only what is true now goes with an ask; the old facts stay, dated.
        assert_eq!(
            facts(&text),
            vec![
                "I use fish",
                "I moved to Pune",
                "my editor is Zed",
                "I have a cat"
            ]
        );
        assert!(text.contains("## No longer true\n* I live in Chennai (until 2026-11-23)\n* my editor is Helix (until 2026-12-01)\n"), "{text}");
        assert!(
            text.find("I have a cat").unwrap() < text.find(NO_LONGER).unwrap(),
            "{text}"
        );
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(meta_path_for(&p));
    }

    #[test]
    fn the_persons_notes_stay_put_and_a_preview_matches() {
        let text = "# mine\n- I live in Chennai\n\n## Personal notes\nDon't share credentials\n";
        let (lines, done) = apply(text, &["I moved to Pune".into()], "2026-11-23");
        assert_eq!(
            lines.join("\n"),
            "# mine\n- I moved to Pune\n\n## Personal notes\nDon't share credentials\n\n## No longer true\n* I live in Chennai (until 2026-11-23)"
        );
        assert_eq!(done[0].1, vec!["I live in Chennai".to_string()]);
        // Both in one import: the second closes the first, as --apply does.
        let (_, done) = apply(
            "",
            &["I live in Chennai".into(), "I moved to Pune".into()],
            "d",
        );
        assert_eq!(done[1].1, vec!["I live in Chennai".to_string()]);
        // A backup's past isn't brought back as current.
        assert_eq!(
            importable(
                "- I use fish\n## No longer true\n* I live in Chennai (until 2026-11-23)\n",
                &[]
            ),
            vec!["I use fish"]
        );
    }

    #[test]
    fn a_password_is_a_secret_and_where_it_is_kept_is_not() {
        for secret in [
            "my password is sunflower",
            "my password for github is sunflower",
            "my password's sunflower",
            "the wifi passphrase: correct horse battery",
            "my pin is 4821",
            "my card is 4111 1111 1111 1111",
        ] {
            assert!(holds_secret(secret), "{secret}");
        }
        for fine in [
            "my password is in Bitwarden",
            "I use a password manager and it is KeePass",
            "I use fish",
            "the LED pin is 13",
        ] {
            assert!(!holds_secret(fine), "{fine}");
        }
    }

    #[test]
    fn context_line_skips_expired_keeps_unlisted_and_masks_secrets() {
        let now = 1_800_000_000;
        let text = "# mine\n- I live in Chennai\n- I use fish\n- my editor is Helix\n- token is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789\n- my password is sunflower\n- my card is 4111 1111 1111 1111\n";
        let mut meta = MetaMap::new();
        meta.insert(
            "I live in Chennai".into(),
            FactMeta {
                added: now - 1000,
                source: SOURCE_YOU_SAID.into(),
                until: Some(now - 10),
            },
        );
        meta.insert(
            "my editor is Helix".into(),
            FactMeta {
                added: now - 500,
                source: SOURCE_IMPORTED.into(),
                until: Some(now + 3600),
            },
        );

        let line = context_line_from(text, &meta, now, true).unwrap();
        assert!(!line.contains("Chennai"), "expired skipped: {line}");
        assert!(line.contains("I use fish"), "no entry means shown: {line}");
        assert!(
            line.contains("my editor is Helix"),
            "future until still shown: {line}"
        );
        for secret in ["sk-ant-api03-", "sunflower", "4111"] {
            assert!(!line.contains(secret), "secrets stay here: {line}");
        }

        // With memory-provenance off, nothing is hidden.
        let unhidden = context_line_from(text, &meta, now, false).unwrap();
        assert!(unhidden.contains("I live in Chennai"), "{unhidden}");
    }

    #[test]
    fn sidecar_saves_atomically_0600_tracks_sources_and_falls_back_to_hand_edit() {
        let dir = std::env::temp_dir().join(format!(
            "friday-test-meta-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mem = dir.join("memory.md");
        let meta_p = meta_path_for(&mem);
        assert_eq!(meta_p, dir.join("memory-meta.json"));

        remember_at(&mem, &["I use fish".into()], "2026-12-01", SOURCE_YOU_SAID).unwrap();
        note_added_at(
            &meta_p,
            "I prefer short answers",
            SOURCE_IMPORTED,
            1_796_000_000,
        )
        .unwrap();
        note_tidied_at(
            &meta_p,
            &["I use fish".into(), "I prefer short answers".into()],
            &["I use fish".into(), "Concise answers".into()],
            1_796_100_000,
        )
        .unwrap();

        let loaded = load_meta(&meta_p);
        assert_eq!(
            loaded.get("I use fish").map(|m| m.source.as_str()),
            Some(SOURCE_YOU_SAID)
        );
        assert!(!loaded.contains_key("I prefer short answers"));
        assert_eq!(
            loaded.get("Concise answers").map(|m| m.source.as_str()),
            Some(SOURCE_TIDIED)
        );

        // No entry counts as "edited by hand" with the file's mtime.
        let hand = provenance_for(&mem, &loaded, "written by me");
        assert_eq!(hand.source, SOURCE_EDITED_BY_HAND);
        assert!(hand.added > 0);
        assert_eq!(hand.until, None);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&meta_p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_secret_and_expired_facts_record_refusals() {
        let dir = std::env::temp_dir().join(format!(
            "friday-test-about-refusals-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mem = dir.join("memory.md");
        let meta_p = meta_path_for(&mem);
        let refusals = dir.join("memory-refusals.jsonl");
        let now = 1_800_000_000;

        remember_recording_at(
            &mem,
            Some(&refusals),
            &["I use fish".into(), "I use fish".into()],
            "2026-12-01",
            SOURCE_YOU_SAID,
            now,
        )
        .unwrap();

        let kept = importable_recording(
            "- I use fish\n- token: sk-ant-api03-PLANTED0123456789abcdefghij\n- I live in Pune\n",
            &["I use fish".into()],
            Some(&refusals),
            now + 1,
        );
        assert_eq!(kept, vec!["I live in Pune"]);

        let mut meta = MetaMap::new();
        meta.insert(
            "I use fish".into(),
            FactMeta {
                added: now - 100,
                source: SOURCE_YOU_SAID.into(),
                until: Some(now - 5),
            },
        );
        save_meta(&meta_p, &meta).unwrap();
        assert!(context_line_recording_at(&mem, &meta_p, Some(&refusals), now + 2).is_none());
        // A second read-time pass does not duplicate the expired refusal.
        assert!(context_line_recording_at(&mem, &meta_p, Some(&refusals), now + 3).is_none());

        let raw = std::fs::read_to_string(&refusals).unwrap();
        assert!(!raw.contains("PLANTED"), "secret leaked: {raw}");

        let list = crate::memory_refusals::list_newest_first_at(&refusals);
        assert_eq!(list.len(), 4, "{list:?}");
        assert_eq!(
            list[0].category,
            crate::memory_refusals::RefusalReason::DeferredOrExpired
        );
        assert_eq!(list[0].snippet.as_deref(), Some("I use fish"));
        assert!(list.iter().any(|r| {
            r.category == crate::memory_refusals::RefusalReason::Secret && r.snippet.is_none()
        }));
        assert_eq!(
            list.iter()
                .filter(|r| r.category == crate::memory_refusals::RefusalReason::Duplicate)
                .count(),
            2
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
