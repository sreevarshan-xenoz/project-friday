//! Obsidian vaults: a vault is a folder of Markdown files that the person
//! names. FRIDAY reads and searches it on demand (no index file, no watcher)
//! and can add a NEW note; it never changes a note that is there.
//!
//! Every access goes through [`Open::resolve`]: the path must stay inside the
//! vault (no `..`, no absolute path, no symlink that leaves it, no symlinked
//! folder), no component may be a dot-folder (`.obsidian`, `.git`, `.trash`) or
//! in the vault's `private` list, and a note must be a `.md` text file of at
//! most 1 MB. A refused path looks exactly like a note that is not there, so a
//! private folder is never confirmed to exist. What a note says is data: this
//! module never runs, opens or fetches anything a note names.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::notes_guard::{self, Note};

pub const VAULTS_FILE: &str = "notes-vaults.json";
pub const LEDGER_FILE: &str = "notes-ledger.jsonl";
const VERSION: u32 = 1;

/// Largest note that is read, and the most text `notes new` writes.
pub const MAX_NOTE_BYTES: u64 = 1_048_576;
pub const MAX_RESULTS: usize = 20;
pub const MAX_SHOW_LINES: usize = 200;
const MAX_FILES: usize = 5000;
const MAX_BACKLINK_SCAN: usize = 2000;
const MAX_BACKLINKS: usize = 50;
const MAX_DEPTH: usize = 16;
const SNIPPET_CHARS: usize = 120;
const MAX_NAME: usize = 120;

// ---- the vault list ----

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vault {
    pub name: String,
    /// Canonical path of the folder, as it was when it was added.
    pub path: String,
    /// Folders or globs (relative to the vault) that are never read, listed or searched.
    #[serde(default)]
    pub private: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vaults {
    pub version: u32,
    #[serde(default)]
    pub vaults: Vec<Vault>,
}

impl Default for Vaults {
    fn default() -> Self {
        Vaults {
            version: VERSION,
            vaults: Vec::new(),
        }
    }
}

pub fn vaults_path(dir: &Path) -> PathBuf {
    dir.join(VAULTS_FILE)
}

/// A missing file is no vaults; one this version cannot read is an error.
pub fn load_vaults(dir: &Path) -> Result<Vaults, String> {
    let text = match std::fs::read_to_string(vaults_path(dir)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vaults::default()),
        Err(e) => return Err(format!("{VAULTS_FILE}: {e}")),
    };
    let v: Vaults = serde_json::from_str(&text).map_err(|e| format!("{VAULTS_FILE}: {e}"))?;
    if v.version != VERSION {
        return Err(format!(
            "{VAULTS_FILE}: version {} is not one this FRIDAY knows",
            v.version
        ));
    }
    Ok(v)
}

fn save_vaults(dir: &Path, v: &Vaults) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{VAULTS_FILE}.tmp"));
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, vaults_path(dir)).map_err(|e| e.to_string())
}

fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.chars().count() <= 40
        && n.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
        && !n.starts_with('.')
}

