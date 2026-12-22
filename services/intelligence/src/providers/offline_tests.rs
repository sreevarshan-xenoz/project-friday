//! A model call that found nothing to connect to is not repeated by the rest of
//! the same ask; a new ask starts fresh (offline fails fast).

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const NO_CONNECTION: &str =
    "HTTP request failed: error sending request for url (http://192.0.2.1/v1/chat/completions) (could not connect)";

#[derive(Clone, Copy)]
enum Answer {
    NoConnection,
    HttpError,
    Ok,
}

struct Endpoint {
    name: &'static str,
    calls: Arc<AtomicUsize>,
    answer: Arc<Mutex<Answer>>,
}

#[async_trait]
impl Provider for Endpoint {
    fn name(&self) -> &str {
        self.name
    }
    async fn complete(&self, _m: &str, _p: &str, _j: bool) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match *self.answer.lock().unwrap() {
            Answer::NoConnection => Err(NO_CONNECTION.to_string()),
            Answer::HttpError => Err("Provider returned error status 500: oops".to_string()),
            Answer::Ok => Ok("an answer".to_string()),
        }
    }
    async fn check_health(&self) -> bool {
        true
    }
}

struct Net {
    fabric: InferenceFabric,
    calls: Vec<Arc<AtomicUsize>>,
    answers: Vec<Arc<Mutex<Answer>>>,
}

impl Net {
    fn new(names: &[&'static str], first: Answer) -> Self {
        let mut fabric = InferenceFabric::new();
        fabric.egress_log_path =
            std::env::temp_dir().join(format!("friday-offline-{}.jsonl", uuid::Uuid::new_v4()));
        let (mut calls, mut answers) = (Vec::new(), Vec::new());
        for (i, name) in names.iter().enumerate() {
            let c = Arc::new(AtomicUsize::new(0));
            let a = Arc::new(Mutex::new(first));
            fabric.register_provider(Box::new(Endpoint {
                name,
                calls: c.clone(),
                answer: a.clone(),
            }));
            fabric.register_model(ModelInfo {
                id: format!("m{i}"),
                family: format!("m{i}"),
                provider: name.to_string(),
                latency_ms: 50 + i as u64,
                reliability: 1.0,
                capabilities: if name.starts_with("local") {
                    vec![ModelCapability::Local]
                } else {
                    vec![]
                },
                max_context: 4096,
                tier: None,
            });
            calls.push(c);
            answers.push(a);
        }
        Net {
            fabric,
            calls,
            answers,
        }
    }
    fn attempts(&self) -> Vec<usize> {
        self.calls
            .iter()
            .map(|c| c.load(Ordering::SeqCst))
            .collect()
    }
    async fn step(&self) -> Result<String, String> {
        self.fabric
            .complete_with(&RequestRequirements::default(), "a question")
            .await
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.fabric.egress_log_path);
    }
}

#[test]
fn only_a_failed_connection_counts_as_not_connected() {
    assert!(not_connected(NO_CONNECTION));
    // Something answered, or the connection was made first.
    assert!(!not_connected(
        "Provider returned error status 429: slow down"
    ));
    assert!(!not_connected(
        "HTTP request failed: error sending request for url (http://x)"
    ));
    assert!(!not_connected("request timed out after 20s"));
    // A gateway's error body can say "connection refused" about its own upstream.
    assert!(!not_connected(
        "Provider returned error status 502: upstream connection refused"
    ));
}

