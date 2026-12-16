//! `find` and `launch`: one ranked index of what a person can open (installed
//! apps, open windows), for a model that is better at copying a key than at
//! guessing a program name. See `docs/roadmap/find-launch.md`.
//!
//! `find` returns at most [`MAX_ROWS`] rows `{label, trail, kind, key}`, best
//! first. `launch` takes a key exactly as `find` gave it, builds the index
//! again and acts only if that key is in it: a typed program name is not a
//! key, and a row that removes, shuts down, locks, installs or runs as root is
//! never a row, so nothing here can reach it. An app starts through the
//! desktop adapter's `launch_app` and a window through its `focus_window`:
//! there is no other way to start a process in this file.
//!
//! The index is built on each call (no process, no timer). It is generic over
//! the desktop adapter (apps from the host's `find_app` on Windows, windows
//! from `windows` with `ids: true`), so it has no platform code but the
//! choice of where apps come from.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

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

/// A key as the model typed it: `app:<id>` or `win:<id>`, nothing else.
pub fn parse_key(key: &str) -> Option<Key> {
    let key = key.trim();
    let (kind, rest) = key.split_once(':')?;
    let ok = !rest.is_empty()
        && rest.chars().count() <= 120
        && rest == rest.trim()
        && !rest.chars().any(char::is_control);
    if !ok {
        return None;
    }
    match kind {
        "app" => Some(Key::App(rest.to_string())),
        "win" => Some(Key::Win(rest.to_string())),
        _ => None,
    }
}

/// The sentence `launch` answers with for a key that is not a row.
pub fn miss(key: &str) -> String {
    let shown: String = key.chars().filter(|c| !c.is_control()).take(60).collect();
    format!(
        "Nothing ran: no row has the key {shown}. Launch a key exactly as find returned it, or find again."
    )
}

// What is never a row. A word counts when it is, or starts with, one of these.
const BLOCKED_PREFIXES: [&str; 29] = [
    "xkill",
    "uninstall",
    "install",
    "remove",
    "delete",
    "erase",
    "wipe",
    "format",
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
    "sudo",
    "gksu",
    "pkexec",
    "systemctl",
    "loginctl",
    "doas",
];
const BLOCKED_WORDS: [&str; 4] = ["su", "rm", "dd", "runuser"];
const BLOCKED_PAIRS: [&str; 4] = ["shut down", "power off", "log out", "sign out"];