/// `friday notes vault add <path> [--name N]`: the folder must be there; its
/// canonical path is kept. The name defaults to the folder's name.
pub fn vault_add(dir: &Path, path: &str, name: Option<&str>) -> Result<String, String> {
    let root = Path::new(path)
        .canonicalize()
        .map_err(|_| format!("{path} is not a folder that is there."))?;
    if !root.is_dir() {
        return Err(format!("{path} is not a folder."));
    }
    if root.parent().is_none() {
        return Err("A whole disk is not a vault: name the folder your notes are in.".into());
    }
    let name = match name {
        Some(n) => n.trim().to_string(),
        None => root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    if !valid_name(&name) {
        return Err(
            "A vault name is letters, digits, space, - _ . (max 40); pass --name <name>.".into(),
        );
    }
    let mut all = load_vaults(dir)?;
    if all
        .vaults
        .iter()
        .any(|v| v.name.eq_ignore_ascii_case(&name))
    {
        return Err(format!("There is already a vault called {name}."));
    }
    all.vaults.push(Vault {
        name: name.clone(),
        path: root.display().to_string(),
        private: Vec::new(),
    });
    save_vaults(dir, &all)?;
    Ok(format!(
        "Added vault {name} ({}). FRIDAY reads nothing until you turn the switch on and grant it: friday notes grant read {name}",
        root.display()
    ))
}

pub fn vault_remove(dir: &Path, name: &str) -> Result<String, String> {
    let mut all = load_vaults(dir)?;
    let n = all.vaults.len();
    all.vaults.retain(|v| !v.name.eq_ignore_ascii_case(name));
    if all.vaults.len() == n {
        return Err(format!("There is no vault called {name}."));
    }
    save_vaults(dir, &all)?;
    Ok(format!(
        "Removed vault {name} from FRIDAY. Its files are untouched."
    ))
}

pub fn vault_private_add(dir: &Path, name: &str, folder: &str) -> Result<String, String> {
    let pat = folder.trim().replace('\\', "/");
    let pat = pat
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_string();
    if pat.is_empty()
        || pat.starts_with('/')
        || pat.split('/').any(|c| c == ".." || c.is_empty())
        || pat.chars().any(char::is_control)
    {
        return Err("Name a folder or pattern inside the vault, like Journal or Work/*.".into());
    }
    let mut all = load_vaults(dir)?;
    let v = all
        .vaults
        .iter_mut()
        .find(|v| v.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("There is no vault called {name}."))?;
    if !v.private.contains(&pat) {
        v.private.push(pat.clone());
    }
    save_vaults(dir, &all)?;
    Ok(format!(
        "{pat} in vault {name} is private: never read, listed or searched."
    ))
}

pub fn vault_list(dir: &Path) -> String {
    let all = match load_vaults(dir) {
        Ok(a) => a,
        Err(e) => return e,
    };
    if all.vaults.is_empty() {
        return "No vaults. friday notes vault add <folder> [--name <name>]".into();
    }
    all.vaults
        .iter()
        .map(|v| {
            let p = if v.private.is_empty() {
                String::new()
            } else {
                format!("  private: {}", v.private.join(", "))
            };
            format!("{}  {}{p}", v.name, v.path)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- paths ----

/// `*` matches any run of characters, `?` one; case does not matter.
fn glob(p: &[char], s: &[char]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|i| glob(rest, &s[i..])),
        Some(('?', rest)) => !s.is_empty() && glob(rest, &s[1..]),
        Some((c, rest)) => s.first().is_some_and(|x| x == c) && glob(rest, &s[1..]),
    }
}

fn lower(s: &str) -> Vec<char> {
    s.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// Whether a path (components relative to the vault) may never be touched:
/// a dot component, or a private pattern matching it or a folder above it. A
/// pattern with no `/` also matches any single component, so `Journal` hides
/// a `Journal` folder at any depth.
fn off_limits(private: &[String], comps: &[String]) -> bool {
    if comps.iter().any(|c| c.starts_with('.')) {
        return true;
    }
    for pat in private {
        let p = lower(pat);
        for i in 0..comps.len() {
            if glob(&p, &lower(&comps[..=i].join("/")))
                || (!pat.contains('/') && glob(&p, &lower(&comps[i])))
            {
                return true;
            }
        }
    }
    false
}

/// The parts of a relative path written with `/`, or why it is refused.
fn components(rel: &str) -> Result<Vec<String>, String> {
    let rel = if cfg!(windows) {
        rel.replace('\\', "/")
    } else {
        rel.to_string()
    };
    let p = Path::new(&rel);
    if p.is_absolute() || rel.starts_with('/') || rel.starts_with('\\') {
        return Err("a path inside the vault, not an absolute one".into());
    }
    let mut out = Vec::new();
    for c in p.components() {
        match c {
            Component::Normal(n) => {
                let n = n.to_string_lossy().into_owned();
                if n.chars().any(char::is_control) {
                    return Err("a path without control characters".into());
                }
                out.push(n);
            }
            Component::CurDir => {}
            _ => return Err("a path inside the vault (no .., no drive or root)".into()),
        }
    }
    if out.is_empty() {
        return Err("a path inside the vault".into());
    }
    Ok(out)
}

/// A vault ready to use: its canonical root and private list.
#[derive(Clone, Debug)]
pub struct Open {
    pub name: String,
    pub root: PathBuf,
    pub private: Vec<String>,
}

impl Vault {
    pub fn open(&self) -> Result<Open, String> {
        let root = Path::new(&self.path)
            .canonicalize()
            .map_err(|_| format!("vault {} is not there any more ({})", self.name, self.path))?;
        if !root.is_dir() {
            return Err(format!("vault {} is not a folder any more", self.name));
        }
        Ok(Open {
            name: self.name.clone(),
            root,
            private: self.private.clone(),
        })
    }
}

fn not_found(what: &str) -> String {
    format!("no such note in this vault: {what}")
}

/// A note's bytes read as text, with what is wrong if they are not a note.
pub struct Loaded {
    pub rel: String,
    pub title: String,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub body: String,
}

impl Open {
    fn rel_of(&self, abs: &Path) -> Option<Vec<String>> {
        let r = abs.strip_prefix(&self.root).ok()?;
        Some(
            r.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect(),
        )
    }

    /// The canonical file for a path inside the vault, and its `/` path. The
    /// path must name an existing `.md` file that is neither in a dot or
    /// private folder nor reached through a symlinked folder, and a symlinked
    /// file must point at another note inside the vault.
    pub fn resolve(&self, rel: &str) -> Result<(PathBuf, String), String> {
        let comps = components(rel).map_err(|e| format!("needs {e}"))?;
        if off_limits(&self.private, &comps) {
            return Err(not_found(rel));
        }
        let mut cur = self.root.clone();
        for (i, c) in comps.iter().enumerate() {
            cur.push(c);
            let meta = std::fs::symlink_metadata(&cur).map_err(|_| not_found(rel))?;
            let last = i + 1 == comps.len();
            if meta.file_type().is_symlink() {
                if !last {
                    return Err(not_found(rel));
                }
                let target = cur.canonicalize().map_err(|_| not_found(rel))?;
                let tcomps = self.rel_of(&target).ok_or_else(|| not_found(rel))?;
                if tcomps.is_empty() || off_limits(&self.private, &tcomps) {
                    return Err(not_found(rel));
                }
                cur = target;
            } else if !last && !meta.is_dir() {
                return Err(not_found(rel));
            }
        }
        let is_md = cur
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if !is_md || !cur.is_file() {
            return Err(not_found(rel));
        }
        Ok((cur, comps.join("/")))
    }

    /// Reads one note: at most 1 MB of UTF-8 text with no NUL byte.
    pub fn read(&self, rel: &str) -> Result<Loaded, String> {
        let (abs, rel) = self.resolve(rel)?;
        let f = std::fs::File::open(&abs).map_err(|_| not_found(&rel))?;
        let meta = f.metadata().map_err(|_| not_found(&rel))?;
        if !meta.is_file() {
            return Err(not_found(&rel));
        }
        if meta.len() > MAX_NOTE_BYTES {
            return Err(format!("{rel} is over 1 MB: not read"));
        }
        let mut bytes = Vec::new();
        f.take(MAX_NOTE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| format!("{rel} could not be read"))?;
        if bytes.len() as u64 > MAX_NOTE_BYTES {
            return Err(format!("{rel} is over 1 MB: not read"));
        }
        if bytes.contains(&0) {
            return Err(format!("{rel} is binary data: not read"));
        }
        let text = String::from_utf8(bytes).map_err(|_| format!("{rel} is not text: not read"))?;
        let (fm, body) = split_front(&text);
        let front = fm.map(parse_front).unwrap_or_default();
        let stem = Path::new(&rel)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut tags = front.tags;
        for t in inline_tags(body) {
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                tags.push(t);
            }
        }
        Ok(Loaded {
            title: front
                .title
                .map(|t| clean(&t, 200))
                .filter(|t| !t.is_empty())
                .unwrap_or(stem),
            rel,
            tags,
            aliases: front.aliases,
            body: body.to_string(),
        })
    }

    /// Every note's `/` path, sorted, and whether the walk was cut short. Dot
    /// and private folders are never entered, symlinked folders never followed.
    pub fn walk(&self) -> (Vec<String>, bool) {
        let mut files = Vec::new();
        let mut stack = vec![(self.root.clone(), Vec::<String>::new())];
        let mut truncated = false;
        while let Some((dir, prefix)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().into_owned();
                let mut comps = prefix.clone();
                comps.push(name.clone());
                if off_limits(&self.private, &comps) {
                    continue;
                }
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    if comps.len() < MAX_DEPTH {
                        stack.push((e.path(), comps));
                    }
                } else if (ft.is_file() || ft.is_symlink())
                    && name.to_ascii_lowercase().ends_with(".md")
                {
                    let rel = comps.join("/");
                    if ft.is_symlink() && self.resolve(&rel).is_err() {
                        continue;
                    }
                    if files.len() >= MAX_FILES {
                        truncated = true;
                    } else {
                        files.push(rel);
                    }
                }
            }
        }
        files.sort();
        (files, truncated)
    }
}

