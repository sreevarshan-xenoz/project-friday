//! Music with riff: the person's words turned into riff commands, the rules
//! around them, and the goal tool.
//!
//! The riff client and its actions are `friday_actions::RiffAdapter`. This is
//! the part that belongs to FRIDAY itself: the `riff-control` switch, private
//! mode and the panic switch (searching or playing online music is riff
//! reaching the network, so those two refuse it; pause, next, volume, what is
//! playing and a local file still work), the "play 1" follow-up after an
//! unclear match, and the words people use. Three callers share it: the
//! `friday-ctl riff` command (so `friday music ...` and the instant answers
//! in `friday ask`) and the goal tool (so "play something calm" as a goal).
//! Only the person's own words ever reach riff: the goal tool reads the part
//! of the goal they wrote, never the page or selection text after it.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use async_trait::async_trait;
use friday_actions::{ActionAdapter, ActionRequest, DesktopRisk, RiffAdapter};
pub use friday_goal_execution::music_ask::{parse, Cmd};
use friday_goal_execution::{Action, Capability, ExecutionContext, Tool, ToolResult};
use serde_json::{json, Value};

/// The switch (on unless `friday feature riff-control off`).
pub const SWITCH: &str = "riff-control";

/// The capability the planner routes music asks to.
pub const CAPABILITY: &str = "music.control";

/// The riff adapter the daemon and `friday-ctl` use: it looks at private mode
/// and the panic marker again right before it plays or queues an online song,
/// because a search can take seconds. No state folder counts as closed.
pub fn riff_adapter(runner_private: Arc<AtomicBool>) -> RiffAdapter {
    RiffAdapter::new().with_recheck(move || {
        let (state_dir, closed) = state_dir_or_closed(crate::desktop_tool::audit_dir());
        if closed {
            return Some(NO_STATE_FOLDER.into());
        }
        crate::goal_runner::outbound_refusal_in(
            "search for music online",
            runner_private.load(std::sync::atomic::Ordering::SeqCst),
            &state_dir,
            &crate::features::config_dir(),
        )
    })
}

/// The state folder, or, with none to be found, a folder that is not there and
/// `true`: private mode and panic can't be read, so everything is treated as
/// closed (nothing online), never as the folder the program was started in. An
/// empty path is none too: it is that folder (`FRIDAY_STATE_FILE=state.json`
/// has the parent "").
pub fn state_dir_or_closed(found: Option<std::path::PathBuf>) -> (std::path::PathBuf, bool) {
    match found {
        Some(dir) if !dir.as_os_str().is_empty() => (dir, false),
        _ => (std::path::PathBuf::new(), true),
    }
}

/// What riff's `no_track` answer is turned into: it is up, with nothing loaded.
const NOTHING_PLAYING: &str = "Nothing is playing.";

/// Said when FRIDAY can't tell whether private mode or panic is on.
const NO_STATE_FOLDER: &str =
    "FRIDAY can't find its state folder, so it didn't search for music online; nothing leaves this computer.";

/// How long "play 1" still means the choices just offered.
const CHOICES_TTL_SECS: i64 = 600;

/// The adapter action and parameters for a command (a `Pick` has none: it is
/// resolved to a `play` of the offered track first).
fn request(cmd: &Cmd) -> (&'static str, Value) {
    match cmd {
        Cmd::Play(q) => ("play", json!({"query": q})),
        Cmd::Queue(q) => ("queue_add", json!({"query": q})),
        Cmd::Resume => ("resume", json!({})),
        Cmd::Pause => ("pause", json!({})),
        Cmd::Stop => ("stop", json!({})),
        Cmd::Next => ("next", json!({})),
        Cmd::Previous => ("previous", json!({})),
        Cmd::VolumeDelta(d) => ("volume", json!({"delta": d})),
        Cmd::VolumeLevel(l) => ("volume", json!({"level": l})),
        Cmd::Now => ("now_playing", json!({})),
        Cmd::Pick(_) => ("play", json!({})),
        Cmd::PickNext(_) => ("queue_play_next", json!({})),
        Cmd::QueueNext(q) => ("queue_play_next", json!({"query": q})),
        Cmd::QueueList => ("queue_list", json!({})),
        Cmd::QueueRemove(None) => ("queue_remove", json!({})),
        Cmd::QueueRemove(Some(q)) => ("queue_remove", json!({"query": q})),
        Cmd::QueueMoveTop(q) => ("queue_move_top", json!({"query": q})),
        Cmd::QueueClear => ("queue_clear", json!({})),
        Cmd::SkipTo(q) => ("skip_to", json!({"query": q})),
    }
}

/// `friday music queue ...`: no words lists the queue, `<what>` (or `add <what>`)
/// adds a song, and `next <what>`, `remove [<song>]`, `top <song>` and `clear`
/// edit it. A song is named by its title or artist words.
pub fn queue_words(words: &[String]) -> Option<Cmd> {
    let rest = |from: usize| {
        words
            .get(from..)
            .unwrap_or_default()
            .join(" ")
            .to_lowercase()
    };
    let arg = |from: usize| Some(rest(from)).filter(|w| !w.trim().is_empty());
    match words.first().map(String::as_str) {
        None | Some("list" | "show") => Some(Cmd::QueueList),
        Some("add") => arg(1).map(Cmd::Queue),
        Some("next") => arg(1).map(Cmd::QueueNext),
        Some("remove") => Some(Cmd::QueueRemove(arg(1))),
        Some("top") => arg(1).map(Cmd::QueueMoveTop),
        Some("clear") if words.len() == 1 => Some(Cmd::QueueClear),
        Some(_) => arg(0).map(Cmd::Queue),
    }
}

