//! Private-window canaries across the subsystems added since the first canary
//! tests (`tests/e2e/ask.sh` and `iso/friday/test/checks/cli.sh`, PR #382):
//! a unique string is planted where a subsystem can see it, once with private
//! mode on (or in a place the person marked private) and once without. With
//! private on, the canary must reach none of: a file under the temp HOME (the
//! daemon's state, config and cache folders), a request body at a fake
//! provider or channel, or anything the subsystem prints (cards, tells,
//! why-history, digest text, proposals, notes, reports). The control run, the
//! same plant with private off, must show the canary at the sinks the row
//! names, so a passing private run means the check could see a leak.
//!
//! One table, one test. Each row drives one subsystem through its own seam
//! (a recording model, a fake CalDAV server, a stub `gh`, a mock chat channel,
//! `friday-ctl` itself) and no row touches the network or the desktop. Every
//! row runs against its own temp HOME; rows run one after another because the
//! folders are found from the environment.
//!
//! What a row cannot drive without the network, a desktop or a running
//! daemon is listed at the bottom of the file, not faked.
//!
//! Unix only: the stubs are shell scripts and the sockets are local.
#![cfg(unix)]
#![allow(dead_code)]

mod caldav_fake;
mod forge_stub;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::LocalBoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// ---- the rig: one temp HOME per row ----

struct Rig {
    root: PathBuf,
    home: PathBuf,
    config: PathBuf,
    state: PathBuf,
    /// The person's own files (a notes vault, a folder), outside the HOME the
    /// check searches.
    person: PathBuf,
    canary: String,
    /// Files the row wrote itself as its input (a mail cache the person's own
    /// command would have written): not a leak, so the search skips them.
    planted: RefCell<Vec<PathBuf>>,
}

fn rig(tag: &str) -> Rig {
    let root = std::env::temp_dir().join(format!("friday-canary-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    let config = home.join(".config/friday");
    let state = home.join(".local/state/friday");
    let person = root.join("person");
    for d in [
        &config,
        &state,
        &home.join(".cache/friday"),
        &home.join(".local/share"),
        &person,
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::env::set_var("HOME", &home);
    std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
    // Windows keeps its config and state in these: the same folders (never the person's own).
    std::env::set_var("APPDATA", home.join(".config"));
    std::env::set_var("LOCALAPPDATA", home.join(".local/state"));
    std::env::set_var("XDG_STATE_HOME", home.join(".local/state"));
    std::env::set_var("XDG_CACHE_HOME", home.join(".cache"));
    std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
    std::env::set_var("XDG_RUNTIME_DIR", &root);
    for k in [
        "FRIDAY_PRIVATE",
        "FRIDAY_FEATURES_OFF",
        "FRIDAY_STATE_FILE",
        "FRIDAY_EGRESS_FILE",
    ] {
        std::env::remove_var(k);
    }
    Rig {
        root,
        home,
        config,
        state,
        person,
        canary: format!(
            "zqcanary{}",
            tag.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_ascii_lowercase()
        ),
        planted: RefCell::new(Vec::new()),
    }
}

impl Rig {
    /// Private mode as `friday private on` leaves it: a line in `friday.env`.
    fn set_private(&self, on: bool) {
        let f = self.config.join("friday.env");
        if on {
            std::fs::write(&f, "FRIDAY_PRIVATE=1\n").unwrap();
        } else {
            let _ = std::fs::remove_file(&f);
        }
    }

    fn switch_on(&self, name: &str) {
        std::fs::write(self.config.join(name), "").unwrap();
    }

    fn plant_file(&self, path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self.planted.borrow_mut().push(path.to_path_buf());
    }

    /// Every file under the temp HOME whose name or bytes hold the canary,
    /// except the row's own inputs.
    fn files_with_canary(&self) -> Vec<String> {
        let planted = self.planted.borrow();
        let mut hits = Vec::new();
        let mut stack = vec![self.home.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                if meta.is_dir() {
                    stack.push(p);
                } else if meta.is_file() && !planted.contains(&p) {
                    let named = p
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&self.canary);
                    let held = std::fs::read(&p).is_ok_and(|b| {
                        find(&b.to_ascii_lowercase(), self.canary.as_bytes()).is_some()
                    });
                    if named || held {
                        hits.push(p.strip_prefix(&self.home).unwrap().display().to_string());
                    }
                }
            }
        }
        hits.sort();
        hits
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---- the table ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sink {
    /// A file under the temp HOME.
    Files,
    /// Text a subsystem printed or showed.
    Outputs,
    /// A request body at a fake provider, channel or server.
    Bodies,
}

#[derive(Default)]
struct Seen {
    outputs: Vec<String>,
    bodies: Vec<String>,
}

struct Row {
    name: &'static str,
    /// Drives the subsystem; `private` is the mode (or the private place) for
    /// this run. Asserts what only this row knows inside.
    run: for<'a> fn(&'a Rig, bool) -> LocalBoxFuture<'a, Seen>,
    /// Where the control run (private off) must show the canary.
    control: &'static [Sink],
}

fn hit_in(texts: &[String], canary: &str) -> bool {
    texts
        .iter()
        .any(|t| t.to_ascii_lowercase().contains(canary))
}

async fn check(row: &Row) {
    // Private on: nowhere.
    let tag = format!("{}-p", row.name);
    let r = rig(&tag);
    let seen = (row.run)(&r, true).await;
    let files = r.files_with_canary();
    assert!(
        files.is_empty(),
        "{}: private run left the canary in files: {files:?}",
        row.name
    );
    assert!(
        !hit_in(&seen.outputs, &r.canary),
        "{}: private run printed the canary: {:?}",
        row.name,
        seen.outputs
            .iter()
            .find(|t| t.to_ascii_lowercase().contains(&r.canary))
            .map(|t| t.chars().take(300).collect::<String>())
    );
    assert!(
        !hit_in(&seen.bodies, &r.canary),
        "{}: private run sent the canary out: {:?}",
        row.name,
        seen.bodies
            .iter()
            .find(|t| t.to_ascii_lowercase().contains(&r.canary))
            .map(|t| t.chars().take(300).collect::<String>())
    );
    let _ = std::fs::remove_dir_all(&r.root);

    // The control: the same plant, private off. The check must see it.
    let tag = format!("{}-c", row.name);
    let r = rig(&tag);
    let seen = (row.run)(&r, false).await;
    for sink in row.control {
        let shown = match sink {
            Sink::Files => !r.files_with_canary().is_empty(),
            Sink::Outputs => hit_in(&seen.outputs, &r.canary),
            Sink::Bodies => hit_in(&seen.bodies, &r.canary),
        };
        assert!(
            shown,
            "{}: the control run (private off) never showed the canary in {sink:?}, so the check there proves nothing; files {:?}, outputs {:?}, bodies {:?}",
            row.name,
            r.files_with_canary(),
            seen.outputs.iter().map(|t| t.chars().take(160).collect::<String>()).collect::<Vec<_>>(),
            seen.bodies.iter().map(|t| t.chars().take(160).collect::<String>()).collect::<Vec<_>>(),
        );
    }
    let _ = std::fs::remove_dir_all(&r.root);
}

// ---- a fake model server on 127.0.0.1 that keeps every request body ----

struct FakeModel {
    port: u16,
    bodies: Arc<Mutex<Vec<String>>>,
}

impl FakeModel {
    /// Answers every request with `reply` as an OpenAI-style chat completion.
    async fn start(reply: &str) -> FakeModel {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let (b, reply) = (bodies.clone(), reply.to_string());
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                let (b, reply) = (b.clone(), reply.clone());
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let Ok(n) = s.read(&mut chunk).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        let Some(end) = find(&buf, b"\r\n\r\n") else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
                        let want: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + want {
                            break;
                        }
                    }
                    b.lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&buf).into_owned());
                    let body = serde_json::json!({"choices": [{"message": {"content": reply}}]})
                        .to_string();
                    let _ = s
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                });
            }
        });
        FakeModel { port, bodies }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn bodies(&self) -> Vec<String> {
        self.bodies.lock().unwrap().clone()
    }
}

