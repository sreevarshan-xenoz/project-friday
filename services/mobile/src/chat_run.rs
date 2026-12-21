//! The chat bridge's other half: what `friday chat telegram connect | pair |
//! status | approvals | unpair | disconnect` do, the real [`Goals`] and
//! [`Controls`] the daemon gives the bridge, and the supervisor that starts
//! and stops it.
//!
//! Setup is for the person at a terminal: an agent, a mission or a pipe cannot
//! connect a bot, make a pairing code or turn approvals on, because whoever
//! holds the pairing becomes the owner. The bot token goes into the keyring and
//! nowhere else.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;

use crate::chat_bridge::{
    self, gate_for, live_path, load_owner, save_owner, write_live, Bridge, Controls, GoalEnd,
    Goals, HeldStep, Settings, SWITCH,
};
use crate::chat_telegram::Telegram;
use crate::secrets::Keychain;

pub const CHANNEL: &str = "telegram";
/// Where the bot token lives in the keyring.
pub const TOKEN_NAME: &str = "telegram-bot-token";

const NEED_PERSON: &str = "Only you can do this, typed at a terminal: an agent, a mission, a pipe or text from outside cannot (whoever holds the pairing becomes the owner).";

pub struct CliEnv<'a> {
    pub cfg: &'a Path,
    pub state: &'a Path,
    pub keychain: &'a dyn Keychain,
    pub now: i64,
    /// The person is at a terminal (see `notes_run::person_at_terminal`).
    pub person: bool,
    /// The Bot API address (Telegram's; a loopback fake in tests).
    pub base: String,
}

fn switch_on(cfg: &Path) -> bool {
    cfg.join(SWITCH).is_file() && crate::features::on_in_dir(cfg, SWITCH)
}

const OFF: &str = "The Telegram bridge is turned off (friday feature telegram-bridge on).";

/// Whether a token looks like one BotFather gives (digits, a colon, a secret).
fn token_shape(t: &str) -> bool {
    t.split_once(':').is_some_and(|(id, secret)| {
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
            && secret.len() >= 8
            && secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    })
}

pub async fn cli(
    env: &CliEnv<'_>,
    args: &[String],
    read_token: &dyn Fn() -> String,
) -> Result<String, String> {
    let sub = args.first().map(String::as_str).unwrap_or("status");
    let usage = "Usage: friday chat telegram connect | pair | status | approvals on|off | unpair | disconnect";
    match (sub, args.len()) {
        ("status", 1) | ("status", 0) => Ok(status(env)),
        ("connect", 1) => connect(env, &read_token()).await,
        ("pair", 1) => pair(env),
        ("unpair", 1) => {
            needs_person(env)?;
            unpair(env)?;
            Ok("Unpaired: no chat is the owner now, so the bot answers no one.".into())
        }
        ("disconnect", 1) => {
            needs_person(env)?;
            unpair(env)?;
            let _ = std::fs::remove_file(live_path(env.state, CHANNEL));
            env.keychain.delete(TOKEN_NAME)?;
            Ok("Disconnected: the bot token is gone from your keyring and no chat is paired. (To make the bot useless to anyone else, delete or revoke it with BotFather.)".into())
        }
        ("approvals", 2) if matches!(args[1].as_str(), "on" | "off") => {
            needs_person(env)?;
            let on = args[1] == "on";
            if on && !switch_on(env.cfg) {
                return Err(OFF.into());
            }
            let mut o = load_owner(env.cfg, CHANNEL);
            o.approvals = on;
            save_owner(env.cfg, CHANNEL, &o)?;
            Ok(if on {
                "Approvals from Telegram are on: /approve <id> runs a held step, only the exact action it showed, only from the paired chat. Turn off any time: friday chat telegram approvals off."
            } else {
                "Approvals from Telegram are off: a held step is approved at the desktop or on your phone."
            }
            .into())
        }
        _ => Err(usage.into()),
    }
}

fn needs_person(env: &CliEnv<'_>) -> Result<(), String> {
    if env.person {
        Ok(())
    } else {
        Err(NEED_PERSON.into())
    }
}

