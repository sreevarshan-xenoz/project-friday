//! Terminal capability adapter (M4.4).
//!
//! Unlike one-shot command execution, this keeps a **persistent shell session**:
//! the same process, working directory, and environment survive across calls,
//! so state like `cd`, exported variables, and running background jobs behave as
//! a user expects. Commands are written to the shell's stdin followed by a unique
//! sentinel echo; the runtime reads merged stdout/stderr until the sentinel
//! appears, marking the command's completion.
//!
//! The sentinel line also carries the command's exit status (`$?` on unix, `%errorlevel%` in
//! cmd on Windows): a non-zero
//! status is a failed call, a zero status only means the shell took the command and it
//! exited 0. A status that was not observed is never a success: a bare sentinel line, or one
//! without a number, is ordinary output. Limits, all safe (the call times out as `uncertain`
//! and the shell is replaced): a command that swallows the sentinel line (a trailing
//! backslash or `&&`, an unclosed quote, an open heredoc) never finishes; `exit` ends the
//! shell, which is reported as a closed session that may have run, with no status; a
//! pipeline reports its last command's status (no `pipefail`); a command that reads its
//! standard input takes the sentinel line itself.
//!
//! Windows (cmd): the error level is reset before each command, and read after it by
//! `call echo ... %^errorlevel%` after the command's last line (see `shell_script`), and the line carries the shell's own
//! command line, so a nested `cmd` that took the sentinel line from the shared stdin is not
//! believed. What each case does is in `windows_tests`, run on the Windows CI job: the
//! rule there is that a call ends with the true status or without one, never as a success
//! it did not observe.

use async_trait::async_trait;
use serde_json::json;
use std::process::Stdio;
use std::sync::Mutex as StdMutex;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use uuid::Uuid;

use crate::adapters::ActionAdapter;
use crate::request::{ActionRequest, ActionResult};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(600);
/// Windows: how long the shell gets to print a call's begin markers. It prints them before it
/// runs anything, so a shell that does not has not taken the command (it is stuck in an
/// earlier block, say): that ends the call at once, not after the command's own timeout.
const BEGIN_WAIT: Duration = Duration::from_secs(5);

fn kill_process_tree(child: &mut Child) {
    let pid = child.id();
    #[cfg(unix)]
    if let Some(pid) = pid {
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    if let Some(pid) = pid {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .status();
    }
    let _ = child.start_kill();
}

/// A long-lived shell process with a merged output channel.
struct TerminalSession {
    child: StdMutex<Option<Child>>,
    stdin: AsyncMutex<Option<ChildStdin>>,
    /// Output lines, each with whether it came from stderr (`true`).
    rx: AsyncMutex<mpsc::Receiver<(bool, String)>>,
    /// Windows: a random word in this shell's own command line (`cmd.exe ... /k rem <word>`),
    /// which the sentinel line prints back as `%cmdcmdline%`. A nested `cmd` that took the
    /// sentinel line from the shared stdin has another command line, so its line is not
    /// accepted. Unused on unix.
    session: String,
}

impl TerminalSession {
    fn spawn() -> Result<Self, String> {
        let shell = if cfg!(windows) { "cmd.exe" } else { "sh" };
        let session = Uuid::new_v4().simple().to_string();
        let mut cmd = Command::new(shell);
        // `/q`: echo off, so the prompts and the lines written for the status are not output;
        // `/d`: no AutoRun commands; `/v:off`: no delayed expansion; `/k rem <word>`: stay
        // interactive, with a command line that is ours.
        #[cfg(windows)]
        cmd.args(["/q", "/d", "/v:off", "/k", "rem", &session]);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        cmd.process_group(0);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn {shell}: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "shell had no stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "shell had no stdout".to_string())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "shell had no stderr".to_string())?;
        let (tx, rx) = mpsc::channel(1024);
        tokio::spawn(merge_streams(stdout, stderr, tx));
        Ok(Self {
            child: StdMutex::new(Some(child)),
            stdin: AsyncMutex::new(Some(stdin)),
            rx: AsyncMutex::new(rx),
            session,
        })
    }

    fn kill(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                kill_process_tree(&mut child);
            }
        }
    }

    fn is_closed(&self) -> bool {
        let Ok(mut guard) = self.child.lock() else {
            return true;
        };
        match guard.as_mut() {
            None => true,
            Some(child) => match child.try_wait() {
                Ok(Some(_status)) => {
                    *guard = None;
                    true
                }
                Ok(None) => false,
                Err(_) => {
                    *guard = None;
                    true
                }
            },
        }
    }

    async fn run(&self, command: &str, timeout: Duration) -> ActionResult {
        // Never, whatever was confirmed or set: wipes, deleting the home
        // folder, sending keys away (`crate::blocklist`).
        if let Some(why) = crate::blocklist::never_run(command) {
            return ActionResult::error(format!("FRIDAY never runs this ({why}): {command}"))
                .with_metadata("dispatch", json!("pre_dispatch"));
        }
        let sentinel = format!("__friday_done_{}__", Uuid::new_v4().simple());
        // Windows: the output of this call starts at its own marker line (see `shell_script`).
        let begin = cfg!(windows).then(|| begin_marker(&sentinel));
        let run_future = async {
            let mut rx = self.rx.lock().await;
            // Lines left over from an earlier call (a loop that printed more after its call
            // ended) are not this command's output.
            while rx.try_recv().is_ok() {}
            {
                let mut guard = self.stdin.lock().await;
                let stdin = match guard.as_mut() {
                    Some(s) => s,
                    None => {
                        self.kill();
                        // Nothing was written to the shell.
                        return ActionResult::error("terminal session closed")
                            .with_metadata("dispatch", json!("pre_dispatch"));
                    }
                };
                // The sentinel line carries the command's exit status and the sentinel is a
                // fresh random id, so output the command prints cannot pass for it; a line
                // that only contains it (a trailing backslash joined the sentinel line to
                // the command's) is output, not the end: that command times out as
                // `uncertain`, never as a success with someone else's status.
                let script = shell_script(command, &sentinel);
                if let Err(e) = stdin.write_all(script.as_bytes()).await {
                    self.kill();
                    // Part of the command may have reached the shell.
                    return ActionResult::error(format!("stdin write failed: {e}"))
                        .with_metadata("dispatch", json!("dispatched"));
                }
                if let Err(e) = stdin.flush().await {
                    self.kill();
                    return ActionResult::error(format!("stdin flush failed: {e}"))
                        .with_metadata("dispatch", json!("dispatched"));
                }
            }

            let read = read_status(
                &mut rx,
                &sentinel,
                &self.session,
                begin.as_deref(),
                BEGIN_WAIT,
            )
            .await;
            let (lines, exit_code, again) = match read {
                Ok(done) => done,
                Err(ReadEnd::NoBegin) => {
                    self.kill();
                    return ActionResult::error(format!(
                        "the shell did not start the command within {} s and was stopped",
                        BEGIN_WAIT.as_secs()
                    ))
                    .with_metadata("dispatch", json!("uncertain"));
                }
                Err(ReadEnd::Closed) => {
                    self.kill();
                    // `exit` (or a crash) ended the shell before the status: the command was
                    // written and may have run, so this is never a success.
                    return ActionResult::error(
                        "terminal session closed before the command finished; it may have run",
                    )
                    .with_metadata("dispatch", json!("dispatched"));
                }
            };
            // A second sentinel line for this call means the status was read more than once
            // (the command's own loop ran it again): which one is the command's is unknown.
            if again {
                self.kill();
                return ActionResult::error(
                    "the shell reported the command's status more than once; it ran, \
                     and its status is not known",
                )
                .with_metadata("dispatch", json!("dispatched"));
            }
            let out = assemble_output(lines);
            if exit_code != 0 {
                // The command ran and ended with a failure status: not a success (K9). The
                // exit code is in the error, the output and the metadata, and the tail of
                // what it printed is kept, since that is where the reason is.
                ActionResult {
                    success: false,
                    output: json!({ "stdout": out, "exit_code": exit_code }),
                    error: Some(failed_exit_message(exit_code, &out)),
                    metadata: Default::default(),
                }
                .with_metadata("dispatch", json!("dispatched"))
                .with_metadata("exit_code", json!(exit_code))
            } else {
                ActionResult::success(json!({ "stdout": out }))
                    .with_metadata("exit_code", json!(exit_code))
            }
        };

        // A caller that stops waiting (the request was cancelled) drops this future with
        // the command still running; its output would land in the next command's
        // result. The shell is killed instead and the next command gets a new one.
        let mut stop_if_dropped = KillOnDrop(Some(self));
        let finished = tokio::time::timeout(timeout, run_future).await;
        stop_if_dropped.0 = None;
        match finished {
            Ok(res) => res,
            Err(_) => {
                self.kill();
                let error_msg = if timeout.as_millis() % 1000 == 0 {
                    format!(
                        "the command did not finish in {} s and was stopped",
                        timeout.as_secs()
                    )
                } else {
                    format!(
                        "the command did not finish in {:.1} s and was stopped",
                        timeout.as_secs_f64()
                    )
                };
                // The command was written and may have done part or all of its work.
                ActionResult::error(error_msg).with_metadata("dispatch", json!("uncertain"))
            }
        }
    }
}

