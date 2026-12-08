//! Answering with an AI account the person already has: Claude Code, Codex,
//! Antigravity (`agy`), Cline or Hermes Agent, through that tool's own CLI and
//! sign-in.
//!
//! FRIDAY holds no credential: the CLI owns its login (`friday connect`
//! runs it in the desktop session, since signing in needs a browser). Each
//! answer is one headless run with no tools, in a fresh empty directory with
//! stdin closed, so the tool can only reply — never read or change files.
//! These providers are text-only: a screenshot never goes to a CLI.
//!
//! OpenCode's CLI is the exception: no sign-in, it reaches Zen's free
//! models, and the fabric adds it whenever `opencode` is installed.
//!
//! Opt-in only: `FRIDAY_AGENT_CLIS=claude,cline` (written by `friday
//! connect`) lists the connected ones; one whose binary isn't on `PATH` is
//! skipped.

use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::providers::{sanitize_candidate_error, Provider};

/// How long one headless run may take: the CLI starts a whole app before it
/// answers, far slower than an HTTP call.
pub const AGENT_CLI_TIMEOUT: Duration = Duration::from_secs(90);

/// Where a connected account ranks (the fabric tries lower latency first).
/// By default after the free models (OpenCode Zen 3000 ms, Kilo 3500 ms):
/// a connected tool starts a whole app per answer (seconds slower) and every
/// ask counts against the person's plan, so it is a fallback. With
/// `FRIDAY_PREFER_ACCOUNTS=1` it comes first, still after the person's own
/// API keys (800 ms).
pub fn account_latency_ms(prefer: bool) -> u64 {
    if prefer {
        1_500
    } else {
        4_000
    }
}

/// Whether the person asked for connected accounts ahead of the free models.
pub fn prefer_accounts() -> bool {
    std::env::var("FRIDAY_PREFER_ACCOUNTS").is_ok_and(|v| v == "1" || v == "true")
}

/// The account tools FRIDAY can answer through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCli {
    Claude,
    Codex,
    Antigravity,
    Cline,
    /// Hermes Agent (Nous Research): whatever provider its own setup chose,
    /// Nous Portal's free tier included.
    Hermes,
    /// OpenCode's own CLI on its free Zen model: not an account (no sign-in),
    /// so it isn't in `ALL`; the fabric adds it when `opencode` is installed.
    OpenCode,
}

impl AgentCli {
    pub const ALL: [AgentCli; 5] = [
        AgentCli::Claude,
        AgentCli::Codex,
        AgentCli::Antigravity,
        AgentCli::Cline,
        AgentCli::Hermes,
    ];

    /// The id `friday connect` and `FRIDAY_AGENT_CLIS` use.
    pub fn id(self) -> &'static str {
        match self {
            AgentCli::Claude => "claude",
            AgentCli::Codex => "codex",
            AgentCli::Antigravity => "agy",
            AgentCli::Cline => "cline",
            AgentCli::Hermes => "hermes",
            AgentCli::OpenCode => "opencode",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == id.trim())
    }

    /// The provider name in routing decisions and errors.
    pub fn provider_name(self) -> &'static str {
        match self {
            AgentCli::Claude => "claude-code",
            AgentCli::Codex => "codex",
            AgentCli::Antigravity => "antigravity",
            AgentCli::Cline => "cline",
            AgentCli::Hermes => "hermes",
            AgentCli::OpenCode => "opencode-cli",
        }
    }

    pub fn binary(self) -> &'static str {
        self.id()
    }

    /// One headless answer with no tools (the same flags `friday connect`
    /// checks the sign-in with).
    pub fn args(self, prompt: &str) -> Vec<String> {
        let p = prompt.to_string();
        let v: Vec<&str> = match self {
            AgentCli::Claude => vec!["-p", &p, "--output-format", "text"],
            AgentCli::Codex => vec![
                "exec",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                &p,
            ],
            AgentCli::Antigravity => vec!["-p", &p, "--mode", "plan", "--effort", "low"],
            AgentCli::Cline => vec!["-p", "--auto-approve", "false", &p],
            // One-shot mode approves every tool call by itself, so it gets
            // `context_engine`, a toolset with no tools; no AGENTS.md or memory.
            AgentCli::Hermes => vec!["--ignore-rules", "-z", &p, "-t", "context_engine"],
            // The plan agent, which doesn't edit files; it runs in an empty directory.
            // A private server (not the person's background service) so the
            // locked-down config in `env` applies; kept out of their sessions.
            AgentCli::OpenCode => vec![
                "run",
                "--standalone",
                "--archived",
                "--agent",
                "plan",
                "-m",
                OPENCODE_CLI_MODEL,
                &p,
            ],
        };
        v.into_iter().map(String::from).collect()
    }

    /// Environment for one run. OpenCode gets fresh XDG homes inside a
    /// temporary FRIDAY-owned directory (so the person's plugins, MCP servers,
    /// and session DB are untouched) and denies every tool except `execute`.
    /// `execute` is OpenCode's sandboxed Code Mode dispatcher: with `"*"`
    /// denied it exposes zero tools, while keeping the tool schema non-empty
    /// so OpenCode Zen does not reject the request as `Free usage limit reached`.
    pub fn env(self, xdg_root: &Path) -> Vec<(&'static str, String)> {
        match self {
            AgentCli::OpenCode => vec![
                (
                    "XDG_CONFIG_HOME",
                    xdg_root.join("config").display().to_string(),
                ),
                ("XDG_DATA_HOME", xdg_root.join("data").display().to_string()),
                (
                    "XDG_STATE_HOME",
                    xdg_root.join("state").display().to_string(),
                ),
                (
                    "XDG_CACHE_HOME",
                    xdg_root.join("cache").display().to_string(),
                ),
                ("OPENCODE_DISABLE_PROJECT_CONFIG", "1".into()),
                ("OPENCODE_DISABLE_CLAUDE_CODE", "1".into()),
                ("OPENCODE_DISABLE_AUTOUPDATE", "1".into()),
                (
                    "OPENCODE_CONFIG_CONTENT",
                    r#"{"permission":{"*":"deny","execute":"allow"}}"#.into(),
                ),
            ],
            _ => Vec::new(),
        }
    }
}