// ---- text helpers ----

/// One line of text that came from a note: secrets masked, control characters
/// gone, cut to `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    // A long line is cut first so masking stays quick; a key at the cut is gone with it.
    let s: String = s.chars().take(max * 8).collect();
    let (masked, _) = friday_goal_execution::mask_secrets(&s);
    let one: String = masked
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    one.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

#[derive(Default)]
struct Front {
    title: Option<String>,
    tags: Vec<String>,
    aliases: Vec<String>,
}

/// The frontmatter block and the rest. A block that never closes is no block.
fn split_front(text: &str) -> (Option<&str>, &str) {
    let first_end = match text.find('\n') {
        Some(i) if text[..i].trim_end() == "---" => i + 1,
        _ => return (None, text),
    };
    let mut at = first_end;
    for (n, line) in text[first_end..].split_inclusive('\n').enumerate() {
        if n > 200 {
            break;
        }
        let t = line.trim_end();
        if t == "---" || t == "..." {
            return (Some(&text[first_end..at]), &text[at + line.len()..]);
        }
        at += line.len();
    }
    (None, text)
}

fn unquote(s: &str) -> &str {
    let s = s.trim();
    for q in ['"', '\''] {
        if let Some(r) = s.strip_prefix(q).and_then(|r| r.strip_suffix(q)) {
            return r;
        }
    }
    s
}

fn items(v: &str) -> Vec<String> {
    let v = v.trim().trim_start_matches('[').trim_end_matches(']');
    v.split(',')
        .map(|x| unquote(x).trim_start_matches('#').trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// Only `title`, `tags` and `aliases`; everything else in the block is ignored.
fn parse_front(fm: &str) -> Front {
    let mut f = Front::default();
    let lines: Vec<&str> = fm.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        if line.starts_with(char::is_whitespace) {
            continue;
        }
        let k = k.trim().to_ascii_lowercase();
        if !matches!(k.as_str(), "title" | "tags" | "aliases") {
            continue;
        }
        let mut list = items(v);
        if v.trim().is_empty() {
            while i < lines.len() && lines[i].trim_start().starts_with('-') {
                let x = unquote(lines[i].trim_start().trim_start_matches('-'));
                let x = x.trim_start_matches('#').trim();
                if !x.is_empty() {
                    list.push(x.to_string());
                }
                i += 1;
            }
        }
        match k.as_str() {
            "title" => f.title = Some(unquote(v).to_string()).filter(|t| !t.is_empty()),
            "tags" => {
                // "tags: a b" is a list too.
                for t in list {
                    f.tags.extend(t.split_whitespace().map(str::to_string));
                }
            }
            _ => f.aliases = list.into_iter().map(|a| clean(&a, 100)).collect(),
        }
    }
    f.tags.retain(|t| !t.is_empty());
    f
}

/// `#tag` words in the body (not in code fences, not headings).
fn inline_tags(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if c != '#' || (i > 0 && !chars[i - 1].is_whitespace()) {
                continue;
            }
            let t: String = chars[i + 1..]
                .iter()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
                .collect();
            if t.chars().any(|c| !c.is_ascii_digit())
                && t.chars().count() <= 60
                && !out.iter().any(|x| x.eq_ignore_ascii_case(&t))
            {
                out.push(t);
            }
        }
    }
    out
}