/// Whether launching this is safe to offer: its name, id and command (as
/// words) hold nothing that removes, shuts down, restarts, logs out, locks,
/// suspends, installs or runs as another user. Anything else is a row.
pub fn is_safe(text: &str) -> bool {
    let words = words(text);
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

fn query_words(query: &str) -> Vec<String> {
    words(query)
        .into_iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .collect()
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
}

impl Cand {
    fn tier(&self, tokens: &[String]) -> Option<(u8, u32)> {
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
        let extra = self.extra.to_lowercase();
        let (mut worst, mut sum) = (0u8, 0u32);
        for t in tokens {
            let tier = match (in_names(shown, t), in_names(other, t).map(|n| n.max(1))) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) if extra.contains(t.as_str()) => 3,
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
        Some((worst, sum))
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
        let tmp = dir.join(format!("{}.tmp", Self::FILE));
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
        if written.is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(Self::FILE));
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
/// whose name, id or command is not [`is_safe`] is left out.
pub fn apps_from_dirs(dirs: &[PathBuf]) -> Vec<Cand> {
    friday_actions::adapters::apps::entries(dirs)
        .into_iter()
        .filter(|e| is_safe(&format!("{} {} {}", e.name, e.id, e.exec)))
        .map(|e| {
            let kind_of = if e.generic.is_empty() {
                e.categories
                    .split(';')
                    .find(|c| !c.is_empty() && !matches!(*c, "GTK" | "Qt" | "GNOME" | "KDE"))
                    .unwrap_or("")
                    .to_string()
            } else {
                e.generic.clone()
            };
            Cand {
                row: Row {
                    key: format!("app:{}", e.id),
                    label: e.name.clone(),
                    trail: if kind_of.is_empty() {
                        "Applications".into()
                    } else {
                        format!("Applications > {kind_of}")
                    },
                    kind: "app".into(),
                },
                names: vec![e.name, e.id],
                extra: format!("{} {} {}", e.generic, e.keywords, e.categories),
                window: false,
                hosted: false,
            }
        })
        .collect()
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
            let app = w["app"].as_str().unwrap_or("").trim();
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
            let title = if private {
                String::new()
            } else {
                let masked =
                    friday_goal_execution::mask_secrets(w["title"].as_str().unwrap_or("")).0;
                masked.trim().chars().take(60).collect::<String>()
            };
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
        .map(|c| {
            (
                c.names.iter().map(|n| squash(n)).collect(),
                c.extra.clone(),
                c.hosted,
            )
        })
        .collect();
    for w in cands.iter_mut().filter(|c| c.window) {
        let own = squash(&w.names[0]);
        if let Some(app) = apps.iter().find(|(names, _, _)| names.contains(&own)) {
            w.names.push(app.0.join(" "));
            w.extra = format!("{} {}", w.extra, app.1);
            w.hosted |= app.2;
        }
    }
}

/// Where the apps come from, and the rest of what one call needs.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// Linux: the folders of `.desktop` files. `None`: ask the host (Windows).
    pub app_dirs: Option<Vec<PathBuf>>,
    pub private: bool,
    /// The state folder (the use counter); none: no counter.
    pub state: Option<PathBuf>,
}

impl Ctx {
    /// This platform's own sources.
    pub fn system(private: bool, state: Option<PathBuf>) -> Self {
        Self {
            app_dirs: (!cfg!(windows)).then(friday_actions::adapters::apps::app_dirs),
            private,
            state,
        }
    }
}

async fn call(adapter: &dyn ActionAdapter, verb: &str, params: Value) -> Result<Value, String> {
    let res = adapter
        .execute(ActionRequest::new("desktop", verb, params))
        .await;
    if res.success {
        Ok(res.output)
    } else {
        Err(res.error.unwrap_or_else(|| "failed".into()))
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
        Some(dirs) => apps_from_dirs(dirs),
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
            "note": format!("nothing matches \"{}\"; try one or two other words, or say you couldn't find it", query.chars().take(60).collect::<String>())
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
            let known = match &ctx.app_dirs {
                Some(dirs) => apps_from_dirs(dirs)
                    .iter()
                    .any(|c| c.row.key == format!("app:{id}")),
                // The host's own search must still hold this exact name.
                None => apps(adapter, ctx, &id)
                    .await
                    .iter()
                    .any(|c| c.row.label.eq_ignore_ascii_case(&id)),
            };
            if !known {
                return Err(miss(key));
            }
            let mut params = json!({ "app": id });
            if background {
                params["background"] = json!(true);
            }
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
    use async_trait::async_trait;
    use friday_actions::ActionResult;
    use std::sync::Mutex;

    fn temp(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "friday-find-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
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
        let all = apps_from_dirs(&[dir.clone()]);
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
        let mut all = apps_from_dirs(&[dir.clone()]);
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
        let plain = rank(apps_from_dirs(&[dir.clone()]), "browser", &Usage::default());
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
            [("launch_app".to_string(), json!({"app": "brave-browser"}))]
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
                json!({"app": "foot", "background": true})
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
        assert!(find(&desk, &ctx, "open the app").await.is_err());
        let none = find(&desk, &ctx, "spreadsheet").await.unwrap();
        assert!(render_find(&none, "spreadsheet").contains("nothing matches"));
    }

    #[tokio::test]
    async fn on_windows_the_hosts_app_search_is_the_source_and_unsafe_names_are_dropped() {
        let desk =
            Desk::new(json!([{"app": "brave", "title": "Docs", "state": "Normal", "id": "w1"}]));
        let ctx = Ctx {
            app_dirs: None,
            private: false,
            state: None,
        };
        let rows = find(&desk, &ctx, "brave browser").await.unwrap();
        // The open window first; then the host's apps (it matched them itself,
        // so "Brave Beta" stays although "browser" is not in its name).
        assert_eq!(keys(&rows), ["win:w1", "app:Brave", "app:Brave Beta"]);
        assert!(rows.iter().all(|r| !r.label.contains("Uninstall")));
        assert_eq!(
            launch(&desk, &ctx, "app:Brave Beta", false, 1).await,
            Ok("ok".into())
        );
        assert_eq!(
            desk.started()[0],
            ("launch_app".to_string(), json!({"app": "Brave Beta"}))
        );
        assert!(launch(&desk, &ctx, "app:Uninstall Brave", false, 1)
            .await
            .is_err());
        assert!(launch(&desk, &ctx, "app:notepad", false, 1).await.is_err());
        assert_eq!(desk.started().len(), 1);
    }
}
