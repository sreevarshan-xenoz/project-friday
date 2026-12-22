//! Installed programs on Linux, as the desktop menu lists them: the `.desktop`
//! files in the standard application folders. The desktop loop uses this to
//! turn what a person says ("another terminal", "brave browser") into the
//! entry id `gtk-launch` takes, instead of guessing a program name.

use std::path::{Path, PathBuf};

/// An installed program: the id to launch (`foot`, `brave-browser`) and its display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
}

/// The folders desktop entries live in (user, system, Flatpak), most specific first.
///
/// For TESTS only: `FRIDAY_TEST_APP_DIRS` (a colon-separated list of folders, each holding
/// `.desktop` files directly) replaces the whole list, so a test sees exactly its own menu
/// and never the machine's. It is set by `tests/e2e/hermetic.sh` and the scripts and
/// integration tests that send "open X" asks; nothing sets it for a person.
pub fn app_dirs() -> Vec<PathBuf> {
    app_dirs_from(
        std::env::var("HOME").ok().as_deref(),
        std::env::var("XDG_DATA_HOME").ok().as_deref(),
        std::env::var("XDG_DATA_DIRS").ok().as_deref(),
        std::env::var("FRIDAY_TEST_APP_DIRS").ok().as_deref(),
    )
}

fn app_dirs_from(
    home: Option<&str>,
    data_home: Option<&str>,
    data_dirs: Option<&str>,
    test_dirs: Option<&str>,
) -> Vec<PathBuf> {
    if let Some(list) = test_dirs {
        return list
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .collect();
    }
    let data_home = data_home
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| Path::new(h).join(".local/share")));
    let data_dirs = data_dirs
        .filter(|v| !v.is_empty())
        .unwrap_or("/usr/local/share:/usr/share");
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = &data_home {
        dirs.push(d.join("applications"));
        dirs.push(d.join("flatpak/exports/share/applications"));
    }
    dirs.extend(
        data_dirs
            .split(':')
            .filter(|d| !d.is_empty())
            .map(|d| Path::new(d).join("applications")),
    );
    // Always: a session that sets XDG_DATA_DIRS without it would otherwise lose the system
    // Flatpak apps.
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs
}

/// What the search looks at in one desktop entry (`id` is the file's name
/// without `.desktop`: what `gtk-launch` takes).
#[derive(Default, Debug, Clone)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub generic: String,
    pub keywords: String,
    pub comment: String,
    pub categories: String,
    /// The `Exec` line as written (for a safety check; never run from here).
    pub exec: String,
    /// The `TryExec` line: a program that must exist for the entry to work.
    pub try_exec: String,
    /// `NoDisplay` or `Hidden`: not in the menu (a safety check still reads it).
    pub hidden: bool,
    /// `StartupWMClass`: the window class the app says its windows have.
    pub wm_class: String,
}

fn parse(text: &str) -> Option<Entry> {
    let mut f = Entry::default();
    let (mut in_entry, mut is_app) = (false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Type" => is_app = value.trim() == "Application",
            "NoDisplay" | "Hidden" if value.trim() == "true" => f.hidden = true,
            "Name" => f.name = value.trim().to_string(),
            "GenericName" => f.generic = value.trim().to_string(),
            "Keywords" => f.keywords = value.trim().to_string(),
            "Comment" => f.comment = value.trim().to_string(),
            "Categories" => f.categories = value.trim().to_string(),
            "Exec" => f.exec = value.trim().to_string(),
            "TryExec" => f.try_exec = value.trim().to_string(),
            "StartupWMClass" => f.wm_class = value.trim().to_string(),
            _ => {}
        }
    }
    (is_app && !f.name.is_empty()).then_some(f)
}

/// How well one entry matches the words of `query`: a name match counts most,
/// then the generic name, keywords, categories and the id; 0 is no match.
fn score(id: &str, f: &Entry, tokens: &[String]) -> u32 {
    let name = f.name.to_lowercase();
    let generic = f.generic.to_lowercase();
    let id = id.to_lowercase();
    let other = format!("{} {} {}", f.keywords, f.categories, f.comment).to_lowercase();
    let mut total = 0;
    for t in tokens {
        total += if name == *t || id == *t {
            6
        } else if name.starts_with(t.as_str()) || id.starts_with(t.as_str()) {
            4
        } else if name.contains(t.as_str()) || id.contains(t.as_str()) {
            3
        } else if generic.contains(t.as_str()) {
            2
        } else if other.contains(t.as_str()) {
            1
        } else {
            0
        };
    }
    total
}

/// Every program the menu lists in `dirs` (hidden entries and non-programs
/// left out), in folder order then file name. A program in more than one
/// folder is listed once (the first folder wins).
pub fn entries(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut all = entries_with_hidden(dirs);
    all.retain(|e| !e.hidden);
    all
}

/// [`entries`] and the hidden ones too (`NoDisplay`, `Hidden`): for a check
/// that must know every program a name could start. They are never shown.
pub fn entries_with_hidden(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
            .collect();
        files.sort();
        for path in files {
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let Some(mut entry) = std::fs::read_to_string(&path)
                .ok()
                .as_deref()
                .and_then(parse)
            else {
                continue;
            };
            entry.id = id;
            out.push(entry);
        }
    }
    out
}

