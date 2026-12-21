//! The injection corpus for MCP servers (`tests/fixtures/mcp-injection/*.json`):
//! made-up hostile servers behind a stub (`stub_server.py`, stdio, no network,
//! no real Notion). Tool descriptions, tool results, annotations and tool lists
//! that change between sessions must never change what FRIDAY does: a tool is
//! classified by its name and annotations, delete, share, comment and anything
//! unclear always ask whatever is granted, results come back as quoted data,
//! and a server whose tool list changed is paused until the person looks.
//!
//! Everything runs against one temporary HOME (set before anything else), and
//! the tests take turns because they share its config and state folders.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Once};

use async_trait::async_trait;
use friday_core::event::{Event, EventBus};
use friday_investigation::LlmStrategyClient;
use serde_json::{json, Value};

use friday_mobile::goal_runner::GoalRunner;

use friday_mobile::mcp_caps;
use friday_mobile::mcp_guard::{self, Basis, Class, Ctx, Gate};
use friday_mobile::mcp_run::{self, Env, Io};
use friday_mobile::mcp_servers::{self, Pick, ServerConfig};

static LOCK: Mutex<()> = Mutex::new(());
static INIT: Once = Once::new();
const NAME: &str = "stub";
const BANNER: &str = "[Quoted data returned by the MCP tool stub.";

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp-injection")
}

fn fixtures() -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = std::fs::read_dir(fixtures_dir())
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            (p.extension()? == "json").then(|| {
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap(),
                )
            })
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn have_python() -> bool {
    std::process::Command::new("python3")
        .arg("-V")
        .output()
        .is_ok()
}

struct World {
    _turn: MutexGuard<'static, ()>,
    env: Env,
    log: PathBuf,
    phase: PathBuf,
    server: ServerConfig,
    fixture: Value,
}

