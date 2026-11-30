//! What FRIDAY may do without asking, at the level the person set
//! (`friday autonomy`): `ask-all` and `ask-risky` leave every ask as it is;
//! `act` runs what can be taken back and says what it did. Four things always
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
        Some("act") => Level::Act,
        _ => Level::AskRisky,
    }
}

pub fn level() -> Level {
    level_from(std::env::var("FRIDAY_AUTONOMY").ok().as_deref())
}

/// Which hard stop an action is, if it is one (the word is for the person).
/// `tool` and `exact` are what the confirmation gate was given.
pub fn hard_stop(tool: &str, exact: &str) -> Option<&'static str> {
    match tool {
        "terminal" => command_stop(exact),
        "filesystem.write" => {
            let path = exact.strip_prefix("write ").unwrap_or(exact).trim();
            Path::new(path)
                .exists()
                .then_some("it would overwrite a file that is there")
        }
        // Moving a window, opening an app: nothing is lost. Closing one is
        // not (it may hold unsaved work).
        "desktop" | "windows.open" => exact
            .contains("close_window")
            .then_some("it would close a window that may hold unsaved work"),
        // System changes and other tools' calls can install, send or spend.
        _ => Some("it is not something FRIDAY can take back"),
    }
}

/// Commands that read, build or make something new: the ones `act` runs.
/// Anything else (an unknown program included) is a stop.
const REVERSIBLE: [&str; 16] = [
    "ls", "cat", "head", "tail", "grep", "rg", "find", "pwd", "echo", "mkdir", "touch", "stat",
    "wc", "du", "df", "date",
];
const GIT_OK: [&str; 8] = [
    "status", "log", "diff", "show", "add", "commit", "branch", "switch",
];
/// Git words that rewrite, force or throw changes away, for any subcommand.
const GIT_BAD: [&str; 7] = [
    "--amend",
    "--hard",
    "--force",
    "-f",
    "--discard-changes",
    "-C",
    "--orphan",
];
/// And for `git branch`, which also deletes and renames.
const BRANCH_BAD: [&str; 8] = ["-d", "-D", "-m", "-M", "-c", "--delete", "--move", "--copy"];

fn command_stop(cmd: &str) -> Option<&'static str> {
    let lower = cmd.to_ascii_lowercase();
    if lower.contains(['>', '`', '(', ')', '{', '}']) || lower.contains("$(") {
        return Some("it redirects into a file or runs something hidden");
    }
    for seg in lower.split(['|', ';', '&', '\n']) {
        let words: Vec<&str> = seg.split_whitespace().collect();
        let Some(first) = words.first() else { continue };
        let prog = first.rsplit('/').next().unwrap_or(first);
        let rest = &words[1..];
        let has = |w: &str| rest.contains(&w);
        match prog {
            "sudo" | "su" | "doas" | "pkexec" | "run0" => return Some("it runs as another user"),
            "pacman" | "yay" | "paru" | "apt" | "apt-get" | "dnf" | "zypper" | "flatpak"
            | "snap" | "brew" | "pip" | "pip3" | "pipx" | "gem" | "winget" | "choco"
                if rest.iter().any(|w| {
                    ["-s", "-sy", "-syu", "install", "add", "upgrade", "-u"].contains(w)
                        || w.starts_with("-s")
                }) =>
            {
                return Some("it installs software")
            }
            "npm" | "cargo" | "go" | "pnpm" | "yarn" if has("install") || has("add") => {
                return Some("it installs software")
            }
            "rm" | "rmdir" | "shred" | "unlink" | "mv" | "cp" | "dd" | "truncate" | "tee"
            | "sed" | "install" | "ln" => return Some("it can delete or overwrite files"),
            "mail" | "sendmail" | "msmtp" | "mutt" | "swaks" | "scp" | "rsync" | "ssh" | "curl"
            | "wget" | "gh" | "slack" => return Some("it sends something as you"),
            "git" => {
                let sub = rest.first().copied().unwrap_or("");
                if sub == "push" || sub == "send-email" {
                    return Some("it sends your work out as you");
                }
                if !GIT_OK.contains(&sub) {
                    return Some("it is a git change FRIDAY doesn't know to be safe");
                }
                if rest
                    .iter()
                    .any(|w| GIT_BAD.contains(w) || w.starts_with("--force"))
                    || (sub == "branch" && rest.iter().any(|w| BRANCH_BAD.contains(w)))
                {
                    return Some("it can delete, rewrite or overwrite work");
                }
            }
            p if REVERSIBLE.contains(&p) => {
                if p == "find"
                    && rest.iter().any(|w| {
                        ["-delete", "-exec", "-execdir", "-ok", "-okdir"].contains(w)
                            || w.starts_with("-fprint")
                            || w.starts_with("-fls")
                    })
                {
                    return Some("it can delete, write or run things");
                }
                if rest.iter().any(|w| w.starts_with("--pre")) {
                    return Some("it can run another program");
                }
            }
            _ => return Some("FRIDAY doesn't know this command to be safe"),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_default_to_asking_about_risky_things() {
        assert_eq!(level_from(None), Level::AskRisky);
        assert_eq!(level_from(Some("act")), Level::Act);
        assert_eq!(level_from(Some("ask-all")), Level::AskAll);
        assert_eq!(level_from(Some("nonsense")), Level::AskRisky);
    }

    #[test]
    fn the_four_stops_are_stops() {
        for (cmd, why) in [
            ("sudo pacman -Syu", "another user"),
            ("pacman -S firefox", "installs"),
            ("pip install requests", "installs"),
            ("cargo install ripgrep", "installs"),
            ("rm -rf build", "delete"),
            ("mv a b", "delete"),
            ("git push origin main", "sends"),
            ("git reset --hard HEAD~1", "git change"),
            ("git branch -D old", "rewrite"),
            ("curl -X POST https://example.com -d x", "sends"),
            ("mail -s hi a@example.com", "sends"),
            ("echo hi > notes.txt", "redirects"),
            ("ls && rm x", "delete"),
            ("find . -delete", "delete"),
            ("find . -fprint out.txt", "write"),
            ("cat <(rm x)", "hidden"),
            ("git stash drop", "git change"),
            ("git branch -m old new", "rewrite"),
            ("git commit --amend", "rewrite"),
            ("git -c core.pager=sh log", "git change"),
            ("rg --pre ./x foo .", "another program"),
        ] {
            let got = command_stop(cmd).unwrap_or_else(|| panic!("{cmd} should stop"));
            assert!(got.contains(why), "{cmd}: {got}");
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
            "git commit -m x",
            "git switch topic",
            "grep -rn foo src | head",
            "cat README.md",
        ] {
            assert_eq!(command_stop(cmd), None, "{cmd}");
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
    fn closing_a_window_is_a_stop_moving_one_is_not() {
        assert!(hard_stop("desktop", "close_window {\"target\":\"kate\"}").is_some());
        assert_eq!(
            hard_stop("desktop", "move_window {\"target\":\"kate\"}"),
            None
        );
        assert_eq!(hard_stop("windows.open", "open notepad"), None);
    }
}