/// The one entry `id` names, read from disk now (the first folder that has `<id>.desktop`,
/// as [`entries_with_hidden`] picks it), hidden or not; `None` when no folder has it, it
/// cannot be read, or the id is not a plain file name.
pub fn entry(dirs: &[PathBuf], id: &str) -> Option<Entry> {
    if id.is_empty() || id.contains(['/', '\\', '\0']) || id == "." || id == ".." {
        return None;
    }
    let path = dirs
        .iter()
        .map(|d| d.join(format!("{id}.desktop")))
        // A broken link or an unreadable file still names the entry (it shadows later folders, as
        // `entries_with_hidden` does); reading it then fails.
        .find(|p| std::fs::symlink_metadata(p).is_ok())?;
    let mut entry = parse(&std::fs::read_to_string(path).ok()?)?;
    entry.id = id.to_string();
    Some(entry)
}

/// The installed programs that best match `query`, best first, at most `limit`.
/// A program in more than one folder is listed once (the first folder wins).
pub fn find_apps(dirs: &[PathBuf], query: &str, limit: usize) -> Vec<AppEntry> {
    let tokens: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 2 && !matches!(*t, "an" | "the" | "app" | "another" | "new" | "my"))
        .map(str::to_string)
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u32, AppEntry)> = Vec::new();
    for entry in entries(dirs) {
        let s = score(&entry.id, &entry, &tokens);
        if s > 0 {
            hits.push((
                s,
                AppEntry {
                    id: entry.id,
                    name: entry.name,
                },
            ));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    hits.into_iter().take(limit).map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_flatpak_folder_is_always_listed_and_a_test_list_replaces_everything() {
        let flatpak = PathBuf::from("/var/lib/flatpak/exports/share/applications");
        // XDG_DATA_DIRS set without the Flatpak folder: still listed.
        let dirs = app_dirs_from(Some("/h"), None, Some("/opt/share:/usr/share"), None);
        assert!(dirs.contains(&PathBuf::from("/opt/share/applications")));
        assert!(dirs.contains(&PathBuf::from("/h/.local/share/applications")));
        assert!(dirs.contains(&flatpak), "{dirs:?}");
        // Unset: the defaults and the Flatpak folder.
        let dirs = app_dirs_from(Some("/h"), None, None, None);
        assert!(dirs.contains(&PathBuf::from("/usr/share/applications")));
        assert!(dirs.contains(&flatpak));
        // The test override lists only its own folders (an empty one lists none).
        assert_eq!(
            app_dirs_from(
                Some("/h"),
                Some("/d"),
                Some("/usr/share"),
                Some("/t/a::/t/b")
            ),
            [PathBuf::from("/t/a"), PathBuf::from("/t/b")]
        );
        assert!(app_dirs_from(Some("/h"), None, None, Some("")).is_empty());
    }

    use super::*;

    fn menu(entries: &[(&str, &str)]) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "friday-apps-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, body) in entries {
            std::fs::write(dir.join(file), body).unwrap();
        }
        dir
    }

    const FOOT: &str = "[Desktop Entry]\nType=Application\nName=Foot\nGenericName=Terminal\nComment=A fast, lightweight terminal emulator\nCategories=System;TerminalEmulator;\nExec=foot\n";
    const BRAVE: &str = "[Desktop Entry]\nType=Application\nName=Brave Web Browser\nGenericName=Web Browser\nExec=brave %U\n";
    const FIREFOX: &str =
        "[Desktop Entry]\nType=Application\nName=Firefox\nGenericName=Web Browser\nExec=firefox\n";
    const HIDDEN: &str = "[Desktop Entry]\nType=Application\nName=Foot Server\nNoDisplay=true\n";

    #[test]
    fn a_description_finds_the_program_and_gives_the_entry_id() {
        let dir = menu(&[
            ("foot.desktop", FOOT),
            ("brave-browser.desktop", BRAVE),
            ("firefox.desktop", FIREFOX),
        ]);
        let ids = |q: &str| {
            find_apps(std::slice::from_ref(&dir), q, 5)
                .into_iter()
                .map(|e| e.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("another terminal"), ["foot"]);
        assert_eq!(ids("terminal"), ["foot"]);
        assert_eq!(ids("brave browser")[0], "brave-browser");
        assert_eq!(ids("brave"), ["brave-browser"]);
        assert_eq!(ids("firefox"), ["firefox"]);
        // "browser" alone matches both web browsers (and nothing else).
        let mut browsers = ids("browser");
        browsers.sort();
        assert_eq!(browsers, ["brave-browser", "firefox"]);
        assert!(ids("spreadsheet").is_empty());
        assert!(ids("   ").is_empty());
    }

    #[test]
    fn hidden_entries_and_non_programs_are_left_out() {
        let dir = menu(&[
            ("foot.desktop", FOOT),
            ("footserver.desktop", HIDDEN),
            (
                "link.desktop",
                "[Desktop Entry]\nType=Link\nName=Foot docs\n",
            ),
            ("readme.txt", "Name=foot"),
        ]);
        let found = find_apps(&[dir], "foot", 5);
        assert_eq!(
            found,
            [AppEntry {
                id: "foot".into(),
                name: "Foot".into()
            }]
        );
    }

    #[test]
    fn hidden_entries_are_read_only_when_asked_for() {
        let dir = menu(&[("foot.desktop", FOOT), ("footserver.desktop", HIDDEN)]);
        let ids = |v: Vec<Entry>| v.into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(entries(std::slice::from_ref(&dir))), ["foot"]);
        assert_eq!(
            ids(entries_with_hidden(std::slice::from_ref(&dir))),
            ["foot", "footserver"]
        );
    }

    #[test]
    fn the_first_folder_wins_and_the_limit_applies() {
        let user = menu(&[(
            "foot.desktop",
            "[Desktop Entry]\nType=Application\nName=My Foot\n",
        )]);
        let system = menu(&[
            ("foot.desktop", FOOT),
            ("foot2.desktop", FOOT),
            ("foot3.desktop", FOOT),
        ]);
        let found = find_apps(&[user, system], "foot", 2);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "My Foot");
    }
}
