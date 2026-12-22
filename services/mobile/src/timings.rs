//! How long each stage of an ask takes, kept on this computer
//! (`timings.jsonl` beside `state.json`, one line per stage): the screen
//! capture, the first word of the answer and the whole answer, from when the
//! daemon got the ask. `friday-ctl timings` (and `friday doctor`) shows the
//! median and the slow end (p95) of each, with the providers' own first words
//! from the egress log. The drawing on screen happens in the hosts, so it isn't
//! in it.
//!
//! The timing contract (FRIDAY Live I0): every ask is also timed by its request
//! id through the stages `press` (the hotkey to the daemon, when the host said
//! when it fired), `admission`, `context` (what collecting the context cost),
//! `feedback` (the first acknowledgement a host can show: `goal.started`),
//! `dispatch` (the first action let through), `verification` (what remained of
//! the cycle after that dispatch), `cancel_ack`, `termination` and `release`
//! (from the cancel). A line is `{ts, goal_id, stage, ms}` and, for the stages
//! kept on the ask's own clock, `at`: milliseconds since the daemon got the ask.
//! Only monotonic clocks make a duration (`ts` is for choosing days); no line
//! holds any text (the provider's name is in a hedge stage's label).
//!
//! Cost: only an ask that began while `ask-timings` was on (and not private) is
//! tracked, and while nothing is tracked every entry point is one atomic load.
//! The switch is a file, looked at at most every 2 s: turning it off stops new
//! asks being recorded within about 2 s, and an ask already tracked finishes.
//! Nothing here does file IO on the caller's thread: lines go to one writer
//! thread (it waits on a channel; no timer), which drops them in private mode.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// One timed thing (an ask by its request id, a screen capture) and the moments of it that
/// later stages are measured from. All of them are monotonic.
struct Ask {
    /// The daemon got the ask (`at` of every line is measured from here).
    received: Instant,
    /// The goal started running (`first_word` and `answer` are measured from here).
    started: Instant,
    /// The first action the final dispatch check let through (not yet a line: it is only a
    /// stage if the call turns out to have been sent, which the end of the cycle says).
    dispatched: Option<Instant>,
    /// A cancel for it was accepted.
    cancelled: Option<Instant>,
}

impl Ask {
    fn new(at: Instant) -> Self {
        Self {
            received: at,
            started: at,
            dispatched: None,
            cancelled: None,
        }
    }
}

static OPEN: LazyLock<Mutex<HashMap<String, Ask>>> = LazyLock::new(Default::default);
/// How many are in `OPEN`: zero means every later stage returns without a lock or a hash.
static TRACKED: AtomicUsize = AtomicUsize::new(0);
/// A bound on `OPEN`, besides the 10 minutes an ask is kept: the oldest goes first.
const MAX_TRACKED: usize = 256;
const KEPT: Duration = Duration::from_secs(600);

/// A lock that a panic elsewhere cannot make a panic here.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn tracking() -> bool {
    TRACKED.load(Ordering::Relaxed) > 0
}

fn insert(key: &str, ask: Ask) {
    let mut open = lock(&OPEN);
    admit(&mut open, key, ask);
    TRACKED.store(open.len(), Ordering::Relaxed);
}

/// Adds `ask`, first dropping what is older than [`KEPT`] and, if the map is full, the oldest.
fn admit(open: &mut HashMap<String, Ask>, key: &str, ask: Ask) {
    open.retain(|_, a| a.received.elapsed() < KEPT);
    if open.len() >= MAX_TRACKED {
        if let Some(oldest) = open
            .iter()
            .min_by_key(|(_, a)| a.received)
            .map(|(k, _)| k.clone())
        {
            open.remove(&oldest);
        }
    }
    open.insert(key.to_string(), ask);
}

fn remove(key: &str) -> Option<Ask> {
    let mut open = lock(&OPEN);
    let ask = open.remove(key);
    TRACKED.store(open.len(), Ordering::Relaxed);
    ask
}

/// How long the `ask-timings` answer is reused: the switch is a file, and it is read at most
/// this often (no timer; a change shows from the next ask after this).
const SWITCH_TTL: Duration = Duration::from_secs(2);
static SWITCH: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Whether `ask-timings` is on, from the last look at the switch if that was just now.
fn enabled() -> bool {
    let mut seen = lock(&SWITCH);
    if let Some((at, on)) = *seen {
        if at.elapsed() < SWITCH_TTL {
            return on;
        }
    }
    let on = crate::features::on("ask-timings");
    *seen = Some((Instant::now(), on));
    on
}