/// Why a call's output ended with no status.
#[derive(Debug, PartialEq)]
enum ReadEnd {
    /// The shell's output ended (it exited) before a sentinel line.
    Closed,
    /// The begin markers did not arrive within the wait: the shell did not take the command.
    NoBegin,
}

/// Read the shell's output up to this call's sentinel line: the lines before it, the status
/// it carried, and whether another sentinel line was already waiting behind it. A success
/// needs a sentinel line that carries a number (and, on Windows, the session word), nothing
/// else ends a call. The check for a second sentinel line is a backstop and a race (it sees
/// only lines already waiting): the real guard is that the status read runs once, which
/// `shell_script` arranges.
///
/// With a begin marker (Windows) the script prints it to stdout and to stderr, and each
/// stream's lines before its own marker are dropped: a prompt or half line an earlier call
/// left (cmd's `More? ` prompts and the prompt after a block have no newline and stick to the
/// next line) is never this command's output, and a stderr line of this command that the
/// reader sees before the stdout marker is kept. Both markers must arrive within
/// `begin_wait`.
async fn read_status(
    rx: &mut mpsc::Receiver<(bool, String)>,
    sentinel: &str,
    session: &str,
    begin: Option<&str>,
    begin_wait: Duration,
) -> Result<(Vec<String>, i32, bool), ReadEnd> {
    let mut lines = Vec::new();
    // (stdout, stderr): whether that stream's marker has been seen (no marker: both are).
    let mut started = (begin.is_none(), begin.is_none());
    let mut status = None;
    let deadline = tokio::time::Instant::now() + begin_wait;
    while !(started.0 && started.1 && status.is_some()) {
        let next = if started.0 && started.1 {
            rx.recv().await
        } else {
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Ok(next) => next,
                Err(_) => return Err(ReadEnd::NoBegin),
            }
        };
        let (err, line) = next.ok_or(ReadEnd::Closed)?;
        let seen = if err { &mut started.1 } else { &mut started.0 };
        if !*seen {
            // Before this stream's marker: not this command's.
            if begin.is_some_and(|b| line.trim_end().ends_with(b)) {
                *seen = true;
            }
        } else if let Some(code) = sentinel_status(&line, sentinel, session) {
            status = Some(code);
        } else {
            lines.push(line);
        }
    }
    let code = status.unwrap_or_default();
    let mut again = false;
    while let Ok((_, line)) = rx.try_recv() {
        again |= sentinel_status(&line, sentinel, session).is_some();
    }
    Ok((lines, code, again))
}

/// The marker line a Windows script prints first: the output of the call starts after it.
fn begin_marker(sentinel: &str) -> String {
    format!("{sentinel}begin")
}

/// What is written to the shell for one command. On unix the status is `$?` on a line of its
/// own (a leading newline ends output that had none). On Windows (cmd): `@echo off` (no
/// prompts or echoed lines in the output) and a marker line, which the reader waits for, so
/// whatever an earlier call left in the pipe (a prompt, a half line) is not this call's output; the error level is reset (`set ERRORLEVEL=`
/// removes a variable of that name, which would shadow the real value, and `(call )` sets
/// the real one to 0: cmd's own commands never reset it); the command's lines run as
/// written, except the last, which is put in parentheses on its own line, `(<last>) & ...`,
/// so the status read runs ONCE after it, also after a `for` loop or an `if` (whose body
/// would otherwise take it), and nothing follows the user's text (`set A=b` would keep a
/// trailing space). A last line that is only `)` closes a block the command opened: it
/// is not wrapped and the read follows it. If cmd cannot parse the line (a dangling `||`, an
/// unmatched `)`) it runs none of it and prints nothing, so the status of an earlier command
/// is never read for this one, and the call ends as `uncertain`. The status is read by
/// `call echo ... %^errorlevel%`, which cmd expands when `call` runs and not when the line is
/// parsed, after `set ERRORLEVEL=` again (and a `set CMDCMDLINE=`), since the command may
/// have set a variable of that name. The line also prints cmd's own command line, which
/// carries the session word. `echo(` first ends a line that has no end (cmd's `More? `
/// prompt has none), so the sentinel line always starts a line, as on unix (`echo.` would
/// look for a program named `echo` in the folder first, and could change the status).
fn shell_script(command: &str, sentinel: &str) -> String {
    if cfg!(windows) {
        let command = command.trim_end_matches(['\r', '\n']);
        let mut lines: Vec<&str> = command
            .split('\n')
            .map(|l| l.trim_end_matches('\r'))
            .collect();
        let last = lines.pop().unwrap_or_default();
        let head: String = lines.iter().map(|l| format!("{l}\r\n")).collect();
        // Only the bare closing line of a block the command opened is left as it is. Any other
        // line that starts with `)` (`) & for ...`, `) else for ...`) would put the status read
        // into a loop or branch body; wrapped, it is a syntax error and the call is `uncertain`.
        let body = if last.trim() == ")" {
            last.to_string()
        } else {
            format!("({last})")
        };
        let begin = begin_marker(sentinel);
        format!(
            "@echo off\r\necho {begin}\r\n(echo {begin})>&2\r\nset ERRORLEVEL=\r\n(call )\r\n{head}{body} & echo(& set ERRORLEVEL=& \
             set CMDCMDLINE=& call echo {sentinel} %^errorlevel% %^cmdcmdline%\r\n"
        )
    } else {
        format!("{command}\nprintf '\\n%s %s\\n' {sentinel} $?\n")
    }
}

