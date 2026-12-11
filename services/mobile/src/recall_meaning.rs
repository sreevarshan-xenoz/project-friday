//! "What was that?" by meaning as well as by words (switch `recall-meaning`,
//! off until you turn it on: `friday recall meaning on`). The words side is
//! the BM25 of [`crate::local_docs`]; this adds a vector side and joins the
//! two lists by reciprocal rank fusion (k = 60).
//!
//! The vector side runs only when ALL of these hold, else recall is
//! words-only and `friday-ctl recall search --why` says which one failed:
//! the switch is on; private mode and panic are off; Ollama answers on this
//! computer (a non-loopback address is refused) and has an embedding model
//! the person installed (FRIDAY never downloads one); at least 2 GB of
//! memory is available right now.
//!
//! Each look's vector is made once, from the start of its text, by that local
//! model, and kept in `recall-vectors` beside the looks (owner-only, a small
//! binary: an id and the numbers, no text). Vectors are made only inside a
//! search (the newest 50 missing, in the time an ask can spare) and by the
//! recall watcher when it keeps a new look; nothing runs on a timer of its
//! own, and nothing leaves this computer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::local_docs::{self, Excerpt};
use crate::recall::{self, Seen};

pub const SWITCH: &str = "recall-meaning";
/// Memory that must be available for the vector side, in MB.
pub const MIN_AVAILABLE_MB: u64 = 2048;
/// The most looks given a vector in one search or save.
pub const PER_CALL: usize = 50;
/// The newest looks that keep a vector (about 12 MB at 768 numbers each).
const MAX_VECTORS: usize = 4000;
const BATCH: usize = 10;
const RRF_K: f64 = 60.0;
/// Meaning hits: the closest few, and only if they are close.
const MEANING_TOP: usize = 3;
const MEANING_MIN: f32 = 0.5;
const SHOWN: usize = 3;
/// How much of a look's text is embedded (and, for a hit by meaning alone, shown).
const EMBED_CHARS: usize = 2000;
/// What a search can spare for the vector side: the ask path gives recall 3 s.
const ASK_BUDGET: Duration = Duration::from_millis(1500);
const SAVE_BUDGET: Duration = Duration::from_secs(10);
/// Models tried first, by name; else any with "embed" in its name.
const PREFERRED: [&str; 5] = [
    "nomic-embed-text",
    "all-minilm",
    "mxbai-embed-large",
    "bge-m3",
    "snowflake-arctic-embed",
];

/// How a hit was found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Via {
    Words,
    Meaning,
    Both,
}

impl Via {
    pub fn label(self) -> &'static str {
        match self {
            Via::Words => "words",
            Via::Meaning => "meaning",
            Via::Both => "words and meaning",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub excerpt: Excerpt,
    pub via: Via,
}

/// Whether the vector side was used, or why not.
#[derive(Debug, Clone, PartialEq)]
pub enum Meaning {
    Used(String),
    Off,
    Private,
    Panic,
    NotLocal,
    LowRam(u64),
    NoEngine,
    NoModel,
    Nothing,
}

impl Meaning {
    pub fn sentence(&self) -> String {
        match self {
            Meaning::Used(m) => format!("meaning: used {m} on this computer"),
            Meaning::Off => "meaning: off, words only (friday recall meaning on)".into(),
            Meaning::Private => "meaning: not used in private mode, words only".into(),
            Meaning::Panic => "meaning: not used while panic is on, words only".into(),
            Meaning::NotLocal => {
                "meaning: the engine address is not on this computer, refused, words only".into()
            }
            Meaning::LowRam(mb) => format!(
                "meaning: only {mb} MB of memory is available (it needs {MIN_AVAILABLE_MB}), words only"
            ),
            Meaning::NoEngine => {
                "meaning: Ollama did not answer on this computer (in time), words only".into()
            }
            Meaning::NoModel => "meaning: Ollama has no embedding model, words only. Install one \
                 yourself (FRIDAY never downloads it): ollama pull nomic-embed-text (about 270 MB; \
                 ollama pull all-minilm is a smaller 46 MB)"
                .into(),
            Meaning::Nothing => "meaning: nothing is kept yet".into(),
        }
    }
}

/// What the vector side depends on. Real values from [`Env::real`]; a test
/// passes its own.
#[derive(Debug, Clone)]
pub struct Env {
    pub on: bool,
    pub private: bool,
    pub panic: bool,
    /// Memory available now, in MB (`None`: unknown, counts as too little).
    pub available_mb: Option<u64>,
    /// Ollama's address (`FRIDAY_OLLAMA_URL`, else its usual one).
    pub url: String,
}

impl Env {
    pub fn real(state_dir: &Path) -> Env {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        Env {
            on: crate::features::opt_in_on(SWITCH),
            private: crate::decision_cards::is_private_mode(state_dir),
            panic: state_dir.join("panic").exists(),
            available_mb: Some(sys.available_memory() / 1_048_576),
            url: std::env::var("FRIDAY_OLLAMA_URL")
                .ok()
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| crate::local_ai::OLLAMA_URL.to_string()),
        }
    }
}

