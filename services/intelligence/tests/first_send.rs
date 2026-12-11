//! First-send preview (`first-send-preview`): the first request to a new
//! provider host is held, shown, and sent only after the person says so.
//!
//! A fake provider speaks real HTTP to a recording server on loopback, but
//! reports a remote host (`api.example.test`) so the check treats it as new.
//! Every test takes the env lock: the switch, the config and the state folders
//! come from the environment.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use friday_intelligence::first_send::{self, Decision, Gate, RequestPreview};
use friday_intelligence::{
    with_hedged_answer, InferenceFabric, ModelCapability, ModelClient, ModelInfo, OpenAiProvider,
    Provider, RequestRequirements,
};

static ENV: Mutex<()> = Mutex::new(());

const KEY: &str = "sk-test-REALKEY0123456789WXYZ";

struct Rig {
    _lock: std::sync::MutexGuard<'static, ()>,
    root: std::path::PathBuf,
    cfg: std::path::PathBuf,
    state: std::path::PathBuf,
}

impl Rig {
    fn new(tag: &str, switch_on: bool) -> Rig {
        let lock = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("friday-fsp-it-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cfg = root.join("cfg").join("friday");
        let state = root.join("state").join("friday");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", root.join("cfg"));
        std::env::set_var("XDG_STATE_HOME", root.join("state"));
        // On Windows the config folder comes from APPDATA instead.
        std::env::set_var("APPDATA", root.join("cfg"));
        std::env::remove_var("FRIDAY_STATE_FILE");
        std::env::remove_var("FRIDAY_FEATURES_OFF");
        if switch_on {
            std::fs::write(cfg.join(first_send::SWITCH), "").unwrap();
        }
        Rig {
            _lock: lock,
            root,
            cfg,
            state,
        }
    }

    fn fabric(&self) -> InferenceFabric {
        let mut f = InferenceFabric::new();
        f.egress_log_path = self.root.join("egress.jsonl");
        f.fabric_dir = self.root.join("fabric");
        f.health_state_path = self.root.join("fabric").join("health.json");
        f
    }

    fn hosts_file(&self) -> std::path::PathBuf {
        self.state.join(first_send::HOSTS_FILE)
    }

    /// Every file under the rig, as text (the key and the preview must be in none).
    fn all_files(&self) -> String {
        fn walk(d: &std::path::Path, out: &mut String) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push_str(&String::from_utf8_lossy(
                        &std::fs::read(&p).unwrap_or_default(),
                    ));
                }
            }
        }
        let mut s = String::new();
        walk(&self.root, &mut s);
        s
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A recording HTTP server on loopback: the raw requests it was sent.
async fn server(delay_ms: u64, answer: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let len = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if body.len() >= len {
                            break;
                        }
                    }
                }
                log.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_string());
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                let body = format!(r#"{{"choices":[{{"message":{{"content":"{answer}"}}}}]}}"#);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
            });
        }
    });
    (base, seen)
}

/// A real OpenAI-compatible provider whose host, as the check sees it, is
/// `host` (so a loopback server stands in for a remote one).
struct Remote {
    inner: OpenAiProvider,
    host: &'static str,
}

fn remote(name: &str, base: &str, host: &'static str) -> Box<Remote> {
    Box::new(Remote {
        inner: OpenAiProvider {
            name: name.to_string(),
            base_url: base.to_string(),
            api_key: KEY.to_string(),
        },
        host,
    })
}

#[async_trait]
impl Provider for Remote {
    fn name(&self) -> &str {
        &self.inner.name
    }
    fn endpoint_host(&self) -> Option<String> {
        Some(self.host.to_string())
    }
    fn preview_request(
        &self,
        model_id: &str,
        prompt: &str,
        stream: bool,
        json: bool,
    ) -> Option<RequestPreview> {
        let mut p = self.inner.preview_request(model_id, prompt, stream, json)?;
        p.host = self.host.to_string();
        Some(p)
    }
    async fn complete(&self, m: &str, prompt: &str, json: bool) -> Result<String, String> {
        self.inner.complete(m, prompt, json).await
    }
    async fn check_health(&self) -> bool {
        true
    }
}