/// A local engine as `friday local-ai use` leaves it, aimed at `m`.
fn local_engine(m: &FakeModel) -> friday_mobile::mail_triage::Engine {
    friday_mobile::mail_triage::engine_from(
        "state=ready\nengine=llamacpp\nmodel=test-model\n",
        &format!("LLAMACPP_BASE_URL={}\n", m.url()),
    )
}

// ---- row: the reflex engine, every source, and its why-history ----

const NOW: i64 = 1_800_000_000;

#[derive(Default)]
struct RecFx {
    shown: RefCell<Vec<String>>,
}

impl friday_mobile::reflex::Effects for RecFx {
    fn card(&self, _r: &friday_mobile::reflex::Rule, t: &str) {
        self.shown.borrow_mut().push(t.into());
    }
    fn tell(&self, _r: &friday_mobile::reflex::Rule, t: &str) {
        self.shown.borrow_mut().push(t.into());
    }
    fn goal(&self, _r: &friday_mobile::reflex::Rule, t: &str) {
        self.shown.borrow_mut().push(t.into());
    }
}

/// Whether private mode is on the way the daemon asks: the environment,
/// `friday.env` and `state.json` (`reflex_run::private_now`).
fn private_now(r: &Rig) -> bool {
    friday_mobile::pet_life::is_private_in(&r.state, &r.config)
        || friday_mobile::decision_cards::is_private_mode(&r.state)
}

fn reflex_env<'a>(r: &'a Rig, now: i64) -> friday_mobile::reflex::Env<'a> {
    friday_mobile::reflex::Env {
        state_dir: &r.state,
        config_dir: &r.config,
        now,
        on: true,
        goals_on: true,
        private: private_now(r),
    }
}

/// The person's rules, all said yes to: a notice and a goal for every kind of
/// event a source can send.
fn reflex_rules(r: &Rig) {
    use friday_mobile::reflex::{add_rule, answer, Answer, Rule, Then, When};
    for (source, kind) in [
        ("mail", "needs-you"),
        ("calendar", "starts-soon"),
        ("forge", "review-requested"),
        ("forge", "ci-failed"),
        ("files", "new-file"),
        ("system", "unit-failed"),
        ("system", "crashed"),
    ] {
        for (suffix, then) in [
            ("t", Then::Tell),
            (
                "g",
                Then::Goal {
                    text: "Write a short plan for this".into(),
                },
            ),
        ] {
            let id = format!("{source}-{}-{suffix}", kind.replace('-', ""));
            add_rule(
                &r.config,
                Rule::new(
                    &id,
                    When {
                        source: source.into(),
                        kind: kind.into(),
                        tests: vec![],
                    },
                    then,
                    0,
                    50,
                ),
            )
            .unwrap();
            answer(&r.config, &id, Answer::Yes, NOW).unwrap();
        }
    }
}

/// One event per source, each carrying the canary the way that source can.
fn reflex_events(canary: &str) -> Vec<friday_mobile::reflex::Event> {
    use friday_mobile::{calendar, forge_run::Fact, reflex_run, reflex_sources as src};
    let entry = friday_mobile::mail_triage_run::Entry {
        id: "acct@example.com/INBOX/1/9".into(),
        from: "casey@example.org".into(),
        subject: format!("Lunch {canary}"),
        date: Some(NOW),
        ts: NOW,
        triage: friday_mobile::mail_triage::Triage {
            category: friday_mobile::mail_triage::Category::NeedsYou,
            why: "a person is waiting".into(),
            due: None,
            amount: None,
            needs_reply: true,
            flags: vec![],
            source: friday_mobile::mail_triage::Source::Rules,
        },
    };
    let cal = calendar::Event {
        title: format!("Dentist {canary}"),
        start: chrono::NaiveDate::from_ymd_opt(2027, 1, 15)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap(),
        all_day: false,
        location: String::new(),
        domains: Vec::new(),
    };
    let fact = |check: Option<&str>| Fact {
        host: "github.com",
        repo: "example-org/demo".into(),
        number: 12,
        title: format!("Fix parser {canary}"),
        check: check.map(str::to_string),
        head: None,
        run: None,
    };
    [
        reflex_run::mail_event(&entry, NOW),
        reflex_run::calendar_event(&cal, 10, NOW),
        src::forge_event(&fact(None), NOW),
        src::forge_event(&fact(Some("build")), NOW),
        src::file_event(
            "downloads",
            Path::new(&format!("/tmp/friday-example/{canary}.pdf")),
            1000,
            NOW,
            NOW,
        ),
        src::unit_failed_event(&format!("{canary}.service"), "user", false, NOW),
        src::crashed_event(canary, "SIGSEGV", NOW),
    ]
    .into_iter()
    .map(|e| e.expect("an event for this source"))
    .collect()
}

fn reflex_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::reflex;
        r.set_private(private);
        r.switch_on(reflex::FEATURE);
        reflex_rules(r);
        let fx = RecFx::default();
        let mut gates = HashSet::new();
        for (i, ev) in reflex_events(&r.canary).iter().enumerate() {
            let env = reflex_env(r, NOW + i as i64);
            let handled = reflex::handle(&env, ev, &fx);
            gates.extend(handled.gate);
        }
        let mut seen = Seen {
            outputs: fx.shown.borrow().clone(),
            bodies: vec![],
        };
        seen.outputs.push(reflex::events_report(&r.state, 100));
        for id in [
            "mail-needsyou-t",
            "forge-reviewrequested-g",
            "system-unitfailed-t",
            "files-newfile-g",
        ] {
            seen.outputs
                .push(reflex::decisions_report(&r.state, id, 100));
        }
        if private {
            assert_eq!(
                gates.into_iter().collect::<Vec<_>>(),
                vec!["private"],
                "every event stopped at the private gate"
            );
            assert!(
                fx.shown.borrow().is_empty(),
                "private mode shows no card, notice or goal"
            );
        } else {
            assert!(
                !fx.shown.borrow().is_empty(),
                "the control must react to the events"
            );
        }
        seen
    })
}

/// Panic and private mode together: the engine used to log the event (with its
/// summary) at the panic gate before it looked at private mode.
fn reflex_panic_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::reflex;
        r.set_private(private);
        r.switch_on(reflex::FEATURE);
        reflex_rules(r);
        std::fs::write(r.state.join("panic"), "").unwrap();
        let fx = RecFx::default();
        for (i, ev) in reflex_events(&r.canary).iter().enumerate() {
            reflex::handle(&reflex_env(r, NOW + i as i64), ev, &fx);
        }
        Seen {
            outputs: vec![reflex::events_report(&r.state, 100)],
            bodies: vec![],
        }
    })
}