async fn connect(env: &CliEnv<'_>, token: &str) -> Result<String, String> {
    needs_person(env)?;
    if !switch_on(env.cfg) {
        return Err(OFF.into());
    }
    let token = token.trim();
    if !token_shape(token) {
        return Err("That does not look like a bot token (BotFather gives one like 123456:ABC...). Nothing was kept.".into());
    }
    let tg = Telegram::with_base(token, &env.base)?;
    let bot = tg.get_me().await.map_err(|_| {
        "Telegram did not accept that token (or could not be reached). Nothing was kept."
            .to_string()
    })?;
    env.keychain.set(TOKEN_NAME, token)?;
    // A new bot starts unpaired: the old owner is not carried over.
    let o = chat_bridge::Owner {
        bot: bot.clone(),
        approvals: load_owner(env.cfg, CHANNEL).approvals,
        ..Default::default()
    };
    save_owner(env.cfg, CHANNEL, &o)?;
    chat_bridge::cancel_pairing(env.state, CHANNEL);
    Ok(format!(
        "Connected to @{bot}. The token is in your keyring (nowhere else). Next: friday chat telegram pair"
    ))
}

fn pair(env: &CliEnv<'_>) -> Result<String, String> {
    needs_person(env)?;
    if !switch_on(env.cfg) {
        return Err(OFF.into());
    }
    if env.keychain.get(TOKEN_NAME).is_none() {
        return Err("No bot is connected yet: friday chat telegram connect".into());
    }
    let o = load_owner(env.cfg, CHANNEL);
    if o.chat.is_some() {
        return Err(
            "A chat is already paired. Unpair it first: friday chat telegram unpair".into(),
        );
    }
    let code = chat_bridge::start_pairing(env.state, CHANNEL, env.now)?;
    let who = if o.bot.is_empty() {
        "your bot".to_string()
    } else {
        format!("@{}", o.bot)
    };
    Ok(format!(
        "Pairing code: {code}\nIn Telegram, send this to {who}:  /pair {code}\nIt works once and for 10 minutes. The first chat that sends it becomes the only chat FRIDAY answers; anyone else is ignored."
    ))
}

fn unpair(env: &CliEnv<'_>) -> Result<(), String> {
    let mut o = load_owner(env.cfg, CHANNEL);
    o.chat = None;
    o.user = None;
    o.paired = 0;
    save_owner(env.cfg, CHANNEL, &o)?;
    chat_bridge::cancel_pairing(env.state, CHANNEL);
    Ok(())
}

fn status(env: &CliEnv<'_>) -> String {
    let o = load_owner(env.cfg, CHANNEL);
    let mut out = Vec::new();
    out.push(format!(
        "Telegram bridge: {}",
        if switch_on(env.cfg) {
            "on"
        } else {
            "off (friday feature telegram-bridge on)"
        }
    ));
    out.push(
        match (env.keychain.get(TOKEN_NAME).is_some(), o.bot.as_str()) {
            (true, "") => "Bot: token in your keyring".into(),
            (true, b) => format!("Bot: @{b} (token in your keyring)"),
            (false, _) => "Bot: none connected (friday chat telegram connect)".into(),
        },
    );
    out.push(match o.chat {
        Some(c) => {
            let id = c.to_string();
            let tail = &id[id.len().saturating_sub(3)..];
            format!("Owner chat: paired (id ends ...{tail})")
        }
        None => match chat_bridge::pairing_left(env.state, CHANNEL, env.now) {
            Some(s) => format!(
                "Owner chat: not paired; a pairing code is waiting ({} min left)",
                (s + 59) / 60
            ),
            None => "Owner chat: not paired (friday chat telegram pair)".into(),
        },
    });
    out.push(format!(
        "Approvals from Telegram: {}",
        if o.approvals { "on" } else { "off" }
    ));
    // The one line the running bridge keeps about itself.
    let settings = Settings::new(env.cfg.to_path_buf(), env.state.to_path_buf());
    let live = match gate_for(&settings, CHANNEL, false, env.now) {
        Err(stop) if stop != chat_bridge::Stop::NotPaired => stop.why().to_string(),
        _ => std::fs::read_to_string(live_path(env.state, CHANNEL))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v["state"].as_str().map(str::to_string))
            .unwrap_or_else(|| {
                "not running yet (the daemon starts it when a chat is paired)".into()
            }),
    };
    out.push(format!("Now: {live}"));
    out.join("\n")
}

// ---- the real goals and controls ----

/// Runs a goal by asking the daemon through `friday-ctl`, the way a typed ask
/// at the desktop does (`friday-ctl goal --wait --json --typed`, the text on
/// stdin, never on a command line).
pub struct CtlGoals {
    pub ctl: PathBuf,
}