/// The free Zen model the OpenCode CLI answers with.
pub const OPENCODE_CLI_MODEL: &str = "opencode/big-pickle";

/// The connected tools listed in `FRIDAY_AGENT_CLIS` (comma-separated ids),
/// in order, without duplicates, keeping only those `installed` says exist.
pub fn agent_clis_from(value: &str, installed: impl Fn(&str) -> bool) -> Vec<AgentCli> {
    let mut out = Vec::new();
    for cli in value.split(',').filter_map(AgentCli::from_id) {
        if !out.contains(&cli) && installed(cli.binary()) {
            out.push(cli);
        }
    }
    out
}

/// Whether `binary` is an executable file on `PATH`.
pub fn on_path(binary: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let candidate = dir.join(binary);
        if cfg!(windows) {
            // Only a native .exe: the question goes in as an argument, which
            // Windows can't hand safely to an npm .cmd/.bat shim.
            candidate.with_extension("exe").is_file()
        } else {
            is_executable(&candidate)
        }
    })
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

struct RunTempDirs {
    dir: PathBuf,
    xdg_root: PathBuf,
}

impl Drop for RunTempDirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        let _ = std::fs::remove_dir_all(&self.xdg_root);
    }
}

/// Allowlisted environment for an isolated `opencode` run so the daemon's API
/// keys and `FRIDAY_*` secrets are never inherited.
fn opencode_env_with(
    xdg_root: &Path,
    get_env: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    const PASSTHROUGH: &[&str] = &[
        "PATH",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "no_proxy",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ];
    let mut vars: Vec<(String, String)> = PASSTHROUGH
        .iter()
        .filter_map(|&k| get_env(k).map(|v| (k.to_string(), v)))
        .collect();
    vars.push(("HOME".to_string(), xdg_root.display().to_string()));
    for (k, v) in AgentCli::OpenCode.env(xdg_root) {
        vars.push((k.to_string(), v));
    }
    vars
}

/// A connected account tool as a fabric provider.
pub struct AgentCliProvider {
    pub cli: AgentCli,
    /// The binary to run (the tool's own on `PATH`; a test shim in tests).
    pub binary: String,
}

impl AgentCliProvider {
    pub fn new(cli: AgentCli) -> Self {
        Self {
            cli,
            binary: cli.binary().to_string(),
        }
    }