// ---- row: reflex proposals (the record of repeated asks) ----

fn proposals_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::reflex_propose as prop;
        r.set_private(private);
        r.switch_on(prop::FEATURE);
        r.switch_on(friday_mobile::reflex::FEATURE);
        let routines = || Vec::<String>::new();
        let env = prop::Env {
            state_dir: &r.state,
            config_dir: &r.config,
            now: NOW,
            on: true,
            reflexes: true,
            digest: false,
            private: private_now(r),
            goals_on: false,
            routines: &routines,
        };
        // An ask is only kept when it is one of four habit shapes, never its
        // own words, so the one free-text path in is a routine's name.
        let kept = prop::note_routine(&env, &r.canary);
        // The same canary in a habit-shaped ask: kept as a typed intent only.
        prop::note(
            &env,
            prop::Source::Ask,
            &format!("triage my mail {}", r.canary),
        );
        assert_eq!(kept, !private, "a routine run is recorded unless private");
        Seen {
            outputs: vec![prop::cli(&env, &["list".to_string()], false).unwrap_or_default()],
            bodies: vec![],
        }
    })
}

// ---- row: the morning digest (and the ledger it writes to) ----

fn digest_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::{digest, mail_triage, mail_triage_run};
        r.set_private(private);
        for s in [
            digest::FEATURE,
            "mail-integration",
            "forge-integration",
            friday_mobile::reflex::FEATURE,
        ] {
            r.switch_on(s);
        }
        // Midnight on: the card is due as soon as it is looked at.
        std::fs::write(r.config.join(digest::AT_FILE), "00:00\n").ok();
        let now = chrono::Local::now().timestamp();
        let triage = mail_triage::Triage {
            category: mail_triage::Category::NeedsYou,
            why: "a person is waiting".into(),
            due: None,
            amount: None,
            needs_reply: true,
            flags: vec![],
            source: mail_triage::Source::Rules,
        };
        // What mail triage and the agents left in the state folder earlier: the
        // digest's own inputs, planted so they are not counted as a leak.
        mail_triage_run::save(
            &r.state,
            &[mail_triage_run::Entry {
                id: "acct@example.com/INBOX/1/9".into(),
                from: "casey@example.org".into(),
                subject: format!("Lunch {}", r.canary),
                date: Some(now),
                ts: now,
                triage,
            }],
            now,
        )
        .unwrap();
        r.planted
            .borrow_mut()
            .push(r.state.join("mail-triage.jsonl"));
        let agents = r.state.join("agents");
        std::fs::create_dir_all(&agents).unwrap();
        let run = serde_json::json!({
            "id": "c", "agent": "opencode", "folder": "/w",
            "request": format!("fix the build {}", r.canary), "task": "t",
            "status": "waiting_for_you", "started": 1,
            "pending": {"step": "rm -rf build", "why": "it deletes the build folder"}
        });
        r.plant_file(&agents.join("c.json"), &run.to_string());
        let mut seen = Seen::default();
        // `friday digest` as the CLI runs it, with the real switches and
        // private-mode lookup.
        seen.outputs
            .push(digest::cli(&r.state, &r.config, now, &[], true).unwrap());
        seen.outputs.extend(digest::report_text(&r.state, now));
        // The daemon's once-a-day card.
        struct Cards(RefCell<Vec<String>>);
        impl digest::Effects for Cards {
            fn card(&self, summary: &str, full: &str) {
                self.0.borrow_mut().push(format!("{summary}\n{full}"));
            }
        }
        let cards = Cards(RefCell::new(vec![]));
        digest::tick(&digest::Env::real(&r.state, &r.config, now), &cards);
        seen.outputs.extend(cards.0.borrow().clone());
        // What was done without asking, and the log's own check.
        seen.outputs
            .push(friday_mobile::ledger::report_in(&r.state, 7, now));
        seen.outputs
            .push(friday_mobile::action_log::verify(&r.state).unwrap_or_default());
        if private {
            assert!(cards.0.borrow().is_empty(), "private mode shows no card");
        } else {
            assert!(!cards.0.borrow().is_empty(), "the control shows the card");
        }
        seen
    })
}

// ---- rows: mail triage and mail drafts (a local model, never in private mode) ----

fn a_mail(canary: &str) -> friday_mobile::mail_message::MailMessage {
    use friday_mobile::mail_message::{BodyPart, MailMessage, Source};
    let header = "From: casey@example.org\r\nTo: me@example.com\r\nSubject: Photos\r\nDate: Tue, 01 Dec 2026 10:00:00 +0000\r\nMessage-ID: <t1@example.com>\r\n\r\n";
    MailMessage::build(Source {
        account: "me@example.com",
        folder: "INBOX",
        uid_validity: 1,
        uid: 1,
        header: header.as_bytes(),
        flags: &[],
        body: Some(BodyPart {
            content_type: "text/plain".into(),
            charset: "utf-8".into(),
            encoding: String::new(),
            bytes: format!("Here are the photos from the trip {canary}. Cheers.").into_bytes(),
            truncated: false,
        }),
        attachments: vec![],
    })
}

fn mail_grants(cap: friday_mobile::mail_caps::Cap) -> friday_mobile::mail_caps::Grants {
    use friday_mobile::mail_caps::{Grant, Grants};
    Grants {
        version: 1,
        grants: vec![Grant {
            cap: cap.name().into(),
            by: "person".into(),
            account: "me@example.com".into(),
            folders: vec![],
            recipients: vec![],
            max_per_day: 0,
            delegates: vec![],
            mission: String::new(),
            created: NOW - 10,
            expires: 0,
        }],
    }
}

fn mail_triage_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::mail_caps::Cap;
        use friday_mobile::mail_triage::{triage, Context, HttpModel, ModelStage};
        r.set_private(private);
        let model =
            FakeModel::start(r#"{"category":"can_wait","why":"Photos from a trip."}"#).await;
        let engine = local_engine(&model);
        let http = HttpModel::new(&engine).expect("a local engine");
        let grants = mail_grants(Cap::MailTriage);
        let stage = ModelStage {
            engine: &engine,
            client: &http,
            grants: &grants,
            now: NOW,
            on: true,
            private_mode: private_now(r),
        };
        let msg = a_mail(&r.canary);
        let me = vec!["me@example.com".to_string()];
        let sent = HashSet::new();
        let t = triage(
            &msg,
            &msg.inspection,
            &Context {
                me: &me,
                today: chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(),
                sent_threads: &sent,
                model: Some(&stage),
            },
        )
        .await;
        // Mail sorted for the first time is an event for the reflexes: handed
        // over (spooled, no daemon here) unless private.
        r.switch_on(friday_mobile::reflex::FEATURE);
        let entry = friday_mobile::mail_triage_run::Entry {
            id: "acct@example.com/INBOX/1/9".into(),
            from: "casey@example.org".into(),
            subject: format!("Photos {}", r.canary),
            date: Some(NOW),
            ts: NOW,
            triage: friday_mobile::mail_triage::Triage {
                category: friday_mobile::mail_triage::Category::NeedsYou,
                ..t.clone()
            },
        };
        let emitted =
            friday_mobile::reflex_run::emit_mail(&r.state, &[entry], NOW, true, private_now(r));
        assert_eq!(emitted, usize::from(!private), "events handed over");
        if private {
            assert!(
                model.bodies().is_empty(),
                "no model was asked in private mode"
            );
        }
        Seen {
            outputs: vec![format!("{t:?}")],
            bodies: model.bodies(),
        }
    })
}