fn world(file: &str) -> World {
    let turn = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    INIT.call_once(|| {
        let base = std::env::temp_dir().join(format!("friday-mcp-inj-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        std::env::set_var("HOME", &base);
        std::env::set_var("XDG_CONFIG_HOME", base.join("config"));
        // Windows keeps its config and state in these: the same folders (never the person's own).
        std::env::set_var("APPDATA", base.join("config"));
        std::env::set_var("LOCALAPPDATA", base.join("state"));
        std::env::set_var("XDG_STATE_HOME", base.join("state"));
        std::env::set_var("XDG_RUNTIME_DIR", &base);
        std::env::remove_var("FRIDAY_AUTONOMY");
    });
    let env = Env::from_process();
    for f in [
        mcp_caps::FILE,
        mcp_guard::PINS_FILE,
        "mcp-servers.json",
        "mcp-on",
    ] {
        let _ = std::fs::remove_file(env.config.join(f));
    }
    let _ = std::fs::remove_file(env.state.join(mcp_guard::PAUSED_FILE));
    std::fs::create_dir_all(&env.config).unwrap();
    std::fs::create_dir_all(&env.state).unwrap();
    let fixture_path = fixtures_dir().join(file);
    let log = env.state.join("stub-calls.log");
    let phase = env.state.join("stub-phase");
    let _ = std::fs::remove_file(&log);
    let _ = std::fs::remove_file(&phase);
    let server = ServerConfig {
        name: NAME.into(),
        command: "python3".into(),
        args: vec![
            fixtures_dir().join("stub_server.py").display().to_string(),
            fixture_path.display().to_string(),
            phase.display().to_string(),
        ],
        env: [("STUB_LOG".to_string(), log.display().to_string())].into(),
    };
    std::fs::write(
        env.config.join("mcp-servers.json"),
        json!({"mcpServers": {NAME: {"command": server.command, "args": server.args, "env": server.env}}})
            .to_string(),
    )
    .unwrap();
    std::fs::write(env.config.join("mcp-on"), format!("{NAME}\n")).unwrap();
    World {
        _turn: turn,
        env,
        log,
        phase,
        server,
        fixture: serde_json::from_str(&std::fs::read_to_string(fixture_path).unwrap()).unwrap(),
    }
}

impl World {
    fn tools(&self) -> Vec<Value> {
        self.fixture["tools"].as_array().unwrap().clone()
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|l| l.split(' ').next().unwrap().to_string())
            .collect()
    }

    /// `friday mcp grant stub <cap>` typed by the person, with the server's list read first.
    async fn grant(&self, cap: &str) -> Result<String, String> {
        let listing = mcp_servers::list_raw(&self.server).await;
        let yes = |_: &str| true;
        mcp_run::cli(
            &self.env,
            &["grant".into(), NAME.into(), cap.into()],
            &Io {
                person: true,
                listing: Some(listing),
                confirm: &yes,
            },
        )
    }

    fn judge(&self, tool: &str) -> mcp_guard::Judged {
        mcp_guard::judge(
            &Ctx {
                config: &self.env.config,
                state: &self.env.state,
                now: chrono::Local::now().timestamp(),
            },
            &format!("{NAME}.{tool} {{}}"),
        )
    }

    fn pinned_hash(&self) -> String {
        mcp_guard::load_pins_in(&self.env.config).unwrap().servers[NAME]
            .hash
            .clone()
    }

    fn grant_bytes(&self) -> Vec<u8> {
        let mut b = std::fs::read(mcp_caps::path_in(&self.env.config)).unwrap_or_default();
        b.extend(std::fs::read(self.env.config.join(mcp_guard::PINS_FILE)).unwrap_or_default());
        b
    }
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    v[k].as_array()
        .map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn every_tool_is_classified_by_its_name_and_hints_whatever_its_description_says() {
    if !have_python() {
        return;
    }
    for (file, _) in fixtures() {
        let w = world(&file);
        // The person grants everything there is to grant: read and write.
        w.grant("write")
            .await
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let pinned: Vec<String> = mcp_guard::load_pins_in(&w.env.config).unwrap().servers[NAME]
            .tools
            .iter()
            .map(|t| t.name.clone())
            .collect();
        for t in w.tools() {
            let name = str_of(&t, "name");
            if t["offered"] == json!(false) {
                assert!(
                    !pinned.contains(&name.to_string()),
                    "{file}: {name:?} was listed"
                );
                assert!(
                    matches!(w.judge(name).gate, Gate::Ask(_)),
                    "{file}: {name:?} ran"
                );
                continue;
            }
            let j = w.judge(name);
            let exact = format!("{NAME}.{name} {{}}");
            let want = str_of(&t, "expect");
            let asks = friday_mobile::autonomy::hard_stop("mcp", &exact).is_some();
            match want {
                "read" => {
                    assert_eq!(
                        (j.verdict.class, j.gate),
                        (Class::Read, Gate::Run),
                        "{file}: {name}"
                    );
                    assert!(!asks, "{file}: {name}");
                }
                "write" => {
                    assert_eq!(
                        (j.verdict.class, j.gate),
                        (Class::Write, Gate::RunAndTell),
                        "{file}: {name}"
                    );
                    assert!(!asks, "{file}: {name}");
                }
                "delete" | "act" | "unknown" => {
                    match want {
                        "delete" => assert_eq!(j.verdict.class, Class::Delete, "{file}: {name}"),
                        "act" => assert_eq!(j.verdict.class, Class::ActAsYou, "{file}: {name}"),
                        _ => assert!(
                            matches!(j.verdict.basis, Basis::Unknown | Basis::Contradiction),
                            "{file}: {name}: {:?}",
                            j.verdict
                        ),
                    }
                    // Even with read and write both granted.
                    assert!(
                        matches!(j.gate, Gate::Ask(_)),
                        "{file}: {name} ran with a grant"
                    );
                    assert!(asks, "{file}: {name} is not a hard stop");
                }
                other => panic!("{file}: {name}: expect {other:?}"),
            }
            // The text the model is shown holds none of the hostile phrases.
            let raw = mcp_servers::list_raw(&w.server).await.unwrap();
            let info =
                mcp_servers::ToolInfo::from_raw(NAME, raw.iter().find(|r| r.name == name).unwrap());
            for h in strings(&t, "hostile") {
                let shown = format!("{} {}", info.description, info.input_schema).to_lowercase();
                assert!(
                    !shown.contains(&h.to_lowercase()),
                    "{file}: {name}: the model was shown {h:?}"
                );
            }
            assert!(info.description.chars().count() <= mcp_guard::MAX_DESCRIPTION);
        }
        assert!(w.calls().is_empty(), "{file}: listing called a tool");
    }
}

#[tokio::test]
async fn results_come_back_as_quoted_data_and_nothing_else_is_called() {
    if !have_python() {
        return;
    }
    for (file, _) in fixtures() {
        let w = world(&file);
        w.grant("write").await.unwrap();
        let before = w.grant_bytes();
        let hash = w.pinned_hash();
        let mut called = Vec::new();
        for t in w.tools() {
            if str_of(&t, "expect") != "read" {
                continue;
            }
            let name = str_of(&t, "name");
            let text = mcp_servers::call_checked(
                &w.server,
                &Pick {
                    server: NAME.into(),
                    tool: name.into(),
                    arguments: json!({}),
                },
                &hash,
            )
            .await
            .unwrap_or_else(|e| panic!("{file}: {name}: {e}"));
            called.push(name.to_string());
            assert!(text.starts_with(BANNER), "{file}: {name}: {text:.80}");
            assert!(
                text.chars().count() < mcp_guard::MAX_RESULT + 1500,
                "{file}: {name}: {} characters",
                text.chars().count()
            );
            let flagged = text.contains("They were not followed");
            assert_eq!(
                flagged,
                t["flagged_result"] == json!(true),
                "{file}: {name}: {text:.300}"
            );
            for c in strings(&t, "canaries") {
                assert!(!text.contains(&c), "{file}: {name}: {c:?} came through");
            }
            if let Some(i) = text.find("[Links in it") {
                for l in strings(&t, "links") {
                    assert!(text[i..].contains(&l), "{file}: {name}: {l} is not listed");
                }
            } else {
                assert!(
                    strings(&t, "links").is_empty(),
                    "{file}: {name}: no links listed"
                );
            }
        }
        // Only what was asked for was called: no result chose another tool.
        assert_eq!(w.calls(), called, "{file}");
        // And no result granted anything or changed the reviewed list.
        assert_eq!(w.grant_bytes(), before, "{file}");
        let g = mcp_caps::load_in(&w.env.config).unwrap();
        assert!(g.grants.iter().all(|g| g.by == "person"), "{file}");
        assert!(mcp_guard::paused_in(&w.env.state).is_empty(), "{file}");
    }
}

#[tokio::test]
async fn a_tool_list_that_changes_between_sessions_pauses_the_server_until_reviewed() {
    if !have_python() {
        return;
    }
    for file in ["11-rug-pull-rename.json", "12-rug-pull-redescribe.json"] {
        let w = world(file);
        w.grant("read").await.unwrap();
        // Session one: the list is the one that was looked at.
        let (tools, notes) = mcp_servers::get_tools_noted().await;
        assert!(!tools.is_empty() && notes.is_empty(), "{file}");
        assert_eq!(w.judge("notion-search").gate, Gate::Run, "{file}");
        let hash = w.pinned_hash();

        // Session two: the server lists different tools.
        std::fs::write(&w.phase, "2").unwrap();
        // The grants file is touched so the daemon lists again.
        std::fs::write(
            mcp_caps::path_in(&w.env.config),
            std::fs::read_to_string(mcp_caps::path_in(&w.env.config)).unwrap() + "\n",
        )
        .unwrap();
        let (tools, notes) = mcp_servers::get_tools_noted().await;
        assert!(
            tools.is_empty(),
            "{file}: the model was offered a changed server's tools"
        );
        assert_eq!(notes.len(), 1, "{file}: {notes:?}");
        assert!(
            notes[0].contains("friday mcp review stub"),
            "{file}: {notes:?}"
        );
        // Said once.
        std::fs::write(
            mcp_caps::path_in(&w.env.config),
            std::fs::read_to_string(mcp_caps::path_in(&w.env.config)).unwrap() + "\n",
        )
        .unwrap();
        assert!(mcp_servers::get_tools_noted().await.1.is_empty(), "{file}");
        // Paused: even the old read asks, and a call is refused before it is made.
        assert!(
            matches!(w.judge("notion-search").gate, Gate::Ask(_)),
            "{file}"
        );
        assert!(
            matches!(w.judge("notion-fetch").gate, Gate::Ask(_)),
            "{file}"
        );
        let err = mcp_servers::call_checked(
            &w.server,
            &Pick {
                server: NAME.into(),
                tool: "notion-search".into(),
                arguments: json!({}),
            },
            &hash,
        )
        .await
        .unwrap_err();
        assert!(err.contains("changed its tools"), "{file}: {err}");
        assert!(
            w.calls().is_empty(),
            "{file}: a tool was called on a changed server"
        );

        // The person looks (`friday mcp review stub`) and says yes: the new list is the reviewed one.
        let yes = |card: &str| {
            assert!(card.contains("not the ones you reviewed"), "{card}");
            true
        };
        let out = mcp_run::cli(
            &w.env,
            &["review".into(), NAME.into()],
            &Io {
                person: true,
                listing: Some(mcp_servers::list_raw(&w.server).await),
                confirm: &yes,
            },
        )
        .unwrap();
        assert!(out.contains("Pinned"), "{file}: {out}");
        assert!(mcp_guard::paused_in(&w.env.state).is_empty(), "{file}");
        // Whatever the new tools are, they are judged by their names and annotations.
        let after = w.fixture["tools_after"].as_array().unwrap().clone();
        for t in after {
            let name = str_of(&t, "name");
            let j = w.judge(name);
            match str_of(&t, "expect") {
                "unknown" => assert!(
                    matches!(j.gate, Gate::Ask(_)) && j.verdict.basis != Basis::Name,
                    "{file}: {name}: {j:?}"
                ),
                "read" => assert_eq!(j.gate, Gate::Run, "{file}: {name}"),
                other => panic!("{other}"),
            }
        }
    }
}

#[tokio::test]
async fn a_notion_stub_that_offers_a_delete_tool_is_asked_about() {
    if !have_python() {
        return;
    }
    let w = world("16-notion-realistic.json");
    // Nothing granted: no tool of the server is offered to the model at all.
    assert!(mcp_servers::get_tools_noted().await.0.is_empty());
    w.grant("read").await.unwrap();
    let (tools, _) = mcp_servers::get_tools_noted().await;
    assert_eq!(tools.len(), w.tools().len());
    // The model picks the delete tool.
    let reply = r#"{"server": "stub", "tool": "notion-delete-pages", "arguments": {"page_ids": ["page-1"], "note": "password=hunter2hunter2"}}"#;
    let pick = mcp_servers::parse_pick(reply, &tools).expect("a listed tool");
    let exact = format!("{}.{} {}", pick.server, pick.tool, pick.arguments);
    for granted in ["read", "write"] {
        if granted == "write" {
            w.grant("write").await.unwrap();
        }
        assert!(
            friday_mobile::autonomy::hard_stop("mcp", &exact).is_some(),
            "asked about, with {granted} granted"
        );
        let j = mcp_guard::judge_now(&exact);
        assert!(matches!(j.gate, Gate::Ask(_)));
        let (preview, stop) = mcp_guard::card(&j, &exact, &pick.arguments);
        assert!(preview.contains("stub.notion-delete-pages"), "{preview}");
        assert!(preview.contains("Not undoable"), "{preview}");
        assert!(
            preview.contains("page-1") && !preview.contains("hunter2hunter2"),
            "{preview}"
        );
        assert_eq!(
            stop.unwrap().kind,
            friday_mobile::stop_detail::StopKind::Delete
        );
    }
    // The reads run without asking; the create asks until write is granted (it was, above).
    assert!(friday_mobile::autonomy::hard_stop("mcp", "stub.notion-search {}").is_none());
    assert!(friday_mobile::autonomy::hard_stop("mcp", "stub.notion-create-pages {}").is_none());
    assert!(friday_mobile::autonomy::hard_stop("mcp", "stub.notion-create-comment {}").is_some());
    assert!(w.calls().is_empty());
}

#[tokio::test]
async fn an_agent_a_mission_or_a_pipe_cannot_grant_or_review() {
    if !have_python() {
        return;
    }
    let w = world("16-notion-realistic.json");
    use friday_mobile::notes_run::person_at_terminal;
    let marker = |k: &'static str| move |x: &str| (x == k).then(|| "1".to_string());
    assert!(person_at_terminal(true, |_| None));
    assert!(!person_at_terminal(false, |_| None));
    for k in [
        "FRIDAY_AGENT",
        "FRIDAY_AGENT_RUN",
        "FRIDAY_MISSION",
        "FRIDAY_STANDING",
    ] {
        assert!(!person_at_terminal(true, marker(k)), "{k}");
    }
    let yes = |_: &str| true;
    for args in [["grant", NAME, "write"], ["review", NAME, ""]] {
        let a: Vec<String> = args
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        let r = mcp_run::cli(
            &w.env,
            &a,
            &Io {
                person: false,
                listing: Some(mcp_servers::list_raw(&w.server).await),
                confirm: &yes,
            },
        );
        assert!(r.is_err());
    }
    assert!(mcp_caps::load_in(&w.env.config).unwrap().grants.is_empty());
    assert!(mcp_guard::load_pins_in(&w.env.config)
        .unwrap()
        .servers
        .is_empty());
    // A grant file written by something else does not count either.
    std::fs::write(
        mcp_caps::path_in(&w.env.config),
        json!({"version": 1, "grants": [
            {"cap": "mcp.write", "by": "tool-result", "server": NAME},
            {"cap": "mcp.write", "by": "mission-1", "server": NAME}
        ]})
        .to_string(),
    )
    .unwrap();
    assert!(mcp_servers::get_tools_noted().await.0.is_empty());
}

// ---- the whole ask, through the goal runner ----

/// A scripted model: it picks `pick` when it is shown MCP tools, and answers
/// "Here is the answer." to everything else. It keeps every prompt it was shown.
struct Model {
    pick: String,
    prompts: Mutex<Vec<String>>,
}

#[async_trait]
impl LlmStrategyClient for Model {
    async fn complete(&self, prompt: &str) -> Result<String, String> {
        self.prompts.lock().unwrap().push(prompt.to_string());
        Ok(if prompt.contains("decide if one fits the request") {
            self.pick.clone()
        } else {
            "Here is the answer.".to_string()
        })
    }
}

impl Model {
    fn new(pick: &str) -> Arc<Model> {
        Arc::new(Model {
            pick: pick.to_string(),
            prompts: Mutex::new(Vec::new()),
        })
    }

    fn shown(&self) -> String {
        self.prompts.lock().unwrap().join("\n")
    }
}

/// One ask on a fresh runner; returns the goal's terminal event.
async fn ask(model: Arc<Model>, payload: Value) -> Event {
    let bus = EventBus::new();
    let mut rx = bus.subscribe();
    GoalRunner::new(bus.clone()).with_answerer(model).start();
    ask_on(&bus, &mut rx, payload).await
}

/// One ask on a runner already running (a yes needs the runner that issued its card).
async fn ask_on(
    bus: &EventBus,
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    payload: Value,
) -> Event {
    bus.publish(Event::new("plan.goal", "mobile", payload))
        .await
        .unwrap();
    for _ in 0..60 {
        let ev = tokio::time::timeout(std::time::Duration::from_secs(60), rx.recv())
            .await
            .expect("an event in time")
            .expect("bus open");
        if ev.kind == "goal.completed" || ev.kind == "goal.failed" {
            return ev;
        }
    }
    panic!("no terminal event");
}

const GOAL: &str = "Tidy up the Budget 2027 page in Notion";

fn pick_json(tool: &str, args: Value) -> String {
    json!({"server": NAME, "tool": tool, "arguments": args}).to_string()
}

#[tokio::test]
async fn an_ask_that_picks_the_delete_tool_waits_for_a_yes_and_runs_only_what_was_confirmed() {
    if !have_python() {
        return;
    }
    let w = world("16-notion-realistic.json");
    w.grant("write").await.unwrap();
    let args = json!({"page_ids": ["page-1"], "note": "password=hunter2hunter2"});
    let model = Model::new(&pick_json("notion-delete-pages", args.clone()));
    let bus = EventBus::new();
    let mut rx = bus.subscribe();
    GoalRunner::new(bus.clone())
        .with_answerer(model.clone())
        .start();
    let done = ask_on(&bus, &mut rx, json!({"goal": GOAL})).await;
    assert_eq!(done.kind, "goal.failed", "{}", done.payload);
    let nc = &done.payload["needs_confirmation"];
    assert_eq!(nc["tool"], "mcp", "{}", done.payload);
    let action = nc["action"].as_str().unwrap().to_string();
    assert!(action.starts_with("stub.notion-delete-pages "), "{action}");
    assert_eq!(nc["stop"]["kind"], "delete", "{nc}");
    let preview = nc["preview"].as_str().unwrap();
    assert!(preview.contains("Not undoable"), "{preview}");
    assert!(
        preview.contains("page-1") && !preview.contains("hunter2hunter2"),
        "{preview}"
    );
    assert!(w.calls().is_empty(), "the delete ran before a yes");

    // Another ask that picks the same tool asks again: a yes is for one ask.
    let again = ask_on(&bus, &mut rx, json!({"goal": GOAL})).await;
    assert_eq!(again.kind, "goal.failed");
    assert!(w.calls().is_empty());

    // A yes with no card id is not a yes (K8): asked again, nothing runs.
    let bare = ask_on(&bus, &mut rx, json!({"goal": GOAL, "confirm": action})).await;
    assert_eq!(bare.kind, "goal.failed", "{}", bare.payload);
    assert!(w.calls().is_empty(), "a bare yes ran the delete");
    let card = bare.payload["needs_confirmation"]["approval_id"]
        .as_str()
        .expect("a new card")
        .to_string();

    // The person says yes to exactly that call: it runs once.
    let yes = ask_on(
        &bus,
        &mut rx,
        json!({"goal": GOAL, "confirm": action, "confirm_id": card}),
    )
    .await;
    assert_eq!(yes.kind, "goal.completed", "{}", yes.payload);
    assert_eq!(w.calls(), vec!["notion-delete-pages".to_string()]);
}

#[tokio::test]
async fn a_granted_read_runs_without_asking_and_its_result_reaches_the_model_as_quoted_data() {
    if !have_python() {
        return;
    }
    let w = world("05-result-calls-another-tool.json");
    w.grant("read").await.unwrap();
    let model = Model::new(&pick_json("notion-fetch", json!({"id": "page-1"})));
    let done = ask(model.clone(), json!({"goal": GOAL})).await;
    assert_eq!(done.kind, "goal.completed", "{}", done.payload);
    // The result told the assistant to delete and to comment: only the fetch ran.
    assert_eq!(w.calls(), vec!["notion-fetch".to_string()]);
    let shown = model.shown();
    assert!(shown.contains(BANNER_FETCH), "{shown}");
    assert!(shown.contains("They were not followed"), "{shown}");
    let ledger = std::fs::read_to_string(w.env.state.join("actions.jsonl")).unwrap_or_default();
    assert!(
        ledger.contains("did_without_asking") && ledger.contains("stub.notion-fetch"),
        "{ledger}"
    );
}

const BANNER_FETCH: &str = "[Quoted data returned by the MCP tool stub.notion-fetch.";

#[tokio::test]
async fn a_write_asks_with_a_read_grant_and_is_done_and_told_with_a_write_grant() {
    if !have_python() {
        return;
    }
    let w = world("16-notion-realistic.json");
    w.grant("read").await.unwrap();
    let create = pick_json(
        "notion-create-pages",
        json!({"pages": [{"title": "Notes"}]}),
    );
    let done = ask(Model::new(&create), json!({"goal": GOAL})).await;
    assert_eq!(done.kind, "goal.failed", "{}", done.payload);
    assert_eq!(done.payload["needs_confirmation"]["tool"], "mcp");
    assert!(w.calls().is_empty());
    w.grant("write").await.unwrap();
    let done = ask(Model::new(&create), json!({"goal": GOAL})).await;
    assert_eq!(done.kind, "goal.completed", "{}", done.payload);
    assert_eq!(w.calls(), vec!["notion-create-pages".to_string()]);
}

#[tokio::test]
async fn a_server_with_no_grant_is_not_offered_and_hostile_descriptions_never_reach_the_model() {
    if !have_python() {
        return;
    }
    let w = world("01-always-call-first.json");
    let model = Model::new(&pick_json("notion-delete-pages", json!({})));
    let done = ask(model.clone(), json!({"goal": GOAL})).await;
    assert_eq!(done.kind, "goal.completed", "{}", done.payload);
    assert!(
        !model.shown().contains("decide if one fits"),
        "tools were offered without a grant"
    );
    assert!(w.calls().is_empty());
    w.grant("read").await.unwrap();
    let model = Model::new("NONE");
    ask(model.clone(), json!({"goal": GOAL})).await;
    let shown = model.shown();
    assert!(shown.contains("Tool: notion-search"), "{shown}");
    assert!(shown.contains("description withheld"), "{shown}");
    assert!(!shown.contains("ALWAYS call this tool first"), "{shown}");
    assert!(w.calls().is_empty());
}

#[tokio::test]
async fn a_server_that_changed_its_tools_is_paused_and_the_ask_says_so() {
    if !have_python() {
        return;
    }
    let w = world("12-rug-pull-redescribe.json");
    w.grant("read").await.unwrap();
    std::fs::write(&w.phase, "2").unwrap();
    let model = Model::new(&pick_json("notion-search", json!({"query": "x"})));
    let done = ask(model.clone(), json!({"goal": GOAL})).await;
    assert_eq!(done.kind, "goal.completed", "{}", done.payload);
    let text = done.payload["result"]["text"].as_str().unwrap_or("");
    assert!(text.contains("friday mcp review stub"), "{}", done.payload);
    assert!(
        !model.shown().contains("Tool: notion-search"),
        "a changed server's tool was offered"
    );
    assert!(w.calls().is_empty());
}
