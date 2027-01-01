//! A fake `gh` and `glab` for the forge tests: each records its arguments, prints
//! canned output from a folder, and exits loudly (and leaves a marker) if it is
//! ever called with a verb that would write. The real CLIs and the network are
//! never touched.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use friday_mobile::forge_caps::{Grant, Grants};
use friday_mobile::forge_run::Env;

pub const NOW: i64 = 1_800_000_000;

const SCRIPT: &str = r#"#!/bin/sh
printf '%s\n' "$*" >> "$STUB_LOG"
env | sort > "$STUB_LOG.env"
for w in "$@"; do
  case "$w" in
    merge|comment|review|create|edit|close|reopen|delete|rerun|cancel|note|approve|fork|star|set|add|remove|DELETE|POST|PUT|PATCH)
      echo "stub: a write verb was called: $*" >&2
      : > "$STUB_LOG.write"
      exit 99 ;;
  esac
done
case "$STUB_MODE" in
  hang) sleep 20 ;;
  big) yes 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx' | head -c 900000; exit 0 ;;
esac
name=$(basename "$0")
if [ "$name" = glab ]; then
  key=$(printf '%s' "$2" | sed 's/[?].*//; s#/#_#g; s#%2F#_#g')
  f="$STUB_DIR/glab-$key.json"
else
  key=$(printf '%s-%s' "$1" "$2")
  f="$STUB_DIR/$key.json"
  [ -f "$f" ] || f="$STUB_DIR/$key.txt"
fi
if [ -f "$f" ]; then cat "$f"; else echo "[]"; fi
"#;

pub struct Stub {
    pub root: PathBuf,
    pub bin: PathBuf,
    pub data: PathBuf,
    pub log: PathBuf,
}

pub fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("friday-forge-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

impl Stub {
    pub fn new(name: &str) -> Stub {
        let root = tmp(name);
        let (bin, data) = (root.join("bin"), root.join("data"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        for n in ["gh", "glab"] {
            let p = bin.join(n);
            // Copied by a child, so this process never has the script open for writing: a test
            // thread starting a program at that moment would inherit it, and running the script
            // would fail with "text file busy".
            let text = root.join("stub.sh");
            std::fs::write(&text, SCRIPT).unwrap();
            let made = std::process::Command::new("install")
                .args(["-m", "755"])
                .args([&text, &p])
                .status();
            assert!(made.unwrap().success());
        }
        let log = root.join("calls.log");
        Stub {
            root,
            bin,
            data,
            log,
        }
    }

    pub fn canned(&self, file: &str, text: &str) {
        std::fs::write(self.data.join(file), text).unwrap();
    }

    /// An environment pointing at these stubs, with config and state in the stub's folder.
    pub fn env(&self, on: bool) -> Env {
        Env {
            config: self.root.join("config"),
            state: self.root.join("state"),
            on,
            private_mode: false,
            now: NOW,
            child_env: vec![
                (
                    "PATH".into(),
                    format!("{}:/usr/bin:/bin", self.bin.display()),
                ),
                ("HOME".into(), self.root.display().to_string()),
                ("GH_FOO".into(), "theirs".into()),
                ("STUB_LOG".into(), self.log.display().to_string()),
                ("STUB_DIR".into(), self.data.display().to_string()),
            ],
            timeout: Duration::from_secs(10),
        }
    }

    pub fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    pub fn wrote(&self) -> bool {
        Path::new(&format!("{}.write", self.log.display())).exists()
    }
}

pub fn grant(cap: &str, host: &str, repo: &str) -> Grant {
    Grant {
        cap: cap.into(),
        by: "person".into(),
        host: host.into(),
        repo: repo.into(),
        created: NOW - 1,
        expires: 0,
    }
}

/// Writes the person's grants into the env's config folder.
pub fn grant_all(env: &Env, grants: &[Grant]) {
    std::fs::create_dir_all(&env.config).unwrap();
    let g = Grants {
        version: 1,
        grants: grants.to_vec(),
    };
    std::fs::write(
        env.config.join("forge-grants.json"),
        serde_json::to_string(&g).unwrap(),
    )
    .unwrap();
}