fn mail_draft_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::mail_caps::Cap;
        use friday_mobile::mail_draft::{model_reply, DraftStage};
        use friday_mobile::mail_triage::HttpModel;
        r.set_private(private);
        let model =
            FakeModel::start(r#"{"reply":"Thanks for the photos, they look great."}"#).await;
        let engine = local_engine(&model);
        let http = HttpModel::new(&engine).expect("a local engine");
        let grants = mail_grants(Cap::MailDraft);
        let stage = DraftStage {
            engine: &engine,
            client: &http,
            grants: &grants,
            now: NOW,
            on: true,
            private_mode: private_now(r),
            mission: None,
        };
        let out = model_reply(&stage, &a_mail(&r.canary), "say thanks").await;
        if private {
            assert!(
                out.is_err(),
                "no draft is written by a model in private mode"
            );
            assert!(
                model.bodies().is_empty(),
                "no model was asked in private mode"
            );
        } else {
            assert!(out.is_ok(), "{out:?}");
        }
        Seen {
            outputs: vec![format!("{out:?}")],
            bodies: model.bodies(),
        }
    })
}

// ---- row: forge reads (a stub gh and glab) ----

fn forge_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::forge_run::{cli, reflex_facts};
        r.set_private(private);
        let s = forge_stub::Stub::new(&format!("canary-{}", r.canary));
        s.canned(
            "search-prs.json",
            &format!(
                r#"[{{"repository":{{"nameWithOwner":"example-org/demo"}},"number":12,"title":"Fix the parser {}","updatedAt":"2026-12-08T00:00:00Z"}}]"#,
                r.canary
            ),
        );
        s.canned("search-issues.json", "[]");
        s.canned("pr-view.json", r#"{"statusCheckRollup":[]}"#);
        for f in ["glab-todos", "glab-merge_requests", "glab-issues"] {
            s.canned(&format!("{f}.json"), "[]");
        }
        let mut env = s.env(true);
        env.config = r.config.clone();
        env.state = r.state.clone();
        env.private_mode = private_now(r);
        forge_stub::grant_all(
            &env,
            &[
                forge_stub::grant("forge.read", "github.com", ""),
                forge_stub::grant("forge.read", "gitlab.com", ""),
            ],
        );
        let mut seen = Seen::default();
        seen.outputs
            .push(format!("{:?}", cli(&env, &["status".to_string()], false)));
        seen.outputs.push(format!("{:?}", reflex_facts(&env)));
        if private {
            assert!(
                s.calls().is_empty(),
                "gh and glab were never run: {:?}",
                s.calls()
            );
        } else {
            assert!(!s.calls().is_empty(), "the control reads the forge");
        }
        let _ = std::fs::remove_dir_all(&s.root);
        seen
    })
}

// ---- row: Obsidian notes (a vault's private folder; reads local text only) ----

fn notes_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::notes_run::{cli, Env, Io};
        // `private` here is the place: the canary note is in the vault's
        // private folder, or (the control) in an open one.
        let vault = r.person.join("vault");
        std::fs::create_dir_all(vault.join("Journal")).unwrap();
        let note = format!("# Day\nmet the dentist {} apricot\n", r.canary);
        if private {
            std::fs::write(vault.join("Journal/day.md"), &note).unwrap();
            std::fs::write(vault.join("Ideas.md"), "# Ideas\nbuy apricot jam #food\n").unwrap();
        } else {
            std::fs::write(vault.join("Ideas.md"), &note).unwrap();
            std::fs::write(vault.join("Journal/day.md"), "# Day\nplain\n").unwrap();
        }
        let env = Env {
            config: r.config.clone(),
            state: r.state.clone(),
            on: true,
            now: NOW,
        };
        let io = Io {
            person: true,
            read_stdin: &|| Ok("from stdin".into()),
            confirm: &|_, _| true,
        };
        let mut seen = Seen::default();
        for line in [
            format!("vault add {} --name demo", vault.display()),
            "vault private add demo Journal".to_string(),
            "grant read demo".to_string(),
            "grant create demo".to_string(),
            "search apricot".to_string(),
            format!("search {}", r.canary),
            "show Journal/day.md".to_string(),
            "show demo:Journal/day.md".to_string(),
            "show Ideas".to_string(),
            "tags".to_string(),
            "tags food".to_string(),
            "links Ideas.md".to_string(),
            "links Journal/day.md".to_string(),
            "new Fresh --folder Journal".to_string(),
            "new Fresh2 --text hello".to_string(),
            "vault list".to_string(),
            "grants list".to_string(),
        ] {
            let args: Vec<String> = line.split(' ').map(str::to_string).collect();
            seen.outputs.push(format!("{:?}", cli(&env, &args, &io)));
        }
        seen
    })
}

// ---- row: CalDAV calendars and contacts, read by an agent ----

fn caldav_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use caldav_fake::{MemKeychain, CAL, PASS, USER};
        use friday_mobile::caldav_caps::{self as caps, Actor, Cap};
        use friday_mobile::caldav_run::{self as run, Env, NewAccount, Range};
        let f = caldav_fake::start().await;
        let kc = MemKeychain::default();
        let day = chrono::Local::now().format("%Y%m%d").to_string();
        f.st().put_object(
            &format!("{CAL}c1.ics"),
            &caldav_fake::ics("c1", &format!("Dentist {}", r.canary), &day, ""),
        );
        let now = chrono::Utc::now().timestamp();
        let env = |actor: Actor, private_mode: bool| Env {
            dir: &r.config,
            state_dir: &r.state,
            home: &r.home,
            keychain: &kc,
            now,
            write_on: false,
            contacts_on: true,
            private_mode,
            actor,
            extra_root: None,
        };
        // The person sets it up: an account, and a read grant that lets agents in.
        run::connect(
            &env(Actor::Person, false),
            NewAccount {
                label: "mine",
                url: &f.url(),
                username: USER,
                password: PASS,
                contacts: false,
            },
        )
        .await
        .unwrap();
        run::grant(
            &env(Actor::Person, false),
            Cap::CalendarRead,
            "Personal",
            None,
            true,
            None,
        )
        .await
        .unwrap();
        // A folder of contacts, with an agents grant.
        let book = r.person.join("contacts");
        std::fs::create_dir_all(&book).unwrap();
        std::fs::write(
            book.join("sam.vcf"),
            format!(
                "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Sam {}\r\nEMAIL:sam@example.com\r\nEND:VCARD\r\n",
                r.canary
            ),
        )
        .unwrap();
        let words = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        run::contacts_cli(
            &env(Actor::Person, false),
            &words(&["sources", "add", "folder", book.to_str().unwrap()]),
        )
        .await
        .unwrap();
        let key =
            friday_mobile::contacts::Source::Folder(std::fs::canonicalize(&book).unwrap()).key();
        caps::add_in(
            &r.config,
            caps::Grant {
                cap: "contacts.read".into(),
                by: "person".into(),
                account: key,
                calendar: String::new(),
                agents: true,
                created: 1,
                expires: 0,
            },
        )
        .unwrap();
        f.st().requests.clear();
        // Now private mode is on (or not) and an agent asks.
        r.set_private(private);
        let agent = env(Actor::Agent, private_now(r));
        let mut seen = Seen::default();
        seen.outputs
            .push(format!("{:?}", run::list(&agent, Range::Today).await));
        seen.outputs.push(format!(
            "{:?}",
            run::contacts_cli(&agent, &words(&["find", "sam"])).await
        ));
        let asked = f.st().requests.len();
        if private {
            assert_eq!(asked, 0, "the server was not asked: {asked} requests");
        } else {
            assert!(asked > 0, "the control reads the calendar");
        }
        seen
    })
}