/// The sentinel line: the sentinel, a space and the exit status (on Windows also the shell's
/// own command line, which must hold `session`). It must START the line (the script puts it
/// on a line of its own). Anything else is ordinary output, never the end of the command:
/// a line that only mentions the sentinel, carries another id, has no number (a bare
/// sentinel included: a status that was not observed is not a success) or, on Windows,
/// comes from another shell than ours (a nested `cmd` that read the line): `None`.
fn sentinel_status(line: &str, sentinel: &str, session: &str) -> Option<i32> {
    let rest = line.trim_end().strip_prefix(sentinel)?.strip_prefix(' ')?;
    if cfg!(windows) {
        let (code, shell) = rest.split_once(' ')?;
        if session.is_empty() || !shell.contains(session) {
            return None;
        }
        code.parse::<i32>().ok()
    } else {
        rest.trim().parse::<i32>().ok()
    }
}

/// The command's output from the lines read before the sentinel. The script's leading newline
/// (`echo(` on Windows) makes the last line empty when the output ended with a newline
/// (dropped), and leaves a non-empty last line when it did not (kept, with no newline added),
/// so the text is exactly what the command printed.
fn assemble_output(mut lines: Vec<String>) -> String {
    let mut out = String::new();
    let unterminated = if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
        None
    } else {
        lines.pop()
    };
    for l in &lines {
        out.push_str(l);
        out.push('\n');
    }
    if let Some(tail) = unterminated {
        out.push_str(&tail);
    }
    out
}

/// The sentence for a command that ended with a failure status: the status first, then the
/// last lines it printed (at most about 600 characters).
fn failed_exit_message(code: i32, out: &str) -> String {
    const TAIL_CHARS: usize = 600;
    let out = out.trim();
    if out.is_empty() {
        return format!("the command failed (exit status {code})");
    }
    let skip = out.chars().count().saturating_sub(TAIL_CHARS);
    let tail: String = out.chars().skip(skip).collect();
    let dots = if skip > 0 { "..." } else { "" };
    format!("the command failed (exit status {code}):\n{dots}{tail}")
}

/// Kills the shell when dropped while armed: a command's wait that was abandoned.
struct KillOnDrop<'a>(Option<&'a TerminalSession>);

impl Drop for KillOnDrop<'_> {
    fn drop(&mut self) {
        if let Some(session) = self.0 {
            session.kill();
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Forward both output streams into one ordered channel. Ordering between the
/// two pipes is best-effort; for ordinary command output this is sufficient.
async fn merge_streams(stdout: ChildStdout, stderr: ChildStderr, tx: mpsc::Sender<(bool, String)>) {
    let mut out = BufReader::new(stdout).lines();
    let mut err = BufReader::new(stderr).lines();
    loop {
        tokio::select! {
            line = out.next_line() => match line {
                Ok(Some(l)) => { if tx.send((false, l)).await.is_err() { break; } }
                Ok(None) => break,
                Err(_) => break,
            },
            line = err.next_line() => match line {
                Ok(Some(l)) => { if tx.send((true, l)).await.is_err() { break; } }
                Ok(None) => break,
                Err(_) => break,
            },
        }
    }
}

/// Terminal adapter: lazily opens one shared [`TerminalSession`] on first use
/// and reuses it for every `run`/`exec` action.
pub struct TerminalAdapter {
    session: AsyncMutex<Option<TerminalSession>>,
}

impl Default for TerminalAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalAdapter {
    pub fn new() -> Self {
        Self {
            session: AsyncMutex::new(None),
        }
    }
}

#[async_trait]
impl ActionAdapter for TerminalAdapter {
    fn tool(&self) -> &str {
        "terminal"
    }

    fn actions(&self) -> Vec<&str> {
        vec!["run", "exec"]
    }

    async fn execute(&self, req: ActionRequest) -> ActionResult {
        let command = match req.param_str("command") {
            Ok(c) => c,
            Err(e) => {
                return ActionResult::error(e).with_metadata("dispatch", json!("pre_dispatch"))
            }
        };
        let timeout = {
            let requested = req
                .parameters
                .get("timeout_ms")
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_i64().filter(|&n| n > 0).map(|n| n as u64))
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
                })
                .map(Duration::from_millis)
                .or(req.timeout);
            requested.unwrap_or(DEFAULT_TIMEOUT).min(MAX_TIMEOUT)
        };
        let mut guard = self.session.lock().await;
        if guard.as_ref().map(|s| s.is_closed()).unwrap_or(true) {
            let session = match TerminalSession::spawn() {
                Ok(s) => s,
                Err(e) => {
                    return ActionResult::error(format!("could not start shell: {e}"))
                        .with_metadata("dispatch", json!("pre_dispatch"))
                }
            };
            *guard = Some(session);
        }
        let session = guard.as_mut().expect("session just initialised");
        let result = session.run(&command, timeout).await;
        if !result.success && session.is_closed() {
            *guard = match TerminalSession::spawn() {
                Ok(new_session) => Some(new_session),
                Err(e) => {
                    tracing::error!("failed to restart shell after timeout: {e}");
                    None
                }
            };
        }
        result
    }
}

/// Capability record published to the Capability Intelligence registry.
pub fn capabilities() -> Vec<friday_capabilities::model::Capability> {
    friday_capabilities::builtins::terminal()
}

/// The reader (both platforms): only a sentinel line that carries a number (and, on Windows,
/// the session word) ends a call; whatever else the shell prints, or if it goes quiet, the
/// call has no status and is never a success.
#[cfg(test)]
mod reader_tests {
    use super::*;

    const S: &str = "__friday_done_abc__";
    const SESSION: &str = "feedbeef";

    /// A sentinel line as the shell prints it for this platform.
    fn status_line(code: i32) -> String {
        if cfg!(windows) {
            format!("{S} {code} \"cmd.exe\" /q /d /v:off /k rem {SESSION}")
        } else {
            format!("{S} {code}")
        }
    }

    type Read = Result<(Vec<String>, i32, bool), ReadEnd>;

    /// stdout lines, then the shell's output ends.
    async fn feed(lines: Vec<String>, begin: Option<&str>) -> Read {
        feed_tagged(lines.into_iter().map(|l| (false, l)).collect(), begin).await
    }

    /// (is stderr, line) pairs, then the shell's output ends.
    async fn feed_tagged(items: Vec<(bool, String)>, begin: Option<&str>) -> Read {
        let (tx, mut rx) = mpsc::channel(32);
        for i in items {
            tx.send(i).await.unwrap();
        }
        drop(tx);
        read_status(&mut rx, S, SESSION, begin, Duration::from_secs(5)).await
    }