/// Everything that can be decided without asking the engine.
fn gate(env: &Env) -> Result<(), Meaning> {
    if !env.on {
        return Err(Meaning::Off);
    }
    if env.private {
        return Err(Meaning::Private);
    }
    if env.panic {
        return Err(Meaning::Panic);
    }
    if !crate::mail_triage::is_loopback(&env.url) {
        return Err(Meaning::NotLocal);
    }
    match env.available_mb {
        Some(mb) if mb >= MIN_AVAILABLE_MB => Ok(()),
        Some(mb) => Err(Meaning::LowRam(mb)),
        None => Err(Meaning::LowRam(0)),
    }
}

/// Where the vectors are kept for the looks at `path`.
pub fn vectors_file(path: &Path) -> PathBuf {
    path.with_file_name("recall-vectors")
}

// ---- the local engine -------------------------------------------------

struct Engine {
    http: reqwest::Client,
    base: String,
    model: String,
}

/// The embedding model to use among Ollama's models, if any.
fn pick_model(names: &[String]) -> Option<String> {
    PREFERRED
        .iter()
        .find_map(|p| names.iter().find(|n| n.starts_with(p)))
        .or_else(|| names.iter().find(|n| n.to_lowercase().contains("embed")))
        .cloned()
}

async fn connect(env: &Env) -> Result<Engine, Meaning> {
    let http = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| Meaning::NoEngine)?;
    let base = env.url.trim_end_matches('/').to_string();
    let tags = async {
        let r = http.get(format!("{base}/api/tags")).send().await.ok()?;
        r.status().is_success().then_some(())?;
        r.text().await.ok()
    }
    .await
    .ok_or(Meaning::NoEngine)?;
    let names: Vec<String> = crate::local_ai::parse_ollama_tags(&tags)
        .into_iter()
        .map(|m| m.name)
        .collect();
    let model = pick_model(&names).ok_or(Meaning::NoModel)?;
    Ok(Engine { http, base, model })
}

impl Engine {
    /// Unit-length vectors for the texts, or `None` if the engine failed.
    async fn embed(&self, texts: &[String], deadline: Instant) -> Option<Vec<Vec<f32>>> {
        let call = async {
            let r = self
                .http
                .post(format!("{}/api/embed", self.base))
                .json(&serde_json::json!({
                    "model": self.model,
                    "input": texts,
                    // Let the model go from memory soon after.
                    "keep_alive": "30s",
                }))
                .send()
                .await
                .ok()?;
            r.status().is_success().then_some(())?;
            r.json::<serde_json::Value>().await.ok()
        };
        let v = tokio::time::timeout_at(deadline.into(), call)
            .await
            .ok()??;
        let rows = v["embeddings"].as_array()?;
        if rows.len() != texts.len() {
            return None;
        }
        rows.iter()
            .map(|row| {
                let mut x: Vec<f32> = row
                    .as_array()?
                    .iter()
                    .map(|n| n.as_f64().map(|f| f as f32))
                    .collect::<Option<_>>()?;
                let norm = x.iter().map(|f| f * f).sum::<f32>().sqrt();
                (norm > 0.0 && norm.is_finite()).then(|| {
                    x.iter_mut().for_each(|f| *f /= norm);
                    x
                })
            })
            .collect()
    }
}

// ---- the vectors file -------------------------------------------------
//
// "FRV1", the model's name (u16 length, bytes), the numbers per vector
// (u32), then one record per look: its id (u64) and the f32s, little-endian.

#[derive(Default)]
struct Store {
    dims: usize,
    rows: HashMap<u64, Vec<f32>>,
}

fn look_id(s: &Seen) -> u64 {
    let mut h = Sha256::new();
    for part in [
        s.ts.to_string(),
        s.app.clone(),
        s.title.clone(),
        s.text.clone(),
    ] {
        h.update(part.as_bytes());
        h.update([0]);
    }
    u64::from_le_bytes(h.finalize()[..8].try_into().unwrap_or([0; 8]))
}

fn header(model: &str, dims: usize) -> Vec<u8> {
    let mut b = b"FRV1".to_vec();
    b.extend((model.len() as u16).to_le_bytes());
    b.extend(model.as_bytes());
    b.extend((dims as u32).to_le_bytes());
    b
}