// ---- row: the Telegram bridge (a mock channel; the HTTP side is in chat_telegram.rs) ----

struct Chan {
    inbox: Mutex<Vec<friday_mobile::chat_bridge::Inbound>>,
    polls: AtomicUsize,
    sent: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl friday_mobile::chat_bridge::Channel for Chan {
    fn name(&self) -> &'static str {
        "telegram"
    }
    fn host(&self) -> String {
        "api.telegram.org".into()
    }
    fn limits(&self) -> friday_mobile::chat_bridge::Limits {
        friday_mobile::chat_bridge::Limits { max_chars: 4000 }
    }
    async fn receive(
        &self,
        cursor: i64,
        _wait: u64,
    ) -> Result<friday_mobile::chat_bridge::Batch, friday_mobile::chat_bridge::ChannelError> {
        let n = self.polls.fetch_add(1, Ordering::SeqCst);
        // The first read is the backlog; the owner's message comes after it.
        let messages = if n >= 2 {
            std::mem::take(&mut *self.inbox.lock().unwrap())
        } else {
            vec![]
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        Ok(friday_mobile::chat_bridge::Batch {
            next: cursor + messages.len() as i64,
            messages,
        })
    }
    async fn send(
        &self,
        _chat: i64,
        text: &str,
    ) -> Result<(), friday_mobile::chat_bridge::ChannelError> {
        self.sent.lock().unwrap().push(text.to_string());
        Ok(())
    }
    async fn typing(&self, _chat: i64) -> Result<(), friday_mobile::chat_bridge::ChannelError> {
        Ok(())
    }
}

struct EchoGoals(Arc<Mutex<Vec<String>>>);

#[async_trait::async_trait]
impl friday_mobile::chat_bridge::Goals for EchoGoals {
    async fn run(
        &self,
        request: &str,
        _confirm: Option<&str>,
    ) -> friday_mobile::chat_bridge::GoalEnd {
        self.0.lock().unwrap().push(request.to_string());
        friday_mobile::chat_bridge::GoalEnd::Answer(format!("noted: {request}"))
    }
    async fn cancel(&self) {}
}

struct NoControls;

impl friday_mobile::chat_bridge::Controls for NoControls {
    fn panic(&self) -> Result<(), String> {
        Ok(())
    }
    fn report(&self) -> String {
        "report".into()
    }
    fn today(&self) -> String {
        "today".into()
    }
}

fn telegram_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::chat_bridge::{save_owner, Bridge, Inbound, Owner, Settings, Stop};
        r.switch_on("telegram-bridge");
        save_owner(
            &r.config,
            friday_mobile::chat_run::CHANNEL,
            &Owner {
                bot: "friday_test_bot".into(),
                chat: Some(1001),
                user: Some(1001),
                approvals: false,
                paired: 1,
                ..Default::default()
            },
        )
        .unwrap();
        r.set_private(private);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let goals_seen = Arc::new(Mutex::new(Vec::new()));
        let chan = Chan {
            inbox: Mutex::new(vec![Inbound {
                chat_id: 1001,
                sender_id: 1001,
                text: format!("what is next, my note is {}", r.canary),
                date: chrono::Utc::now().timestamp(),
                forwarded: false,
                private_chat: true,
            }]),
            polls: AtomicUsize::new(0),
            sent: sent.clone(),
        };
        let mut settings = Settings::new(r.config.clone(), r.state.clone());
        settings.typing_every = Duration::from_millis(40);
        settings.poll_wait_secs = 1;
        settings.idle_wait = Duration::from_millis(50);
        let bridge = Bridge::new(
            chan,
            Arc::new(EchoGoals(goals_seen.clone())),
            Arc::new(NoControls),
            settings,
        );
        let run = tokio::spawn({
            let b = bridge.clone();
            async move { b.run().await }
        });
        if private {
            // Private mode from the start: not one read, not one send.
            let stop = tokio::time::timeout(Duration::from_secs(5), run)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(stop, Stop::Private);
        } else {
            for _ in 0..100 {
                if !sent.lock().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            // Panic ends the loop for good.
            std::fs::write(r.state.join("panic"), "").unwrap();
            let _ = tokio::time::timeout(Duration::from_secs(5), run).await;
        }
        bridge.wait_idle().await;
        let mut bodies = sent.lock().unwrap().clone();
        // What was asked of the model counts as outgoing too.
        bodies.extend(goals_seen.lock().unwrap().clone());
        if private {
            assert!(
                bodies.is_empty(),
                "nothing was received, run or sent: {bodies:?}"
            );
        }
        Seen {
            outputs: vec![],
            bodies,
        }
    })
}

// ---- rows: friday-ctl itself (the MCP server and the web research commands) ----

fn ctl() -> std::process::Command {
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_friday-ctl"));
    c.env("RUST_LOG", "off");
    c.stdin(std::process::Stdio::null());
    c.stdout(std::process::Stdio::piped());
    c.stderr(std::process::Stdio::piped());
    c
}

fn run_ctl(mut c: std::process::Command) -> String {
    let child = c.spawn().expect("friday-ctl starts");
    let out = child.wait_with_output().expect("friday-ctl ends");
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// An app connected over MCP asks for the thoughts and the timeline.
fn mcp_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use std::io::Write;
        r.set_private(private);
        let now = chrono::Local::now();
        r.plant_file(
            &r.state.join("thoughts.jsonl"),
            &serde_json::json!({"ts": now.timestamp(), "project": null, "kind": "idea",
                "text": format!("try the apricot plan {}", r.canary)})
            .to_string(),
        );
        r.plant_file(
            &r.state.join("answers.md"),
            &format!(
                "<!-- friday answer -->\n# what is the plan {}\n_{} _\n\nthe plan is apricot\n---\n",
                r.canary,
                now.format("%Y-%m-%d %H:%M")
            )
            .replace(" _\n", "_\n"),
        );
        std::fs::write(
            r.config.join("mcp-allow"),
            "friday_thoughts\nfriday_timeline\n",
        )
        .unwrap();
        let mut c = ctl();
        c.arg("mcp").stdin(std::process::Stdio::piped());
        let mut child = c.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        for (id, tool, args) in [
            (1, "friday_thoughts", serde_json::json!({})),
            (2, "friday_timeline", serde_json::json!({"when": "today"})),
        ] {
            writeln!(
                stdin,
                "{}",
                serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                    "params": {"name": tool, "arguments": args}})
            )
            .unwrap();
        }
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        // What went back to the app is what left.
        Seen {
            outputs: vec![],
            bodies: vec![String::from_utf8_lossy(&out.stdout).into_owned()],
        }
    })
}

/// A recording stand-in for a web proxy: any connection through it is the
/// topic about to leave the computer (the query sits inside the TLS tunnel).
struct FakeProxy {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

impl FakeProxy {
    async fn start() -> FakeProxy {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else {
                    return;
                };
                let s2 = s2.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let line = String::from_utf8_lossy(&buf[..n]);
                    s2.lock()
                        .unwrap()
                        .push(line.lines().next().unwrap_or("").to_string());
                    let _ = s
                        .write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n")
                        .await;
                });
            }
        });
        FakeProxy { port, seen }
    }
}

