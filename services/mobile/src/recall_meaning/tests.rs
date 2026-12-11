use super::*;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

fn tmp() -> PathBuf {
    std::env::temp_dir()
        .join(format!("friday-recall-meaning-{}", uuid::Uuid::new_v4()))
        .join("recall.jsonl")
}

fn seen(ts: i64, app: &str, text: &str) -> Seen {
    Seen {
        ts,
        app: app.into(),
        title: "t".into(),
        text: text.into(),
    }
}

/// A made-up embedding with three axes: memory trouble, errors, the rest.
fn axes(text: &str) -> Vec<f32> {
    let t = text.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| t.contains(w)) as u8 as f32;
    vec![
        has(&["oom", "memory", "exhaust"]),
        has(&["error", "e0425"]),
        0.2,
    ]
}

/// A fake Ollama on loopback: its models, and an embedding for every text
/// asked for. Records each request as `"<method> <path> <body>"`.
struct Fake {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn start(models: &[&str]) -> Fake {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let tags = serde_json::json!({"models": models.iter().map(|m| serde_json::json!({"name": m, "size": 1})).collect::<Vec<_>>()})
            .to_string();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let body_at = loop {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break None;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(p + 4);
                    }
                };
                let Some(at) = body_at else { continue };
                let head = String::from_utf8_lossy(&buf[..at]).to_string();
                let want: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse().unwrap_or(0))
                    })
                    .unwrap_or(0);
                while buf.len() < at + want {
                    let n = s.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let body = String::from_utf8_lossy(&buf[at..]).to_string();
                let mut first = head.lines().next().unwrap_or("").split_whitespace();
                let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
                log.lock().unwrap().push(format!("{method} {path} {body}"));
                let reply = if path == "/api/tags" {
                    tags.clone()
                } else {
                    let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                    let rows: Vec<Vec<f32>> = v["input"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|t| axes(t.as_str().unwrap_or("")))
                        .collect();
                    serde_json::json!({"embeddings": rows}).to_string()
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
            }
        });
        Fake { url, seen }
    }

    fn requests(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }

    fn embedded_texts(&self) -> usize {
        self.requests()
            .iter()
            .filter(|r| r.starts_with("POST /api/embed"))
            .count()
    }
}

fn env(url: &str) -> Env {
    Env {
        on: true,
        private: false,
        panic: false,
        available_mb: Some(8000),
        url: url.to_string(),
    }
}

/// Three looks: one whose words the question lacks but whose meaning fits,
/// one error, and one about something else.
fn fixture() -> PathBuf {
    let p = tmp();
    recall::add(
        &p,
        seen(
            100,
            "kitty",
            "oom-killer invoked: Killed process 4242 (firefox)",
        ),
    )
    .unwrap();
    recall::add(
        &p,
        seen(
            200,
            "kitty",
            "error[E0425]: cannot find value `cfg` in this scope",
        ),
    )
    .unwrap();
    recall::add(&p, seen(300, "firefox", "Pasta recipes for a quiet Sunday")).unwrap();
    p
}

const NOW: i64 = 400;

#[test]
fn bm25_puts_the_exact_error_text_first() {
    let p = tmp();
    recall::add(
        &p,
        seen(
            100,
            "kitty",
            "error: cannot find the linker `cc`; value of PATH is unset",
        ),
    )
    .unwrap();
    recall::add(
        &p,
        seen(
            200,
            "kitty",
            "error[E0425]: cannot find value `cfg` in this scope",
        ),
    )
    .unwrap();
    recall::add(
        &p,
        seen(
            300,
            "firefox",
            "How to find a value in a Python list, an error FAQ",
        ),
    )
    .unwrap();
    let found = local_docs::passages_at(
        "error[E0425]: cannot find value `cfg` in this scope",
        &recall::index(&p, 400).1,
    );
    assert!(!found.is_empty());
    let (looks, _) = recall::index(&p, 400);
    assert!(looks[found[0].0].text.contains("E0425"), "{found:?}");
    assert!(found[0].1.text.contains("E0425"));
}