/// The vectors made by `model`; nothing if the file is another model's or unreadable.
fn load(file: &Path, model: &str) -> Store {
    let Ok(b) = std::fs::read(file) else {
        return Store::default();
    };
    let head = header(model, 0);
    let at = head.len() - 4;
    if b.len() < head.len() || b[..at] != head[..at] {
        return Store::default();
    }
    let dims = u32::from_le_bytes(b[at..at + 4].try_into().unwrap_or([0; 4])) as usize;
    if dims == 0 {
        return Store::default();
    }
    let rec = 8 + 4 * dims;
    // A cut-short or interleaved write: all of it is dropped and made again.
    if (b.len() - at - 4) % rec != 0 {
        return Store::default();
    }
    let rows = b[at + 4..]
        .chunks_exact(rec)
        .map(|c| {
            let id = u64::from_le_bytes(c[..8].try_into().unwrap_or([0; 8]));
            let v = c[8..]
                .chunks_exact(4)
                .map(|f| f32::from_le_bytes(f.try_into().unwrap_or([0; 4])))
                .collect();
            (id, v)
        })
        .collect();
    Store { dims, rows }
}

fn open_private(file: &Path, truncate: bool) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true)
        .write(true)
        .append(!truncate)
        .truncate(truncate);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let f = o.open(file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(f)
}

fn encode(rows: &[(u64, &Vec<f32>)]) -> Vec<u8> {
    let mut b = Vec::new();
    for (id, v) in rows {
        b.extend(id.to_le_bytes());
        v.iter().for_each(|f| b.extend(f.to_le_bytes()));
    }
    b
}

/// Adds records (writing the header first if the file is new or another
/// model's, which is replaced).
fn append(file: &Path, model: &str, store: &Store, new: &[(u64, Vec<f32>)]) -> std::io::Result<()> {
    use std::io::Write;
    let fresh = store.rows.is_empty() || std::fs::metadata(file).is_err();
    let dims = new.first().map_or(store.dims, |(_, v)| v.len());
    let mut f = open_private(file, fresh)?;
    let mut out = if fresh {
        header(model, dims)
    } else {
        Vec::new()
    };
    out.extend(encode(
        &new.iter().map(|(i, v)| (*i, v)).collect::<Vec<_>>(),
    ));
    f.write_all(&out)
}

/// Rewrites the file with only `keep`'s records (written whole, then renamed).
fn compact(file: &Path, model: &str, store: &Store, keep: &HashSet<u64>) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = file.with_extension("tmp");
    let mut f = open_private(&tmp, true)?;
    let rows: Vec<(u64, &Vec<f32>)> = store
        .rows
        .iter()
        .filter(|(id, _)| keep.contains(*id))
        .map(|(i, v)| (*i, v))
        .collect();
    f.write_all(&header(model, store.dims))?;
    f.write_all(&encode(&rows))?;
    drop(f);
    std::fs::rename(&tmp, file)
}

fn text_of(s: &Seen) -> String {
    format!(
        "{} — {}\n{}",
        s.app,
        s.title,
        local_docs::clip(&s.text, EMBED_CHARS)
    )
}

/// Drops the vectors of looks that are gone (or past the newest
/// [`MAX_VECTORS`]), then gives the newest looks without one a vector, at
/// most [`PER_CALL`], a batch at a time, each saved as it comes, until
/// `deadline`. `looks` is newest first. Returns what is known.
async fn sync(file: &Path, eng: &Engine, looks: &[Seen], deadline: Instant) -> Store {
    let kept: Vec<(u64, &Seen)> = looks
        .iter()
        .take(MAX_VECTORS)
        .map(|s| (look_id(s), s))
        .collect();
    let ids: HashSet<u64> = kept.iter().map(|(i, _)| *i).collect();
    let mut store = load(file, &eng.model);
    if store.rows.keys().any(|i| !ids.contains(i)) {
        if compact(file, &eng.model, &store, &ids).is_err() {
            let _ = std::fs::remove_file(file);
            store = Store::default();
        }
        store.rows.retain(|i, _| ids.contains(i));
    }
    let missing: Vec<&(u64, &Seen)> = kept
        .iter()
        .filter(|(i, _)| !store.rows.contains_key(i))
        .take(PER_CALL)
        .collect();
    for batch in missing.chunks(BATCH) {
        if Instant::now() >= deadline {
            break;
        }
        let texts: Vec<String> = batch.iter().map(|(_, s)| text_of(s)).collect();
        let Some(vs) = eng.embed(&texts, deadline).await else {
            break;
        };
        if vs.iter().any(|v| v.len() != vs[0].len())
            || (store.dims != 0 && !store.rows.is_empty() && vs[0].len() != store.dims)
        {
            break;
        }
        let new: Vec<(u64, Vec<f32>)> = batch.iter().map(|(i, _)| *i).zip(vs).collect();
        if append(file, &eng.model, &store, &new).is_err() {
            break;
        }
        store.dims = new[0].1.len();
        store.rows.extend(new);
    }
    store
}