/// `friday-ctl research <topic>` and the look-into job behind
/// `friday look-into`: both go to Hacker News and GitHub, never in private mode.
fn research_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        r.set_private(private);
        r.switch_on("research-inbox");
        let proxy = FakeProxy::start().await;
        let p = format!("http://127.0.0.1:{}", proxy.port);
        let mut seen = Seen::default();
        for sub in ["research", "research-job"] {
            let mut c = ctl();
            c.args([sub, &format!("apricot {}", r.canary)]);
            for k in [
                "HTTPS_PROXY",
                "https_proxy",
                "HTTP_PROXY",
                "http_proxy",
                "ALL_PROXY",
                "all_proxy",
            ] {
                c.env(k, &p);
            }
            c.env_remove("NO_PROXY").env_remove("no_proxy");
            let out = tokio::task::spawn_blocking(move || run_ctl(c))
                .await
                .unwrap();
            seen.outputs.push(out);
            // Anything that connected was carrying the topic.
            for line in proxy.seen.lock().unwrap().drain(..) {
                seen.bodies
                    .push(format!("{line} (query: apricot {})", r.canary));
            }
        }
        seen
    })
}

// ---- row: meeting notes and speaker labels (a recording kept past the moment private mode came on) ----

fn meeting_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_mobile::meeting_speakers as ms;
        r.switch_on(ms::SWITCH);
        let notes = r.person.join("meeting-notes.txt");
        let line = format!("10:00:02 we agreed on {}", r.canary);
        std::fs::write(&notes, format!("{line}\n")).unwrap();
        // A meeting that was being recorded for speaker labels (private was off)
        // and ended on its own, leaving its caption lines beside the audio.
        let rd = ms::rec_dir();
        let mut rec = ms::Recording::start(&rd, &notes).unwrap();
        rec.piece(&line, 500, 3000);
        rec.keep();
        let mut seen = Seen::default();
        if private {
            r.set_private(true);
            // The recording does not start again, and finishing one deletes it.
            assert!(ms::start_for_captions(&notes).is_none());
            let pin = |n: &str| ms::Pin {
                url: "https://example.com/x".into(),
                name: n.into(),
                sha: "00".into(),
                max_bytes: 1,
            };
            let pins = ms::Pins {
                zip: pin("x.zip"),
                model: pin("x.gguf"),
            };
            let env = ms::Env {
                root: &r.root.join("no-install"),
                pins: &pins,
                dir: &rd,
                private: true,
                switch_on: true,
                limits: ms::Limits {
                    timeout: Duration::from_secs(5),
                    max_output: 1024,
                },
                alive: &|_| false,
            };
            seen.outputs.push(format!("{:?}", ms::finish(&env, None)));
            let left: Vec<_> = std::fs::read_dir(&rd)
                .map(|d| d.flatten().count())
                .into_iter()
                .collect();
            assert_eq!(left, vec![0], "no recording is left behind");
        }
        seen
    })
}

// ---- row: coding agents (the supervisor starts none in private mode) ----

/// A model that plans one `agents.run` call.
struct Plan(String);

#[async_trait::async_trait]
impl friday_investigation::LlmStrategyClient for Plan {
    async fn complete(&self, _prompt: &str) -> Result<String, String> {
        Ok(self.0.clone())
    }
}

fn agents_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        use friday_goal_execution::{Action, Capability, ExecutionContext, Tool};
        r.set_private(private);
        // The only agent program on this PATH is a stub that ends at once, so a
        // run that does start only fails and leaves its record (which holds the
        // task). The real agents are never started.
        let empty = r.root.join("stub-programs");
        std::fs::create_dir_all(&empty).unwrap();
        let stub = empty.join("opencode");
        std::fs::write(&stub, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let old_path = std::env::var_os("PATH");
        std::env::set_var("PATH", &empty);
        let folder = r.person.join("code");
        std::fs::create_dir_all(&folder).unwrap();
        let dir = r.state.join("agents");
        let plan = format!(
            r#"{{"op": "run", "agent": "opencode", "folder": "{}", "task": "add a README, note {}"}}"#,
            folder.display(),
            r.canary
        );
        let tool = friday_mobile::agent_runs::AgentsTool::new(Arc::new(Plan(plan)), dir.clone())
            .with_private(private_now(r));
        let action = Action::single(
            "have opencode add a README",
            Capability::Custom(friday_mobile::agent_runs::CAPABILITY.into()),
            "g1",
        );
        let result = tool
            .execute(&action, &ExecutionContext::for_goal("g1"))
            .await;
        // Let a started run write its record and fail.
        tokio::time::sleep(Duration::from_millis(500)).await;
        match old_path {
            Some(p) => std::env::set_var("PATH", p),
            None => std::env::remove_var("PATH"),
        }
        if private {
            assert!(
                result
                    .error
                    .clone()
                    .unwrap_or_default()
                    .contains("Private mode is on"),
                "{result:?}"
            );
            assert!(
                friday_mobile::agent_runs::list(&dir).is_empty(),
                "no run was recorded"
            );
        }
        Seen {
            outputs: vec![format!("{result:?}")],
            bodies: vec![],
        }
    })
}

// ---- rows: "show me where" (`ui.where`; the window's control names, from a fake accessibility bus) ----

/// What a password field is called in the fake tree: it must never reach a model.
const PASSWORD_NAME: &str = "Master passphrase zzpwfield";

/// Controls a model is shown only when the question's own words don't settle
/// it: one of them carries the canary in its name. Every read, of the list, of
/// a place or of a point, is counted, so a refusal can prove nothing was read.
/// A point at x = `POINT_OK` finds that control; at `POINT_SECRET`, a password field.
#[derive(Clone)]
struct CanaryControls {
    canary: String,
    reads: Arc<AtomicUsize>,
}

const POINT_OK: i32 = 10;
const POINT_SECRET: i32 = 20;