/// The real errors of a real client: refused, name not resolved and connect
/// timeout are "could not connect"; a server that takes the request and never
/// answers, or hangs up, is not.
#[tokio::test]
async fn each_kind_of_transport_error_is_told_apart() {
    let client = |connect_ms: u64, total_ms: u64| {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_millis(connect_ms))
            .timeout(std::time::Duration::from_millis(total_ms))
            .build()
            .unwrap()
    };
    let say = |e: reqwest::Error| transport_error("HTTP request failed", &e);

    // Refused: a port nobody listens on.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let refused = client(2000, 4000)
        .post(format!("http://127.0.0.1:{port}/v1"))
        .send()
        .await
        .map_err(say)
        .unwrap_err();
    assert!(not_connected(&refused), "{refused}");

    // A name that does not resolve.
    let no_name = client(2000, 4000)
        .post("http://friday-no-such-host.invalid/v1")
        .send()
        .await
        .map_err(say)
        .unwrap_err();
    assert!(not_connected(&no_name), "{no_name}");

    // A connect that never completes (a documentation address): no route or a timeout.
    let nowhere = client(300, 2000)
        .post("http://192.0.2.1/v1")
        .send()
        .await
        .map_err(say)
        .unwrap_err();
    assert!(not_connected(&nowhere), "{nowhere}");

    // Connected, never answered: a timeout after the connection was made.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", silent.local_addr().unwrap());
    let hold = tokio::spawn(async move {
        let _conn = silent.accept().await;
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    });
    let stalled = client(2000, 300)
        .post(&url)
        .send()
        .await
        .map_err(say)
        .unwrap_err();
    assert!(!not_connected(&stalled), "{stalled}");
    hold.abort();

    // Connected, then hung up without an answer.
    let hangup = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", hangup.local_addr().unwrap());
    tokio::spawn(async move {
        let (conn, _) = hangup.accept().await.unwrap();
        drop(conn);
    });
    let cut = client(2000, 2000)
        .post(&url)
        .send()
        .await
        .map_err(say)
        .unwrap_err();
    assert!(!not_connected(&cut), "{cut}");
}

#[tokio::test]
async fn the_rest_of_an_ask_does_not_retry_what_could_not_be_connected_to() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["local", "opencode", "kilo"], Answer::NoConnection);
    let (first, second, third) = with_ask_reach(async {
        let first = net.step().await;
        let after_first = net.attempts();
        assert_eq!(after_first, vec![1, 1, 1], "the first step tries each once");
        (first, net.step().await, net.step().await)
    })
    .await;
    let first = first.unwrap_err();
    assert!(
        first.starts_with("All candidates failed (3 tried)"),
        "{first}"
    );
    assert_eq!(second.unwrap_err(), first, "the same message as the first");
    assert_eq!(third.unwrap_err(), first);
    assert_eq!(
        net.attempts(),
        vec![1, 1, 1],
        "no attempt after the first step"
    );
}

#[tokio::test]
async fn a_new_ask_tries_again() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["local", "opencode"], Answer::NoConnection);
    with_ask_reach(async {
        let _ = net.step().await;
    })
    .await;
    with_ask_reach(async {
        let _ = net.step().await;
    })
    .await;
    assert_eq!(net.attempts(), vec![2, 2]);
}

#[tokio::test]
async fn a_provider_that_answered_in_any_way_keeps_todays_behaviour() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["opencode", "kilo"], Answer::NoConnection);
    *net.answers[1].lock().unwrap() = Answer::HttpError;
    with_ask_reach(async {
        let _ = net.step().await;
        let _ = net.step().await;
    })
    .await;
    assert_eq!(
        net.attempts(),
        vec![2, 2],
        "one answered with an error: both tried again"
    );
}

#[tokio::test]
async fn a_provider_not_tried_before_is_still_tried() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["opencode", "kilo"], Answer::NoConnection);
    *net.answers[1].lock().unwrap() = Answer::Ok;
    let only_first = vec!["opencode".to_string()];
    let got = with_ask_reach(async {
        let one = net
            .fabric
            .complete_with_among(&RequestRequirements::default(), &only_first, "q", None)
            .await;
        assert!(one.is_err());
        // The next step may use any provider: the one that was unreachable is skipped.
        net.step().await
    })
    .await;
    assert_eq!(got.unwrap(), "an answer");
    assert_eq!(net.attempts(), vec![1, 1]);
}

#[tokio::test]
async fn with_the_switch_off_every_step_tries_every_provider() {
    let _env = features_off_for_test(Some("fast-fail-chain"));
    let net = Net::new(&["local", "opencode"], Answer::NoConnection);
    with_ask_reach(async {
        let _ = net.step().await;
        let _ = net.step().await;
    })
    .await;
    assert_eq!(net.attempts(), vec![2, 2]);
}

/// The hardest case: every circuit is open from the offline asks and the one
/// that would be probed first is the local server, which is still down. The
/// hosted providers are back, so the ask must still be answered.
#[tokio::test]
async fn open_circuits_do_not_hide_a_provider_that_is_back() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["local", "opencode", "kilo"], Answer::NoConnection);
    {
        let mut circuits = net.fabric.circuits.lock().unwrap();
        for (name, rest_secs) in [("local", 1), ("opencode", 5), ("kilo", 6)] {
            let cb = circuits.get_mut(name).unwrap();
            cb.state = CircuitState::Open;
            cb.failures = 3;
            cb.last_failure = Some(Instant::now());
            cb.resting_until = Some(Instant::now() + std::time::Duration::from_secs(rest_secs));
        }
    }
    *net.answers[1].lock().unwrap() = Answer::Ok;
    *net.answers[2].lock().unwrap() = Answer::Ok;
    let got = with_ask_reach(net.step()).await;
    assert_eq!(got.as_deref(), Ok("an answer"), "{got:?}");
}