#[cfg(test)]
thread_local! {
    /// A test's own config folder, for the private marker (the real one is process-wide).
    static TEST_CONFIG: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Whether private mode is on now (the marker `friday private on` writes first, or the env).
fn private() -> bool {
    #[cfg(test)]
    if let Some(dir) = TEST_CONFIG.with(|c| c.borrow().clone()) {
        return crate::find_launch::private_live_in(&dir);
    }
    crate::find_launch::private_live()
}

/// Something started now (an ask, by its goal id; a screen capture). Not in private mode.
pub fn start(key: &str) {
    let now = Instant::now();
    if tracking() {
        if let Some(ask) = lock(&OPEN).get_mut(key) {
            // The ask was seen at the door already: its goal starts now.
            ask.started = now;
            return;
        }
    }
    if enabled() && !private() {
        insert(key, Ask::new(now));
    }
}

/// The daemon got ask `id` at `received` (taken first thing, before anything else is done
/// with it). Off, or in private mode, it is not tracked at all: later stages find nothing
/// to record.
pub fn begin_at(id: &str, received: Instant) {
    if enabled() && !private() {
        insert(id, Ask::new(received));
    }
}

/// Private mode began after `id` was admitted: nothing more is recorded for it.
pub fn forget(id: &str) {
    if tracking() {
        remove(id);
    }
}

/// `id` ended without a cancel waiting on it: it is done with.
pub fn finish(id: &str) {
    if !tracking() {
        return;
    }
    let mut open = lock(&OPEN);
    // A cancelled ask stays until its release is recorded.
    if open.get(id).is_some_and(|a| a.cancelled.is_none()) {
        open.remove(id);
        TRACKED.store(open.len(), Ordering::Relaxed);
    }
}

/// `stage` of `id` reached now, measured from when the ask was received.
pub fn mark(id: &str, stage: &str) {
    if !tracking() {
        return;
    }
    let at = lock(&OPEN).get(id).map(|a| a.received);
    if let Some(t) = at {
        let ms = t.elapsed().as_millis() as u64;
        record_at(id, stage, ms, Some(ms));
    }
}

/// How long the hotkey took to reach the daemon: the host said when it fired, in
/// milliseconds since boot (CLOCK_BOOTTIME, which only goes forward).
pub fn press(id: &str, press_boot_ms: u64) {
    if !tracking() || !lock(&OPEN).contains_key(id) {
        return;
    }
    if let Some(ms) = press_age_ms(press_boot_ms, boot_ms_now()) {
        record_at(id, "press", ms, None);
    }
}

/// The age of a press stamped at `stamp` when it is `now` (both ms since boot). A stamp from
/// the future or older than a minute is no press of this ask: nothing is made up for it.
fn press_age_ms(stamp: u64, now: Option<u64>) -> Option<u64> {
    let age = now?.checked_sub(stamp)?;
    (age <= 60_000).then_some(age)
}

/// Milliseconds since boot on a clock that never goes back (Linux); none elsewhere.
pub fn boot_ms_now() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid timespec for the call to fill in.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
        (rc == 0).then(|| ts.tv_sec as u64 * 1000 + ts.tv_nsec as u64 / 1_000_000)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// What collecting the context for `id` cost.
pub fn context(id: &str, ms: u64) {
    if !tracking() {
        return;
    }
    let at = lock(&OPEN).get(id).map(|a| a.received.elapsed());
    if let Some(at) = at {
        record_at(id, "context", ms, Some(at.as_millis() as u64));
    }
}

/// The first action of `id` passed the final dispatch check. Only remembered here (this runs
/// inside the request table's lock): [`verified`] says at the end of the cycle whether the
/// call really was sent, and only then are the `dispatch` and `verification` lines written.
pub fn dispatched(id: &str) {
    if !tracking() {
        return;
    }
    if let Some(a) = lock(&OPEN).get_mut(id) {
        a.dispatched.get_or_insert_with(Instant::now);
    }
}

/// The cycle of `id` ended. If an action was dispatched and still counts as sent
/// (`still_dispatched()`: a call that turned out never to have been sent is taken back), writes
/// `dispatch` (when, from the ask's receipt) and `verification`: what remained of the cycle
/// after that dispatch, which is the call's running time and its checking together, not a
/// check apart. A cycle that ended without a dispatch writes neither.
pub fn verified(id: &str, still_dispatched: impl FnOnce() -> bool) {
    if !tracking() {
        return;
    }
    let seen = lock(&OPEN).get_mut(id).and_then(|a| {
        let d = a.dispatched.take()?;
        Some((
            d.saturating_duration_since(a.received).as_millis() as u64,
            d.elapsed().as_millis() as u64,
            a.received.elapsed().as_millis() as u64,
        ))
    });
    if let Some((dispatch_at, after, now_at)) = seen.filter(|_| still_dispatched()) {
        record_at(id, "dispatch", dispatch_at, Some(dispatch_at));
        record_at(id, "verification", after, Some(now_at));
    }
}

/// A cancel for `id` was accepted (it was running or waiting): from now the cancel stages are
/// measured. True the first time only, so a repeated cancel is not acknowledged twice. A
/// stale or unknown one is never passed here. In-memory only: safe inside the table's lock.
pub fn cancel_received(id: &str) -> bool {
    if !tracking() {
        return false;
    }
    match lock(&OPEN).get_mut(id) {
        Some(a) if a.cancelled.is_none() => {
            a.cancelled = Some(Instant::now());
            true
        }
        _ => false,
    }
}

/// `stage` (`cancel_ack`, `termination` or `release`) of the cancel of `id`, measured from
/// when it was accepted. `release` is the last of an ask: it is done with after it.
pub fn since_cancel(id: &str, stage: &str) {
    if !tracking() {
        return;
    }
    let seen = {
        let mut open = lock(&OPEN);
        let seen = open.get(id).and_then(|a| {
            Some((
                a.cancelled?.elapsed().as_millis() as u64,
                a.received.elapsed().as_millis() as u64,
            ))
        });
        if seen.is_some() && stage == "release" {
            open.remove(id);
            TRACKED.store(open.len(), Ordering::Relaxed);
        }
        seen
    };
    if let Some((ms, at)) = seen {
        record_at(id, stage, ms, Some(at));
    }
}

/// `stage` took this long since `key` started; `key` stays open.
pub fn lap(key: &str, stage: &str) {
    if !tracking() {
        return;
    }
    let at = lock(&OPEN).get(key).map(|a| (a.started, a.received));
    if let Some((t, r)) = at {
        record_at(
            key,
            stage,
            t.elapsed().as_millis() as u64,
            Some(r.elapsed().as_millis() as u64),
        );
    }
}

/// `stage` took this long since `key` started; `key` is done.
pub fn end(key: &str, stage: &str) {
    end_for(key, Some(key), stage);
}

/// Like [`end`], attributing the timing line to `goal_id` when known. (The screen capture
/// passes the id the client gave the ask: an id a client made up gets a line like any other,
/// and nothing else.)
pub fn end_for(key: &str, goal_id: Option<&str>, stage: &str) {
    if !tracking() {
        return;
    }
    if let Some(a) = remove(key) {
        record_at(
            goal_id.unwrap_or(""),
            stage,
            a.started.elapsed().as_millis() as u64,
            goal_id.map(|_| a.received.elapsed().as_millis() as u64),
        );
    }
}

/// Record whether screen or selection context was included for `goal_id` (booleans only).
pub fn record_context_flags(goal_id: &str, screen: bool, selection: bool) {
    if !enabled() {
        return;
    }
    emit(&serde_json::json!({
        "ts": chrono::Utc::now().timestamp(),
        "goal_id": goal_id,
        "stage": "ask",
        "ms": 0,
        "screen": screen,
        "selection": selection,
    }));
}

/// Format the stage label for a hedged answer (`hedge:first:<provider>` or
/// `hedge:second:<provider>`), fitting the `{ts, stage, ms}` schema.
pub fn hedge_stage(second_won: bool, provider: &str) -> String {
    let which = if second_won { "second" } else { "first" };
    format!("hedge:{which}:{provider}")
}

/// Record that a hedge fired for `key` and which candidate won (`first` or
/// `second`, with its provider name).
pub fn hedge(key: &str, second_won: bool, provider: &str) {
    lap(key, &hedge_stage(second_won, provider));
}

fn path() -> std::path::PathBuf {
    friday_intelligence::egress::default_state_dir().join("timings.jsonl")
}

/// One stage line for `goal_id` (empty or `screen`: none); `at` is the ask's own clock.
/// Reached only for something that was tracked, so the switch was on when it began.
fn record_at(goal_id: &str, stage: &str, ms: u64, at: Option<u64>) {
    let mut obj = serde_json::json!({
        "ts": chrono::Utc::now().timestamp(),
        "stage": stage,
        "ms": ms,
    });
    if !goal_id.is_empty() && goal_id != "screen" {
        obj["goal_id"] = serde_json::json!(goal_id);
        if let Some(at) = at {
            obj["at"] = serde_json::json!(at);
        }
    }
    emit(&obj);
}

/// Every line goes through here, and a line is never written in private mode: a private ask
/// that began before the daemon saw the marker is dropped at this one point.
#[cfg(not(test))]
fn emit(obj: &serde_json::Value) {
    use std::sync::{mpsc, OnceLock};
    static WRITER_TX: OnceLock<mpsc::SyncSender<String>> = OnceLock::new();
    let tx = WRITER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<String>(256);
        // One writer thread, started by the first line; it sleeps on the channel. The file
        // (and the private marker's) IO is on it, never on the caller's thread.
        let _ = std::thread::Builder::new()
            .name("timings".into())
            .spawn(move || {
                for line in rx {
                    if !private() {
                        write_line(&line);
                    }
                }
            });
        tx
    });
    // Full (a stalled disk): the line is dropped, the caller never waits.
    let _ = tx.try_send(obj.to_string());
}