impl CanaryControls {
    fn new(canary: &str) -> Self {
        CanaryControls {
            canary: canary.to_string(),
            reads: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl friday_mobile::show_me::ControlSource for CanaryControls {
    async fn controls(&self) -> Option<Vec<friday_mobile::show_me::Control>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let c = |role: &str, name: &str, path: &str| friday_mobile::show_me::Control {
            path: path.into(),
            role: role.into(),
            name: name.into(),
            parent: "Toolbar".into(),
            parent_window: false,
            app: "app".into(),
        };
        Some(vec![
            c("Button", "Open", "0/1"),
            c("Button", &format!("Share {}", self.canary), "0/2"),
            c("Button", "Dark style", "0/3"),
            c("PasswordText", PASSWORD_NAME, "0/4"),
        ])
    }

    async fn locate(
        &self,
        _: &friday_mobile::show_me::Control,
    ) -> Result<friday_mobile::show_me::Bounds, String> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(friday_mobile::show_me::Bounds {
            x: 1,
            y: 2,
            width: 3,
            height: 4,
        })
    }

    async fn control_at(&self, x: i64, _y: i64) -> friday_mobile::show_me::PointAt {
        self.reads.fetch_add(1, Ordering::SeqCst);
        match x as i32 {
            POINT_OK => friday_mobile::show_me::PointAt::Found(friday_mobile::show_me::Pointed {
                text: friday_mobile::show_me::pointed_text(
                    "Button",
                    &format!("Share {}", self.canary),
                    Some(("ToolBar", "Main")),
                    &[],
                ),
                bounds: Some(friday_mobile::show_me::Bounds {
                    x: 1,
                    y: 2,
                    width: 3,
                    height: 4,
                }),
            }),
            POINT_SECRET => friday_mobile::show_me::PointAt::Secret,
            _ => friday_mobile::show_me::PointAt::Nothing,
        }
    }
}

/// A model that keeps every prompt it is sent.
#[derive(Clone, Default)]
struct PromptSeam(Arc<Mutex<Vec<String>>>);

#[async_trait::async_trait]
impl friday_mobile::context_read::ProviderSeam for PromptSeam {
    async fn send(&self, payload: &str) -> Result<String, String> {
        self.0.lock().unwrap().push(payload.to_string());
        Ok(r#"{"id":"c3","reason":"the theme switch"}"#.into())
    }
}

/// One reader over a window of `class` and the fake tree, with the go-ahead
/// given (the key press); `mode` is private mode (no local model) and `panic`
/// is `friday panic`.
fn show_me_reader(
    r: &Rig,
    class: &str,
    mode: bool,
    panic: bool,
) -> (
    friday_mobile::context_read::ScreenReader<
        friday_context_collector::FakeCommandRunner,
        PromptSeam,
    >,
    PromptSeam,
    CanaryControls,
) {
    use friday_context_collector::{window_command, ContextCollector, FakeCommandRunner};
    r.set_private(mode);
    if panic {
        std::fs::write(r.state.join("panic"), "").unwrap();
    }
    let win = window_command();
    let args: Vec<&str> = win.1.iter().map(String::as_str).collect();
    let json = format!(r#"{{"class":"{class}","title":"notes","at":[0,0],"size":[800,600]}}"#);
    let runner = FakeCommandRunner::new().script_stdout(&win.0, &args, json.as_bytes());
    let seam = PromptSeam::default();
    let controls = CanaryControls::new(&r.canary);
    let reader = friday_mobile::context_read::ScreenReader::new(
        ContextCollector::new(runner),
        seam.clone(),
        "fabric",
    )
    .with_controls(Arc::new(controls.clone()));
    reader.consent();
    (reader, seam, controls)
}

/// Asks "where's the night theme?" in a window of `class`; `private` is what the
/// row makes private: the window, private mode (no local model) or panic. A
/// private window and panic refuse before the tree is read at all; private mode
/// reads the names on this computer (a name that matches needs no model) and
/// refuses to ask one.
async fn where_run(r: &Rig, class: &str, mode: bool, panic: bool) -> Seen {
    use friday_mobile::show_me;
    let (reader, seam, controls) = show_me_reader(r, class, mode, panic);
    let (ok, result) = reader.where_result("where's the night theme").await;
    let bodies = seam.0.lock().unwrap().clone();
    let refused_why = if panic {
        Some(show_me::PANIC)
    } else if class == "keepassxc" {
        Some(show_me::PRIVATE_WINDOW)
    } else if mode {
        Some(show_me::PRIVATE_NO_LOCAL)
    } else {
        None
    };
    match refused_why {
        Some(why) => {
            assert!(!ok, "refused: {result}");
            assert_eq!(result["reason"], why, "the plain refusal");
            assert!(bodies.is_empty(), "nothing was sent: {bodies:?}");
            if mode && !panic && class != "keepassxc" {
                assert!(controls.reads() > 0, "the names are read on this computer");
            } else {
                assert_eq!(controls.reads(), 0, "nothing was read");
            }
        }
        None => {
            assert!(ok, "{result}");
            assert_eq!(result["name"], "Dark style");
        }
    }
    Seen {
        outputs: vec![result.to_string()],
        bodies,
    }
}

fn where_window_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    // `private` is the place: a password manager's window, or (the control) an editor.
    Box::pin(async move {
        where_run(r, if private { "keepassxc" } else { "gedit" }, false, false).await
    })
}

fn where_mode_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move { where_run(r, "gedit", private, false).await })
}

fn where_panic_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move { where_run(r, "gedit", false, private).await })
}

// ---- rows: a point ask (`context.read` with a click; `friday ask --point`) ----

/// Clicks the control at `x` in a window of `class` and asks about it. A
/// private window, private mode without a local model and panic refuse before
/// the tree is read; a normal window reads the one control and sends it.
async fn point_run(r: &Rig, class: &str, mode: bool, panic: bool) -> Seen {
    use friday_context_collector::ScreenRegion;
    use friday_mobile::context_read::ContextReadError;
    use friday_mobile::show_me;
    let (reader, seam, controls) = show_me_reader(r, class, mode, panic);
    let got = reader
        .ask_routed(
            Some("what does this do?"),
            Some(ScreenRegion::new(POINT_OK, 10, 1, 1)),
            &|_: &str| {},
            &|_: String| {},
        )
        .await;
    let bodies = seam.0.lock().unwrap().clone();
    if panic {
        assert!(
            matches!(&got, Err(ContextReadError::Refused(m)) if m == show_me::PANIC),
            "{got:?}"
        );
    } else if mode {
        assert!(
            matches!(&got, Err(ContextReadError::Refused(m)) if m == show_me::PRIVATE_NO_LOCAL),
            "{got:?}"
        );
    } else if class == "keepassxc" {
        assert!(
            matches!(got, Err(ContextReadError::PrivateWindow)),
            "{got:?}"
        );
    }
    let outputs = match &got {
        Ok((answer, _)) => {
            assert_eq!(bodies.len(), 1, "the one control went to the model");
            assert!(reader.anchor().is_some(), "and the place is known");
            vec![answer.clone()]
        }
        Err(e) => {
            assert_eq!(controls.reads(), 0, "nothing was read");
            assert!(bodies.is_empty(), "nothing was sent: {bodies:?}");
            // What the daemon tells the person: plain words.
            vec![friday_mobile::failures::plain_screen_error(e)]
        }
    };
    Seen { outputs, bodies }
}

fn point_window_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move {
        point_run(r, if private { "keepassxc" } else { "gedit" }, false, false).await
    })
}

fn point_mode_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move { point_run(r, "gedit", private, false).await })
}

fn point_panic_row(r: &Rig, private: bool) -> LocalBoxFuture<'_, Seen> {
    Box::pin(async move { point_run(r, "gedit", false, private).await })
}