/// A second model of a provider that could not be connected to is at the same
/// address: it is not tried; one that answered badly has its other models tried.
#[tokio::test]
async fn another_model_of_an_unreachable_provider_is_not_tried() {
    let _env = features_off_for_test(None);
    let mut net = Net::new(&["opencode", "kilo"], Answer::NoConnection);
    for (i, provider) in ["opencode", "kilo"].into_iter().enumerate() {
        net.fabric.register_model(ModelInfo {
            id: format!("second{i}"),
            family: format!("second{i}"),
            provider: provider.to_string(),
            latency_ms: 90 + i as u64,
            reliability: 1.0,
            capabilities: vec![],
            max_context: 4096,
            tier: None,
        });
    }
    let err = net.step().await.unwrap_err();
    assert!(err.starts_with("All candidates failed (2 tried)"), "{err}");
    assert_eq!(net.attempts(), vec![1, 1]);

    // One that answered badly: its other model is still tried.
    let mut bad = Net::new(&["opencode"], Answer::HttpError);
    bad.fabric.register_model(ModelInfo {
        id: "second".to_string(),
        family: "second".to_string(),
        provider: "opencode".to_string(),
        latency_ms: 90,
        reliability: 1.0,
        capabilities: vec![],
        max_context: 4096,
        tier: None,
    });
    let _ = bad.step().await;
    assert_eq!(bad.attempts(), vec![2]);
}

/// The memory lives 10 s: a step 5 s after is skipped, one 11 s after tries
/// again (a long job whose network dropped for a moment goes on).
#[tokio::test]
async fn the_memory_is_short_lived() {
    let _env = features_off_for_test(None);
    let now = Arc::new(Mutex::new(Instant::now()));
    let clock_now = now.clone();
    let mut net = Net::new(&["opencode", "kilo"], Answer::NoConnection);
    net.fabric
        .set_clock(Arc::new(move || *clock_now.lock().unwrap()));
    let later = |secs: u64| *now.lock().unwrap() += std::time::Duration::from_secs(secs);
    with_ask_reach(async {
        assert!(net.step().await.is_err());
        assert_eq!(net.attempts(), vec![1, 1]);
        later(5);
        assert!(net.step().await.is_err());
        assert_eq!(net.attempts(), vec![1, 1], "5 s after: skipped");
        // The network comes back for a long job.
        *net.answers[0].lock().unwrap() = Answer::Ok;
        later(6);
        assert_eq!(net.step().await.as_deref(), Ok("an answer"), "11 s after");
        assert_eq!(net.attempts()[0], 2);
        // And it goes on: later steps are asked normally.
        assert_eq!(net.step().await.as_deref(), Ok("an answer"));
    })
    .await;
}

/// A server that connects and then breaks TLS, and a proxy that answers 407:
/// both are answers (today's behaviour), not "could not connect".
#[tokio::test]
async fn a_tls_failure_and_a_proxy_that_answers_are_not_could_not_connect() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let say = |e: reqwest::Error| {
        use std::error::Error;
        let mut chain = vec![e.to_string()];
        let mut next = e.source();
        while let Some(c) = next {
            chain.push(c.to_string());
            next = c.source();
        }
        (transport_error("HTTP request failed", &e), chain)
    };
    // Accepts, then answers the TLS hello with plain text.
    let tls = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}/v1", tls.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut conn, _) = tls.accept().await.unwrap();
        let mut hello = [0u8; 512];
        let _ = conn.read(&mut hello).await;
        let _ = conn
            .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\nnot tls")
            .await;
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let (broken_tls, chain) = say(client.post(&url).send().await.unwrap_err());
    assert!(!not_connected(&broken_tls), "{broken_tls} / {chain:?}");

    // A proxy that answers the CONNECT with 407.
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut conn, _) = proxy.accept().await.unwrap();
        let mut req = [0u8; 1024];
        let _ = conn.read(&mut req).await;
        let _ = conn
            .write_all(
                b"HTTP/1.1 407 Proxy Authentication Required\r\n\
                  Proxy-Authenticate: Basic realm=\"x\"\r\nContent-Length: 0\r\n\r\n",
            )
            .await;
    });
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(&proxy_url).unwrap())
        .build()
        .unwrap();
    let (denied, chain) = say(client
        .post("https://example.invalid/v1")
        .send()
        .await
        .unwrap_err());
    assert!(!not_connected(&denied), "{denied} / {chain:?}");

    // A proxy that is not there is not connected to.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{port}")).unwrap())
        .build()
        .unwrap();
    let (dead, chain) = say(client
        .post("https://example.invalid/v1")
        .send()
        .await
        .unwrap_err());
    assert!(not_connected(&dead), "{dead} / {chain:?}");
}