    #[tokio::test]
    async fn output_with_no_status_line_is_not_a_status() {
        let mut quiet = vec![
            "hi".to_string(),
            "More? More? ".to_string(),
            "C:\\work>".to_string(),
            S.to_string(),
            format!("{S} "),
            format!("{S} x"),
            format!("echo {}", status_line(0)),
            format!("  {}", status_line(0)),
        ];
        if cfg!(windows) {
            // A status line from another shell (no session word): a nested cmd's.
            quiet.push(format!("{S} 0 cmd"));
        }
        assert_eq!(feed(quiet, None).await, Err(ReadEnd::Closed));
        assert_eq!(feed(Vec::new(), None).await, Err(ReadEnd::Closed));
    }

    #[tokio::test]
    async fn one_begin_marker_alone_is_not_a_begun_call() {
        let stale = vec![
            "C:\\work>".to_string(),
            status_line(9),
            "old".to_string(),
            "C:\\work>__B__".to_string(),
            "new".to_string(),
            status_line(0),
        ];
        // Only the stdout marker: the stderr one never comes, so the call has not begun.
        assert_eq!(feed(stale, Some("__B__")).await, Err(ReadEnd::Closed));
    }

    #[tokio::test]
    async fn each_stream_drops_its_stale_lines_and_keeps_the_commands_own() {
        let tagged = |err: bool, l: &str| (err, l.to_string());
        // A stderr line of this command read BEFORE the stdout marker is kept; stale lines
        // before each stream's own marker are not.
        let items = vec![
            tagged(true, "old error"),
            tagged(false, "C:\\work>"),
            tagged(false, "old output"),
            tagged(true, "__B__"),
            tagged(true, "'foo' is not recognized"),
            tagged(false, "C:\\work>__B__"),
            tagged(false, "new output"),
            (false, status_line(1)),
        ];
        let got = feed_tagged(items, Some("__B__")).await;
        assert_eq!(
            got,
            Ok((
                vec![
                    "'foo' is not recognized".to_string(),
                    "new output".to_string()
                ],
                1,
                false
            ))
        );
        // The status line may come before the stderr marker is read.
        let early = vec![
            tagged(false, "__B__"),
            (false, status_line(0)),
            tagged(true, "__B__"),
        ];
        assert_eq!(
            feed_tagged(early, Some("__B__")).await,
            Ok((Vec::new(), 0, false))
        );
    }

    /// The shell never prints the markers (it is stuck in an earlier block): the call ends
    /// after the begin wait, not after the command's own timeout.
    #[tokio::test]
    async fn a_missing_begin_marker_ends_the_call_after_the_begin_wait() {
        let (tx, mut rx) = mpsc::channel(8);
        tx.send((false, "C:\\work>".to_string())).await.unwrap();
        let started = std::time::Instant::now();
        let got = read_status(
            &mut rx,
            S,
            SESSION,
            Some("__B__"),
            Duration::from_millis(100),
        )
        .await;
        assert_eq!(got, Err(ReadEnd::NoBegin));
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(tx);
    }

    #[tokio::test]
    async fn a_status_line_ends_the_call_and_a_second_one_is_noticed() {
        let one = feed(vec!["a".into(), "b".into(), status_line(3)], None).await;
        assert_eq!(one, Ok((vec!["a".to_string(), "b".to_string()], 3, false)));
        let twice = feed(
            vec!["a".into(), status_line(0), "b".into(), status_line(5)],
            None,
        )
        .await;
        assert_eq!(twice.map(|(_, _, again)| again), Ok(true));
    }
}