/// The positive control, in a normal window: nothing is read without the
/// go-ahead; with it, a password field is never listed, named to the model or
/// pointed at, and a secret in another name is masked before it goes.
async fn a_normal_window_reads_masks_and_sends_only_after_consent() {
    use friday_context_collector::ScreenRegion;
    use friday_mobile::show_me;
    let r = rig("show-me-normal");

    // No go-ahead: no read and nothing sent.
    let (reader, seam, controls) = show_me_reader(&r, "gedit", false, false);
    reader.revoke();
    let (ok, result) = reader.where_result("where's the night theme").await;
    assert!(!ok && result["reason"] == show_me::NOT_OKAYED, "{result}");
    assert!(reader
        .ask_routed(
            None,
            Some(ScreenRegion::new(POINT_OK, 10, 1, 1)),
            &|_: &str| {},
            &|_: String| {}
        )
        .await
        .is_err());
    assert_eq!(controls.reads(), 0, "nothing was read without the go-ahead");
    assert!(seam.0.lock().unwrap().is_empty());

    // With it: the model sees the names, not the password field's.
    let (reader, seam, controls) = show_me_reader(&r, "gedit", false, false);
    let (ok, result) = reader.where_result("where's the night theme").await;
    assert!(ok, "{result}");
    assert!(controls.reads() > 0);
    let bodies = seam.0.lock().unwrap().clone();
    assert_eq!(bodies.len(), 1, "{bodies:?}");
    assert!(bodies[0].contains("Dark style"), "{}", bodies[0]);
    assert!(
        !bodies[0].contains("zzpwfield") && !bodies[0].contains("Master"),
        "a password field's name reached the model: {}",
        bodies[0]
    );

    // A question that names the password field is answered in words, not asked.
    let (reader, seam, _) = show_me_reader(&r, "gedit", false, false);
    let (ok, result) = reader.where_result("where's the master passphrase").await;
    assert!(!ok && result["reason"] == show_me::PASSWORD, "{result}");
    assert!(seam.0.lock().unwrap().is_empty());

    // Pointing at a password field sends nothing.
    let (reader, seam, _) = show_me_reader(&r, "gedit", false, false);
    let got = reader
        .ask_routed(
            Some("what is this?"),
            Some(ScreenRegion::new(POINT_SECRET, 10, 1, 1)),
            &|_: &str| {},
            &|_: String| {},
        )
        .await;
    assert!(got.is_err(), "{got:?}");
    assert!(seam.0.lock().unwrap().is_empty());

    // A secret in a control name is masked on its way out, by both.
    let key = format!("sk-{}", "a1B2c3D4e5F6g7H8i9J0k1L2");
    struct Keyed(String);
    #[async_trait::async_trait]
    impl show_me::ControlSource for Keyed {
        async fn controls(&self) -> Option<Vec<show_me::Control>> {
            let c = |name: String, path: &str| show_me::Control {
                path: path.into(),
                role: "Button".into(),
                name,
                parent: "Toolbar".into(),
                parent_window: false,
                app: "app".into(),
            };
            Some(vec![
                c("Open".into(), "0/1"),
                c(format!("Use {}", self.0), "0/2"),
            ])
        }
        async fn locate(&self, _: &show_me::Control) -> Result<show_me::Bounds, String> {
            Ok(show_me::Bounds {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            })
        }
        async fn control_at(&self, _: i64, _: i64) -> show_me::PointAt {
            show_me::PointAt::Found(show_me::Pointed {
                text: show_me::pointed_text("Button", &format!("Use {}", self.0), None, &[]),
                bounds: None,
            })
        }
    }
    let (reader, seam, _) = show_me_reader(&r, "gedit", false, false);
    let reader = reader.with_controls(Arc::new(Keyed(key.clone())));
    let _ = reader.where_result("where's the night theme").await;
    reader.consent();
    let _ = reader
        .ask_routed(
            Some("what is this?"),
            Some(ScreenRegion::new(POINT_OK, 10, 1, 1)),
            &|_: &str| {},
            &|_: String| {},
        )
        .await;
    let bodies = seam.0.lock().unwrap().clone();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    for b in &bodies {
        assert!(
            !b.contains(&key) && b.contains("[secret masked]"),
            "a secret in a name went out: {b}"
        );
    }
    let _ = std::fs::remove_dir_all(&r.root);
}

// ---- what no row drives, and why ----
//
// Nothing here is faked: these are the seams that need the network, a desktop
// or a running daemon.
//
// - Slack and Discord reads: there is no such subsystem on this branch.
// - The MCP guard: this branch has the MCP server (`friday-ctl mcp`, driven
//   by `mcp_row` for the tools that read FRIDAY's records) and the MCP
//   client (`mcp_servers`, which the goal runner calls only when private mode
//   is off, `goal_runner.rs`); the client's gate sits inside the goal runner,
//   which needs a daemon and a model to run, so only `tests/e2e/ask.sh`
//   reaches it. `friday_ask` over MCP is a goal for the same reason.
// - The real Telegram HTTP calls: `tests/chat_telegram.rs` drives them
//   against a fake Bot API; `telegram_row` uses a mock channel because the
//   private gate is above the transport.
// - IMAP and SMTP: reading mail needs the TLS fake in `mail_triage_run.rs`;
//   `mail_triage_row` and `mail_draft_row` drive the model stage and the
//   event spool, the places private mode decides. FRIDAY never sends mail.
//   The triage cache holds subject and sender on this computer in both
//   modes (a local file the person's own command wrote), so it is a planted
//   input here, not a sink.
// - Meeting notes made from live captions and the speaker program: the
//   diarizer needs its pinned download; `meeting_row` covers the recording
//   that outlives the moment private mode comes on.
// - The agent supervisor's rules for answering an agent's approval: they run
//   inside a live agent session; `agents_row` covers starting one.
// - The egress log and the action log: no row feeds them directly. Every
//   row's file search covers `egress.jsonl` and `actions.jsonl`, and two rows
//   do write to them (the digest to the action log, the Telegram bridge and
//   the research commands to the egress log), so a canary there would show.
// - Obsidian notes: the notes commands read local files and never consult
//   private mode (their output goes to the person or to a local model), so
//   `notes_row` plants the canary in the vault's private folder, which is the
//   boundary they do keep.
// - `friday report` (a bash command): `iso/friday/test/checks/cli.sh`.

// ---- the table and the test ----

#[tokio::test(flavor = "multi_thread")]
async fn a_canary_in_private_mode_reaches_no_subsystem() {
    let rows = [
        Row {
            name: "reflex",
            run: reflex_row,
            control: &[Sink::Files, Sink::Outputs],
        },
        Row {
            name: "reflex-panic",
            run: reflex_panic_row,
            control: &[Sink::Files, Sink::Outputs],
        },
        Row {
            name: "proposals",
            run: proposals_row,
            control: &[Sink::Files],
        },
        Row {
            name: "digest",
            run: digest_row,
            control: &[Sink::Outputs],
        },
        Row {
            name: "mail-triage",
            run: mail_triage_row,
            control: &[Sink::Bodies, Sink::Files],
        },
        Row {
            name: "mail-draft",
            run: mail_draft_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "forge",
            run: forge_row,
            control: &[Sink::Outputs],
        },
        Row {
            name: "notes",
            run: notes_row,
            control: &[Sink::Outputs],
        },
        Row {
            name: "caldav",
            run: caldav_row,
            control: &[Sink::Outputs],
        },
        Row {
            name: "telegram",
            run: telegram_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "mcp",
            run: mcp_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "research",
            run: research_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "meeting",
            run: meeting_row,
            control: &[Sink::Files],
        },
        Row {
            name: "agents",
            run: agents_row,
            control: &[Sink::Files],
        },
        Row {
            name: "where-window",
            run: where_window_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "where-mode",
            run: where_mode_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "where-panic",
            run: where_panic_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "point-window",
            run: point_window_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "point-mode",
            run: point_mode_row,
            control: &[Sink::Bodies],
        },
        Row {
            name: "point-panic",
            run: point_panic_row,
            control: &[Sink::Bodies],
        },
    ];
    for row in &rows {
        check(row).await;
    }
    a_normal_window_reads_masks_and_sends_only_after_consent().await;
}