// ---- ranking ----------------------------------------------------------

/// Reciprocal rank fusion of two best-first lists of look numbers: each list
/// gives 1 / (60 + rank) (rank from 1) to its looks; best sum first, a tie
/// goes to the newer look. Each look appears once.
pub fn fuse(words: &[usize], meaning: &[usize]) -> Vec<(usize, Via)> {
    let mut score: HashMap<usize, (f64, bool, bool)> = HashMap::new();
    for (list, is_words) in [(words, true), (meaning, false)] {
        for (r, k) in list.iter().enumerate() {
            let e = score.entry(*k).or_default();
            e.0 += 1.0 / (RRF_K + r as f64 + 1.0);
            if is_words {
                e.1 = true;
            } else {
                e.2 = true;
            }
        }
    }
    let mut out: Vec<(usize, (f64, bool, bool))> = score.into_iter().collect();
    out.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(&b.0)));
    out.into_iter()
        .map(|(k, (_, w, m))| {
            (
                k,
                if w && m {
                    Via::Both
                } else if w {
                    Via::Words
                } else {
                    Via::Meaning
                },
            )
        })
        .collect()
}

/// The vector side: the looks closest in meaning to `question`, best first
/// (indices into `looks`), or why it wasn't used.
async fn by_meaning(
    path: &Path,
    looks: &[Seen],
    question: &str,
    env: &Env,
    budget: Duration,
) -> Result<(Vec<usize>, String), Meaning> {
    gate(env)?;
    if looks.is_empty() {
        return Err(Meaning::Nothing);
    }
    let deadline = Instant::now() + budget;
    let eng = connect(env).await?;
    let q = eng
        .embed(&[question.to_string()], deadline)
        .await
        .and_then(|mut v| v.pop())
        .ok_or(Meaning::NoEngine)?;
    let store = sync(&vectors_file(path), &eng, looks, deadline).await;
    let mut close: Vec<(f32, usize)> = looks
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            let v = store.rows.get(&look_id(s))?;
            (v.len() == q.len()).then(|| (v.iter().zip(&q).map(|(a, b)| a * b).sum::<f32>(), k))
        })
        .filter(|(c, _)| *c >= MEANING_MIN)
        .collect();
    close.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok((
        close
            .into_iter()
            .take(MEANING_TOP)
            .map(|(_, k)| k)
            .collect(),
        eng.model,
    ))
}

/// Recall's answer to a question: words and meaning joined (the passages,
/// best first, each saying how it was found), and whether meaning was used.
/// With the vector side off or unavailable, exactly [`recall::search`].
pub async fn search(path: &Path, now: i64, question: &str, env: &Env) -> (Vec<Hit>, Meaning) {
    let (looks, text) = recall::index(path, now);
    let words = local_docs::passages_at(question, &text);
    let (meaning, state) = match by_meaning(path, &looks, question, env, ASK_BUDGET).await {
        Ok((list, model)) => (list, Meaning::Used(model)),
        Err(why) => (Vec::new(), why),
    };
    let word_ks: Vec<usize> = words.iter().map(|(k, _)| *k).collect();
    let hits = fuse(&word_ks, &meaning)
        .into_iter()
        .take(SHOWN)
        .filter_map(|(k, via)| {
            let excerpt = match words.iter().find(|(w, _)| *w == k) {
                Some((_, e)) => e.clone(),
                None => Excerpt {
                    source: recall::title_line(looks.get(k)?, now),
                    text: local_docs::clip(&looks[k].text, local_docs::PASSAGE_CHARS),
                },
            };
            Some(Hit { excerpt, via })
        })
        .collect();
    (hits, state)
}

/// The recall watcher calls this after it keeps a look: vectors for what has
/// none yet (when the vector side may run). Never on a timer of its own.
pub async fn refresh(path: &Path, now: i64, env: &Env) {
    if gate(env).is_err() {
        return;
    }
    let (looks, _) = recall::index(path, now);
    if looks.is_empty() {
        return;
    }
    if let Ok(eng) = connect(env).await {
        sync(
            &vectors_file(path),
            &eng,
            &looks,
            Instant::now() + SAVE_BUDGET,
        )
        .await;
    }
}

/// Whether meaning search could run now, ignoring the switch (what
/// `friday recall meaning on|status` tells).
pub async fn readiness(env: &Env) -> Meaning {
    let env = Env {
        on: true,
        private: false,
        panic: false,
        ..env.clone()
    };
    if let Err(why) = gate(&env) {
        return why;
    }
    match connect(&env).await {
        Ok(eng) => Meaning::Used(eng.model),
        Err(why) => why,
    }
}

#[cfg(test)]
mod tests;