#[test]
fn fusion_is_reciprocal_rank_with_k_60_and_each_look_once() {
    // words: 5, 7; meaning: 7, 9, 5. 7 = 1/62 + 1/61; 5 = 1/61 + 1/63; 9 = 1/62.
    let f = fuse(&[5, 7], &[7, 9, 5]);
    assert_eq!(
        f,
        [(7, Via::Both), (5, Via::Both), (9, Via::Meaning)],
        "{f:?}"
    );
    assert_eq!(fuse(&[3, 1], &[]), [(3, Via::Words), (1, Via::Words)]);
    assert_eq!(fuse(&[], &[2]), [(2, Via::Meaning)]);
    // A tie goes to the newer look (the smaller number).
    assert_eq!(fuse(&[4], &[2]), [(2, Via::Meaning), (4, Via::Words)]);
}

#[tokio::test]
async fn meaning_finds_what_words_miss_and_says_how() {
    let p = fixture();
    let fake = Fake::start(&["llama3:8b", "nomic-embed-text:latest"]);
    let q = "why did my machine run low on exhaustion";
    // Words alone find nothing for this question.
    assert!(recall::search(&p, NOW, q).is_empty());
    let (hits, state) = search(&p, NOW, q, &env(&fake.url)).await;
    assert_eq!(state, Meaning::Used("nomic-embed-text:latest".into()));
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].via, Via::Meaning);
    assert!(hits[0].excerpt.text.contains("oom-killer"));
    assert!(hits[0].excerpt.source.starts_with("kitty — t"));

    // An error question: the error look is found by words and by meaning.
    let (hits, _) = search(
        &p,
        NOW,
        "what was that cannot find value error?",
        &env(&fake.url),
    )
    .await;
    assert_eq!(hits[0].via, Via::Both, "{hits:?}");
    assert!(hits[0].excerpt.text.contains("E0425"));
}

