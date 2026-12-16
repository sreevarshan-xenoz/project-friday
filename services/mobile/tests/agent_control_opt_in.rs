//! Agent control is opt-in: with the switch off (the default) FRIDAY writes
//! nothing about coding agents, and a hook left in the person's settings by
//! an earlier version does nothing. Every run here has its own temporary home
//! (never the real one); `friday-ctl` is the program the agents call.

#![cfg(unix)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let home =
            std::env::temp_dir().join(format!("friday-control-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        Home(home)
    }

    /// Runs friday-ctl with this home; returns (success, stdout, stderr).
    fn ctl(&self, args: &[&str], stdin: &str) -> (bool, String, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_friday-ctl"))
            .args(args)
            .env_clear()
            // No notify-send, no daemon, no agent on the path.
            .env("PATH", "/nonexistent")
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join(".config"))
            .env("XDG_STATE_HOME", self.0.join(".local/state"))
            .env("XDG_RUNTIME_DIR", &self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("friday-ctl starts");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn claude(&self) -> PathBuf {
        self.0.join(".claude/settings.json")
    }

    fn agy(&self) -> PathBuf {
        self.0.join(".gemini/config/hooks.json")
    }

    fn flag(&self) -> PathBuf {
        self.0.join(".config/friday/agent-control")
    }

    /// Every file and folder under the home, relative, sorted.
    fn tree(&self) -> Vec<String> {
        fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                out.push(path.strip_prefix(base).unwrap().display().to_string());
                if path.is_dir() {
                    walk(&path, base, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &self.0, &mut out);
        out.sort();
        out
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A step the firewall refuses when an agent runs unattended.
const RISKY: &str = r#"{"cwd":"/tmp","permission_mode":"bypassPermissions","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"rm -rf ~"}}"#;
const AGY_RISKY: &str =
    r#"{"cwd":"/tmp","toolCall":{"name":"run_command","args":{"CommandLine":"rm -rf ~"}}}"#;

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn off_by_default_nothing_is_written_and_a_leftover_hook_is_inert() {
    let home = Home::new("off");
    // An old FRIDAY hook from an earlier version is in the settings.
    let ours = r#"{"hooks":{"PermissionRequest":[{"matcher":"*","hooks":[{"type":"command","command":"\"/usr/bin/friday-ctl\" agent-hook claude"}]}],"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"\"/usr/bin/friday-ctl\" agent-hook claude-pre"}]}]}}"#;
    put(&home.claude(), ours);
    let before = home.tree();

    for (arg, input) in [("claude", RISKY), ("claude-pre", RISKY)] {
        let (ok, out, err) = home.ctl(&["agent-hook", arg], input);
        assert!(ok, "{arg}: {err}");
        assert_eq!(out, "", "{arg} has no opinion");
    }
    // agy wants an answer each time: "ask" is what it does without FRIDAY.
    let (ok, out, _) = home.ctl(&["agent-hook", "agy"], AGY_RISKY);
    assert!(ok);
    assert_eq!(out.trim(), r#"{"decision":"ask"}"#);

    // Nothing logged, nothing created, the settings untouched.
    assert_eq!(home.tree(), before);
    assert_eq!(std::fs::read_to_string(home.claude()).unwrap(), ours);
    assert!(!home.agy().exists() && !home.flag().exists());

    // `friday doctor` says so, and names the way to clean up.
    let (_, doc, _) = home.ctl(&["agent-hooks", "doctor"], "");
    assert!(doc.contains("ok agent control: off (opt-in)"), "{doc}");
    assert!(
        doc.contains("warn old FRIDAY agent hook found in Claude Code; inert while agent-control is off; remove with `friday agents hooks remove`"),
        "{doc}"
    );
    // Status and doctor wrote nothing either.
    assert_eq!(home.tree(), before);
    // `remove` takes out only FRIDAY's lines, without turning anything on.
    let (ok, _, err) = home.ctl(&["agent-hooks", "remove"], "");
    assert!(ok, "{err}");
    assert!(!std::fs::read_to_string(home.claude())
        .unwrap()
        .contains("agent-hook"));
    assert!(!home.flag().exists());
}

#[test]
fn nothing_is_written_until_the_person_says_yes() {
    let home = Home::new("ask");
    let (ok, out, _) = home.ctl(&["agent-hooks", "on", "--allow-dev-build"], "");
    assert!(ok);
    assert!(out.contains("Agent control writes this, and nothing else:"));
    assert!(out.contains(".claude/settings.json") && out.contains(".gemini/config/hooks.json"));
    assert!(out.contains("Nothing was written."), "{out}");
    assert!(home.tree().is_empty(), "{:?}", home.tree());
    let (ok, out, _) = home.ctl(&["agent-hooks", "on", "--allow-dev-build"], "n\n");
    assert!(ok && out.contains("Nothing was written."));
    assert!(home.tree().is_empty());
}

#[test]
fn on_installs_once_keeps_the_persons_settings_and_off_removes_only_ours() {
    let home = Home::new("on");
    let theirs = r#"{"theme":"dark","hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"/home/x/audit.sh"}]}]}}"#;
    put(&home.claude(), theirs);
    put(&home.agy(), r#"{"mine":{"PreToolUse":[]}}"#);

    let (ok, out, err) = home.ctl(&["agent-hooks", "on", "--yes", "--allow-dev-build"], "");
    assert!(ok, "{err}");
    assert!(out.contains("agent-control: on"), "{out}");
    assert!(home.flag().is_file());
    let claude = std::fs::read_to_string(home.claude()).unwrap();
    assert!(claude.contains("agent-hook claude-pre") && claude.contains("PermissionRequest"));
    assert!(claude.contains("/home/x/audit.sh") && claude.contains("\"theme\""));
    let agy = std::fs::read_to_string(home.agy()).unwrap();
    assert!(agy.contains("\"friday\"") && agy.contains("\"mine\""));

    // Idempotent: a second `on` changes no byte.
    let (ok, _, err) = home.ctl(&["agent-hooks", "on", "--yes", "--allow-dev-build"], "");
    assert!(ok, "{err}");
    assert_eq!(std::fs::read_to_string(home.claude()).unwrap(), claude);
    assert_eq!(std::fs::read_to_string(home.agy()).unwrap(), agy);

    // On, the hooks decide as before: a never-run step is refused.
    let (ok, out, _) = home.ctl(&["agent-hook", "claude-pre"], RISKY);
    assert!(ok);
    assert!(out.contains(r#""permissionDecision":"deny""#), "{out}");
    let (_, out, _) = home.ctl(&["agent-hook", "agy"], AGY_RISKY);
    assert!(out.contains(r#""decision":"deny""#), "{out}");
    assert!(home
        .0
        .join(".local/state/friday/agents/hooks.jsonl")
        .is_file());

    // Off: says what it removes, takes out only FRIDAY's lines, drops the flag.
    let (ok, out, err) = home.ctl(&["agent-hooks", "off"], "");
    assert!(ok, "{err}");
    assert!(
        out.contains("removes only FRIDAY's own hook lines"),
        "{out}"
    );
    assert!(!home.flag().exists());
    let after: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(home.claude()).unwrap()).unwrap();
    assert_eq!(
        after,
        serde_json::from_str::<serde_json::Value>(theirs).unwrap()
    );
    assert!(!std::fs::read_to_string(home.agy())
        .unwrap()
        .contains("friday"));
    assert!(std::fs::read_to_string(home.agy())
        .unwrap()
        .contains("mine"));
    // And the hooks are inert again.
    let (_, out, _) = home.ctl(&["agent-hook", "claude-pre"], RISKY);
    assert_eq!(out, "");
}