impl CtlGoals {
    pub fn find() -> Self {
        let sibling = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("friday-ctl")))
            .filter(|p| p.is_file());
        CtlGoals {
            ctl: sibling.unwrap_or_else(|| PathBuf::from("friday-ctl")),
        }
    }
}

/// How a `friday-ctl goal --json` result becomes a [`GoalEnd`].
pub fn goal_end(stdout: &str) -> GoalEnd {
    let Some(v) = stdout
        .lines()
        .rev()
        .find_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
    else {
        return GoalEnd::Failed("FRIDAY did not answer (is it running?)".into());
    };
    if let Some(nc) = v.get("needs_confirmation").filter(|n| !n.is_null()) {
        let action = nc["action"].as_str().unwrap_or("").to_string();
        if action.is_empty() {
            return GoalEnd::Failed("a step needs your yes but did not say what it is".into());
        }
        return GoalEnd::Held(HeldStep {
            action,
            approval_id: nc["approval_id"].as_str().map(str::to_string),
            kind: nc["stop"]["kind"].as_str().map(str::to_string),
            details: nc["stop"]["details"]
                .as_array()
                .map(|d| {
                    d.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        });
    }
    if v["outcome"] == "completed" {
        return GoalEnd::Answer(v["result"].as_str().unwrap_or("").to_string());
    }
    GoalEnd::Failed(v["error"].as_str().unwrap_or("no answer").to_string())
}

impl CtlGoals {
    /// `friday-ctl goal` with the text on stdin. With `confirm` the held step with exactly
    /// that action is answered yes; the card's id goes with it (K8: without it the daemon
    /// asks again).
    async fn ask(
        &self,
        request: &str,
        confirm: Option<&str>,
        approval_id: Option<&str>,
    ) -> GoalEnd {
        use tokio::io::AsyncWriteExt;
        let mut cmd = tokio::process::Command::new(&self.ctl);
        cmd.args(["goal", "--wait", "--json", "--typed"]);
        if let Some(c) = confirm {
            cmd.arg("--confirm").arg(c);
            if let Some(id) = approval_id {
                cmd.arg("--confirm-id").arg(id);
            }
        }
        cmd.arg("-")
            .env("FRIDAY_CTL_WAIT_SECS", "300")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            // Dropping the task (cancel, panic) stops the wait.
            .kill_on_drop(true);
        let Ok(mut child) = cmd.spawn() else {
            return GoalEnd::Failed("FRIDAY could not start (is friday-ctl installed?)".into());
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(request.as_bytes()).await;
        }
        match child.wait_with_output().await {
            Ok(out) => goal_end(&String::from_utf8_lossy(&out.stdout)),
            Err(_) => GoalEnd::Failed("FRIDAY stopped before it answered".into()),
        }
    }
}

#[async_trait]
impl Goals for CtlGoals {
    async fn run(&self, request: &str, confirm: Option<&str>) -> GoalEnd {
        self.ask(request, confirm, None).await
    }

    async fn run_approved(
        &self,
        request: &str,
        confirm: &str,
        approval_id: Option<&str>,
    ) -> GoalEnd {
        self.ask(request, Some(confirm), approval_id).await
    }

    async fn cancel(&self) {
        let child = tokio::process::Command::new(&self.ctl)
            .arg("cancel")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn();
        if let Ok(mut c) = child {
            let _ = tokio::time::timeout(Duration::from_secs(10), c.wait()).await;
        }
    }
}

fn find_in_path(name: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    path.map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATH"))
        .and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(name))
                .find(|f| f.is_file())
        })
}

pub struct RealControls {
    pub state_dir: PathBuf,
    pub standing: PathBuf,
    /// Where to look for `friday` and `systemd-run` instead of `PATH` (tests).
    pub path: Option<std::ffi::OsString>,
}

