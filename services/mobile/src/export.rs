//! `friday export <folder>` (switch: `readable-export`): what FRIDAY has
//! stored about the person as one readable Markdown file, `friday-export.md`.
//!
//! Only four named sources are read: memory.md, the answers the person gave
//! `friday know` (know.json), the saved answers (answers.1.md, answers.md)
//! and the question history (ask-history). Nothing else is copied: not
//! settings, friday.env, keys, provider receipts, screen context or device
//! data. Keys and passwords are blanked in the text, and so is the value of
//! every configured credential wherever it appears.

use std::path::{Path, PathBuf};

use crate::backup;

/// The name of the file written in the folder.
pub const FILE: &str = "friday-export.md";
const MASKED: &str = "[secret masked]";
const MARK: &str = "<!-- friday answer -->";

/// The explicit list of files the export reads.
pub struct Sources {
    pub memory: PathBuf,
    pub know: PathBuf,
    pub answers: Vec<PathBuf>,
    pub history: PathBuf,
}

impl Sources {
    /// FRIDAY's own files: `config` is its config folder, `state` its state folder.
    pub fn in_dirs(config: &Path, state: &Path) -> Self {
        Self {
            memory: config.join("memory.md"),
            know: state.join("know.json"),
            answers: vec![state.join("answers.1.md"), state.join("answers.md")],
            history: state.join("ask-history"),
        }
    }
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

/// Values of the configured credentials (KEY, TOKEN, SECRET, PASS settings)
/// in `friday.env` text and in `vars`, longest first.
pub fn credential_values(env_text: &str, vars: &[(String, String)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: &str, value: &str| {
        let v = value.trim().trim_matches(['"', '\'']).trim();
        let flag = matches!(
            v.to_ascii_lowercase().as_str(),
            "true" | "false" | "yes" | "no" | "on" | "off"
        );
        if backup::secret_name(name) && v.chars().count() >= 6 && !flag {
            out.push(v.to_string());
        }
    };
    for l in env_text.lines() {
        let l = l.trim_start();
        if l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").unwrap_or(l);
        if let Some((name, value)) = l.split_once('=') {
            add(name.trim(), value);
        }
    }
    for (name, value) in vars {
        add(name, value);
    }
    out.sort_by_key(|v| std::cmp::Reverse(v.len()));
    out.dedup();
    out
}

fn clean(text: &str, secrets: &[String]) -> String {
    let mut t = text.to_string();
    for s in secrets {
        t = t.replace(s.as_str(), MASKED);
    }
    friday_goal_execution::mask_secrets(&t).0
}

/// The Markdown text of the export.
pub fn render(src: &Sources, secrets: &[String]) -> String {
    let mut out = String::from(
        "# What FRIDAY has stored about you\n\nWritten by `friday export`. Keys and passwords are blanked.\n",
    );
    let section = |out: &mut String, title: &str, body: String| {
        out.push_str(&format!("\n## {title}\n\n"));
        if body.trim().is_empty() {
            out.push_str("(nothing saved)\n");
        } else {
            out.push_str(body.trim_end());
            out.push('\n');
        }
    };
    section(&mut out, "Memory notes", clean(&read(&src.memory), secrets));
    let prefs = serde_json::from_str::<serde_json::Value>(&read(&src.know))
        .ok()
        .and_then(|v| v.get("answers").and_then(|a| a.as_object().cloned()))
        .map(|m| {
            m.iter()
                .map(|(k, v)| format!("- {k}: {}\n", v.as_str().unwrap_or("")))
                .collect::<String>()
        })
        .unwrap_or_default();
    section(&mut out, "Preferences", clean(&prefs, secrets));
    let mut answers = String::new();
    let mut n = 0;
    for p in &src.answers {
        for block in read(p).split(MARK).skip(1) {
            let body = block.trim().trim_end_matches("---").trim();
            if !body.is_empty() {
                n += 1;
                answers.push_str(&format!("### Answer {n}\n\n{body}\n\n"));
            }
        }
    }
    section(&mut out, "Saved answers", clean(&answers, secrets));
    let history: String = read(&src.history)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| format!("- {l}\n"))
        .collect();
    section(&mut out, "Question history", clean(&history, secrets));
    out
}

/// Checks `dest` can take the file: not inside FRIDAY's own folders, not a
/// symlink or a file, and empty (any entry at all, hidden ones too, means no)
/// or not there yet. Touches nothing.
pub fn check_destination(dest: &Path, own: &[(&str, PathBuf)]) -> Result<(), String> {
    let mut near = dest;
    while std::fs::symlink_metadata(near).is_err() {
        match near.parent() {
            Some(p) if !p.as_os_str().is_empty() => near = p,
            _ => {
                near = Path::new(".");
                break;
            }
        }
    }
    backup::outside_sources(near, own, "the export")?;
    match std::fs::symlink_metadata(dest) {
        Err(_) => Ok(()),
        Ok(m) if m.file_type().is_symlink() => {
            Err(format!("{} is a link; name a plain folder", dest.display()))
        }
        Ok(m) if !m.is_dir() => Err(format!("{} isn't a folder", dest.display())),
        Ok(_) => match std::fs::read_dir(dest) {
            Ok(mut d) => match d.next() {
                None => Ok(()),
                Some(_) => Err(format!(
                    "{} isn't empty; name an empty or new folder",
                    dest.display()
                )),
            },
            Err(e) => Err(format!("can't read {}: {e}", dest.display())),
        },
    }
}

/// Writes the export into `dest`. Returns the file's path.
pub fn run(
    dest: &Path,
    src: &Sources,
    own: &[(&str, PathBuf)],
    secrets: &[String],
) -> Result<PathBuf, String> {
    use std::io::Write;
    check_destination(dest, own)?;
    let text = render(src, secrets);
    let existed = dest.exists();
    if !existed {
        let mut b = std::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(dest).map_err(|e| e.to_string())?;
    }
    let path = dest.join(FILE);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let wrote = opts
        .open(&path)
        .and_then(|mut f| f.write_all(text.as_bytes()));
    if let Err(e) = wrote {
        let _ = std::fs::remove_file(&path);
        if !existed {
            let _ = std::fs::remove_dir(dest);
        }
        return Err(e.to_string());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fx {
        root: PathBuf,
        src: Sources,
        own: Vec<(&'static str, PathBuf)>,
        key: String,
    }

    fn fx(name: &str) -> Fx {
        let root =
            std::env::temp_dir().join(format!("friday-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (cfg, st) = (root.join("cfg"), root.join("state"));
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::create_dir_all(&st).unwrap();
        let key = format!("zz{}", "q".repeat(24));
        std::fs::write(
            cfg.join("memory.md"),
            format!("- I use the fish shell\n- my work key is {key}\n"),
        )
        .unwrap();
        std::fs::write(
            cfg.join("friday.env"),
            format!("EXAMPLE_API_KEY={key}\nOTHER=1\n"),
        )
        .unwrap();
        std::fs::write(st.join("know.json"), r#"{"answers":{"length":"brief"}}"#).unwrap();
        std::fs::write(
            st.join("answers.md"),
            format!("{MARK}\nUse `ls -la`.\n\n---\n\n"),
        )
        .unwrap();
        std::fs::write(st.join("ask-history"), "how do I list files\n").unwrap();
        std::fs::write(st.join("provider-receipt.json"), "receipt-marker").unwrap();
        let own = vec![("config", cfg.clone()), ("state", st.clone())];
        Fx {
            src: Sources::in_dirs(&cfg, &st),
            own,
            root,
            key,
        }
    }

    fn secrets(f: &Fx) -> Vec<String> {
        credential_values(&read(&f.root.join("cfg/friday.env")), &[])
    }

    #[test]
    fn the_four_sources_appear_each_under_a_heading() {
        let f = fx("four");
        let dest = f.root.join("out");
        let p = run(&dest, &f.src, &f.own, &secrets(&f)).unwrap();
        let t = read(&p);
        for want in [
            "## Memory notes",
            "I use the fish shell",
            "## Preferences",
            "- length: brief",
            "## Saved answers",
            "Use `ls -la`.",
            "## Question history",
            "- how do I list files",
        ] {
            assert!(t.contains(want), "missing {want}");
        }
        assert!(!t.contains("receipt-marker"));
        let _ = std::fs::remove_dir_all(&f.root);
    }

    #[test]
    fn a_configured_key_is_blanked_wherever_it_appears() {
        let f = fx("key");
        let dest = f.root.join("out");
        let p = run(&dest, &f.src, &f.own, &secrets(&f)).unwrap();
        let t = read(&p);
        assert!(!t.contains(&f.key));
        assert!(t.contains(MASKED));
        // Also from the environment, with no friday.env line.
        let vars = vec![("MY_SERVICE_TOKEN".to_string(), f.key.clone())];
        assert_eq!(credential_values("", &vars), vec![f.key.clone()]);
        let _ = std::fs::remove_dir_all(&f.root);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_file_is_written_with_private_modes() {
        use std::os::unix::fs::PermissionsExt;
        let f = fx("mode");
        let dest = f.root.join("new/out");
        let p = run(&dest, &f.src, &f.own, &[]).unwrap();
        let names: Vec<_> = std::fs::read_dir(&dest).unwrap().flatten().collect();
        assert_eq!(names.len(), 1);
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let _ = std::fs::remove_dir_all(&f.root);
    }

    #[test]
    fn a_hidden_file_makes_the_folder_not_empty_and_it_is_left_alone() {
        let f = fx("hidden");
        let dest = f.root.join("out");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join(".keep"), "").unwrap();
        assert!(run(&dest, &f.src, &f.own, &[]).is_err());
        let names: Vec<_> = std::fs::read_dir(&dest).unwrap().flatten().collect();
        assert_eq!(names.len(), 1);
        let _ = std::fs::remove_dir_all(&f.root);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_a_file_and_an_own_folder_are_refused() {
        let f = fx("refuse");
        let real = f.root.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = f.root.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(run(&link, &f.src, &f.own, &[]).is_err());
        assert!(!real.join(FILE).exists());
        let file = f.root.join("plain");
        std::fs::write(&file, "x").unwrap();
        assert!(run(&file, &f.src, &f.own, &[]).is_err());
        assert!(run(&f.root.join("cfg/sub"), &f.src, &f.own, &[]).is_err());
        let _ = std::fs::remove_dir_all(&f.root);
    }

    #[test]
    fn an_existing_export_is_never_overwritten() {
        let f = fx("again");
        let dest = f.root.join("out");
        run(&dest, &f.src, &f.own, &[]).unwrap();
        let before = read(&dest.join(FILE));
        assert!(run(&dest, &f.src, &f.own, &[]).is_err());
        assert_eq!(read(&dest.join(FILE)), before);
        let _ = std::fs::remove_dir_all(&f.root);
    }
}