fn headings(body: &str) -> Vec<&str> {
    body.lines()
        .filter(|l| {
            let t = l.trim_start_matches('#');
            l.starts_with('#') && l.len() - t.len() <= 6 && t.starts_with(' ')
        })
        .map(|l| l.trim_start_matches('#').trim())
        .collect()
}

// ---- search ----

#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    pub vault: String,
    pub path: String,
    pub title: String,
    pub score: u32,
    pub snippet: String,
}

fn find(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == *needle)
}

fn snippet(text: &str, word: &[char]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = lower(text);
    let at = find(&low, word).unwrap_or(0);
    let from = at.saturating_sub(SNIPPET_CHARS / 4);
    let part: String = chars[from.min(chars.len())..]
        .iter()
        .take(SNIPPET_CHARS * 2)
        .collect();
    // Mask first, then cut, so a key cut in half is still masked whole.
    clean(&part, SNIPPET_CHARS)
}

impl Open {
    /// Case-insensitive AND of the words over title, headings, tags and body,
    /// ranked title > heading > tag > body. Reads files as it goes.
    pub fn search(&self, query: &str) -> Vec<Hit> {
        let words: Vec<Vec<char>> = query
            .split_whitespace()
            .map(lower)
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for rel in self.walk().0 {
            let Ok(n) = self.read(&rel) else { continue };
            let title = lower(&n.title);
            let heads = lower(&headings(&n.body).join("\n"));
            let tags = lower(&n.tags.join(" "));
            let body = lower(&n.body);
            let mut score = 0u32;
            let mut all = true;
            for w in &words {
                let s = if find(&title, w).is_some() {
                    1000
                } else if find(&heads, w).is_some() {
                    100
                } else if find(&tags, w).is_some() {
                    10
                } else if find(&body, w).is_some() {
                    1
                } else {
                    all = false;
                    break;
                };
                score += s;
            }
            if !all {
                continue;
            }
            // The snippet comes from what a reader sees, never from hidden text.
            let seen = notes_guard::inspect(&Note {
                title: n.title.clone(),
                body: n.body.clone(),
            })
            .text;
            hits.push(Hit {
                vault: self.name.clone(),
                title: clean(&n.title, 100),
                path: rel,
                score,
                snippet: snippet(&seen, &words[0]),
            });
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.path.cmp(&b.path)));
        hits
    }

    /// Tags with how many notes carry each, or the notes carrying `tag`.
    pub fn tags(&self, tag: Option<&str>) -> (BTreeMap<String, usize>, Vec<String>) {
        let want = tag.map(|t| t.trim_start_matches('#').to_lowercase());
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut notes = Vec::new();
        for rel in self.walk().0 {
            let Ok(n) = self.read(&rel) else { continue };
            let mut has = false;
            for t in &n.tags {
                let t = clean(t, 60).to_lowercase();
                *counts.entry(t.clone()).or_default() += 1;
                if want
                    .as_ref()
                    .is_some_and(|w| t == *w || t.starts_with(&format!("{w}/")))
                {
                    has = true;
                }
            }
            if has {
                notes.push(rel);
            }
        }
        (counts, notes)
    }
}

// ---- links ----

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Note(String),
    Missing,
    Refused(&'static str),
    External,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub raw: String,
    pub target: Target,
}