fn model(id: &str, provider: &str, latency_ms: u64, local: bool) -> ModelInfo {
    ModelInfo {
        id: id.to_string(),
        family: id.to_string(),
        provider: provider.to_string(),
        latency_ms,
        reliability: 1.0,
        capabilities: if local {
            vec![ModelCapability::Local]
        } else {
            vec![]
        },
        max_context: 8192,
        tier: None,
    }
}

/// A gate that answers as told and keeps what it was shown.
struct Says {
    answer: Decision,
    shown: Mutex<Vec<RequestPreview>>,
    asked: AtomicUsize,
}

impl Says {
    fn new(answer: Decision) -> Arc<Says> {
        Arc::new(Says {
            answer,
            shown: Mutex::new(Vec::new()),
            asked: AtomicUsize::new(0),
        })
    }
}

impl Gate for Says {
    fn decide(&self, req: &RequestPreview) -> Decision {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.shown.lock().unwrap().push(req.clone());
        self.answer.clone()
    }
}

fn as_gate(g: &Arc<Says>) -> Option<Arc<dyn Gate>> {
    Some(g.clone() as Arc<dyn Gate>)
}

#[tokio::test]
async fn the_first_request_is_held_shown_and_sent_only_after_send() {
    let rig = Rig::new("send", true);
    let (base, seen) = server(0, "pong").await;
    let mut fabric = rig.fabric();
    fabric.register_provider(remote("opencode", &base, "api.example.test"));
    fabric.register_model(model("m1", "opencode", 50, false));

    // Not allowed (held): nothing reaches the server, nothing is remembered,
    // and the ask ends with the held note.
    let hold = Says::new(Decision::Hold("held: ask the person".into()));
    let res = first_send::with_gate(as_gate(&hold), fabric.complete("hello there")).await;
    assert_eq!(res.unwrap_err(), "held: ask the person");
    assert_eq!(hold.asked.load(Ordering::SeqCst), 1);
    assert!(seen.lock().unwrap().is_empty(), "a held request was sent");
    assert!(!rig.hosts_file().exists());

    // Allowed: it is sent, once, and the host is remembered.
    let send = Says::new(Decision::Send);
    let res = first_send::with_gate(as_gate(&send), fabric.complete("hello there")).await;
    assert_eq!(res.unwrap(), "pong");
    assert_eq!(send.asked.load(Ordering::SeqCst), 1);
    assert_eq!(seen.lock().unwrap().len(), 1);

    // What was shown is the request that went out: same body, same address.
    let shown = send.shown.lock().unwrap()[0].clone();
    let raw = seen.lock().unwrap()[0].clone();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /v1/chat/completions"));
    let sent: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(shown.body, sent);
    assert_eq!(shown.body["messages"][0]["content"], "hello there");
    assert_eq!(shown.method, "POST");
    assert!(shown.url.ends_with("/v1/chat/completions"));

    // Remembered: host and first-seen time, no content.
    let hosts = std::fs::read_to_string(rig.hosts_file()).unwrap();
    assert!(hosts.contains("api.example.test") && hosts.contains("opencode"));
    assert!(hosts.contains("first_seen"));
    assert!(!hosts.contains("hello there") && !hosts.contains("REALKEY"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(rig.hosts_file())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // A second ask is not previewed: the gate is not asked, the request goes.
    let again = Says::new(Decision::Hold("must not be asked".into()));
    let res = first_send::with_gate(as_gate(&again), fabric.complete("second")).await;
    assert_eq!(res.unwrap(), "pong");
    assert_eq!(again.asked.load(Ordering::SeqCst), 0);
    assert_eq!(seen.lock().unwrap().len(), 2);

    // The real key and the prompt are in no file FRIDAY wrote.
    let files = rig.all_files();
    assert!(
        !files.contains(KEY) && !files.contains("REALKEY"),
        "a key was written"
    );
    assert!(
        !files.contains("hello there"),
        "the preview's prompt was written"
    );
}

#[tokio::test]
async fn the_preview_masks_keys_to_their_last_four() {
    let rig = Rig::new("mask", true);
    let (base, seen) = server(0, "pong").await;
    let mut fabric = rig.fabric();
    fabric.register_provider(remote("opencode", &base, "api.example.test"));
    fabric.register_model(model("m1", "opencode", 50, false));

    let send = Says::new(Decision::Send);
    first_send::with_gate(as_gate(&send), fabric.complete("hi"))
        .await
        .unwrap();
    // The real request did carry the key; the preview must not.
    assert!(seen.lock().unwrap()[0].contains(KEY));
    let shown = send.shown.lock().unwrap()[0].clone();
    let text = shown.render();
    assert!(!text.contains(KEY) && !text.contains("REALKEY"), "{text}");
    assert!(text.contains("authorization: Bearer ****WXYZ"), "{text}");
    assert!(!format!("{shown:?}").contains("REALKEY"));
    assert!(!rig.all_files().contains("REALKEY"));
}

#[tokio::test]
async fn nobody_to_ask_skips_the_provider_and_falls_through() {
    let rig = Rig::new("skip", true);
    let (new_base, new_seen) = server(0, "from-new").await;
    let (old_base, old_seen) = server(0, "from-old").await;
    let mut fabric = rig.fabric();
    // The new host ranks first; the other one is allowed already.
    fabric.register_provider(remote("opencode", &new_base, "new.example.test"));
    fabric.register_model(model("m1", "opencode", 10, false));
    fabric.register_provider(remote("kilo", &old_base, "old.example.test"));
    fabric.register_model(model("m2", "kilo", 900, false));
    first_send::remember_in(&rig.state, "kilo", "old.example.test");

    // An agent, a mission or a pipe: no gate at all.
    let res = fabric.complete("a secret question").await;
    assert_eq!(res.unwrap(), "from-old");
    assert!(
        new_seen.lock().unwrap().is_empty(),
        "the new host was sent to"
    );
    assert_eq!(old_seen.lock().unwrap().len(), 1);
    // The skip is on the routing trail, as a failure would be.
    let d = fabric.last_decision().unwrap();
    assert!(d
        .failures
        .iter()
        .any(|f| f.error == "not sent: the first request to new.example.test needs your look"));
    // And it was not remembered.
    assert!(!first_send::known_in(
        &rig.state,
        "opencode",
        "new.example.test"
    ));

    // With only the new host, the ask fails and says why.
    let mut only = rig.fabric();
    only.register_provider(remote("opencode", &new_base, "new.example.test"));
    only.register_model(model("m1", "opencode", 10, false));
    let err = only.complete("a secret question").await.unwrap_err();
    assert!(
        err.contains("not sent: the first request to new.example.test needs your look"),
        "{err}"
    );
    assert!(new_seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_local_engine_on_loopback_is_never_previewed() {
    let rig = Rig::new("loop", true);
    let (base, seen) = server(0, "local-pong").await;
    let mut fabric = rig.fabric();
    // A real OpenAI-compatible provider on 127.0.0.1: its own host, unmasked.
    fabric.register_provider(Box::new(OpenAiProvider {
        name: "llamacpp".to_string(),
        base_url: base,
        api_key: String::new(),
    }));
    fabric.register_model(model("local", "llamacpp", 10, true));

    let gate = Says::new(Decision::Hold("must not be asked".into()));
    let res = first_send::with_gate(
        as_gate(&gate),
        fabric.complete_with(&RequestRequirements::default(), "hi"),
    )
    .await;
    assert_eq!(res.unwrap(), "local-pong");
    assert_eq!(gate.asked.load(Ordering::SeqCst), 0);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(!rig.hosts_file().exists());
    // Without a gate too (an agent's ask on a local engine still works).
    assert_eq!(
        fabric
            .complete_with(&RequestRequirements::default(), "hi again")
            .await
            .unwrap(),
        "local-pong"
    );
}

#[tokio::test]
async fn with_the_switch_off_nothing_changes() {
    let rig = Rig::new("off", false);
    let (base, seen) = server(0, "pong").await;
    let mut fabric = rig.fabric();
    fabric.register_provider(remote("opencode", &base, "api.example.test"));
    fabric.register_model(model("m1", "opencode", 50, false));

    // No gate and a new host: sent, exactly as before the feature.
    assert_eq!(fabric.complete("hi").await.unwrap(), "pong");
    // A gate that would hold is never asked.
    let gate = Says::new(Decision::Hold("must not be asked".into()));
    let res = first_send::with_gate(as_gate(&gate), fabric.complete("hi")).await;
    assert_eq!(res.unwrap(), "pong");
    assert_eq!(gate.asked.load(Ordering::SeqCst), 0);
    assert_eq!(seen.lock().unwrap().len(), 2);
    assert!(!rig.hosts_file().exists());
    // `features-off` turns an opted-in switch off too.
    std::fs::write(rig.cfg.join(first_send::SWITCH), "").unwrap();
    std::fs::write(rig.cfg.join("features-off"), "first-send-preview\n").unwrap();
    assert_eq!(fabric.complete("hi").await.unwrap(), "pong");
    assert!(!rig.hosts_file().exists());
}

#[tokio::test]
async fn the_hedge_never_races_a_host_nobody_looked_at() {
    let rig = Rig::new("hedge", true);
    // The first provider is allowed already but slow; the second is new and fast.
    let (slow_base, slow_seen) = server(2600, "from-slow").await;
    let (fast_base, fast_seen) = server(0, "from-fast").await;
    let build = |rig: &Rig| {
        let mut f = rig.fabric();
        f.register_provider(remote("opencode", &slow_base, "slow.example.test"));
        f.register_model(model("m1", "opencode", 50, false));
        f.register_provider(remote("kilo", &fast_base, "fast.example.test"));
        f.register_model(model("m2", "kilo", 100, false));
        f
    };
    first_send::remember_in(&rig.state, "opencode", "slow.example.test");

    // The hedge would fire after 1.5 s and ask the new host: it must not.
    let fabric = build(&rig);
    let (res, hedge) =
        with_hedged_answer(fabric.complete_with(&RequestRequirements::default(), "hello")).await;
    assert_eq!(res.unwrap(), "from-slow");
    assert_eq!(hedge, None);
    assert!(
        fast_seen.lock().unwrap().is_empty(),
        "the hedge sent a first request"
    );
    assert!(!first_send::known_in(
        &rig.state,
        "kilo",
        "fast.example.test"
    ));

    // The control: once that host is allowed, the same race does hedge, so the
    // check above could have seen a hedged request.
    first_send::remember_in(&rig.state, "kilo", "fast.example.test");
    let fabric = build(&rig);
    let (res, hedge) =
        with_hedged_answer(fabric.complete_with(&RequestRequirements::default(), "hello")).await;
    assert_eq!(res.unwrap(), "from-fast");
    assert!(hedge.is_some_and(|h| h.second_won));
    assert_eq!(fast_seen.lock().unwrap().len(), 1);
    assert_eq!(slow_seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_held_request_in_a_goal_is_not_remembered_and_a_screenshot_is_listed_not_shown() {
    let rig = Rig::new("shot", true);
    let (base, _seen) = server(0, "pong").await;
    let mut fabric = rig.fabric();
    fabric.register_provider(remote("opencode", &base, "api.example.test"));
    fabric.register_model(model("m1", "opencode", 50, false));
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let prompt =
        format!("SCREEN_CAPTURE mime=image/png data={png} bytes=70\nQUESTION: what is this");
    let hold = Says::new(Decision::Hold("held".into()));
    let _ = first_send::with_gate(as_gate(&hold), fabric.complete(&prompt)).await;
    let shown = hold.shown.lock().unwrap()[0].render();
    assert!(!shown.contains(png), "the image bytes were shown");
    assert!(
        shown.contains("Attachments sent with it:") && shown.contains("image/png"),
        "{shown}"
    );
    assert!(!rig.hosts_file().exists());
}