/// Every circuit open, each resting for `secs[i]` more seconds.
fn open_all(net: &Net, names: &[&str], secs: &[u64]) {
    let mut circuits = net.fabric.circuits.lock().unwrap();
    for (name, rest) in names.iter().zip(secs) {
        let cb = circuits.get_mut(*name).unwrap();
        cb.state = CircuitState::Open;
        cb.failures = 3;
        cb.last_failure = Some(Instant::now());
        cb.resting_until = Some(Instant::now() + std::time::Duration::from_secs(*rest));
    }
}

fn state_of(net: &Net, name: &str) -> CircuitState {
    net.fabric.circuits.lock().unwrap().get(name).unwrap().state
}

/// The second probe is tried only if the first failed: a local server that
/// answers leaves the hosted provider's circuit exactly as it was.
#[tokio::test]
async fn the_second_probe_is_promoted_only_if_the_first_failed() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["local", "opencode"], Answer::NoConnection);
    open_all(&net, &["local", "opencode"], &[1, 5]);
    *net.answers[0].lock().unwrap() = Answer::Ok;
    assert_eq!(net.step().await.as_deref(), Ok("an answer"));
    assert_eq!(net.attempts(), vec![1, 0]);
    assert_eq!(state_of(&net, "opencode"), CircuitState::Open);

    // Had the first probe failed, the second is promoted and tried.
    let net = Net::new(&["local", "opencode"], Answer::NoConnection);
    open_all(&net, &["local", "opencode"], &[1, 5]);
    *net.answers[1].lock().unwrap() = Answer::Ok;
    assert_eq!(net.step().await.as_deref(), Ok("an answer"));
    assert_eq!(net.attempts(), vec![1, 1]);
}

static PRIVATE_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn private_now() -> bool {
    PRIVATE_NOW.load(Ordering::SeqCst)
}

/// Private mode turned on while the circuits were open: no hosted provider is
/// probed, promoted or logged as a probe (the local one still is).
#[tokio::test]
async fn private_mode_turned_on_at_run_time_never_probes_a_hosted_provider() {
    let _env = features_off_for_test(None);
    let mut net = Net::new(&["local", "opencode", "kilo"], Answer::NoConnection);
    net.fabric.private_probe = Some(private_now);
    open_all(&net, &["local", "opencode", "kilo"], &[5, 1, 2]);
    PRIVATE_NOW.store(true, Ordering::SeqCst);
    let err = net.step().await.unwrap_err();
    PRIVATE_NOW.store(false, Ordering::SeqCst);
    assert!(!err.is_empty());
    assert_eq!(
        net.attempts(),
        vec![1, 0, 0],
        "only the local server was tried"
    );
    assert_eq!(state_of(&net, "opencode"), CircuitState::Open);
    assert_eq!(state_of(&net, "kilo"), CircuitState::Open);
}

/// A hosted model resting as tools-only is not a probe either.
#[tokio::test]
async fn a_resting_tools_only_model_is_not_probed() {
    let _env = features_off_for_test(None);
    let net = Net::new(&["local", "toolshost"], Answer::NoConnection);
    open_all(&net, &["local", "toolshost"], &[5, 1]);
    TOOLS_ONLY_MODELS
        .lock()
        .unwrap()
        .insert("toolshost/m1".to_string(), Instant::now());
    let _ = net.step().await;
    TOOLS_ONLY_MODELS.lock().unwrap().remove("toolshost/m1");
    assert_eq!(net.attempts(), vec![1, 0]);
    assert_eq!(state_of(&net, "toolshost"), CircuitState::Open);
}