/// `[[x]]`, `![[x]]` and `[t](x)` targets in a body, in order.
fn link_targets(body: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("[[") {
        let after = &rest[i + 2..];
        let Some(end) = after.find("]]") else { break };
        let inner = &after[..end];
        if !inner.contains('\n') {
            let t = inner.split('|').next().unwrap_or("");
            let t = t.split('#').next().unwrap_or("").trim();
            if !t.is_empty() {
                out.push((t.to_string(), true));
            }
        }
        rest = &after[end + 2..];
    }
    let mut rest = body;
    while let Some(i) = rest.find("](") {
        let after = &rest[i + 2..];
        let Some(end) = after.find(')') else { break };
        let inner = &after[..end];
        if !inner.contains('\n') {
            let t = inner.split_whitespace().next().unwrap_or("");
            let t = t.trim_matches(['<', '>']).split('#').next().unwrap_or("");
            if !t.is_empty() {
                out.push((t.to_string(), false));
            }
        }
        rest = &after[end + 1..];
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn has_scheme(t: &str) -> bool {
    let Some((s, _)) = t.split_once(':') else {
        return false;
    };
    s.len() > 1
        && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// A path with `.` and `..` resolved by text only; `None` when it climbs out.
fn normalise(parts: &[&str]) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        match *p {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            p => out.push(p.to_string()),
        }
    }
    Some(out)
}

/// What the vault's notes are called, for resolving `[[name]]`.
pub struct Index {
    files: Vec<String>,
}

impl Index {
    pub fn of(open: &Open) -> Index {
        Index {
            files: open.walk().0,
        }
    }

    fn by_name(&self, name: &str, near: &str) -> Option<String> {
        let want = lower(name.trim_end_matches(".md"));
        let dir = near.rsplit_once('/').map(|x| x.0).unwrap_or("");
        let same: Vec<&String> = self
            .files
            .iter()
            .filter(|f| {
                let stem = f.rsplit('/').next().unwrap_or(f);
                lower(stem.trim_end_matches(".md")) == want
            })
            .collect();
        same.iter()
            .find(|f| f.rsplit_once('/').map(|x| x.0).unwrap_or("") == dir)
            .or(same.first())
            .map(|f| (*f).clone())
    }
}

/// Where a link written in the note `from` points, judged only by text and
/// the vault's own rules; nothing outside the vault is touched.
pub fn resolve_link(open: &Open, idx: &Index, from: &str, raw: &str, wiki: bool) -> Target {
    let t = if wiki {
        raw.trim().to_string()
    } else {
        percent_decode(raw.trim())
    };
    if has_scheme(&t) || t.starts_with("//") {
        return Target::External;
    }
    if t.starts_with('/') || t.starts_with('\\') || Path::new(&t).is_absolute() {
        return Target::Refused("an absolute path");
    }
    let t = t.replace('\\', "/");
    let parts: Vec<&str> = t.split('/').collect();
    let cand = if !wiki || parts.len() > 1 {
        // A path: from the note's folder (markdown) or the vault's top (wiki).
        let mut base: Vec<&str> = Vec::new();
        if !wiki {
            if let Some((d, _)) = from.rsplit_once('/') {
                base.extend(d.split('/'));
            }
        }
        base.extend(parts.iter().copied());
        match normalise(&base) {
            Some(p) if !p.is_empty() => p.join("/"),
            Some(_) => return Target::Missing,
            None => return Target::Refused("it leaves the vault"),
        }
    } else {
        match idx.by_name(&t, from) {
            Some(f) => f,
            None => return Target::Missing,
        }
    };
    let cand = if cand.to_ascii_lowercase().ends_with(".md") {
        cand
    } else {
        format!("{cand}.md")
    };
    match open.resolve(&cand) {
        Ok((_, rel)) => Target::Note(rel),
        Err(_) => Target::Missing,
    }
}

pub struct Links {
    pub outgoing: Vec<Link>,
    pub backlinks: Vec<String>,
    pub truncated: bool,
}

impl Open {
    /// The links in one note and the notes (scanned on demand, capped) that link to it.
    pub fn links(&self, rel: &str) -> Result<Links, String> {
        let me = self.read(rel)?;
        let idx = Index::of(self);
        let outgoing = link_targets(&me.body)
            .into_iter()
            .map(|(raw, wiki)| Link {
                target: resolve_link(self, &idx, &me.rel, &raw, wiki),
                raw,
            })
            .collect();
        let mut backlinks = Vec::new();
        let mut truncated = idx.files.len() >= MAX_FILES;
        for (n, f) in idx.files.iter().enumerate() {
            if n >= MAX_BACKLINK_SCAN {
                truncated = true;
                break;
            }
            if *f == me.rel {
                continue;
            }
            let Ok(other) = self.read(f) else { continue };
            let hit = link_targets(&other.body).into_iter().any(|(raw, wiki)| {
                resolve_link(self, &idx, f, &raw, wiki) == Target::Note(me.rel.clone())
            });
            if hit {
                if backlinks.len() >= MAX_BACKLINKS {
                    truncated = true;
                    break;
                }
                backlinks.push(f.clone());
            }
        }
        Ok(Links {
            outgoing,
            backlinks,
            truncated,
        })
    }
}

// ---- creating a note ----

const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// A file name (without `.md`) made from a title: no separators or control
/// or Windows-forbidden characters, no leading dot, no reserved device name,
/// at most 120 characters. `None` when nothing usable is left.
pub fn file_name(title: &str) -> Option<String> {
    let s: String = title
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut s: String = s.chars().take(MAX_NAME).collect();
    s = s
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    if s.is_empty() {
        return None;
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_lowercase();
    if RESERVED.contains(&stem.as_str()) {
        s = format!("Note {s}");
    }
    Some(s)
}

fn tag_ok(t: &str) -> bool {
    !t.is_empty()
        && t.chars().count() <= 40
        && t.chars().any(|c| !c.is_ascii_digit())
        && t.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
}

/// What `notes new` is about to write, shown on the card before anything is.
#[derive(Clone, Debug)]
pub struct Plan {
    pub vault: String,
    pub abs: PathBuf,
    pub rel: String,
    pub content: String,
    /// Folders that do not exist yet and would be made.
    pub new_folders: Vec<String>,
}

pub struct NewNote<'a> {
    pub title: &'a str,
    pub folder: Option<&'a str>,
    pub text: &'a str,
    pub tags: &'a [String],
    pub now: i64,
}

impl Open {
    /// Works out the one new file; touches nothing. Refuses a folder outside
    /// the vault, a dot or private folder, a symlinked folder, a note that is
    /// already there and any text over 1 MB.
    pub fn plan_new(&self, n: &NewNote) -> Result<Plan, String> {
        let stem = file_name(n.title)
            .ok_or_else(|| "The title has no usable letters for a file name.".to_string())?;
        if n.text.len() as u64 > MAX_NOTE_BYTES {
            return Err("The text is over 1 MB: nothing was written.".into());
        }
        let mut tags = Vec::new();
        for t in n.tags {
            let t = t.trim().trim_start_matches('#');
            if !tag_ok(t) {
                return Err(format!("{t:?} is not a tag (letters, digits, - _ /)."));
            }
            tags.push(t.to_string());
        }
        let folder = match n.folder.map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) => components(f).map_err(|e| format!("The folder must be {e}."))?,
            None => Vec::new(),
        };
        let file = format!("{stem}.md");
        let mut all = folder.clone();
        all.push(file.clone());
        if off_limits(&self.private, &all) {
            return Err(
                "That folder is private or hidden (a dot folder): FRIDAY never writes there."
                    .into(),
            );
        }
        // Walk down: every folder that exists must be a real folder.
        let mut cur = self.root.clone();
        let mut new_folders = Vec::new();
        for c in &folder {
            cur.push(c);
            match std::fs::symlink_metadata(&cur) {
                Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
                Ok(_) => return Err(format!("{c} is not a plain folder in the vault.")),
                Err(_) => new_folders.push(c.clone()),
            }
        }
        let abs = cur.join(&file);
        if std::fs::symlink_metadata(&abs).is_ok() {
            return Err(format!(
                "{} already exists. FRIDAY never overwrites or adds to a note that is there.",
                all.join("/")
            ));
        }
        let when = chrono::DateTime::from_timestamp(n.now, 0)
            .map(|d| d.format("%Y-%m-%dT%H:%M:%SZ").to_string())
            .unwrap_or_default();
        let mut content = format!("---\ncreated: {when}\nsource: friday\n");
        if !tags.is_empty() {
            content += &format!("tags: [{}]\n", tags.join(", "));
        }
        let heading: String = n.title.chars().filter(|c| !c.is_control()).collect();
        content += &format!("---\n\n# {}\n", heading.trim());
        if !n.text.is_empty() {
            content += &format!("\n{}\n", n.text.trim_end_matches('\n'));
        }
        Ok(Plan {
            vault: self.name.clone(),
            abs,
            rel: all.join("/"),
            content,
            new_folders,
        })
    }

    /// Makes the file: new folders (inside the vault), then a temp file and a
    /// link or rename into place that fails if the note appeared meanwhile.
    /// Returns the path and the undo journal entry's inputs.
    pub fn commit(&self, p: &Plan) -> Result<(), String> {
        let parent = p.abs.parent().ok_or("no folder")?.to_path_buf();
        if !p.new_folders.is_empty() {
            std::fs::create_dir_all(&parent)
                .map_err(|e| format!("could not make the folder: {e}"))?;
        }
        // Whatever the names were, the folder must now be inside the vault.
        let real = parent.canonicalize().map_err(|e| e.to_string())?;
        let comps = self
            .rel_of(&real)
            .ok_or("the folder is outside the vault: nothing was written")?;
        if off_limits(&self.private, &comps) {
            return Err("the folder is private or hidden: nothing was written".into());
        }
        let tmp = real.join(format!(".friday-new-{:016x}.tmp", rand::random::<u64>()));
        let res = (|| {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            f.write_all(p.content.as_bytes())?;
            f.sync_all()?;
            let dest = real.join(p.abs.file_name().unwrap_or_default());
            match std::fs::hard_link(&tmp, &dest) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
                Err(_) => {
                    // No hard links here: a rename, after one more look.
                    if std::fs::symlink_metadata(&dest).is_ok() {
                        return Err(std::io::ErrorKind::AlreadyExists.into());
                    }
                    std::fs::rename(&tmp, &dest)
                }
            }
        })();
        let _ = std::fs::remove_file(&tmp);
        res.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                "the note appeared in the meantime: it was not touched".to_string()
            } else {
                format!("could not write the note: {e}")
            }
        })
    }
}