    async fn run(&self, prompt: &str) -> Result<String, String> {
        static RUN: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "friday-{}-{}-{}",
            self.cli.id(),
            std::process::id(),
            RUN.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", self.cli.provider_name()))?;
        let xdg_root = dir.with_extension("xdg");
        let _guard = RunTempDirs {
            dir: dir.clone(),
            xdg_root: xdg_root.clone(),
        };
        let mut cmd = tokio::process::Command::new(&self.binary);
        cmd.args(self.cli.args(prompt));
        if self.cli == AgentCli::OpenCode {
            cmd.env_clear()
                .envs(opencode_env_with(&xdg_root, |k| std::env::var(k).ok()));
        } else {
            cmd.envs(self.cli.env(&xdg_root)).env_remove("PWD");
        }
        let out = cmd
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .output()
            .await;
        drop(_guard);
        let name = self.cli.provider_name();
        let out = out.map_err(|e| format!("{name} isn't available: {e}"))?;
        let answer = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() && !answer.is_empty() {
            return Ok(answer);
        }
        let stderr: String = String::from_utf8_lossy(&out.stderr)
            .trim()
            .chars()
            .take(300)
            .collect();
        Err(sanitize_candidate_error(&if out.status.success() {
            format!("{name} gave no answer")
        } else if stderr.is_empty() {
            format!("{name} failed (exit {:?})", out.status.code())
        } else {
            format!("{name} failed: {stderr}")
        }))
    }
}

#[async_trait]
impl Provider for AgentCliProvider {
    fn name(&self) -> &str {
        self.cli.provider_name()
    }

    async fn complete(
        &self,
        _model_id: &str,
        prompt: &str,
        _require_json: bool,
    ) -> Result<String, String> {
        self.run(prompt).await
    }

    fn min_request_timeout(&self) -> Option<Duration> {
        Some(AGENT_CLI_TIMEOUT)
    }