#[tokio::test]
async fn vectors_are_made_once_kept_owner_only_and_hold_no_text() {
    let p = fixture();
    let fake = Fake::start(&["all-minilm"]);
    search(&p, NOW, "anything about exhaustion", &env(&fake.url)).await;
    let first = fake.embedded_texts();
    // One request for the question, one batch for the three looks.
    assert_eq!(first, 2, "{:?}", fake.requests());
    let file = vectors_file(&p);
    let bytes = std::fs::read(&file).unwrap();
    assert!(bytes.starts_with(b"FRV1"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(!text.contains("oom-killer") && !text.contains("firefox"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // The second search embeds only the question again.
    search(&p, NOW, "anything about exhaustion", &env(&fake.url)).await;
    assert_eq!(fake.embedded_texts(), first + 1);
    // A new look gets its vector when the watcher saves it.
    recall::add(&p, seen(350, "kitty", "OOM again")).unwrap();
    refresh(&p, NOW, &env(&fake.url)).await;
    assert_eq!(fake.embedded_texts(), first + 2);
    assert_eq!(load(&file, "all-minilm").rows.len(), 4);
}

#[tokio::test]
async fn at_most_fifty_looks_get_a_vector_per_call_and_gone_looks_lose_theirs() {
    let p = tmp();
    for i in 0..60 {
        recall::add(&p, seen(100 + i, "kitty", &format!("note number {i}"))).unwrap();
    }
    let fake = Fake::start(&["nomic-embed-text"]);
    refresh(&p, 200, &env(&fake.url)).await;
    assert_eq!(load(&vectors_file(&p), "nomic-embed-text").rows.len(), 50);
    refresh(&p, 200, &env(&fake.url)).await;
    assert_eq!(load(&vectors_file(&p), "nomic-embed-text").rows.len(), 60);
    // The keep runs out for the older looks: their vectors go with them.
    refresh(&p, 100 + 30 + recall::KEEP_SECS, &env(&fake.url)).await;
    assert_eq!(load(&vectors_file(&p), "nomic-embed-text").rows.len(), 30);
    // Another model's vectors are not used: they are made again.
    let other = Fake::start(&["all-minilm"]);
    refresh(&p, 100 + 30 + recall::KEEP_SECS, &env(&other.url)).await;
    assert_eq!(load(&vectors_file(&p), "all-minilm").rows.len(), 30);
}

async fn words_only(p: &Path, e: &Env, want: Meaning) {
    let (hits, state) = search(p, NOW, "what was that cannot find value error?", e).await;
    assert_eq!(state, want);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].via, Via::Words);
    // Exactly what recall found before there was a vector side.
    let old = recall::search(p, NOW, "what was that cannot find value error?");
    assert_eq!(vec![hits[0].excerpt.clone()], old);
}

#[tokio::test]
async fn switch_off_private_panic_low_ram_and_a_far_engine_never_ask_the_engine() {
    let p = fixture();
    let fake = Fake::start(&["nomic-embed-text"]);
    let base = env(&fake.url);
    words_only(
        &p,
        &Env {
            on: false,
            ..base.clone()
        },
        Meaning::Off,
    )
    .await;
    words_only(
        &p,
        &Env {
            private: true,
            ..base.clone()
        },
        Meaning::Private,
    )
    .await;
    words_only(
        &p,
        &Env {
            panic: true,
            ..base.clone()
        },
        Meaning::Panic,
    )
    .await;
    words_only(
        &p,
        &Env {
            available_mb: Some(1999),
            ..base.clone()
        },
        Meaning::LowRam(1999),
    )
    .await;
    words_only(
        &p,
        &Env {
            available_mb: None,
            ..base.clone()
        },
        Meaning::LowRam(0),
    )
    .await;
    for far in [
        "http://192.0.2.7:11434",
        "https://127.0.0.1:11434",
        "http://example.com",
    ] {
        words_only(
            &p,
            &Env {
                url: far.into(),
                ..base.clone()
            },
            Meaning::NotLocal,
        )
        .await;
    }
    refresh(
        &p,
        NOW,
        &Env {
            on: false,
            ..base.clone()
        },
    )
    .await;
    refresh(
        &p,
        NOW,
        &Env {
            private: true,
            ..base.clone()
        },
    )
    .await;
    assert!(fake.requests().is_empty(), "{:?}", fake.requests());
    assert!(!vectors_file(&p).exists());
    // Exactly 2048 MB is enough.
    let (_, state) = search(
        &p,
        NOW,
        "x",
        &Env {
            available_mb: Some(2048),
            ..base
        },
    )
    .await;
    assert!(matches!(state, Meaning::Used(_)), "{state:?}");
}

#[tokio::test]
async fn no_engine_or_no_embedding_model_is_words_only() {
    let p = fixture();
    // Nothing listening.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gone = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    words_only(&p, &env(&gone), Meaning::NoEngine).await;
    // An engine with chat models only: asked for its list, nothing else.
    let fake = Fake::start(&["llama3:8b", "qwen3:0.6b"]);
    words_only(&p, &env(&fake.url), Meaning::NoModel).await;
    let reqs = fake.requests();
    assert_eq!(reqs.len(), 1, "{reqs:?}");
    assert!(reqs[0].starts_with("GET /api/tags"));
    assert!(Meaning::NoModel
        .sentence()
        .contains("ollama pull nomic-embed-text"));
    assert!(!vectors_file(&p).exists());
}

#[tokio::test]
async fn readiness_says_what_is_missing_without_the_switch() {
    let fake = Fake::start(&["llama3:8b"]);
    let off = Env {
        on: false,
        ..env(&fake.url)
    };
    assert_eq!(readiness(&off).await, Meaning::NoModel);
    let fake = Fake::start(&["mxbai-embed-large:latest"]);
    let off = Env {
        on: false,
        private: true,
        ..env(&fake.url)
    };
    assert_eq!(
        readiness(&off).await,
        Meaning::Used("mxbai-embed-large:latest".into())
    );
    assert_eq!(fake.embedded_texts(), 0);
}

#[test]
fn a_damaged_or_foreign_vectors_file_is_not_read() {
    let p = tmp();
    let file = vectors_file(&p);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let store = Store {
        dims: 2,
        ..Store::default()
    };
    let new = vec![(7u64, vec![1.0f32, 0.0])];
    append(&file, "m", &store, &new).unwrap();
    assert_eq!(load(&file, "m").rows.len(), 1);
    assert!(load(&file, "other").rows.is_empty());
    let mut b = std::fs::read(&file).unwrap();
    b.push(1);
    std::fs::write(&file, &b).unwrap();
    assert!(load(&file, "m").rows.is_empty(), "a cut-short record");
    std::fs::write(&file, b"junk").unwrap();
    assert!(load(&file, "m").rows.is_empty());
}