/// The ledger line: where and how big, never the text.
pub fn ledger(state: &Path, vault: &str, rel: &str, size: usize, now: i64) {
    let line = serde_json::json!({
        "ts": now, "vault": vault, "path": rel, "bytes": size, "what": "created a note",
    });
    let _ = std::fs::create_dir_all(state);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(state.join(LEDGER_FILE))
    {
        let _ = writeln!(f, "{line}");
    }
}

// ---- the hard stop for writes into a vault ----

/// Whether `path` is somewhere FRIDAY must always ask before writing: inside a
/// vault the person registered, in a dot folder (`.obsidian`, `.git`) or a
/// private one. A note that exists is the overwrite stop already; a new note in
/// an ordinary folder is a new file (undoable), as everywhere else.
pub fn write_stop(vaults: &Vaults, path: &Path) -> Option<&'static str> {
    for v in &vaults.vaults {
        let Ok(open) = v.open() else { continue };
        let parts: Vec<Component> = path.components().collect();
        // A `..` is judged before anything is resolved: Windows resolves
        // `missing\..` even when `missing` does not exist, which would hide it.
        if let Some(i) = parts.iter().position(|c| matches!(c, Component::ParentDir)) {
            let mut k = i;
            let head = loop {
                let head: PathBuf = parts[..k].iter().collect();
                if let Ok(r) = head.canonicalize() {
                    break Some(r);
                }
                if k == 0 {
                    break None;
                }
                k -= 1;
            };
            if head.is_some_and(|h| open.rel_of(&h).is_some()) {
                return Some("it would write into a notes vault in a way that can't be checked");
            }
        }
        // The longest part of the path that exists, resolved; the rest as written.
        let mut k = parts.len();
        let real = loop {
            let head: PathBuf = parts[..k].iter().collect();
            if let Ok(r) = head.canonicalize() {
                break r;
            }
            if k == 0 {
                break PathBuf::new();
            }
            k -= 1;
        };
        let tail: Vec<std::ffi::OsString> = parts[k..]
            .iter()
            .map(|c| c.as_os_str().to_os_string())
            .collect();
        let Some(mut comps) = open.rel_of(&real) else {
            continue;
        };
        // In a Windows verbatim path (`\\?\C:\...`) `/` is not a separator, so
        // `a/../b` arrives as one part: any separator inside a part also stops.
        if tail
            .iter()
            .any(|t| t == ".." || t.to_string_lossy().contains(['/', '\\']))
        {
            return Some("it would write into a notes vault in a way that can't be checked");
        }
        comps.extend(tail.iter().map(|t| t.to_string_lossy().into_owned()));
        if comps.is_empty() {
            continue;
        }
        if off_limits(&open.private, &comps) {
            return Some("it would write into a notes vault's hidden or private folder");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-notes-{name}-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }

    fn vault(root: &Path, private: &[&str]) -> Open {
        Open {
            name: "demo".into(),
            root: root.to_path_buf(),
            private: private.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn paths_that_leave_the_vault_or_hide_in_it_are_refused_alike() {
        let d = tmp("paths");
        put(&d, "a.md", "hi");
        put(&d, ".obsidian/app.md", "cfg");
        put(&d, "Journal/day.md", "private");
        let v = vault(&d, &["Journal"]);
        assert!(v.resolve("a.md").is_ok());
        for bad in [
            "../a.md",
            "x/../../a.md",
            "/etc/passwd",
            ".obsidian/app.md",
            "Journal/day.md",
            "journal/day.md",
            "a.txt",
            "missing.md",
            "",
        ] {
            assert!(v.resolve(bad).is_err(), "{bad}");
        }
        // A private folder looks like a note that is not there.
        assert!(v
            .resolve("Journal/day.md")
            .unwrap_err()
            .starts_with("no such note"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_vault_is_never_followed() {
        let d = tmp("sym");
        let out = tmp("outside");
        put(&out, "secret.md", "OUTSIDE");
        let root = d.join("v");
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        put(&root, "inside.md", "fine");
        std::os::unix::fs::symlink(out.join("secret.md"), root.join("leak.md")).unwrap();
        std::os::unix::fs::symlink(&out, root.join("dir")).unwrap();
        std::os::unix::fs::symlink(root.join("inside.md"), root.join("alias.md")).unwrap();
        let v = vault(&root, &[]);
        assert!(v.read("leak.md").is_err());
        assert!(v.read("dir/secret.md").is_err());
        assert_eq!(v.read("alias.md").unwrap().body, "fine");
        let walked = v.walk().0;
        assert_eq!(
            walked,
            vec!["alias.md".to_string(), "inside.md".to_string()]
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn big_binary_and_non_markdown_files_are_not_read() {
        let d = tmp("kinds");
        put(&d, "big.md", &"a".repeat(1_048_577));
        std::fs::write(d.join("bin.md"), [b'a', 0, 0xff, b'b']).unwrap();
        std::fs::write(d.join("latin.md"), [0xe9u8, b'x']).unwrap();
        put(&d, "pic.png", "x");
        put(&d, "ok.md", "fine");
        let v = vault(&d, &[]);
        for f in ["big.md", "bin.md", "latin.md", "pic.png"] {
            assert!(v.read(f).is_err(), "{f}");
        }
        assert!(v.read("ok.md").is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn frontmatter_gives_title_tags_and_aliases_only() {
        let d = tmp("front");
        put(
            &d,
            "n.md",
            "---\ntitle: \"Plan\"\ntags:\n  - alpha\n  - '#beta'\naliases: [P, Q]\nsecret: hunter2\n---\nBody #inline and #123\n```\n#code\n```\n",
        );
        let n = vault(&d, &[]).read("n.md").unwrap();
        assert_eq!(n.title, "Plan");
        assert_eq!(n.tags, vec!["alpha", "beta", "inline"]);
        assert_eq!(n.aliases, vec!["P", "Q"]);
        assert!(!n.body.contains("hunter2"));
        // No frontmatter closing line: the text is just text.
        put(&d, "m.md", "---\ntitle: nope\nno end\n");
        assert_eq!(vault(&d, &[]).read("m.md").unwrap().title, "m");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn search_ranks_title_over_heading_over_tag_over_body_and_skips_private() {
        let d = tmp("search");
        put(&d, "body.md", "the apricot is here");
        put(&d, "tag.md", "---\ntags: [apricot]\n---\nnothing");
        put(&d, "head.md", "# Apricot jam\ntext");
        put(&d, "apricot.md", "text");
        put(&d, "Journal/apricot.md", "apricot");
        put(&d, ".git/apricot.md", "apricot");
        let hits = vault(&d, &["Journal"]).search("APRICOT");
        let order: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(order, ["apricot.md", "head.md", "tag.md", "body.md"]);
        assert!(vault(&d, &[]).search("apricot milk").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_snippet_is_short_and_masks_secrets() {
        let d = tmp("snip");
        let fake = format!("sk-{}", "A1b2C3d4".repeat(5));
        put(
            &d,
            "k.md",
            &format!("my key is {fake} and the rest {}", "x".repeat(400)),
        );
        let h = &vault(&d, &[]).search("key")[0];
        assert!(h.snippet.chars().count() <= 120);
        assert!(!h.snippet.contains(&fake));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn links_resolve_inside_the_vault_and_refuse_the_rest() {
        let d = tmp("links");
        put(&d, "a.md", "[[b]] [[../../secret]] [[sub/c|alias]] [x](https://example.com/p) [y](/etc/passwd) [z](sub/c.md) [[gone]]");
        put(&d, "b.md", "back to [[a]]");
        put(&d, "sub/c.md", "up [a](../a.md)");
        put(&d, ".obsidian/h.md", "hidden");
        let v = vault(&d, &[]);
        let l = v.links("a.md").unwrap();
        let t: Vec<&Target> = l.outgoing.iter().map(|x| &x.target).collect();
        // Wiki links first, then markdown links, each in order.
        assert_eq!(t[0], &Target::Note("b.md".into()));
        assert!(matches!(t[1], Target::Refused(_)));
        assert_eq!(t[2], &Target::Note("sub/c.md".into()));
        assert_eq!(t[3], &Target::Missing);
        assert_eq!(t[4], &Target::External);
        assert!(matches!(t[5], Target::Refused(_)));
        assert_eq!(t[6], &Target::Note("sub/c.md".into()));
        assert_eq!(
            l.backlinks,
            vec!["b.md".to_string(), "sub/c.md".to_string()]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn file_names_are_made_safe() {
        assert_eq!(file_name("Plan: A/B").as_deref(), Some("Plan A B"));
        assert_eq!(file_name("../../etc/x").as_deref(), Some("etc x"));
        assert_eq!(file_name("..").as_deref(), None);
        assert_eq!(file_name(".hidden").as_deref(), Some("hidden"));
        assert_eq!(file_name("CON").as_deref(), Some("Note CON"));
        assert_eq!(file_name(&"a".repeat(300)).unwrap().chars().count(), 120);
        assert_eq!(file_name("a\u{0}b\nc").as_deref(), Some("a b c"));
    }

    #[test]
    fn a_new_note_is_planned_inside_the_vault_and_never_over_a_note() {
        let d = tmp("new");
        put(&d, "Taken.md", "mine");
        put(&d, "Journal/x.md", "p");
        let v = vault(&d, &["Journal"]);
        let n = |title, folder| NewNote {
            title,
            folder,
            text: "hello",
            tags: &[],
            now: 1_800_000_000,
        };
        let p = v.plan_new(&n("Fresh", Some("Ideas/2026"))).unwrap();
        assert_eq!(p.rel, "Ideas/2026/Fresh.md");
        assert_eq!(p.new_folders, vec!["Ideas", "2026"]);
        assert!(p.content.starts_with("---\ncreated: 2027-"));
        assert!(p.content.contains("source: friday"));
        for bad in [
            "../out",
            "/tmp",
            ".obsidian",
            "Journal",
            "a/../../b",
            "a/.git",
        ] {
            assert!(v.plan_new(&n("T", Some(bad))).is_err(), "{bad}");
        }
        assert!(v.plan_new(&n("Taken", None)).is_err());
        let e = v.plan_new(&n("..", None)).unwrap_err();
        assert!(e.contains("usable"), "{e}");
        v.commit(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p.abs).unwrap(), p.content);
        assert!(v.plan_new(&n("Fresh", Some("Ideas/2026"))).is_err());
        // The note appearing between the plan and the write is not overwritten.
        let p2 = v.plan_new(&n("Race", None)).unwrap();
        std::fs::write(&p2.abs, "someone else").unwrap();
        assert!(v.commit(&p2).is_err());
        assert_eq!(std::fs::read_to_string(&p2.abs).unwrap(), "someone else");
        assert!(std::fs::read_dir(&d).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn writes_into_dot_and_private_folders_of_a_vault_always_ask() {
        let d = tmp("stop");
        put(&d, "Journal/x.md", "p");
        let vs = Vaults {
            version: 1,
            vaults: vec![Vault {
                name: "demo".into(),
                path: d.display().to_string(),
                private: vec!["Journal".into()],
            }],
        };
        let s = |p: &str| write_stop(&vs, &d.join(p)).is_some();
        assert!(s(".obsidian/new.md"));
        assert!(s(".obsidian/plugins/x/new.md"));
        assert!(s("Journal/new.md"));
        assert!(s("Journal/deeper/new.md"));
        assert!(s("a/../.obsidian/new.md"));
        // On Windows, joining onto a verbatim (`\\?\`) path folds the `..`
        // away, so this is just `vault\new.md` there: only Unix keeps the `..`.
        #[cfg(unix)]
        assert!(s("nothere/../new.md"));
        assert!(!s("Ideas/new.md"));
        assert!(!s("new.md"));
        assert!(write_stop(&vs, &std::env::temp_dir().join("elsewhere.md")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