    async fn check_health(&self) -> bool {
        on_path(&self.binary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_unknown_ids_are_ignored() {
        for cli in AgentCli::ALL {
            assert_eq!(AgentCli::from_id(cli.id()), Some(cli));
        }
        assert_eq!(AgentCli::from_id("bard"), None);
    }

    #[test]
    fn the_list_keeps_order_drops_duplicates_unknowns_and_missing_tools() {
        let installed = |b: &str| b != "codex";
        assert_eq!(
            agent_clis_from("cline, claude,cline,bard,codex,agy", installed),
            vec![AgentCli::Cline, AgentCli::Claude, AgentCli::Antigravity]
        );
        assert!(agent_clis_from("", |_| true).is_empty());
    }

    #[test]
    fn every_tool_is_asked_headless_with_the_prompt_as_one_argument() {
        let prompt = "why does \"$(rm -rf ~)\" fail?";
        for cli in AgentCli::ALL {
            let args = cli.args(prompt);
            assert_eq!(
                args.iter().filter(|a| a.as_str() == prompt).count(),
                1,
                "{cli:?}: {args:?}"
            );
        }
        assert_eq!(
            AgentCli::Claude.args("q"),
            ["-p", "q", "--output-format", "text"]
        );
        assert_eq!(
            AgentCli::Antigravity.args("q"),
            ["-p", "q", "--mode", "plan", "--effort", "low"]
        );
        assert_eq!(
            AgentCli::Cline.args("q"),
            ["-p", "--auto-approve", "false", "q"]
        );
        assert_eq!(
            AgentCli::Hermes.args("q"),
            ["--ignore-rules", "-z", "q", "-t", "context_engine"]
        );
        assert_eq!(
            AgentCli::OpenCode.args("q"),
            [
                "run",
                "--standalone",
                "--archived",
                "--agent",
                "plan",
                "-m",
                "opencode/big-pickle",
                "q"
            ]
        );
        let root = Path::new("/x");
        let env = AgentCli::OpenCode.env(root);
        assert_eq!(
            env,
            vec![
                ("XDG_CONFIG_HOME", root.join("config").display().to_string()),
                ("XDG_DATA_HOME", root.join("data").display().to_string()),
                ("XDG_STATE_HOME", root.join("state").display().to_string()),
                ("XDG_CACHE_HOME", root.join("cache").display().to_string()),
                ("OPENCODE_DISABLE_PROJECT_CONFIG", "1".into()),
                ("OPENCODE_DISABLE_CLAUDE_CODE", "1".into()),
                ("OPENCODE_DISABLE_AUTOUPDATE", "1".into()),
                (
                    "OPENCODE_CONFIG_CONTENT",
                    r#"{"permission":{"*":"deny","execute":"allow"}}"#.into(),
                ),
            ]
        );
        assert!(AgentCli::Claude.env(root).is_empty());
        assert_eq!(AgentCli::from_id("opencode"), None, "not an account");
        assert_eq!(
            AgentCli::Codex.args("q"),
            [
                "exec",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "q"
            ]
        );
    }

    #[cfg(unix)]
    /// A script at a fresh path. A separate `sh` writes it: had this process
    /// held it open for writing, a child forked meanwhile by another test
    /// thread could inherit that handle and running it would fail with "Text
    /// file busy" (ETXTBSY).
    fn shim(name: &str, body: &str) -> String {
        let dir =
            std::env::temp_dir().join(format!("friday-agent-shim-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let ok = std::process::Command::new("sh")
            .args([
                "-c",
                "printf '%s\\n' \"$1\" >\"$2\" && chmod 755 \"$2\"",
                "sh",
            ])
            .arg(format!("#!/bin/sh\n{body}"))
            .arg(&path)
            .status()
            .unwrap()
            .success();
        assert!(ok, "couldn't write {}", path.display());
        path.display().to_string()
    }

    /// The answer comes from stdout; the run happens in an empty directory
    /// that is gone afterwards, with stdin closed.
    #[cfg(unix)]
    #[tokio::test]
    async fn answers_from_an_empty_directory_with_no_input() {
        let binary = shim(
            "answer",
            r#"[ -z "$(ls -A .)" ] || { echo "cwd not empty" >&2; exit 2; }
pwd > "$TMPDIR_MARK"
read -r line && { echo "stdin was open" >&2; exit 3; }
echo "answer to: $2""#,
        );
        let mark = std::env::temp_dir().join(format!("friday-agent-mark-{}", std::process::id()));
        std::env::set_var("TMPDIR_MARK", &mark);
        let p = AgentCliProvider {
            cli: AgentCli::Claude,
            binary,
        };
        assert_eq!(
            p.complete("m", "hello", false).await.unwrap(),
            "answer to: hello"
        );
        let ran_in = std::fs::read_to_string(&mark).unwrap();
        assert!(
            !Path::new(ran_in.trim()).exists(),
            "the run's directory is removed"
        );
        let _ = std::fs::remove_file(mark);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failing_or_silent_tool_is_an_error() {
        let failing = AgentCliProvider {
            cli: AgentCli::Cline,
            binary: shim("fails", "echo 'not signed in' >&2; exit 1"),
        };
        let e = failing.complete("m", "q", false).await.unwrap_err();
        assert!(e.contains("cline failed: not signed in"), "{e}");
        let silent = AgentCliProvider {
            cli: AgentCli::Codex,
            binary: shim("silent", "exit 0"),
        };
        assert!(silent
            .complete("m", "q", false)
            .await
            .unwrap_err()
            .contains("gave no answer"));
        let missing = AgentCliProvider {
            cli: AgentCli::Antigravity,
            binary: "/nonexistent/agy".into(),
        };
        assert!(missing
            .complete("m", "q", false)
            .await
            .unwrap_err()
            .contains("isn't available"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn opencode_run_isolates_xdg_dirs_and_cleans_up() {
        let mark =
            std::env::temp_dir().join(format!("friday-opencode-mark-{}", std::process::id()));
        let binary = shim(
            "opencode-iso",
            &format!(
                r#"[ "$PWD" = "$(pwd)" ] || {{ echo "PWD mismatch: $PWD vs $(pwd)" >&2; exit 2; }}
mkdir -p "$XDG_DATA_HOME/opencode"
: > "$XDG_DATA_HOME/opencode/opencode.db"
printf '%s\n%s\n%s\n%s\n%s\n' "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME" "$XDG_CACHE_HOME" "$OPENCODE_CONFIG_CONTENT" > "{}"
echo "ok""#,
                mark.display()
            ),
        );
        let p = AgentCliProvider {
            cli: AgentCli::OpenCode,
            binary,
        };
        assert_eq!(p.complete("m", "hello", false).await.unwrap(), "ok");
        let recorded = std::fs::read_to_string(&mark).unwrap();
        let _ = std::fs::remove_file(&mark);
        let lines: Vec<&str> = recorded.lines().collect();
        assert_eq!(lines.len(), 5, "{lines:?}");
        for dir in &lines[..4] {
            assert!(
                !Path::new(dir).exists(),
                "XDG dir {dir} should be cleaned up"
            );
        }
        assert_eq!(lines[4], r#"{"permission":{"*":"deny","execute":"allow"}}"#);
    }

    #[test]
    fn agent_tools_get_more_time_than_an_http_call() {
        assert_eq!(
            AgentCliProvider::new(AgentCli::Claude).min_request_timeout(),
            Some(AGENT_CLI_TIMEOUT)
        );
    }

    #[test]
    fn run_temp_dirs_guard_cleans_up_on_drop() {
        let base = std::env::temp_dir().join(format!("friday-guard-test-{}", std::process::id()));
        let dir = base.join("run");
        let xdg_root = dir.with_extension("xdg");
        let db_dir = xdg_root.join("data").join("opencode");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&db_dir).unwrap();
        std::fs::write(dir.join("tmp"), b"x").unwrap();
        std::fs::write(db_dir.join("opencode.db"), b"db").unwrap();

        let guard = RunTempDirs {
            dir: dir.clone(),
            xdg_root: xdg_root.clone(),
        };
        drop(guard);

        assert!(!dir.exists());
        assert!(!xdg_root.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn opencode_env_allowlist_drops_api_keys_and_friday_secrets() {
        let xdg = Path::new("/tmp/friday-test-xdg");
        let fake_env = |k: &str| -> Option<String> {
            match k {
                "PATH" => Some("/usr/bin".into()),
                "HOME" => Some("/home/realuser".into()),
                "LANG" => Some("C.UTF-8".into()),
                "LC_ALL" => Some("C.UTF-8".into()),
                "TMPDIR" => Some("/tmp".into()),
                "HTTP_PROXY" => Some("http://proxy:8080".into()),
                "https_proxy" => Some("http://proxy:8443".into()),
                "NO_PROXY" => Some("localhost".into()),
                "SSL_CERT_FILE" => Some("/etc/ssl/cert.pem".into()),
                "SSL_CERT_DIR" => Some("/etc/ssl/certs".into()),
                "OPENAI_API_KEY" => Some("sk-secret".into()),
                "KILO_API_KEY" => Some("kilo-secret".into()),
                "FRIDAY_TOKEN" => Some("tok-secret".into()),
                _ => None,
            }
        };
        let env = opencode_env_with(xdg, fake_env);
        assert!(!env.iter().any(|(k, _)| k.ends_with("_API_KEY")));
        assert!(!env.iter().any(|(k, _)| k.starts_with("FRIDAY_")));
        assert!(env
            .iter()
            .any(|(k, v)| k == "HOME" && v == &xdg.display().to_string()));
        assert!(env.iter().any(|(k, v)| k == "PATH" && v == "/usr/bin"));
        assert!(env.iter().any(|(k, v)| k == "LANG" && v == "C.UTF-8"));
        assert!(env.iter().any(|(k, v)| k == "LC_ALL" && v == "C.UTF-8"));
        assert!(env.iter().any(|(k, v)| k == "TMPDIR" && v == "/tmp"));
        assert!(env
            .iter()
            .any(|(k, v)| k == "HTTP_PROXY" && v == "http://proxy:8080"));
        assert!(env
            .iter()
            .any(|(k, v)| k == "https_proxy" && v == "http://proxy:8443"));
        assert!(env
            .iter()
            .any(|(k, v)| k == "SSL_CERT_FILE" && v == "/etc/ssl/cert.pem"));
        assert!(env
            .iter()
            .any(|(k, v)| k == "XDG_DATA_HOME" && v.contains("data")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn dropped_opencode_run_cleans_up_temp_dirs_and_strips_env() {
        let mark =
            std::env::temp_dir().join(format!("friday-opencode-drop-{}", std::process::id()));
        let binary = shim(
            "opencode-drop",
            &format!(
                r#"mkdir -p "$XDG_DATA_HOME/opencode"
: > "$XDG_DATA_HOME/opencode/opencode.db"
printf '%s\n%s\n%s\n%s\n' "$PWD" "$XDG_DATA_HOME" "${{OPENAI_API_KEY:-}}" "${{FRIDAY_CTL_TOKEN:-}}" > "{}"
sleep 10"#,
                mark.display()
            ),
        );
        std::env::set_var("OPENAI_API_KEY", "sk-should-not-leak");
        std::env::set_var("FRIDAY_CTL_TOKEN", "secret-token");
        let p = AgentCliProvider {
            cli: AgentCli::OpenCode,
            binary,
        };
        let fut = p.complete("m", "hello", false);
        let deadline = tokio::time::sleep(Duration::from_millis(250));
        tokio::select! {
            _ = fut => panic!("shim should have been cancelled before exiting"),
            _ = deadline => {}
        }
        let recorded = std::fs::read_to_string(&mark).unwrap();
        let _ = std::fs::remove_file(&mark);
        let lines: Vec<&str> = recorded.split('\n').collect();
        assert!(!Path::new(lines[0]).exists(), "run dir must be cleaned up");
        assert!(
            !Path::new(lines[1]).exists(),
            "xdg dir must be cleaned up on drop"
        );
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "");
    }
}