impl Controls for RealControls {
    /// `friday panic on`, outside this daemon's own control group when systemd
    /// is there: panic stops the daemon, and the rest of the command must
    /// outlive it.
    fn panic(&self) -> Result<(), String> {
        let friday = find_in_path("friday", self.path.as_deref())
            .ok_or("the friday command was not found")?;
        let mut cmd = match find_in_path("systemd-run", self.path.as_deref()) {
            Some(sd) => {
                let mut c = std::process::Command::new(sd);
                c.args(["--user", "--collect", "--quiet"]).arg(&friday);
                c
            }
            None => std::process::Command::new(&friday),
        };
        cmd.args(["panic", "on"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|_| "it could not be started".to_string())?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    fn report(&self) -> String {
        let now = chrono::Local::now().timestamp();
        crate::brief::daily(&self.state_dir, now, true)
            .unwrap_or_else(|| "Nothing to report for the last day.".into())
    }

    fn today(&self) -> String {
        if !crate::features::on("brief") {
            return "The brief is turned off (friday feature brief on).".into();
        }
        let now = chrono::Local::now().timestamp();
        let since = crate::brief::since(&self.state_dir, now);
        crate::brief::text(&self.state_dir, &self.standing, since, now)
    }
}

// ---- the supervisor ----

/// The settings the daemon runs with.
pub fn real_settings() -> Settings {
    let state = friday_intelligence::default_state_dir();
    let mut s = Settings::new(crate::features::config_dir(), state);
    s.egress = crate::egress_path();
    s.audit_dir = crate::desktop_tool::audit_dir();
    s
}

/// Starts the bridge with the daemon. It does nothing, and touches no network,
/// until the switch is on and a chat is paired (or a pairing code is waiting).
pub fn start() {
    let s = real_settings();
    let standing = crate::standing::store_path();
    let controls = Arc::new(RealControls {
        state_dir: s.state_dir.clone(),
        standing,
        path: None,
    });
    let token: Arc<dyn Fn() -> Option<String> + Send + Sync> = Arc::new(|| {
        use crate::secrets::Keychain;
        crate::secrets::SecretService.get(TOKEN_NAME)
    });
    tokio::spawn(supervise(
        s,
        token,
        Arc::new(CtlGoals::find()),
        controls,
        crate::chat_telegram::base_from_env(),
    ));
}

/// Looks at the gate every `idle_wait` (a file read, no network) and runs the
/// bridge while it is open. After `/panic` from the chat it parks for good.
pub async fn supervise(
    s: Settings,
    token: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    goals: Arc<dyn Goals>,
    controls: Arc<dyn Controls>,
    base: String,
) {
    loop {
        if let Err(stop) = gate_for(&s, CHANNEL, false, (s.now)()) {
            write_live(&s.state_dir, CHANNEL, stop.why());
            tokio::time::sleep(s.idle_wait).await;
            continue;
        }
        let t = token.clone();
        let tok = tokio::task::spawn_blocking(move || t())
            .await
            .ok()
            .flatten();
        let Some(tok) = tok.filter(|t| token_shape(t)) else {
            write_live(
                &s.state_dir,
                CHANNEL,
                "waiting: no bot token in the keyring (friday chat telegram connect)",
            );
            tokio::time::sleep(s.idle_wait).await;
            continue;
        };
        let Ok(tg) = Telegram::with_base(&tok, &base) else {
            tokio::time::sleep(s.idle_wait).await;
            continue;
        };
        let bridge = Bridge::new(tg, goals.clone(), controls.clone(), s.clone());
        if bridge.run().await == chat_bridge::Stop::Halted {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(s.idle_wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_goal_result_becomes_an_answer_a_hold_or_a_failure() {
        assert_eq!(
            goal_end("noise\n{\"outcome\":\"completed\",\"result\":\"4\",\"error\":null}\n"),
            GoalEnd::Answer("4".into())
        );
        let held = goal_end(
            r#"{"outcome":"failed","result":null,"error":null,"needs_confirmation":{"tool":"terminal","action":"rm x","approval_id":"abc123","stop":{"kind":"delete","details":["Deletes x"]}}}"#,
        );
        assert_eq!(
            held,
            GoalEnd::Held(HeldStep {
                action: "rm x".into(),
                kind: Some("delete".into()),
                details: vec!["Deletes x".into()],
                approval_id: Some("abc123".into()),
            })
        );
        assert_eq!(
            goal_end(r#"{"outcome":"failed","result":null,"error":"no model"}"#),
            GoalEnd::Failed("no model".into())
        );
        assert!(matches!(goal_end(""), GoalEnd::Failed(_)));
        assert!(matches!(
            goal_end(r#"{"outcome":"failed","needs_confirmation":{"action":""}}"#),
            GoalEnd::Failed(_)
        ));
    }

    #[test]
    fn a_token_has_digits_a_colon_and_a_secret() {
        let fake = format!("0:{}", "x".repeat(10));
        assert!(token_shape(&fake));
        assert!(!token_shape("nocolon"));
        assert!(!token_shape("abc:xxxxxxxxxx"));
        assert!(!token_shape("1:short"));
        assert!(!token_shape("1:has space inside"));
    }
}
