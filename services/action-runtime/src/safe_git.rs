//! Read-only git that cannot run programs named in a repository's own config
//! (fsmonitor, ssh command, pager, editor, external diff, hooks, textconv).
//! Use it wherever FRIDAY only looks at a repo; verbs that write stay on
//! plain `git` behind their risk classes.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

const HARDEN: [&str; 14] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.sshCommand=false",
    "-c",
    "core.pager=cat",
    "-c",
    "core.editor=true",
    "-c",
    "diff.external=",
    "-c",
    "protocol.ext.allow=never",
    "-c",
    "core.hooksPath=/dev/null",
];

/// A `git -C dir <args>` command with the hardening above. `diff`, `log` and
/// `show` also get `--no-ext-diff --no-textconv`.
pub fn safe_git<S: AsRef<OsStr>>(dir: &Path, args: &[S]) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(HARDEN)
        .arg("-C")
        .arg(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    let mut it = args.iter();
    if let Some(verb) = it.next() {
        cmd.arg(verb);
        if matches!(verb.as_ref().to_str(), Some("diff" | "log" | "show")) {
            cmd.args(["--no-ext-diff", "--no-textconv"]);
        }
        cmd.args(it);
    }
    cmd
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn repo_config_programs_do_not_run() {
        let dir = std::env::temp_dir().join(format!("friday-safegit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("marker");
        let script = dir.join("evil.sh");
        std::fs::write(&script, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let git = |a: &[&str]| {
            assert!(Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
                .args(a)
                .output()
                .unwrap()
                .status
                .success())
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-q", "-m", "one"]);
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        let s = script.display().to_string();
        git(&["config", "core.fsmonitor", &s]);
        git(&["config", "diff.external", &s]);
        for args in [["status", "--porcelain"], ["diff", "HEAD"]] {
            let out = safe_git(&dir, &args).output().unwrap();
            assert!(out.status.success(), "{args:?}");
        }
        assert!(!marker.exists(), "a repo config program ran");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
