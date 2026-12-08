//! The daemon never touches another tool's settings: with Claude Code's and
//! agy's settings folders present in a (temporary) home, a run of it leaves
//! them without FRIDAY's hooks. Only `friday agents hooks on` installs them.

#![cfg(unix)]

use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
fn the_daemon_leaves_claude_code_and_agy_settings_alone() {
    let home = std::env::temp_dir().join(format!("friday-daemon-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(home.join(".gemini/config")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_friday-linux-daemon"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_RUNTIME_DIR", &home)
        .env("FRIDAY_LISTEN", "127.0.0.1:0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the daemon starts");
    // Long enough for startup, where the old first-run install happened.
    std::thread::sleep(Duration::from_secs(5));
    assert!(
        child.try_wait().unwrap().is_none(),
        "the daemon was still running after startup"
    );
    let _ = child.kill();
    let _ = child.wait();
    assert!(!home.join(".claude/settings.json").exists());
    assert!(!home.join(".gemini/config/hooks.json").exists());
    assert!(!home
        .join(".local/state/friday/agent-hooks-offered")
        .exists());
    let _ = std::fs::remove_dir_all(&home);
}