/// The same contract on Windows (cmd): runs on the Windows CI job only. The rule for every
/// case: the call never reports a success it did not observe (a timeout or a closed shell is
/// fine, a wrong status is not).
#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use std::time::Duration;

    async fn run_with(adapter: &TerminalAdapter, command: &str, timeout_ms: u64) -> ActionResult {
        // Bounded twice: a hung call must fail the test, not hang CI.
        tokio::time::timeout(
            Duration::from_millis(timeout_ms + 30_000),
            adapter.execute(ActionRequest::new(
                "terminal",
                "run",
                json!({ "command": command, "timeout_ms": timeout_ms }),
            )),
        )
        .await
        .unwrap_or_else(|_| panic!("{command}: the call did not return"))
    }

    async fn run_cmd(adapter: &TerminalAdapter, command: &str) -> ActionResult {
        run_with(adapter, command, 30_000).await
    }

    /// The true status is `code`: the call says so, or it says it does not know (no exit
    /// code on a failure). A success is allowed only when the true status is 0. `Some(why)`
    /// when the result is not one of those.
    fn false_success(res: &ActionResult, code: i32) -> Option<String> {
        if res.success {
            if code != 0 {
                return Some(format!("a success for a status of {code}"));
            }
            if res.metadata.get("exit_code") != Some(&json!(0)) {
                return Some("a success with no status read".to_string());
            }
        } else if let Some(got) = res.metadata.get("exit_code") {
            if got != &json!(code) {
                return Some(format!("status {got} for a true status of {code}"));
            }
        }
        None
    }

    /// K9 (V13) on Windows: the exit status is read; before, any command whose shell
    /// survived was a success.
    #[tokio::test]
    async fn a_failing_exit_status_is_not_a_success_and_is_reported() {
        let adapter = TerminalAdapter::new();
        for (command, code) in [
            ("cmd /c exit 3", 3),
            ("cmd /c exit 1", 1),
            ("dir C:\\friday-no-such-dir", 1),
        ] {
            let res = run_cmd(&adapter, command).await;
            assert!(!res.success, "{command}: {res:?}");
            let err = res.error.clone().unwrap_or_default();
            assert!(
                err.contains(&format!("exit status {code}")),
                "{command}: the code is in the error: {err}"
            );
            assert_eq!(res.output["exit_code"], code, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], code, "{command}: {res:?}");
            assert_eq!(res.metadata["dispatch"], "dispatched", "{command}");
        }
    }

    #[tokio::test]
    async fn a_zero_exit_status_is_a_success() {
        let adapter = TerminalAdapter::new();
        for command in ["cmd /c exit 0", "echo ok"] {
            let res = run_cmd(&adapter, command).await;
            assert!(res.success, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], 0, "{command}");
        }
        let res = run_cmd(&adapter, "echo ok").await;
        assert!(
            res.output["stdout"]
                .as_str()
                .unwrap_or_default()
                .contains("ok"),
            "{res:?}"
        );
    }

    /// cmd's own commands do not reset the error level: a success after a failure must
    /// not carry the failure's status (the reason for `(call )`).
    #[tokio::test]
    async fn a_success_after_a_failure_does_not_inherit_its_status() {
        let adapter = TerminalAdapter::new();
        assert!(!run_cmd(&adapter, "cmd /c exit 7").await.success);
        for command in ["echo clean", "cd .", "cmd /c exit 0"] {
            let res = run_cmd(&adapter, command).await;
            assert!(res.success, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], 0, "{command}: {res:?}");
        }
    }

    /// A variable named ERRORLEVEL shadows the real value in `%errorlevel%`: one the command
    /// sets, or one the daemon inherited, must not hide the status.
    #[tokio::test]
    async fn an_errorlevel_variable_does_not_hide_the_status() {
        let adapter = TerminalAdapter::new();
        for (command, code) in [
            ("set ERRORLEVEL=0 & cmd /c exit 5", 5),
            ("set ERRORLEVEL=0", 0),
            ("set ERRORLEVEL=3", 0),
            ("set ERRORLEVEL=0& cmd /c exit 2", 2),
        ] {
            let res = run_cmd(&adapter, command).await;
            assert_eq!(res.success, code == 0, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], code, "{command}: {res:?}");
        }
        // And the one that stays in the shell does not leak into the next command.
        let next = run_cmd(&adapter, "cmd /c exit 4").await;
        assert_eq!(next.metadata["exit_code"], 4, "{next:?}");
    }

    #[tokio::test]
    async fn an_inherited_errorlevel_variable_does_not_hide_the_status() {
        // The shell is started while the daemon's own environment holds ERRORLEVEL=0.
        std::env::set_var("ERRORLEVEL", "0");
        let adapter = TerminalAdapter::new();
        let res = run_cmd(&adapter, "cmd /c exit 5").await;
        std::env::remove_var("ERRORLEVEL");
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["exit_code"], 5, "{res:?}");
    }

    /// A command cannot fake its own status: a line that only looks like the sentinel is
    /// output, and the real status counts, both ways.
    #[tokio::test]
    async fn a_command_that_prints_a_sentinel_look_alike_cannot_fake_the_status() {
        let adapter = TerminalAdapter::new();
        let fake = format!("__friday_done_{}__", "0".repeat(32));
        let res = run_cmd(&adapter, &format!("echo {fake} 0 & cmd /c exit 1")).await;
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["exit_code"], 1, "{res:?}");
        let ok = run_cmd(&adapter, &format!("echo {fake} 7")).await;
        assert!(ok.success, "{ok:?}");
        assert_eq!(ok.metadata["exit_code"], 0);
    }

    /// Commands that leave the line open or that cmd cannot parse: each ends with the true
    /// status, or without one (a timeout, a closed shell); never a success. Every case is
    /// run and every failure is collected, so one CI run shows them all.
    #[tokio::test]
    async fn commands_that_join_the_sentinel_line_never_report_a_false_success() {
        let mut failures: Vec<String> = Vec::new();
        for (command, code) in [
            ("cmd /c exit 5 ||", 5),
            ("cmd /c exit 5 |", 5),
            ("cmd /c exit 5 &", 5),
            ("cmd /c exit 5 &&", 5),
            ("cmd /c exit 5 ^\\", 5),
            ("cmd /c exit 5 ^", 5),
            ("echo a ^", 0),
            ("echo a & cmd /c exit 4", 4),
            ("cmd /c exit 4 && echo no", 4),
            // `echo` is an internal command and does not reset ERRORLEVEL, so after the
            // failing `cmd /c exit 4` the live level is still 4: a false failure, which is
            // acceptable (never a false success).
            ("cmd /c exit 4 || echo yes", 4),
            ("cmd /c exit 0 && echo yes", 0),
            ("cmd /c exit 4 || cmd /c exit 0", 0),
            ("cmd /c exit 0 && cmd /c exit 6", 6),
            ("echo \"a", 0),
            ("echo 100%", 0),
            ("rem cmd /c exit 5", 0),
            // An unmatched parenthesis: cmd cannot parse the line, so nothing is read.
            ("echo a)", 0),
            ("(echo a", 0),
            ("exit /b 3", 3),
        ] {
            // A fresh shell each, so a case that ends the shell does not touch the next.
            let adapter = TerminalAdapter::new();
            let res = run_with(&adapter, command, 4_000).await;
            if let Some(why) = false_success(&res, code) {
                failures.push(format!("{command}: {why}: {res:?}"));
            }
            // And the shell is usable afterwards, with a clean status.
            let next = run_cmd(&adapter, "cmd /c exit 2").await;
            if next.metadata.get("exit_code") != Some(&json!(2)) {
                failures.push(format!("{command}, then: {next:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} case(s):\n{}",
            failures.len(),
            failures.join("\n")
        );
    }

    /// `for` and `if` take what follows them on the line as their body: the status read must
    /// run once, after the whole command, not on every iteration. The status is the last
    /// iteration's (or uncertain), a benign loop prints every item, and the next command
    /// gets none of the loop's lines. Every case is run; every failure is collected.
    #[tokio::test]
    async fn a_loop_or_an_if_reads_the_status_once_and_leaks_nothing_into_the_next_call() {
        let mut failures: Vec<String> = Vec::new();
        for (command, code) in [
            ("for %i in (0 5) do cmd /c exit %i", 5),
            ("for %i in (5 0) do cmd /c exit %i", 0),
            ("for %i in (a b c) do echo %i", 0),
            ("for %i in () do echo %i", 0),
            ("if 1==1 (cmd /c exit 5) else (cmd /c exit 6)", 5),
            ("if 1==0 (cmd /c exit 5) else (cmd /c exit 6)", 6),
            ("if 1==1 cmd /c exit 7", 7),
            ("if 1==0 cmd /c exit 7", 0),
            ("if 1==1 (echo a) else (echo b)", 0),
            // A last line that starts with `)` but is not the bare `)` is wrapped, which cmd
            // cannot parse: no status, never a success for the first iteration.
            (
                "if 1==1 (\r\necho a\r\n) & for %i in (0 5) do cmd /c exit %i",
                5,
            ),
            (
                "if 1==0 (\r\necho a\r\n) else for %i in (0 5) do cmd /c exit %i",
                5,
            ),
            ("if 1==0 (\r\necho a\r\n) else (\r\ncmd /c exit 6\r\n)", 6),
            // A block the command opens itself: the last line is its `)`.
            ("if 1==1 (\r\necho a\r\n)", 0),
            ("echo before\r\nif 1==1 (\r\ncmd /c exit 5\r\n)", 5),
        ] {
            let adapter = TerminalAdapter::new();
            let res = run_with(&adapter, command, 6_000).await;
            if let Some(why) = false_success(&res, code) {
                failures.push(format!("{command}: {why}: {res:?}"));
            }
            // A benign loop prints all its items.
            if command.contains("(a b c)") {
                let out = res.output["stdout"].as_str().unwrap_or_default();
                if !(out.contains('a') && out.contains('b') && out.contains('c')) {
                    failures.push(format!("{command}: not every item printed: {res:?}"));
                }
            }
            // Nothing of the loop reaches the next call.
            let next = run_cmd(&adapter, "echo next").await;
            let out = next.output["stdout"].as_str().unwrap_or_default();
            if !next.success || out != "next\n" {
                failures.push(format!("{command}, then: {next:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} case(s):\n{}",
            failures.len(),
            failures.join("\n")
        );
    }

    /// The user's text is run as written: nothing is added after it, so `set` keeps its
    /// value as typed and a pipe's last stage gets the text without a trailing space; a
    /// command of several lines runs all of them.
    #[tokio::test]
    async fn the_command_text_is_run_as_written() {
        let adapter = TerminalAdapter::new();
        assert!(run_cmd(&adapter, "set FOO=bar").await.success);
        let shown = run_cmd(&adapter, "echo [%FOO%]").await;
        assert_eq!(
            shown.output["stdout"].as_str(),
            Some("[bar]\n"),
            "{shown:?}"
        );
        // No space before the `|`: cmd's `echo` would pipe it as part of the text.
        let piped = run_cmd(&adapter, "echo a| findstr \"^a$\"").await;
        assert!(piped.success, "{piped:?}");
        assert_eq!(piped.output["stdout"].as_str(), Some("a\n"), "{piped:?}");
        let multi = run_cmd(&adapter, "echo one\r\necho two\r\ncmd /c exit 3").await;
        assert_eq!(multi.metadata["exit_code"], 3, "{multi:?}");
        assert_eq!(
            multi.output["stdout"].as_str(),
            Some("one\ntwo\n"),
            "{multi:?}"
        );
    }

    /// Only the command's own output is returned: none of the lines written to read the
    /// status (the sentinel id, `ERRORLEVEL`, `cmdcmdline`, the prompts) show up, in the
    /// output of a success or in the error of a failure.
    #[tokio::test]
    async fn the_output_holds_nothing_of_the_status_lines() {
        let adapter = TerminalAdapter::new();
        // The first call may carry what cmd prints at start; the checks are on later ones.
        run_cmd(&adapter, "echo warm up").await;
        let ok = run_cmd(&adapter, "echo ok").await;
        // No space before the `&`: cmd's `echo` would print it as part of the text.
        let failed = run_cmd(&adapter, "echo before& cmd /c exit 3").await;
        for res in [&ok, &failed] {
            let seen = format!("{} {}", res.output, res.error.clone().unwrap_or_default());
            for noise in [
                "__friday_done_",
                "ERRORLEVEL",
                "cmdcmdline",
                "CMDCMDLINE",
                "rem ",
            ] {
                assert!(!seen.contains(noise), "{noise} in {res:?}");
            }
        }
        // The second call in one shell: exactly what the command printed.
        assert_eq!(ok.output["stdout"].as_str(), Some("ok\n"), "{ok:?}");
        assert_eq!(
            failed.output["stdout"].as_str(),
            Some("before\n"),
            "{failed:?}"
        );
    }

    /// A program named `echo` in the shell's folder: `call` runs a file in the folder before
    /// the internal command, so the status read (`call echo <sentinel> ...`) runs it, prints
    /// nothing, and no status line comes. The call then fails safe: it ends `uncertain` (the
    /// short timeout), or with the true status, never as a success. (Planting a program in
    /// the shell's folder is code execution already; this only checks the status stays
    /// honest.) The status read's own `echo(` does not look for the file.
    #[tokio::test]
    async fn a_program_named_echo_in_the_folder_is_never_a_false_success() {
        let dir = std::env::temp_dir().join(format!("friday-echo-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let planted = dir.join("echo.bat");
        std::fs::write(&planted, "@exit /b 0\r\n").unwrap();
        let adapter = TerminalAdapter::new();
        let moved = run_with(&adapter, &format!("cd /d \"{}\"", dir.display()), 4_000).await;
        let started = std::time::Instant::now();
        let failed = run_with(&adapter, "cmd /c exit 5", 4_000).await;
        let took = started.elapsed();
        // The shell is gone before its folder is removed.
        drop(adapter);
        let _ = std::fs::remove_file(&planted);
        let _ = std::fs::remove_dir_all(&dir);
        // Not a success, and either the true status or uncertain (not vacuous: a closed
        // shell or any other ending is a failure of this test).
        assert!(!failed.success, "{failed:?} (after {moved:?})");
        let true_status = failed.metadata.get("exit_code") == Some(&json!(5));
        let uncertain = failed.metadata.get("dispatch") == Some(&json!("uncertain"));
        assert!(true_status || uncertain, "{failed:?} (after {moved:?})");
        assert!(took < Duration::from_secs(15), "took {took:?}");
    }

    /// After a call that ended with no status (here: cmd waiting for the rest of a command),
    /// the next call gets a clean shell and exactly its own output.
    #[tokio::test]
    async fn after_a_call_with_no_status_the_next_call_is_clean() {
        let adapter = TerminalAdapter::new();
        for command in ["echo \"a", "(echo a", "if 1==1 (\r\necho a\r\n() & echo b)"] {
            let res = run_with(&adapter, command, 3_000).await;
            let next = run_cmd(&adapter, "echo next").await;
            assert_eq!(
                next.output["stdout"].as_str(),
                Some("next\n"),
                "{command}: {res:?} then {next:?}"
            );
        }
    }

    /// A nested `cmd` reads the rest of the shared stdin, the sentinel line included: that is
    /// never a success, the call ends as `uncertain`, and the next command gets a new shell.
    #[tokio::test]
    async fn a_nested_cmd_that_takes_the_sentinel_line_is_never_a_success() {
        let adapter = TerminalAdapter::new();
        let res = run_with(&adapter, "cmd", 4_000).await;
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["dispatch"], "uncertain", "{res:?}");
        let next = run_cmd(&adapter, "cmd /c exit 2").await;
        assert_eq!(next.metadata["exit_code"], 2, "{next:?}");
    }

    /// `exit` ends the shell before any status: a failure that says it may have run, no
    /// exit code, and the next command gets a new shell.
    #[tokio::test]
    async fn exit_ends_the_shell_and_says_the_command_may_have_run() {
        let adapter = TerminalAdapter::new();
        let res = run_cmd(&adapter, "exit 3").await;
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["dispatch"], "dispatched");
        assert!(!res.metadata.contains_key("exit_code"));
        assert!(run_cmd(&adapter, "echo again").await.success);
    }

    #[test]
    fn the_script_resets_then_reads_the_error_level() {
        let tail =
            "& echo(& set ERRORLEVEL=& set CMDCMDLINE=& call echo __S__ %^errorlevel% %^cmdcmdline%\r\n";
        let pre = "@echo off\r\necho __S__begin\r\n(echo __S__begin)>&2\r\nset ERRORLEVEL=\r\n(call )\r\n";
        assert_eq!(
            shell_script("echo hi", "__S__"),
            format!("{pre}(echo hi) {tail}")
        );
        // Only the last line is wrapped; a trailing newline is not a line.
        assert_eq!(
            shell_script("echo a\r\necho b\r\n", "__S__"),
            format!("{pre}echo a\r\n(echo b) {tail}")
        );
        // Only the bare `)` is left alone; any other line starting with `)` is wrapped.
        assert_eq!(
            shell_script("if 1==1 (\necho a\n) & echo b", "__S__"),
            format!("{pre}if 1==1 (\r\necho a\r\n() & echo b) {tail}")
        );
        // A last line that closes the command's own block is not wrapped.
        assert_eq!(
            shell_script("if 1==1 (\necho a\n)", "__S__"),
            format!("{pre}if 1==1 (\r\necho a\r\n) {tail}")
        );
    }

    #[test]
    fn the_sentinel_line_needs_a_number_and_our_own_shell() {
        let sess = "abc123";
        let ours = "\"cmd.exe\" /d /v:off /k rem abc123";
        assert_eq!(
            sentinel_status(&format!("__S__ 3 {ours}\r"), "__S__", sess),
            Some(3)
        );
        assert_eq!(
            sentinel_status(&format!("__S__ -1073741510 {ours}"), "__S__", sess),
            Some(-1073741510)
        );
        // Another shell's command line (a nested cmd, a pipe's side), no number, none at all.
        assert_eq!(sentinel_status("__S__ 0 cmd", "__S__", sess), None);
        assert_eq!(sentinel_status("__S__ 0", "__S__", sess), None);
        assert_eq!(sentinel_status("__S__", "__S__", sess), None);
        assert_eq!(sentinel_status("__S__  ", "__S__", sess), None);
        assert_eq!(
            sentinel_status(&format!("__S__  {ours}"), "__S__", sess),
            None
        );
        assert_eq!(
            sentinel_status(&format!("__S__ x {ours}"), "__S__", sess),
            None
        );
        assert_eq!(
            sentinel_status("__S__ %^errorlevel% %^cmdcmdline%", "__S__", sess),
            None
        );
        // The echo of our own line starts with the prompt, not the sentinel.
        assert_eq!(
            sentinel_status(&format!("C:\\>call echo __S__ 3 {ours}"), "__S__", sess),
            None
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    /// On the hard blocklist: refused before the shell sees it. (Harmless
    /// even if it ran: there is no such file.)
    #[tokio::test]
    async fn a_never_run_command_never_reaches_the_shell() {
        let adapter = TerminalAdapter::new();
        let res = adapter
            .execute(ActionRequest::new(
                "terminal",
                "run",
                json!({ "command": "mkfs.ext4 /tmp/friday-blocklist-none.img" }),
            ))
            .await;
        assert!(!res.success);
        assert!(res.error.unwrap_or_default().contains("never runs"));
        // K7: refused before anything was written, so a second try is safe.
        assert_eq!(res.metadata["dispatch"], "pre_dispatch");
    }

    /// K5 (V14): a command whose caller stops waiting is killed, and the next command's
    /// output holds only its own lines. Before, the abandoned `sleep` kept running in the
    /// shell and the next command waited behind it.
    #[tokio::test]
    async fn an_abandoned_command_is_killed_and_the_next_output_is_clean() {
        let adapter = TerminalAdapter::new();
        let slow = ActionRequest::new(
            "terminal",
            "run",
            json!({ "command": "echo first; sleep 30; echo late" }),
        );
        // The caller gives up on it (a cancel drops the future); it was sent.
        let gave_up = tokio::time::timeout(Duration::from_millis(300), adapter.execute(slow)).await;
        assert!(gave_up.is_err(), "the command was still running");
        let started = std::time::Instant::now();
        let next = adapter
            .execute(ActionRequest::new(
                "terminal",
                "run",
                json!({ "command": "echo clean", "timeout_ms": 20000 }),
            ))
            .await;
        assert!(next.success, "{next:?}");
        let out = next.output["stdout"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            out.trim(),
            "clean",
            "no output of the killed command: {out:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the next command did not wait behind the sleep"
        );
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn terminal_timeout_kills_child_and_restarts_shell() {
        let adapter = TerminalAdapter::new();
        let req = ActionRequest::new(
            "terminal",
            "run",
            json!({
                "command": "sleep 30",
                "timeout_ms": 1000
            }),
        );
        let start = std::time::Instant::now();
        let res = adapter.execute(req).await;
        let elapsed = start.elapsed();

        assert!(!res.success, "expected command to time out and fail");
        // K7: a timeout never proves that nothing happened.
        assert_eq!(res.metadata["dispatch"], "uncertain");
        let err = res.error.expect("should have error message");
        assert!(
            err.contains("the command did not finish in 1 s and was stopped"),
            "unexpected error message: {err}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "command should time out within a few seconds, took {elapsed:?}"
        );

        // Next command should still work because shell was restarted
        let next_req = ActionRequest::new(
            "terminal",
            "run",
            json!({
                "command": "echo ok"
            }),
        );
        let next_res = adapter.execute(next_req).await;
        assert!(
            next_res.success,
            "next command after timeout should succeed: {:?}",
            next_res.error
        );
        let stdout = next_res.output["stdout"].as_str().unwrap_or_default();
        assert!(
            stdout.contains("ok"),
            "expected 'ok' in stdout, got: {stdout}"
        );
    }

    #[tokio::test]
    #[cfg(unix)]
    async fn terminal_exit_detects_closed_and_respawns_shell() {
        let adapter = TerminalAdapter::new();

        // 1. Run 'exit': shell exits, command returns an error and marks session closed
        let exit_req = ActionRequest::new(
            "terminal",
            "run",
            json!({
                "command": "exit"
            }),
        );
        let exit_res = adapter.execute(exit_req).await;
        assert!(!exit_res.success, "exit command must report closed/error");

        // 2. Run 'echo ok': session must be respawned and succeed instead of failing with BrokenPipe
        let ok_req = ActionRequest::new(
            "terminal",
            "run",
            json!({
                "command": "echo ok"
            }),
        );
        let ok_res = adapter.execute(ok_req).await;
        assert!(
            ok_res.success,
            "next command after exit must succeed: {:?}",
            ok_res.error
        );
        let stdout = ok_res.output["stdout"].as_str().unwrap_or_default();
        assert!(
            stdout.contains("ok"),
            "expected 'ok' in stdout, got: {stdout}"
        );
    }
    async fn run_cmd(adapter: &TerminalAdapter, command: &str) -> ActionResult {
        adapter
            .execute(ActionRequest::new(
                "terminal",
                "run",
                json!({ "command": command, "timeout_ms": 20000 }),
            ))
            .await
    }

    /// K9 (V13): the exit status is read. Before, any command whose shell survived was a
    /// success, `false` and `exit 3` included.
    #[tokio::test]
    async fn a_failing_exit_status_is_not_a_success_and_is_reported() {
        let adapter = TerminalAdapter::new();
        for (command, code) in [
            ("false", 1),
            ("sh -c 'exit 3'", 3),
            ("ls /friday-no-such-dir", 2),
        ] {
            let res = run_cmd(&adapter, command).await;
            assert!(!res.success, "{command}: {res:?}");
            let err = res.error.clone().unwrap_or_default();
            assert!(
                err.contains(&format!("exit status {code}")),
                "{command}: the code is in the error: {err}"
            );
            assert_eq!(res.output["exit_code"], code, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], code, "{command}: {res:?}");
            // K7: it ran, so it is never tried again.
            assert_eq!(res.metadata["dispatch"], "dispatched", "{command}");
        }
    }

    #[tokio::test]
    async fn a_zero_exit_status_is_a_success_with_its_output_unchanged() {
        let adapter = TerminalAdapter::new();
        for command in ["true", "echo ok"] {
            let res = run_cmd(&adapter, command).await;
            assert!(res.success, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], 0, "{command}");
            // The output has only `stdout`, as before.
            assert_eq!(res.output.as_object().map(|o| o.len()), Some(1), "{res:?}");
        }
        let res = run_cmd(&adapter, "echo ok").await;
        assert_eq!(
            res.output["stdout"].as_str().unwrap_or_default().trim(),
            "ok"
        );
    }

    /// A command cannot fake its own status: the sentinel is a fresh random id, and a line
    /// that only looks like one is output. The real status is the one that counts.
    #[tokio::test]
    async fn a_command_that_prints_a_sentinel_look_alike_cannot_fake_the_status() {
        let adapter = TerminalAdapter::new();
        let fake = format!("__friday_done_{}__", "0".repeat(32));
        let res = run_cmd(
            &adapter,
            &format!("echo {fake} 0; echo __friday_done_ 0; echo {fake}; false"),
        )
        .await;
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["exit_code"], 1, "{res:?}");
        let out = res.output["stdout"].as_str().unwrap_or_default();
        assert!(out.contains(&fake), "the look-alike is output: {out}");
        // And the other way: a look-alike claiming failure cannot fail a success.
        let ok = run_cmd(&adapter, &format!("echo {fake} 7")).await;
        assert!(ok.success, "{ok:?}");
        assert_eq!(ok.metadata["exit_code"], 0);
    }

    /// The next command's output holds only its own lines after a failure, and a failure
    /// leaves the shell usable.
    #[tokio::test]
    async fn the_next_command_after_a_failure_has_clean_output() {
        let adapter = TerminalAdapter::new();
        let failed = run_cmd(&adapter, "echo before; false").await;
        assert!(!failed.success);
        let next = run_cmd(&adapter, "echo clean").await;
        assert!(next.success, "{next:?}");
        assert_eq!(
            next.output["stdout"].as_str().unwrap_or_default().trim(),
            "clean"
        );
    }

    #[tokio::test]
    async fn the_failure_message_keeps_the_tail_of_the_output() {
        let long = "x\n".repeat(1000);
        let said = failed_exit_message(2, &format!("{long}the reason"));
        assert!(
            said.starts_with("the command failed (exit status 2):"),
            "{said}"
        );
        assert!(said.ends_with("the reason"), "{said}");
        assert!(said.chars().count() < 700, "{}", said.chars().count());
        assert_eq!(
            failed_exit_message(4, "  "),
            "the command failed (exit status 4)"
        );
    }

    #[test]
    fn the_sentinel_line_is_the_id_and_a_status_and_nothing_else() {
        let id = "__friday_done_abc__";
        assert_eq!(sentinel_status("__friday_done_abc__ 3", id, ""), Some(3));
        // Trailing space or a carriage return is fine; text before it is not (it must start
        // the line, which the script guarantees).
        assert_eq!(sentinel_status("__friday_done_abc__ 0  ", id, ""), Some(0));
        assert_eq!(sentinel_status("  __friday_done_abc__ 0", id, ""), None);
        assert_eq!(sentinel_status("hi__friday_done_abc__ 0", id, ""), None);
        // No status was observed: not the end, never a success.
        assert_eq!(sentinel_status("__friday_done_abc__", id, ""), None);
        assert_eq!(sentinel_status("__friday_done_abc__ ", id, ""), None);
        assert_eq!(sentinel_status("__friday_done_abd__ 0", id, ""), None);
        assert_eq!(sentinel_status("__friday_done_abc__ zero", id, ""), None);
        assert_eq!(sentinel_status("__friday_done_abc__x 0", id, ""), None);
        assert_eq!(sentinel_status("echo __friday_done_abc__ 0", id, ""), None);
    }
    async fn run_with(adapter: &TerminalAdapter, command: &str, timeout_ms: u64) -> ActionResult {
        adapter
            .execute(ActionRequest::new(
                "terminal",
                "run",
                json!({ "command": command, "timeout_ms": timeout_ms }),
            ))
            .await
    }

    /// Output with no trailing newline used to hang to the timeout: the sentinel was glued to
    /// its last line. The output is now exactly what the command printed, and the status is
    /// read.
    #[tokio::test]
    async fn output_without_a_trailing_newline_is_kept_exactly_and_does_not_hang() {
        let adapter = TerminalAdapter::new();
        let started = std::time::Instant::now();
        for (command, stdout, code) in [
            ("printf 'hi'", "hi", 0),
            ("echo -n ok", "ok", 0),
            ("printf 'hi'; false", "hi", 1),
            ("printf 'a\\nb'", "a\nb", 0),
            ("printf 'a\\n'", "a\n", 0),
            ("printf '\\n\\n'", "\n\n", 0),
            ("true", "", 0),
            ("echo ok", "ok\n", 0),
        ] {
            let res = run_cmd(&adapter, command).await;
            assert_eq!(res.success, code == 0, "{command}: {res:?}");
            assert_eq!(res.metadata["exit_code"], code, "{command}: {res:?}");
            let got = res.output["stdout"].as_str().unwrap_or_default();
            assert_eq!(
                got, stdout,
                "{command}: the output is exactly what it printed"
            );
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "none of them waited for the timeout"
        );
        // And the next command is clean.
        let next = run_cmd(&adapter, "echo clean").await;
        assert_eq!(next.output["stdout"].as_str(), Some("clean\n"));
    }

    /// A trailing backslash joins the sentinel line to the command's: the sentinel never
    /// starts a line, so the call ends as `uncertain` after the timeout (never as a success
    /// with an earlier command's status), the shell is replaced, and the next command is
    /// clean. The same goes for an unclosed quote, a trailing `&&` and a heredoc; none of
    /// them is solved here.
    #[tokio::test]
    async fn a_command_that_swallows_the_sentinel_ends_uncertain_and_the_next_is_clean() {
        let adapter = TerminalAdapter::new();
        let failed_first = run_cmd(&adapter, "false").await;
        assert!(!failed_first.success);
        let res = run_with(&adapter, "echo a \\", 1500).await;
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["dispatch"], "uncertain", "{res:?}");
        let next = run_cmd(&adapter, "echo clean").await;
        assert!(next.success, "{next:?}");
        assert_eq!(next.output["stdout"].as_str(), Some("clean\n"));
    }

    /// The status is the LAST command's, as the shell reports it: a pipeline's is its final
    /// stage (no `pipefail`), so `false | true` reports 0. Documented, not changed.
    #[tokio::test]
    async fn a_pipeline_reports_the_status_of_its_last_command() {
        let adapter = TerminalAdapter::new();
        let res = run_cmd(&adapter, "false | true").await;
        assert!(res.success, "{res:?}");
        assert_eq!(res.metadata["exit_code"], 0);
    }

    /// `exit 3` ends the shell before any status: the command may have run, so it is a
    /// failure that says so (class `dispatched`, never retried) with no exit code, and the
    /// next command gets a new shell.
    #[tokio::test]
    async fn exit_ends_the_shell_and_says_the_command_may_have_run() {
        let adapter = TerminalAdapter::new();
        let res = run_cmd(&adapter, "exit 3").await;
        assert!(!res.success, "{res:?}");
        assert_eq!(res.metadata["dispatch"], "dispatched");
        assert!(!res.metadata.contains_key("exit_code"));
        let said = res.error.clone().unwrap_or_default();
        assert!(said.starts_with("terminal session closed"), "{said}");
        assert!(said.contains("it may have run"), "{said}");
        assert!(run_cmd(&adapter, "echo again").await.success);
    }

    #[test]
    fn the_output_is_assembled_exactly_from_the_lines_before_the_sentinel() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(assemble_output(l(&[""])), "");
        assert_eq!(assemble_output(l(&["hi", ""])), "hi\n");
        assert_eq!(assemble_output(l(&["hi"])), "hi");
        assert_eq!(assemble_output(l(&["a", "b"])), "a\nb");
        assert_eq!(assemble_output(l(&["a", "", ""])), "a\n\n");
    }
}