// Tests never write to the person's own folder: they read what would have been written.
#[cfg(test)]
thread_local! {
    static WRITTEN: std::cell::RefCell<Vec<serde_json::Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn emit(obj: &serde_json::Value) {
    if !private() {
        WRITTEN.with(|w| w.borrow_mut().push(obj.clone()));
    }
}

/// One writer at a time: an append never lands in the middle of a rotation, which reads the
/// file and renames a shorter one over it (an append in between was lost or torn).
static WRITER: Mutex<()> = Mutex::new(());

/// The file is kept small: the newest 2000 lines once it grows past about 200 KB.
const ROTATE_OVER_BYTES: u64 = 200_000;
const KEEP_LINES: usize = 2000;

#[cfg_attr(test, allow(dead_code))]
fn write_line(line: &str) {
    write_line_in(&path(), line, ROTATE_OVER_BYTES, KEEP_LINES);
}

fn write_line_in(p: &std::path::Path, line: &str, rotate_over: u64, keep_lines: usize) {
    // A writer that panicked holds nothing half done: its lock is still good.
    let _one = lock(&WRITER);
    let _ = crate::jsonl::append(p, line);
    if std::fs::metadata(p).is_ok_and(|m| m.len() > rotate_over) {
        if let Ok(text) = std::fs::read_to_string(p) {
            let lines: Vec<&str> = text.lines().collect();
            let keep = lines[lines.len().saturating_sub(keep_lines)..].join("\n") + "\n";
            // A reader never sees it half written, and it stays owner-only like the file it
            // replaces.
            let tmp = p.with_extension("jsonl.tmp");
            if write_private(&tmp, keep.as_bytes()).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        }
    }
}

fn write_private(p: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(p)?.write_all(bytes)
}

/// The file's text, empty when there is none.
pub fn read() -> String {
    std::fs::read_to_string(path()).unwrap_or_default()
}

/// The nearest-rank percentile: p95 of a few asks is the slowest of them.
fn pct(v: &mut [u64], p: usize) -> u64 {
    v.sort_unstable();
    let rank = (v.len() * p).div_ceil(100).max(1);
    v[rank - 1]
}

fn secs(ms: u64) -> String {
    format!("{:.1} s", ms as f64 / 1000.0)
}

/// The stages of the timing contract that `report` shows, by their line's stage name.
const CONTRACT_ROWS: [(&str, &str); 9] = [
    ("press", "the hotkey to the daemon"),
    ("admission", "admission, from the ask"),
    ("context", "collecting context"),
    ("feedback", "first acknowledgement, from the ask"),
    ("dispatch", "first action sent, from the ask"),
    ("verification", "checking, from the first action"),
    ("cancel_ack", "cancel acknowledged"),
    ("termination", "cancel, work ended"),
    ("release", "cancel, everything released"),
];

/// The stages since `since` (unix seconds), p50 and p95 each.
pub fn report(timings: &str, egress: &str, since: i64, days: u32) -> String {
    let mut by: HashMap<String, Vec<u64>> = HashMap::new();
    let (mut hedge_total, mut hedge_second) = (0usize, 0usize);
    for line in timings.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let (Some(ts), Some(stage), Some(ms)) =
            (v["ts"].as_i64(), v["stage"].as_str(), v["ms"].as_u64())
        else {
            continue;
        };
        if ts >= since {
            if let Some(rest) = stage.strip_prefix("hedge:") {
                hedge_total += 1;
                if rest.starts_with("second:") {
                    hedge_second += 1;
                }
            }
            by.entry(stage.to_string()).or_default().push(ms);
        }
    }
    for line in egress.lines() {
        let Ok(e) = serde_json::from_str::<friday_intelligence::EgressEntry>(line) else {
            continue;
        };
        let recent =
            chrono::DateTime::parse_from_rfc3339(&e.ts).is_ok_and(|t| t.timestamp() >= since);
        if let (true, "ok", Some(f)) = (recent, e.outcome.as_str(), e.first_ms) {
            by.entry("provider".into()).or_default().push(f);
        }
    }
    let rows = [
        ("capture", "screen capture, until it went"),
        ("provider", "the provider's first words"),
        ("first_word", "the first word, from the ask"),
        ("answer", "the whole answer"),
    ];
    let mut out = vec![format!(
        "How long asks took, last {days} day(s) (median / slowest 5%):"
    )];
    for (key, label) in rows {
        if let Some(v) = by.get_mut(key).filter(|v| !v.is_empty()) {
            let n = v.len();
            out.push(format!(
                "  {label}: {} / {} ({n})",
                secs(pct(v, 50)),
                secs(pct(v, 95))
            ));
        }
    }
    // The timing contract's stages, in milliseconds (they are short).
    for (key, label) in CONTRACT_ROWS {
        if let Some(v) = by.get_mut(key).filter(|v| !v.is_empty()) {
            let n = v.len();
            out.push(format!(
                "  {label}: {} ms / {} ms ({n})",
                pct(v, 50),
                pct(v, 95)
            ));
        }
    }
    if hedge_total > 0 {
        out.push(format!(
            "  hedged answers: {hedge_total} (2nd won {hedge_second})"
        ));
    }
    if out.len() == 1 {
        return format!("No asks timed in the last {days} day(s).");
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stage_shows_its_median_and_slow_end() {
        let mut t = String::new();
        for ms in [1000, 1200, 1100, 900, 8000] {
            t.push_str(&format!(
                "{{\"ts\":100,\"stage\":\"first_word\",\"ms\":{ms}}}\n"
            ));
        }
        t.push_str("{\"ts\":100,\"stage\":\"capture\",\"ms\":300}\n");
        t.push_str("{\"ts\":1,\"stage\":\"answer\",\"ms\":99}\nnot json\n");
        let egress = r#"{"ts":"2026-11-24T08:00:00Z","provider":"p","model":"m","kinds":["text"],"text_chars":1,"outcome":"ok","ms":3000,"first_ms":700}"#;
        let out = report(&t, egress, 50, 7);
        assert!(
            out.contains("the first word, from the ask: 1.1 s / 8.0 s (5)"),
            "{out}"
        );
        assert!(
            out.contains("screen capture, until it went: 0.3 s / 0.3 s (1)"),
            "{out}"
        );
        assert!(out.contains("the provider's first words: 0.7 s"), "{out}");
        assert!(
            !out.contains("whole answer"),
            "older lines are left out: {out}"
        );
        assert!(report("", "", 0, 7).starts_with("No asks timed"));
    }

    #[cfg(test)]
    fn begin_tracked(id: &str, received: Instant) {
        insert(id, Ask::new(received));
    }

    fn is_open(id: &str) -> bool {
        lock(&OPEN).contains_key(id)
    }

    #[test]
    fn an_ask_is_timed_from_its_start() {
        begin_tracked("g1", Instant::now());
        std::thread::sleep(Duration::from_millis(5));
        lap("g1", "first_word");
        end("g1", "answer");
        assert!(!is_open("g1"));
        end("never", "answer");
    }

    fn lines_of(id: &str) -> Vec<serde_json::Value> {
        WRITTEN.with(|w| {
            w.borrow()
                .iter()
                .filter(|l| l["goal_id"] == id)
                .cloned()
                .collect()
        })
    }

    fn ms(l: &serde_json::Value) -> u64 {
        l["ms"].as_u64().unwrap()
    }

    #[test]
    fn the_stages_of_an_ask_come_in_order_on_its_own_clock_and_hold_no_text() {
        let id = "t-order";
        begin_tracked(id, Instant::now());
        std::thread::sleep(Duration::from_millis(20));
        mark(id, "admission");
        context(id, 2);
        start(id);
        mark(id, "feedback");
        std::thread::sleep(Duration::from_millis(20));
        dispatched(id);
        dispatched(id); // only the first action is a stage
        lap(id, "first_word");
        std::thread::sleep(Duration::from_millis(20));
        verified(id, || true);
        end(id, "answer");
        let lines = lines_of(id);
        let stages: Vec<&str> = lines.iter().map(|l| l["stage"].as_str().unwrap()).collect();
        assert_eq!(
            stages,
            [
                "admission",
                "context",
                "feedback",
                "first_word",
                "dispatch",
                "verification",
                "answer"
            ]
        );
        // By the ask's own clock they never go back, whichever order they were written in
        // (`dispatch` is written at the end of the cycle, with the time it happened).
        let at = |stage: &str| {
            lines.iter().find(|l| l["stage"] == stage).unwrap()["at"]
                .as_u64()
                .unwrap()
        };
        let chain = [
            "admission",
            "context",
            "feedback",
            "dispatch",
            "verification",
            "answer",
        ];
        let chain_at: Vec<u64> = chain.iter().map(|s| at(s)).collect();
        assert!(chain_at.windows(2).all(|w| w[0] <= w[1]), "{chain_at:?}");
        assert!(at("feedback") <= at("first_word") && at("first_word") <= at("answer"));
        assert!(
            at("admission") >= 20,
            "admission is measured from the receipt"
        );
        // From the first action to the end of the cycle: not more than the whole ask.
        let ver = lines.iter().find(|l| l["stage"] == "verification").unwrap();
        assert!(ms(ver) >= 20 && ms(ver) <= at("answer"));
        // Ids, stage names and milliseconds only.
        for l in &lines {
            for k in l.as_object().unwrap().keys() {
                assert!(
                    ["ts", "goal_id", "stage", "ms", "at"].contains(&k.as_str()),
                    "{k}"
                );
            }
        }
        assert!(!is_open(id), "ended asks are forgotten");
    }

    #[test]
    fn a_dispatch_that_was_taken_back_or_never_made_writes_nothing() {
        // The call passed the check but was never sent (`unmark`): neither line.
        let id = "t-unmarked";
        begin_tracked(id, Instant::now());
        dispatched(id);
        verified(id, || false);
        // A cycle with no dispatch at all.
        let id2 = "t-nodispatch";
        begin_tracked(id2, Instant::now());
        verified(id2, || true);
        assert!(lines_of(id).is_empty() && lines_of(id2).is_empty());
        finish(id);
        finish(id2);
    }

    #[test]
    fn a_cancel_is_acknowledged_then_terminated_then_released_in_that_order() {
        let id = "t-cancel";
        begin_tracked(id, Instant::now());
        start(id);
        assert!(cancel_received(id));
        since_cancel(id, "cancel_ack");
        std::thread::sleep(Duration::from_millis(20));
        since_cancel(id, "termination");
        std::thread::sleep(Duration::from_millis(20));
        since_cancel(id, "release");
        let lines = lines_of(id);
        let got: Vec<(&str, u64)> = lines
            .iter()
            .map(|l| (l["stage"].as_str().unwrap(), ms(l)))
            .collect();
        assert_eq!(
            got.iter().map(|g| g.0).collect::<Vec<_>>(),
            ["cancel_ack", "termination", "release"]
        );
        assert!(got[0].1 <= got[1].1 && got[1].1 <= got[2].1, "{got:?}");
        assert!(got[1].1 >= 20 && got[2].1 >= 40, "{got:?}");
        assert!(!is_open(id), "released: done with");
    }

    #[test]
    fn only_an_accepted_cancel_starts_the_cancel_clock_and_only_once() {
        let id = "t-stale";
        begin_tracked(id, Instant::now());
        // A stale or unknown cancel is never passed to the timings (the runner stamps inside
        // the table's lock, after the table said Running or Queued). A second accepted
        // cancel of the same request does not restart the clock nor acknowledge again.
        assert!(cancel_received(id), "the first accepted cancel");
        std::thread::sleep(Duration::from_millis(20));
        assert!(!cancel_received(id), "a repeat is not a new cancel");
        since_cancel(id, "cancel_ack");
        let ack = lines_of(id);
        assert_eq!(ack.len(), 1);
        assert!(
            ms(&ack[0]) >= 20,
            "measured from the first cancel: {:?}",
            ack[0]
        );
        // Nothing to measure from for an ask that was never cancelled.
        let other = "t-never-cancelled";
        begin_tracked(other, Instant::now());
        since_cancel(other, "cancel_ack");
        assert!(lines_of(other).is_empty());
        assert!(!cancel_received("t-unknown"));
        finish(other);
        since_cancel(id, "release");
    }

    #[test]
    fn a_private_ask_writes_nothing_at_any_entry_point() {
        // `friday private on` wrote its marker; the daemon (and this ask) started before it.
        let dir =
            std::env::temp_dir().join(format!("friday-timings-priv-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let id = "t-private";
        begin_tracked(id, Instant::now());
        std::fs::write(dir.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        TEST_CONFIG.with(|c| *c.borrow_mut() = Some(dir.clone()));
        mark(id, "admission");
        press(id, boot_ms_now().unwrap_or(0));
        context(id, 3);
        start(id);
        mark(id, "feedback");
        dispatched(id);
        lap(id, "first_word");
        verified(id, || true);
        assert!(cancel_received(id));
        since_cancel(id, "cancel_ack");
        since_cancel(id, "termination");
        since_cancel(id, "release");
        record_context_flags(id, true, true);
        end_for(id, Some(id), "answer");
        assert!(
            WRITTEN.with(|w| w.borrow().is_empty()),
            "a private ask left timing lines: {:?}",
            WRITTEN.with(|w| w.borrow().clone())
        );
        // And a new ask is not tracked at all while the marker is there.
        begin_at("t-private-new", Instant::now());
        start("t-private-new2");
        assert!(!is_open("t-private-new") && !is_open("t-private-new2"));
        TEST_CONFIG.with(|c| *c.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_map_is_bounded_and_ended_asks_leave_it() {
        let mut local = HashMap::new();
        for i in 0..(MAX_TRACKED + 40) {
            admit(&mut local, &format!("c{i}"), Ask::new(Instant::now()));
        }
        assert_eq!(local.len(), MAX_TRACKED);
        assert!(
            local.contains_key(&format!("c{}", MAX_TRACKED + 39)),
            "the newest is kept"
        );
        assert!(!local.contains_key("c0"), "the oldest went");
        // A cancelled ask stays for its release; an ended one goes.
        let base = Instant::now();
        begin_tracked("t-fin-a", base);
        begin_tracked("t-fin-b", base);
        assert!(cancel_received("t-fin-b"));
        finish("t-fin-a");
        finish("t-fin-b");
        assert!(!is_open("t-fin-a") && is_open("t-fin-b"));
        since_cancel("t-fin-b", "release");
        assert!(!is_open("t-fin-b"));
    }

    #[cfg(unix)]
    #[test]
    fn a_rotated_file_stays_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("friday-timings-mode-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("timings.jsonl");
        for n in 0..40 {
            write_line_in(
                &p,
                &format!("{{\"n\":{n},\"pad\":\"{}\"}}", "x".repeat(60)),
                1_000,
                5,
            );
        }
        assert!(
            std::fs::read_to_string(&p).unwrap().lines().count() < 40,
            "it rotated"
        );
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_ask_that_was_never_tracked_records_nothing() {
        // The switch was off (or it was private) when it came in: no entry, no line.
        let id = "t-untracked";
        mark(id, "admission");
        context(id, 5);
        dispatched(id);
        verified(id, || true);
        cancel_received(id);
        since_cancel(id, "cancel_ack");
        press(id, 1);
        assert!(lines_of(id).is_empty());
        assert!(!is_open(id));
    }

    #[test]
    fn a_press_stamp_counts_only_when_it_is_of_now() {
        assert_eq!(press_age_ms(1_000, Some(1_450)), Some(450));
        assert_eq!(press_age_ms(1_000, Some(1_000)), Some(0));
        assert_eq!(press_age_ms(2_000, Some(1_000)), None, "from the future");
        assert_eq!(press_age_ms(1, Some(120_000)), None, "older than a minute");
        assert_eq!(press_age_ms(1_000, None), None, "no clock here");
        // The clock the stamp is read on goes forward.
        if cfg!(target_os = "linux") {
            let a = boot_ms_now().unwrap();
            let b = boot_ms_now().unwrap();
            assert!(b >= a && a > 0);
        }
    }

    #[test]
    fn the_report_shows_the_contract_stages_in_milliseconds() {
        let t = concat!(
            "{\"ts\":100,\"stage\":\"admission\",\"ms\":3}\n",
            "{\"ts\":100,\"stage\":\"admission\",\"ms\":9}\n",
            "{\"ts\":100,\"stage\":\"cancel_ack\",\"ms\":12}\n",
        );
        let out = report(t, "", 50, 7);
        assert!(
            out.contains("admission, from the ask: 3 ms / 9 ms (2)"),
            "{out}"
        );
        assert!(
            out.contains("cancel acknowledged: 12 ms / 12 ms (1)"),
            "{out}"
        );
    }

    #[test]
    fn appends_during_rotations_never_tear_or_interleave_a_line() {
        let dir = std::env::temp_dir().join(format!("friday-timings-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("timings.jsonl");
        // 8 appenders, 600 lines each, a file that rotates every ~300 lines: many rotations
        // overlap the appends.
        let threads: Vec<_> = (0..8)
            .map(|t| {
                let p = p.clone();
                std::thread::spawn(move || {
                    for n in 0..600 {
                        let line = format!(
                            "{{\"t\":{t},\"n\":{n},\"pad\":\"{}\"}}",
                            "x".repeat(40 + (n % 7) * 9)
                        );
                        write_line_in(&p, &line, 60_000, 300);
                    }
                })
            })
            .collect();
        for h in threads {
            h.join().unwrap();
        }
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(!text.is_empty());
        for l in text.lines() {
            let v: serde_json::Value = serde_json::from_str(l)
                .unwrap_or_else(|e| panic!("a torn or interleaved line {l:?}: {e}"));
            assert!(
                v["t"].is_u64() && v["n"].is_u64() && v["pad"].is_string(),
                "{l}"
            );
        }
        assert!(text.ends_with('\n'));
        // Rotation only trims the front: each appender's kept lines run on without a gap (an
        // append that a racing rotation threw away would leave one).
        let mut last: [Option<u64>; 8] = [None; 8];
        for l in text.lines() {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            let (t, n) = (v["t"].as_u64().unwrap() as usize, v["n"].as_u64().unwrap());
            if let Some(prev) = last[t] {
                assert_eq!(n, prev + 1, "thread {t} lost a line between {prev} and {n}");
            }
            last[t] = Some(n);
        }
        // Rotation ran: of the 4,800 lines appended, far fewer are left.
        assert!(
            text.lines().count() < 1500,
            "{} lines",
            text.lines().count()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hedge_records_which_won_without_schema_change() {
        assert_eq!(hedge_stage(false, "opencode"), "hedge:first:opencode");
        assert_eq!(hedge_stage(true, "groq"), "hedge:second:groq");
        let t = concat!(
            "{\"ts\":100,\"stage\":\"answer\",\"ms\":1800}\n",
            "{\"ts\":100,\"stage\":\"hedge:second:groq\",\"ms\":1600}\n",
            "{\"ts\":101,\"stage\":\"hedge:first:opencode\",\"ms\":1700}\n",
        );
        let out = report(t, "", 50, 7);
        assert!(out.contains("hedged answers: 2 (2nd won 1)"), "{out}");
    }
}