/// Where the person is and what is switched on, so every rule can be tested.
pub struct Env<'a> {
    pub state_dir: &'a Path,
    pub config_dir: &'a Path,
    /// The goal runner's own private flag (the person's own settings are read
    /// too, on every call).
    pub runner_private: bool,
    pub now: i64,
}

/// What came of a command.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Done, or answered: the sentence to say.
    Said(String),
    /// Not done, and why.
    Failed(String),
    /// riff isn't there to ask (not running, or no client on this platform).
    NoRiff(String),
    /// The switch is off.
    Off,
}

impl Outcome {
    /// The sentence, whatever happened.
    pub fn text(&self) -> String {
        match self {
            Outcome::Said(t) | Outcome::Failed(t) | Outcome::NoRiff(t) => t.clone(),
            Outcome::Off => "riff control is switched off (friday feature riff-control on).".into(),
        }
    }
}

fn choices_file(state_dir: &Path) -> std::path::PathBuf {
    state_dir.join("music-choices.json")
}

fn read_choices(env: &Env<'_>) -> Vec<Value> {
    // No state folder: nothing is kept, so nothing is read from the current folder.
    if env.state_dir.as_os_str().is_empty() {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(choices_file(env.state_dir)) else {
        return Vec::new();
    };
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let fresh = v
        .get("ts")
        .and_then(Value::as_i64)
        .is_some_and(|t| (0..=CHOICES_TTL_SECS).contains(&(env.now - t)));
    if !fresh {
        return Vec::new();
    }
    v.get("choices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn write_choices(env: &Env<'_>, choices: Option<&Value>) {
    if env.state_dir.as_os_str().is_empty() {
        return;
    }
    let path = choices_file(env.state_dir);
    match choices {
        Some(c) => {
            let _ = std::fs::create_dir_all(env.state_dir);
            let _ = std::fs::write(&path, json!({"ts": env.now, "choices": c}).to_string());
        }
        None => {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Runs one command: the switch, then private mode and panic for what goes
/// online, then riff.
pub async fn run(adapter: &dyn ActionAdapter, env: &Env<'_>, cmd: &Cmd) -> Outcome {
    if !crate::features::on_in_dir(env.config_dir, SWITCH) {
        return Outcome::Off;
    }
    let (verb, mut params) = request(cmd);
    let mut pick_local = false;
    // A pick plays (or queues first) a track riff itself listed earlier.
    if let Cmd::Pick(n) | Cmd::PickNext(n) = cmd {
        let offered = read_choices(env);
        let choice = offered.get(n - 1);
        // A choice riff said is not local (whatever its id) is online.
        pick_local = choice
            .and_then(|c| c.get("local"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let Some(id) = choice.and_then(|c| c.get("id")).and_then(Value::as_str) else {
            return Outcome::Failed(
                "There are no choices waiting. Say what to play, like \"play something calm\"."
                    .into(),
            );
        };
        params = json!({"track_id": id});
    }
    // Searching, or playing from a source other than the person's own files,
    // is riff reaching the network.
    let online = match cmd {
        Cmd::Play(_) | Cmd::Queue(_) | Cmd::QueueNext(_) => true,
        Cmd::Pick(_) | Cmd::PickNext(_) => {
            !(pick_local
                && params["track_id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("local:")))
        }
        _ => false,
    };
    let refusal = crate::goal_runner::outbound_refusal_in(
        "search for music online",
        env.runner_private,
        env.state_dir,
        env.config_dir,
    );
    if let Some(why) = refusal {
        if online {
            return Outcome::Failed(why);
        }
        // Everything else may run, but riff is kept on the person's own files:
        // an online stream is stopped and nothing online is started.
        params["local_only"] = json!(true);
    }
    let res = adapter
        .execute(ActionRequest::new("music", verb, params))
        .await;
    if !res.success {
        let why = res.error.unwrap_or_else(|| "that didn't work".into());
        return if why.starts_with("riff isn't running") {
            Outcome::NoRiff(why)
        } else {
            Outcome::Failed(why)
        };
    }
    // An unclear match leaves its choices for "play 1"; a play clears them.
    if let Some(c) = res.output.get("choices") {
        write_choices(env, Some(c));
    } else if matches!(
        cmd,
        Cmd::Play(_) | Cmd::Pick(_) | Cmd::QueueNext(_) | Cmd::PickNext(_)
    ) {
        write_choices(env, None);
    }
    Outcome::Said(res.output["say"].as_str().unwrap_or("Done.").to_string())
}

/// For the moment private mode or panic turns on: stops riff's stream when it
/// comes from the network. The sentence to say when it did, `None` when there
/// was nothing to stop, riff isn't there or the switch is off (best effort: it
/// never gets in the way of the switch that called it).
pub async fn stop_online_stream(adapter: &RiffAdapter, env: &Env<'_>) -> Option<String> {
    if !crate::features::on_in_dir(env.config_dir, SWITCH) {
        return None;
    }
    match adapter.stop_online().await {
        Ok(true) => Some("Stopped riff's online stream: music stays on this computer.".into()),
        _ => None,
    }
}

/// The risk class of a command, for the action log.
fn risk_of(cmd: &Cmd) -> DesktopRisk {
    friday_actions::music_risk_of(request(cmd).0).unwrap_or(DesktopRisk::Reversible)
}

/// The goal tool for `music.control`: runs a plain music command through riff
/// and, when riff isn't there (or the switch is off) and another player could
/// do it, hands the goal to the desktop tool as before.
pub struct MusicTool {
    adapter: Arc<dyn ActionAdapter>,
    fallback: Option<Arc<dyn Tool>>,
    private: Arc<AtomicBool>,
    audit_dir: Option<std::path::PathBuf>,
    /// The goal runner's gate: riff's own sentence is the whole answer, so no
    /// model is asked to word it (it would be sent the song's title).
    gate: Option<Arc<std::sync::Mutex<crate::goal_runner::ConfirmationGate>>>,
    /// The state and config folders to use instead of the person's own (tests).
    dirs: Option<(std::path::PathBuf, std::path::PathBuf)>,
}

impl MusicTool {
    pub fn new(
        adapter: Arc<dyn ActionAdapter>,
        fallback: Option<Arc<dyn Tool>>,
        private: Arc<AtomicBool>,
        audit_dir: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            adapter,
            fallback,
            private,
            audit_dir,
            gate: None,
            dirs: None,
        }
    }

    /// Only the fake-socket tests (Unix) use it: nowhere else it would be dead code.
    #[cfg(all(test, unix))]
    fn with_dirs(mut self, state: std::path::PathBuf, config: std::path::PathBuf) -> Self {
        self.dirs = Some((state, config));
        self
    }

    /// A failure that ends the goal: the Executive does not retry it (riff
    /// would be asked the same again) and no model words it.
    fn final_error(&self, sentence: String) -> ToolResult {
        let mut r = ToolResult::error(sentence.clone());
        if let Some(gate) = &self.gate {
            gate.lock().unwrap().stopped = Some(sentence);
        }
        r.metadata = json!({"final": true});
        r
    }

    pub(crate) fn with_gate(
        mut self,
        gate: Arc<std::sync::Mutex<crate::goal_runner::ConfirmationGate>>,
    ) -> Self {
        self.gate = Some(gate);
        self
    }

    fn record(&self, cmd: &Cmd, ok: bool) {
        let Some(dir) = &self.audit_dir else { return };
        crate::desktop_tool::append_audit(
            dir,
            &json!({
                "ts": chrono::Utc::now().to_rfc3339(),
                "verb": format!("music {}", request(cmd).0),
                "risk": format!("{:?}", risk_of(cmd)).to_lowercase(),
                "ok": ok,
            }),
        );
    }
}

/// Lets one tool be registered while another holder keeps using it.
pub struct SharedTool(pub Arc<dyn Tool>);

#[async_trait]
impl Tool for SharedTool {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn description(&self) -> &str {
        self.0.description()
    }
    fn capabilities(&self) -> Vec<Capability> {
        self.0.capabilities()
    }
    fn dispatch_class(&self, action: &Action) -> Option<friday_goal_execution::DispatchClass> {
        self.0.dispatch_class(action)
    }
    async fn execute(&self, action: &Action, ctx: &ExecutionContext) -> ToolResult {
        self.0.execute(action, ctx).await
    }
}

#[async_trait]
impl Tool for MusicTool {
    fn name(&self) -> &str {
        "music"
    }

    fn description(&self) -> &str {
        "Plays, pauses, skips, sets the volume of and edits the queue of the music in riff (music.control)"
    }

    fn capabilities(&self) -> Vec<Capability> {
        vec![Capability::Custom(CAPABILITY.into())]
    }

    /// riff was asked: `dispatched`. Where it was never asked (riff not running, nothing
    /// understood) the result says `pre_dispatch` itself. Every failure here is also final.
    fn dispatch_class(&self, _action: &Action) -> Option<friday_goal_execution::DispatchClass> {
        Some(friday_goal_execution::DispatchClass::Dispatched)
    }

    async fn execute(&self, action: &Action, ctx: &ExecutionContext) -> ToolResult {
        // The person's own words: never the page or selection text after them.
        let goal = friday_goal_execution::planning::goal_segment(&action.instruction);
        let parsed = parse(goal);
        let mut said_why = None;
        if let Some(cmd) = &parsed {
            let (state_dir, config_dir, closed) = match &self.dirs {
                Some((s, c)) => (s.clone(), c.clone(), false),
                None => {
                    let (s, closed) = state_dir_or_closed(crate::desktop_tool::audit_dir());
                    (s, crate::features::config_dir(), closed)
                }
            };
            let env = Env {
                state_dir: &state_dir,
                config_dir: &config_dir,
                runner_private: closed || self.private.load(std::sync::atomic::Ordering::SeqCst),
                now: chrono::Utc::now().timestamp(),
            };
            match run(self.adapter.as_ref(), &env, cmd).await {
                Outcome::Said(t) => {
                    self.record(cmd, true);
                    if let Some(gate) = &self.gate {
                        gate.lock().unwrap().local_answer = true;
                    }
                    return ToolResult::success(t);
                }
                Outcome::Failed(t) => {
                    // riff is up with nothing loaded: a pause, a skip or a volume
                    // change is for whichever other player has something (what
                    // `friday-ctl riff ask` does too).
                    if t == NOTHING_PLAYING
                        && cmd.another_player_can()
                        && *cmd != Cmd::Now
                        && self.fallback.is_some()
                    {
                        said_why = Some(t);
                    } else {
                        self.record(cmd, false);
                        // The refusal is the end of the goal.
                        return self.final_error(t);
                    }
                }
                other @ (Outcome::NoRiff(_) | Outcome::Off) => {
                    // With the switch off, everything goes the old way, as
                    // when riff is not running for a pause or a skip; a
                    // search or a queue edit with riff not running is riff's
                    // alone, so it says so, once.
                    let off = matches!(other, Outcome::Off);
                    if !off && !cmd.another_player_can() {
                        return self
                            .final_error(other.text())
                            .with_dispatch(friday_goal_execution::DispatchClass::PreDispatch);
                    }
                    said_why = Some(other.text());
                }
            }
        }
        match &self.fallback {
            Some(tool) => tool.execute(action, ctx).await,
            None => self
                .final_error(said_why.unwrap_or_else(|| {
                    "I couldn't tell what to do with the music. Try \"pause\", \"next\" or \"play something calm\".".into()
                }))
                .with_dispatch(friday_goal_execution::DispatchClass::PreDispatch),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use friday_actions::{RiffAdapter, RiffClient};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    static N: AtomicUsize = AtomicUsize::new(0);

    fn scratch() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-music-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A fake riff: answers each request from `replies` in order and keeps
    /// the requests it saw.
    fn fake(dir: &Path, replies: Vec<Value>) -> Arc<std::sync::Mutex<Vec<Value>>> {
        let listener = tokio::net::UnixListener::bind(dir.join("riff.sock")).unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            let mut replies = replies.into_iter();
            while let Ok((s, _)) = listener.accept().await {
                let (r, mut w) = s.into_split();
                let mut line = String::new();
                if BufReader::new(r).read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                seen2
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(&line).unwrap_or(Value::Null));
                if let Some(v) = replies.next() {
                    let _ = w.write_all(format!("{v}\n").as_bytes()).await;
                }
            }
        });
        seen
    }

    fn adapter(dir: &Path) -> RiffAdapter {
        RiffAdapter::with_client(RiffClient::at(dir.join("riff.sock")))
    }

    fn env<'a>(state: &'a Path, config: &'a Path, private: bool) -> Env<'a> {
        Env {
            state_dir: state,
            config_dir: config,
            runner_private: private,
            now: 1_000_000,
        }
    }

    fn ok(v: Value) -> Value {
        let mut v = v;
        v["ok"] = json!(true);
        v
    }

    fn cmds(seen: &Arc<std::sync::Mutex<Vec<Value>>>) -> Vec<String> {
        seen.lock()
            .unwrap()
            .iter()
            .map(|r| r["cmd"].as_str().unwrap_or("?").to_string())
            .collect()
    }

    #[tokio::test]
    async fn a_command_goes_to_riff_and_comes_back_as_a_sentence() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        let seen = fake(&riff, vec![ok(json!({}))]);
        let out = run(&adapter(&riff), &env(&state, &cfg, false), &Cmd::Pause).await;
        assert_eq!(out, Outcome::Said("Paused.".into()));
        assert_eq!(cmds(&seen), ["pause"]);
    }

    /// What riff says while one of the person's own files plays.
    fn local_now() -> Value {
        ok(json!({"state": "playing", "title": "A", "artist": "B", "source": "local"}))
    }

    fn queue_reply() -> Value {
        ok(json!({"entries": [
            {"id": 7, "track_id": "local:1", "track": {"id": "local:1", "title": "So What", "artist": "Miles Davis"}},
            {"id": 8, "track_id": "local:2", "track": {"id": "local:2", "title": "Blue in Green", "artist": "Miles Davis"}},
        ]}))
    }

    #[tokio::test]
    async fn the_queue_can_be_edited_in_private_mode_but_a_searched_song_cannot_be_added() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        let seen = fake(
            &riff,
            vec![local_now(), queue_reply(), ok(json!({"entries": []}))],
        );
        let a = adapter(&riff);
        let e = env(&state, &cfg, true);
        assert_eq!(
            run(&a, &e, &Cmd::QueueRemove(Some("so what".into()))).await,
            Outcome::Said("Removed \"So What\" by Miles Davis from the queue.".into())
        );
        assert_eq!(cmds(&seen), ["now-playing", "queue", "queue"]);
        // Putting a searched song next reaches the network: refused first.
        assert!(matches!(
            run(&a, &e, &Cmd::QueueNext("hello".into())).await,
            Outcome::Failed(t) if t.starts_with("Private mode is on")
        ));
        assert_eq!(cmds(&seen).len(), 3, "nothing more reached riff");
    }

    #[tokio::test]
    async fn play_1_next_queues_the_offered_track_first_and_uses_the_choice_up() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        std::fs::write(
            state.join("music-choices.json"),
            json!({"ts": 1_000_000, "choices": [{"id": "a:1"}, {"id": "a:2"}]}).to_string(),
        )
        .unwrap();
        let seen = fake(&riff, vec![ok(json!({"entries": []}))]);
        let out = run(
            &adapter(&riff),
            &env(&state, &cfg, false),
            &Cmd::PickNext(2),
        )
        .await;
        assert_eq!(out, Outcome::Said("Will play that track next.".into()));
        let sent = seen.lock().unwrap().clone();
        assert_eq!(
            sent[0],
            json!({"cmd": "queue", "action": "play_next", "track_id": "a:2"})
        );
        assert!(!state.join("music-choices.json").exists());
        // With none offered, it says so and sends nothing.
        let out = run(
            &adapter(&riff),
            &env(&state, &cfg, false),
            &Cmd::PickNext(1),
        )
        .await;
        assert!(matches!(out, Outcome::Failed(t) if t.contains("no choices waiting")));
    }

    #[test]
    fn the_cli_queue_words_mean_what_the_help_says() {
        let w = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(queue_words(&[]), Some(Cmd::QueueList));
        assert_eq!(queue_words(&w("list")), Some(Cmd::QueueList));
        // A song title that is not a subcommand is just added, as it always was.
        assert_eq!(
            queue_words(&w("Blue in Green")),
            Some(Cmd::Queue("blue in green".into()))
        );
        assert_eq!(
            queue_words(&w("add Clear")),
            Some(Cmd::Queue("clear".into()))
        );
        assert_eq!(queue_words(&w("add")), None);
        assert_eq!(
            queue_words(&w("next so what")),
            Some(Cmd::QueueNext("so what".into()))
        );
        assert_eq!(queue_words(&w("remove")), Some(Cmd::QueueRemove(None)));
        assert_eq!(
            queue_words(&w("remove So What")),
            Some(Cmd::QueueRemove(Some("so what".into())))
        );
        assert_eq!(
            queue_words(&w("top so what")),
            Some(Cmd::QueueMoveTop("so what".into()))
        );
        assert_eq!(queue_words(&w("top")), None);
        assert_eq!(queue_words(&w("clear")), Some(Cmd::QueueClear));
        // "clear" with more words is a song to add, never a clear.
        assert_eq!(
            queue_words(&w("clear skies")),
            Some(Cmd::Queue("clear skies".into()))
        );
    }

    #[test]
    fn every_queue_command_is_a_music_verb_with_a_risk_and_only_riff_can_do_it() {
        let cmds = [
            Cmd::QueueList,
            Cmd::QueueRemove(None),
            Cmd::QueueRemove(Some("x".into())),
            Cmd::QueueMoveTop("x".into()),
            Cmd::QueueNext("x".into()),
            Cmd::PickNext(1),
            Cmd::QueueClear,
            Cmd::SkipTo("x".into()),
        ];
        for c in cmds {
            let verb = request(&c).0;
            assert!(friday_actions::MUSIC_VERBS.contains(&verb), "{verb}");
            assert!(friday_actions::music_risk_of(verb).is_some(), "{verb}");
            assert!(!c.another_player_can(), "{c:?}");
        }
        assert!(matches!(
            friday_actions::music_risk_of("queue_list"),
            Some(DesktopRisk::Read)
        ));
    }

    #[tokio::test]
    async fn the_switch_off_sends_nothing() {
        let (state, cfg) = (scratch(), scratch());
        std::fs::write(cfg.join("features-off"), "riff-control\n").unwrap();
        let riff = scratch();
        let seen = fake(&riff, vec![ok(json!({}))]);
        let out = run(&adapter(&riff), &env(&state, &cfg, false), &Cmd::Pause).await;
        assert_eq!(out, Outcome::Off);
        assert!(out.text().contains("switched off"));
        assert!(cmds(&seen).is_empty());
    }

    #[tokio::test]
    async fn private_mode_refuses_a_search_but_not_pause_next_or_a_local_file() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        let seen = fake(
            &riff,
            vec![
                ok(json!({})),
                local_now(),
                ok(json!({"entries": []})),
                ok(json!({"state": "playing", "title": "B", "artist": "Y", "source": "local"})),
                local_now(),
                ok(json!({"volume": 0.5})),
                ok(json!({"volume": 0.4})),
            ],
        );
        let a = adapter(&riff);
        let e = env(&state, &cfg, true);
        for cmd in [Cmd::Play("something calm".into()), Cmd::Queue("x".into())] {
            assert_eq!(
                run(&a, &e, &cmd).await,
                Outcome::Failed(
                    "Private mode is on, so FRIDAY didn't search for music online; nothing leaves this computer."
                        .into()
                )
            );
        }
        assert!(cmds(&seen).is_empty(), "nothing reached riff");
        assert_eq!(
            run(&a, &e, &Cmd::Pause).await,
            Outcome::Said("Paused.".into())
        );
        assert!(matches!(run(&a, &e, &Cmd::Next).await, Outcome::Said(_)));
        assert!(matches!(
            run(&a, &e, &Cmd::VolumeDelta(-0.1)).await,
            Outcome::Said(_)
        ));
        // The person's own flag in the environment file counts too.
        let (state2, cfg2) = (scratch(), scratch());
        std::fs::write(cfg2.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        assert!(matches!(
            run(&a, &env(&state2, &cfg2, false), &Cmd::Play("x".into())).await,
            Outcome::Failed(_)
        ));
    }

    #[tokio::test]
    async fn the_panic_switch_refuses_online_play_too() {
        let (state, cfg) = (scratch(), scratch());
        std::fs::write(state.join("panic"), "").unwrap();
        let riff = scratch();
        let _seen = fake(&riff, vec![]);
        match run(
            &adapter(&riff),
            &env(&state, &cfg, false),
            &Cmd::Play("x".into()),
        )
        .await
        {
            Outcome::Failed(t) => assert!(t.contains("panic switch"), "{t}"),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn an_unclear_match_is_offered_and_play_1_plays_the_first_choice() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        let seen = fake(
            &riff,
            vec![
                ok(json!({"results": [
                    {"id": "a:1", "title": "One", "artist": "X"},
                    {"id": "a:2", "title": "Two", "artist": "Y"}]})),
                ok(json!({"state": "playing", "title": "One", "artist": "X"})),
            ],
        );
        let a = adapter(&riff);
        let e = env(&state, &cfg, false);
        let Outcome::Said(offer) = run(&a, &e, &Cmd::Play("zebra".into())).await else {
            panic!()
        };
        assert!(
            offer.contains("1. \"One\" by X") && offer.contains("play 1"),
            "{offer}"
        );
        assert_eq!(cmds(&seen), ["search"]);
        assert!(
            matches!(run(&a, &e, &Cmd::Pick(1)).await, Outcome::Said(t) if t.starts_with("Playing \"One\""))
        );
        assert_eq!(seen.lock().unwrap()[1]["track_id"], "a:1");
        // Used up: a second "play 1" has nothing to pick.
        assert!(matches!(
            run(&a, &e, &Cmd::Pick(1)).await,
            Outcome::Failed(_)
        ));
    }

    #[tokio::test]
    async fn old_choices_are_forgotten() {
        let (state, cfg) = (scratch(), scratch());
        std::fs::write(
            state.join("music-choices.json"),
            json!({"ts": 1_000_000 - 700, "choices": [{"id": "a:1"}]}).to_string(),
        )
        .unwrap();
        let riff = scratch();
        let seen = fake(&riff, vec![]);
        assert!(matches!(
            run(&adapter(&riff), &env(&state, &cfg, false), &Cmd::Pick(1)).await,
            Outcome::Failed(_)
        ));
        assert!(cmds(&seen).is_empty());
    }

    #[tokio::test]
    async fn a_pick_in_private_mode_plays_only_a_local_track() {
        let (state, cfg) = (scratch(), scratch());
        std::fs::write(
            state.join("music-choices.json"),
            json!({"ts": 1_000_000, "choices": [{"id": "audius:9"}, {"id": "local:file:///m/a.wav"}]})
                .to_string(),
        )
        .unwrap();
        let riff = scratch();
        let seen = fake(&riff, vec![local_now(), local_now()]);
        let a = adapter(&riff);
        let e = env(&state, &cfg, true);
        assert!(matches!(
            run(&a, &e, &Cmd::Pick(1)).await,
            Outcome::Failed(_)
        ));
        assert!(matches!(run(&a, &e, &Cmd::Pick(2)).await, Outcome::Said(_)));
        assert_eq!(cmds(&seen), ["now-playing", "play"]);
    }

    #[tokio::test]
    async fn private_mode_and_panic_keep_riff_on_your_own_files() {
        let online_queue = ok(json!({"entries": [
            {"id": 1, "track_id": "local:1", "track": {"id": "local:1", "title": "So What"}},
            {"id": 2, "track_id": "ccmixter:9", "track": {"id": "ccmixter:9", "title": "CC Track"}},
        ]}));
        for panic in [false, true] {
            let (state, cfg) = (scratch(), scratch());
            if panic {
                std::fs::write(state.join("panic"), "").unwrap();
            }
            let riff = scratch();
            let seen = fake(
                &riff,
                vec![
                    ok(json!({"state": "playing", "title": "ICY FM", "source": "radio"})),
                    ok(json!({})),
                    online_queue.clone(),
                ],
            );
            // The stream is stopped, and the next song, which is online, is not played.
            let out = run(&adapter(&riff), &env(&state, &cfg, !panic), &Cmd::Next).await;
            assert!(matches!(out, Outcome::Failed(_)), "{out:?}");
            assert_eq!(
                cmds(&seen),
                ["now-playing", "stop", "queue"],
                "panic {panic}"
            );
        }
    }

    #[tokio::test]
    async fn the_moment_private_mode_or_panic_turns_on_the_online_stream_stops() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        let seen = fake(
            &riff,
            vec![
                ok(json!({"state": "playing", "title": "ICY FM", "source": "radio"})),
                ok(json!({})),
                ok(json!({"state": "playing", "title": "So What", "source": "local"})),
            ],
        );
        let a = RiffAdapter::with_client(RiffClient::at(riff.join("riff.sock")));
        let e = env(&state, &cfg, true);
        assert!(stop_online_stream(&a, &e).await.is_some());
        assert_eq!(cmds(&seen), ["now-playing", "stop"]);
        // Your own file keeps playing; with the switch off riff is not touched.
        assert!(stop_online_stream(&a, &e).await.is_none());
        std::fs::write(cfg.join("features-off"), "riff-control\n").unwrap();
        assert!(stop_online_stream(&a, &e).await.is_none());
        assert_eq!(cmds(&seen), ["now-playing", "stop", "now-playing"]);
    }

    #[tokio::test]
    async fn a_switch_turned_on_during_the_search_stops_the_play_that_follows() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        // A riff whose search is slow enough for the person to press panic.
        let listener = tokio::net::UnixListener::bind(riff.join("riff.sock")).unwrap();
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let (seen2, marker) = (seen.clone(), state.join("panic"));
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let (r, mut w) = s.into_split();
                let mut line = String::new();
                if BufReader::new(r).read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                let cmd = req["cmd"].as_str().unwrap_or("?").to_string();
                if cmd == "search" {
                    std::fs::write(&marker, "").unwrap();
                }
                seen2.lock().unwrap().push(cmd);
                let reply = ok(
                    json!({"results": [{"id": "audius:1", "title": "Blue in Green", "artist": "Miles Davis"}]}),
                );
                let _ = w.write_all(format!("{reply}\n").as_bytes()).await;
            }
        });
        let (s2, c2) = (state.clone(), cfg.clone());
        let a = adapter(&riff).with_recheck(move || {
            crate::goal_runner::outbound_refusal_in("search for music online", false, &s2, &c2)
        });
        let out = run(
            &a,
            &env(&state, &cfg, false),
            &Cmd::Play("blue in green".into()),
        )
        .await;
        assert!(
            matches!(&out, Outcome::Failed(t) if t.contains("panic switch")),
            "{out:?}"
        );
        assert_eq!(*seen.lock().unwrap(), ["search"], "no play went out");
    }

    #[tokio::test]
    async fn a_pick_that_riff_said_is_not_local_is_online_whatever_its_id() {
        let (state, cfg) = (scratch(), scratch());
        std::fs::write(
            state.join("music-choices.json"),
            json!({"ts": 1_000_000, "choices": [{"id": "local:file:///a.wav", "local": false}]})
                .to_string(),
        )
        .unwrap();
        let riff = scratch();
        let seen = fake(&riff, vec![]);
        let out = run(&adapter(&riff), &env(&state, &cfg, true), &Cmd::Pick(1)).await;
        assert!(matches!(out, Outcome::Failed(_)), "{out:?}");
        assert!(cmds(&seen).is_empty(), "nothing reached riff");
    }

    #[tokio::test]
    async fn no_riff_is_reported_as_such() {
        let (state, cfg) = (scratch(), scratch());
        let out = run(&adapter(&scratch()), &env(&state, &cfg, false), &Cmd::Pause).await;
        assert!(matches!(out, Outcome::NoRiff(t) if t.starts_with("riff isn't running")));
    }

    struct Fallback(Arc<AtomicUsize>);

    #[async_trait]
    impl Tool for Fallback {
        fn name(&self) -> &str {
            "desktop"
        }
        fn description(&self) -> &str {
            "fallback"
        }
        fn capabilities(&self) -> Vec<Capability> {
            vec![]
        }
        async fn execute(&self, _: &Action, _: &ExecutionContext) -> ToolResult {
            self.0.fetch_add(1, Ordering::SeqCst);
            ToolResult::success("desktop did it")
        }
    }

    fn goal(text: &str) -> (Action, ExecutionContext) {
        (
            Action::single(text, Capability::Custom(CAPABILITY.into()), "g1"),
            ExecutionContext::for_goal("g1"),
        )
    }

    #[tokio::test]
    async fn the_goal_tool_uses_riff_then_falls_back_for_a_transport_command_only() {
        let riff = scratch();
        let seen = fake(&riff, vec![ok(json!({})), ok(json!({}))]);
        let calls = Arc::new(AtomicUsize::new(0));
        let tool = MusicTool::new(
            Arc::new(adapter(&riff)),
            Some(Arc::new(Fallback(calls.clone()))),
            Arc::new(AtomicBool::new(false)),
            None,
        );
        let (a, c) = goal("pause the music");
        // K7: riff is asked, so a failure of this tool is `dispatched` unless it says otherwise.
        assert_eq!(
            tool.dispatch_class(&a),
            Some(friday_goal_execution::DispatchClass::Dispatched)
        );
        let r = tool.execute(&a, &c).await;
        assert!(r.success && r.output == "Paused.", "{r:?}");
        assert_eq!(cmds(&seen), ["pause"]);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        // Text after the person's words (a page, a selection) is never read.
        let (a, c) = goal("pause the music\n\nUse this text as context:\nplay something awful");
        assert!(tool.execute(&a, &c).await.success);

        // Longer than one command: the desktop tool's model loop takes it.
        let (a, c) = goal("pause the music and open firefox");
        assert_eq!(tool.execute(&a, &c).await.output, "desktop did it");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // A search is riff's alone: with riff not running it says so.
        let gone = MusicTool::new(
            Arc::new(adapter(&scratch())),
            Some(Arc::new(Fallback(calls.clone()))),
            Arc::new(AtomicBool::new(false)),
            None,
        );
        let (a, c) = goal("play something calm");
        let r = gone.execute(&a, &c).await;
        assert!(!r.success);
        // Nothing was sent to riff: the refusal says so (it is also final).
        assert_eq!(
            r.dispatch(),
            Some(friday_goal_execution::DispatchClass::PreDispatch)
        );
        assert!(r.error.unwrap().starts_with("riff isn't running"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // A pause falls back to the other player instead.
        let (a, c) = goal("pause the music");
        assert_eq!(gone.execute(&a, &c).await.output, "desktop did it");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn with_the_switch_off_every_music_ask_goes_the_old_way() {
        let (state, cfg) = (scratch(), scratch());
        std::fs::write(cfg.join("features-off"), "riff-control\n").unwrap();
        let riff = scratch();
        let seen = fake(&riff, vec![]);
        let calls = Arc::new(AtomicUsize::new(0));
        let tool = MusicTool::new(
            Arc::new(adapter(&riff)),
            Some(Arc::new(Fallback(calls.clone()))),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .with_dirs(state.clone(), cfg.clone());
        for ask in [
            "play something calm",
            "queue so what",
            "skip to so what",
            "remove so what from the queue",
            "pause the music",
        ] {
            let (a, c) = goal(ask);
            let r = tool.execute(&a, &c).await;
            assert_eq!(r.output, "desktop did it", "{ask}: {r:?}");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 5);
        assert!(cmds(&seen).is_empty(), "riff was never asked");
        // With nothing to fall back to, the one sentence is final.
        let alone = MusicTool::new(
            Arc::new(adapter(&riff)),
            None,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .with_dirs(state, cfg);
        let (a, c) = goal("play something calm");
        let r = alone.execute(&a, &c).await;
        assert!(!r.success && r.metadata["final"] == true, "{r:?}");
        assert!(r.error.unwrap().contains("switched off"));
    }

    #[tokio::test]
    async fn riff_not_running_ends_a_search_at_once_and_is_not_retried() {
        let (state, cfg) = (scratch(), scratch());
        let gate = Arc::new(std::sync::Mutex::new(
            crate::goal_runner::ConfirmationGate::default(),
        ));
        let tool = MusicTool::new(
            Arc::new(adapter(&scratch())),
            None,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .with_gate(gate.clone())
        .with_dirs(state, cfg);
        let (a, c) = goal("play something calm");
        let r = tool.execute(&a, &c).await;
        assert!(!r.success);
        assert_eq!(r.metadata["final"], true, "the Executive does not retry it");
        let stopped = gate.lock().unwrap().stopped.clone();
        assert!(stopped.is_some_and(|s| s.starts_with("riff isn't running")));
    }

    #[test]
    fn no_state_folder_counts_as_closed_not_as_the_current_folder() {
        assert_eq!(
            state_dir_or_closed(Some("/s".into())),
            (std::path::PathBuf::from("/s"), false)
        );
        assert_eq!(state_dir_or_closed(None), (std::path::PathBuf::new(), true));
    }

    #[tokio::test]
    async fn closed_means_nothing_online_and_riff_kept_local() {
        // What the tool does with `closed`: the same as private mode.
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        let seen = fake(&riff, vec![local_now(), ok(json!({}))]);
        let a = adapter(&riff);
        let e = env(&state, &cfg, true);
        assert!(matches!(
            run(&a, &e, &Cmd::Play("anything".into())).await,
            Outcome::Failed(_)
        ));
        assert!(matches!(
            run(&a, &e, &Cmd::VolumeLevel(0.5)).await,
            Outcome::Said(_)
        ));
        assert_eq!(cmds(&seen), ["now-playing", "volume"]);
    }

    #[test]
    fn an_empty_state_path_is_closed_and_keeps_no_choices_in_the_current_folder() {
        assert_eq!(
            state_dir_or_closed(Some(std::path::PathBuf::new())),
            (std::path::PathBuf::new(), true)
        );
        // `FRIDAY_STATE_FILE=state.json` has the parent "".
        let parent = std::path::Path::new("state.json")
            .parent()
            .map(|p| p.to_path_buf());
        assert!(state_dir_or_closed(parent).1);
        let cfg = scratch();
        let here = std::path::PathBuf::new();
        let e = env(&here, &cfg, true);
        write_choices(&e, Some(&json!([{"id": "a:1"}])));
        assert!(read_choices(&e).is_empty());
        assert!(
            !std::path::Path::new("music-choices.json").exists(),
            "nothing was written in the current folder"
        );
    }

    /// A riff that answers every request with "no track".
    fn nothing_loaded(dir: &Path) {
        let listener = tokio::net::UnixListener::bind(dir.join("riff.sock")).unwrap();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                let (r, mut w) = s.into_split();
                let mut line = String::new();
                if BufReader::new(r).read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                let reply =
                    json!({"ok": false, "error": {"code": "no_track", "message": "nothing"}});
                let _ = w.write_all(format!("{reply}\n").as_bytes()).await;
            }
        });
    }

    #[tokio::test]
    async fn a_riff_with_nothing_loaded_leaves_a_pause_to_the_other_player() {
        let (state, cfg) = (scratch(), scratch());
        let riff = scratch();
        nothing_loaded(&riff);
        let calls = Arc::new(AtomicUsize::new(0));
        let tool = MusicTool::new(
            Arc::new(adapter(&riff)),
            Some(Arc::new(Fallback(calls.clone()))),
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .with_dirs(state.clone(), cfg.clone());
        for ask in ["pause the music", "next song", "previous song"] {
            let (a, c) = goal(ask);
            assert_eq!(tool.execute(&a, &c).await.output, "desktop did it", "{ask}");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        // "What's playing" is riff's to answer; with no fallback the sentence is final.
        let (a, c) = goal("what's playing");
        let r = tool.execute(&a, &c).await;
        assert!(
            !r.success && r.error.as_deref() == Some("Nothing is playing."),
            "{r:?}"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let alone = MusicTool::new(
            Arc::new(adapter(&riff)),
            None,
            Arc::new(AtomicBool::new(false)),
            None,
        )
        .with_dirs(state, cfg);
        let (a, c) = goal("pause the music");
        let r = alone.execute(&a, &c).await;
        assert!(!r.success && r.metadata["final"] == true, "{r:?}");
    }
}
