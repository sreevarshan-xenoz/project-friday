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
//! Cost, exactly: only an ask that began while `ask-timings` was on (and not private) is
//! tracked, and while nothing is tracked a later stage is one atomic load. Starting to
//! track an ask (`begin_at`, `start`, `record_context_flags`) looks at the switch, a file
//! read at most every 2 s with no lock held across it, and at the private marker (an open and
//! an fstat of `friday.env`, cached by `find_launch`); a stage of a tracked ask looks at the
//! marker too. Those few microseconds are on the caller's thread (the technical-debt register,
//! TD-19, has the figures); the append and the rotation of the file never are: lines are queued
//! (bounded, never waiting) to one writer thread that the daemon starts at startup and that
//! sleeps on the queue (no timer). It is best-effort: a full queue drops the line (counted,
//! and shown by `friday-ctl timings`), and up to 256 queued lines are lost at exit.
//! Turning the switch off stops new asks being recorded within about 2 s; an ask already
//! tracked finishes. In private mode every entry point does nothing and a line is checked
//! again before it is queued and before it is written.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
    /// Its cancel ended with a call still running: a `release` line will follow.
    release_pending: bool,
    /// Its launch is being watched for a window (I7): its `verification` line is what the
    /// watch sees, and follows (or never comes).
    watching: bool,
    /// The ask ended while it was being watched: the end of the watch removes it.
    finished: bool,
}

impl Ask {
    fn new(at: Instant) -> Self {
        Self {
            received: at,
            started: at,
            dispatched: None,
            cancelled: None,
            release_pending: false,
            watching: false,
            finished: false,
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
    TRACKED.load(Ordering::Acquire) > 0
}

/// The one guard of a stage of a tracked ask: something is tracked and it is not private mode
/// (the marker `friday private on` writes counts at once). In private mode nothing is changed
/// and nothing is queued.
fn live() -> bool {
    tracking() && !private()
}

fn insert(key: &str, ask: Ask) {
    let mut open = lock(&OPEN);
    admit(&mut open, key, ask);
    TRACKED.store(open.len(), Ordering::Release);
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
    TRACKED.store(open.len(), Ordering::Release);
    ask
}

/// How long the `ask-timings` answer is reused: the switch is a file, and it is read at most
/// this often (no timer; a change shows from the next ask after this).
const SWITCH_TTL: Duration = Duration::from_secs(2);
static SWITCH: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Whether `ask-timings` is on, from the last look at the switch if that was just now.
fn enabled() -> bool {
    if let Some((at, on)) = *lock(&SWITCH) {
        if at.elapsed() < SWITCH_TTL {
            return on;
        }
    }
    // The file is read with no lock held (two callers may both read it: the same answer).
    let on = crate::features::on("ask-timings");
    *lock(&SWITCH) = Some((Instant::now(), on));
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
            // The ask was seen at the door already: its goal starts now (in private mode the
            // runner has just forgotten it, so this stays harmless).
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

/// `id` ended: it is done with (unless its cancel left a call running, whose release follows).
pub fn finish(id: &str) {
    if !tracking() {
        return;
    }
    let mut open = lock(&OPEN);
    // An ask with a call still running after its cancel stays until its release line, and a
    // watched launch until its watch ends.
    match open.get_mut(id) {
        Some(a) if a.release_pending => {}
        Some(a) if a.watching => a.finished = true,
        Some(_) => {
            open.remove(id);
            TRACKED.store(open.len(), Ordering::Release);
        }
        None => {}
    }
}

/// The cancelled `id` ended with a call still running: its `release` line follows later.
pub fn release_pending(id: &str) {
    if tracking() {
        if let Some(a) = lock(&OPEN).get_mut(id) {
            a.release_pending = true;
        }
    }
}

/// Ends the screen capture's timer on every way out of the read that began it.
pub struct ScreenTimer;
impl Drop for ScreenTimer {
    fn drop(&mut self) {
        forget("screen");
    }
}

/// `stage` of `id` reached now, measured from when the ask was received.
pub fn mark(id: &str, stage: &str) {
    if !live() {
        return;
    }
    let at = lock(&OPEN).get(id).map(|a| a.received);
    if let Some(t) = at {
        let ms = t.elapsed().as_millis() as u64;
        record_at(id, stage, ms, Some(ms));
    }
}

/// How long the host's stamp took to reach the daemon: the host said when it handed the ask on
/// (Linux: `friday ask` with its words in hand; Windows: the tray's send, after its own
/// reading), in milliseconds since boot on the clock of [`boot_ms_now`], which only goes forward.
pub fn press(id: &str, press_boot_ms: u64) {
    if !live() || !lock(&OPEN).contains_key(id) {
        return;
    }
    if let Some(ms) = press_age_ms(press_boot_ms, boot_ms_now()) {
        record_at(id, "press", ms, None);
    }
}

/// How long the host took from its press stamp (it handed the ask on) to the call that shows
/// its first card returning (the tray's "Thinking" card; not the pixel), both stamps from the
/// host's own clock (that of [`boot_ms_now`]). Written only when both are of now and the card
/// came after the press: a host with no card stamp or no press stamp leaves no `react` line.
pub fn react(id: &str, press_boot_ms: u64, shown_boot_ms: u64) {
    if !live() || !lock(&OPEN).contains_key(id) {
        return;
    }
    if let Some(ms) = react_ms(press_boot_ms, shown_boot_ms, boot_ms_now()) {
        record_at(id, "react", ms, None);
    }
}

/// The press-to-card time, when both stamps are of `now` (see [`press_age_ms`]) and in order.
fn react_ms(press: u64, shown: u64, now: Option<u64>) -> Option<u64> {
    press_age_ms(press, now)?;
    press_age_ms(shown, now)?;
    shown.checked_sub(press)
}

/// The age of a press stamped at `stamp` when it is `now` (both ms since boot). A stamp from
/// the future or older than a minute is no press of this ask: nothing is made up for it.
fn press_age_ms(stamp: u64, now: Option<u64>) -> Option<u64> {
    let age = now?.checked_sub(stamp)?;
    (age <= 60_000).then_some(age)
}

/// Milliseconds since boot on a clock a host process can read too and that never goes back:
/// Linux CLOCK_BOOTTIME (the host reads `/proc/uptime`), Windows `GetTickCount64` (the tray
/// reads `Environment.TickCount64`, the same call, to about 16 ms). Another system: none.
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
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetTickCount64() -> u64;
        }
        // SAFETY: a call with no arguments that only reads the system's tick count.
        Some(unsafe { GetTickCount64() })
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// What collecting the context for `id` cost.
pub fn context(id: &str, ms: u64) {
    if !live() {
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
    if !live() {
        return;
    }
    if let Some(a) = lock(&OPEN).get_mut(id) {
        a.dispatched.get_or_insert_with(Instant::now);
    }
}

/// The call that passed the check was taken back (never sent) and no other is counted as
/// sent: forget the stamp, so a later call that does go out is the one `dispatch` shows.
/// In memory only: it runs inside the request table's lock.
pub fn undispatched(id: &str) {
    if tracking() {
        if let Some(a) = lock(&OPEN).get_mut(id) {
            a.dispatched = None;
        }
    }
}

/// The cycle of `id` ended. If an action was dispatched and still counts as sent
/// (`still_dispatched()`: a call that turned out never to have been sent is taken back), writes
/// `dispatch` (when, from the ask's receipt) and `verification`: what remained of the cycle
/// after that dispatch, which is the call's running time and its checking together, not a
/// check apart. A cycle that ended without a dispatch writes neither.
pub fn verified(id: &str, still_dispatched: impl FnOnce() -> bool) {
    if !live() {
        return;
    }
    let seen = lock(&OPEN).get_mut(id).and_then(|a| {
        let d = a.dispatched.take()?;
        Some((
            d.saturating_duration_since(a.received).as_millis() as u64,
            d.elapsed().as_millis() as u64,
            a.received.elapsed().as_millis() as u64,
            a.watching,
        ))
    });
    if let Some((dispatch_at, after, now_at, watching)) = seen.filter(|_| still_dispatched()) {
        record_at(id, "dispatch", dispatch_at, Some(dispatch_at));
        // A watched launch's `verification` is what the watch saw, written when it ends.
        if !watching {
            record_at(id, "verification", after, Some(now_at));
        }
    }
}

/// The launch of `id` is watched for a window (I7): it stays timed until [`observed`].
pub fn watching(id: &str) {
    if live() {
        if let Some(a) = lock(&OPEN).get_mut(id) {
            a.watching = true;
        }
    }
}

/// The watch of `id` ended. `after` is how long after the launch was sent a window was seen:
/// the `verification` stage, from real evidence. Nothing seen (or no watch to its end): no line.
pub fn observed(id: &str, after: Option<Duration>) {
    if !tracking() {
        return;
    }
    let at = {
        let mut open = lock(&OPEN);
        let Some(a) = open.get_mut(id).filter(|a| a.watching) else {
            return;
        };
        a.watching = false;
        let at = a.received.elapsed().as_millis() as u64;
        // An ask that has not ended (a cancel reached it first) is ended by its own end, after
        // its cancel stages; one that has ended goes now, unless a release line is still due.
        if a.finished && !a.release_pending {
            open.remove(id);
        }
        TRACKED.store(open.len(), Ordering::Release);
        Some(at)
    };
    if let (Some(at), Some(after)) = (at, after) {
        record_at(id, "verification", after.as_millis() as u64, Some(at));
    }
}

/// A cancel for `id` was accepted (it was running or waiting): from now the cancel stages are
/// measured. True the first time only, so a repeated cancel is not acknowledged twice. A
/// stale or unknown one is never passed here. In-memory only: safe inside the table's lock.
pub fn cancel_received(id: &str) -> bool {
    if !live() {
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
            TRACKED.store(open.len(), Ordering::Release);
        }
        seen
    };
    if let Some((ms, at)) = seen.filter(|_| !private()) {
        record_at(id, stage, ms, Some(at));
    }
}

/// `stage` took this long since `key` started; `key` stays open.
pub fn lap(key: &str, stage: &str) {
    if !live() {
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
    // The entry goes whatever the mode (a watched launch's stays until its watch ends, I7); a
    // line only outside private mode.
    let moments = {
        let mut open = lock(&OPEN);
        match open.get_mut(key) {
            Some(a) if a.watching => {
                a.finished = true;
                Some((a.started, a.received))
            }
            _ => {
                let ask = open.remove(key);
                TRACKED.store(open.len(), Ordering::Release);
                ask.map(|a| (a.started, a.received))
            }
        }
    };
    if let Some((started, received)) = moments.filter(|_| !private()) {
        record_at(
            goal_id.unwrap_or(""),
            stage,
            started.elapsed().as_millis() as u64,
            goal_id.map(|_| received.elapsed().as_millis() as u64),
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

/// Every line goes through here: checked for private mode again at the queue (a stage's own
/// guard looked a moment ago) and checked once more by the writer before it writes.
fn emit(obj: &serde_json::Value) {
    if !private() {
        sink(obj);
    }
}

/// How many queued lines the writer takes: when it is behind, the rest are dropped, never waited for.
const QUEUE: usize = 256;
/// Lines that could not be queued since the writer last said so (it writes a `dropped` line).
static DROPPED: AtomicU64 = AtomicU64::new(0);
static WARNED: AtomicBool = AtomicBool::new(false);
static WRITER_TX: std::sync::OnceLock<std::sync::mpsc::SyncSender<String>> =
    std::sync::OnceLock::new();

/// Starts the writer thread. The daemon calls it once at startup, so no stage ever spawns
/// anything on a caller's thread; before that (or if the thread could not start) lines are
/// dropped and counted.
pub fn start_writer() {
    WRITER_TX.get_or_init(|| {
        spawn_writer(|line: String| {
            // Written only outside private mode (the marker may have come since it was queued).
            if private() {
                return;
            }
            let lost = DROPPED.swap(0, Ordering::Relaxed);
            if lost > 0 {
                let note = serde_json::json!({
                    "ts": chrono::Utc::now().timestamp(), "stage": "dropped", "ms": lost,
                });
                write_line(&note.to_string());
            }
            write_line(&line);
        })
    });
}

/// A writer thread over a bounded queue, calling `sink` for each line in order. It waits on
/// the queue (no timer). If the thread cannot start the queue is simply closed.
fn spawn_writer(
    mut sink: impl FnMut(String) + Send + 'static,
) -> std::sync::mpsc::SyncSender<String> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(QUEUE);
    let _ = std::thread::Builder::new()
        .name("timings".into())
        .spawn(move || {
            for line in rx {
                sink(line);
            }
        });
    tx
}

/// Queues `line` without waiting; false (counted, and said once at debug level, no content)
/// when the queue is full or the writer is gone.
fn enqueue(tx: &std::sync::mpsc::SyncSender<String>, line: String) -> bool {
    match tx.try_send(line) {
        Ok(()) => true,
        Err(e) => {
            note_dropped(matches!(e, std::sync::mpsc::TrySendError::Full(_)));
            false
        }
    }
}

fn note_dropped(full: bool) {
    DROPPED.fetch_add(1, Ordering::Relaxed);
    if !WARNED.swap(true, Ordering::Relaxed) {
        tracing::debug!(
            "timings: a line was dropped ({}); timings are best-effort",
            if full {
                "the queue is full"
            } else {
                "the writer is not running"
            }
        );
    }
}

#[cfg(not(test))]
fn sink(obj: &serde_json::Value) {
    match WRITER_TX.get() {
        Some(tx) => {
            enqueue(tx, obj.to_string());
        }
        None => note_dropped(false),
    }
}

// Tests never write to the person's own folder: they read what would have been queued.
#[cfg(test)]
thread_local! {
    static WRITTEN: std::cell::RefCell<Vec<serde_json::Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A test's way to time an ask by id, and to read the stages it was given (their names only).
#[cfg(all(test, unix))]
pub(crate) fn test_track(id: &str) {
    insert(id, Ask::new(Instant::now()));
}

#[cfg(all(test, unix))]
pub(crate) fn test_stages(id: &str) -> Vec<String> {
    WRITTEN.with(|w| {
        w.borrow()
            .iter()
            .filter(|l| l["goal_id"] == id)
            .filter_map(|l| l["stage"].as_str().map(str::to_string))
            .collect()
    })
}

#[cfg(test)]
fn sink(obj: &serde_json::Value) {
    WRITTEN.with(|w| w.borrow_mut().push(obj.clone()));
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
    // A leftover from a crash may have looser permissions, and a mode only applies to a file
    // that is created here.
    let _ = std::fs::remove_file(p);
    let mut opts = std::fs::OpenOptions::new();
    opts.create_new(true).write(true);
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
const CONTRACT_ROWS: [(&str, &str); 10] = [
    ("press", "the host's stamp to the daemon"),
    ("react", "the host's stamp to its first card shown"),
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
    let mut lost = 0u64;
    for line in timings.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let (Some(ts), Some(stage), Some(ms)) =
            (v["ts"].as_i64(), v["stage"].as_str(), v["ms"].as_u64())
        else {
            continue;
        };
        if ts >= since && stage == "dropped" {
            lost += ms;
        } else if ts >= since {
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
    if lost > 0 {
        out.push(format!(
            "  timing lines lost (the queue was full or the writer was gone): {lost}"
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

    /// An ask that was received `ago` ago, with no waiting: the clocks are monotonic
    /// `Instant`s, so a test moves a moment back instead of sleeping.
    fn begin_ago(id: &str, ago_ms: u64) {
        let at = Instant::now() - Duration::from_millis(ago_ms);
        begin_tracked(id, at);
    }

    fn move_back(id: &str, which: &str, ms: u64) {
        let mut open = lock(&OPEN);
        let a = open.get_mut(id).unwrap();
        let back = Duration::from_millis(ms);
        match which {
            "dispatched" => a.dispatched = a.dispatched.map(|t| t - back),
            "cancelled" => a.cancelled = a.cancelled.map(|t| t - back),
            _ => unreachable!(),
        }
    }

    #[test]
    fn an_ask_is_timed_from_its_start() {
        begin_ago("g1", 5);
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

    /// I7: a watched launch's `verification` is what the watch saw (written when it ends, after
    /// the ask itself was finished), the cycle's own figure is left out, and a watch that saw
    /// nothing writes no `verification` at all.
    #[cfg(unix)]
    #[test]
    fn a_watched_launch_times_verification_from_the_window_seen() {
        let (seen, none) = ("t-seen", "t-none");
        for id in [seen, none] {
            begin_ago(id, 30);
            dispatched(id);
            watching(id);
            verified(id, || true);
            end(id, "answer");
            finish(id);
            assert!(is_open(id), "kept for the watch");
            assert!(!lines_of(id).iter().any(|l| l["stage"] == "verification"));
        }
        observed(seen, Some(Duration::from_millis(250)));
        observed(none, None);
        let ver: Vec<_> = lines_of(seen)
            .into_iter()
            .filter(|l| l["stage"] == "verification")
            .collect();
        assert_eq!(ver.len(), 1);
        assert_eq!(ms(&ver[0]), 250);
        assert!(lines_of(seen).iter().any(|l| l["stage"] == "answer"));
        assert!(!lines_of(none).iter().any(|l| l["stage"] == "verification"));
        assert!(!is_open(seen) && !is_open(none));
    }

    #[test]
    fn the_stages_of_an_ask_come_in_order_on_its_own_clock_and_hold_no_text() {
        let id = "t-order";
        begin_ago(id, 40);
        mark(id, "admission");
        context(id, 2);
        start(id);
        mark(id, "feedback");
        dispatched(id);
        dispatched(id); // only the first action is a stage
        lap(id, "first_word");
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
            at("admission") >= 40,
            "admission is measured from the receipt"
        );
        // From the first action to the end of the cycle: not more than the whole ask.
        let ver = lines.iter().find(|l| l["stage"] == "verification").unwrap();
        assert!(ms(ver) <= at("answer"));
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
        move_back(id, "cancelled", 20);
        since_cancel(id, "termination");
        move_back(id, "cancelled", 20);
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
        move_back(id, "cancelled", 30);
        assert!(!cancel_received(id), "a repeat is not a new cancel");
        since_cancel(id, "cancel_ack");
        let ack = lines_of(id);
        assert_eq!(ack.len(), 1);
        assert!(
            ms(&ack[0]) >= 30,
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
        assert!(
            !cancel_received(id),
            "a cancel is not stamped in private mode"
        );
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
        begin_tracked("t-fin-c", base);
        assert!(cancel_received("t-fin-b"));
        release_pending("t-fin-b"); // a call still running: its release follows
        assert!(cancel_received("t-fin-c")); // cancelled after the answer: nothing follows
        finish("t-fin-a");
        finish("t-fin-b");
        finish("t-fin-c");
        assert!(!is_open("t-fin-a") && !is_open("t-fin-c") && is_open("t-fin-b"));
        since_cancel("t-fin-b", "release");
        assert!(!is_open("t-fin-b"));
    }

    #[test]
    fn the_dispatch_shown_is_the_call_that_went_out() {
        let id = "t-undispatch";
        begin_ago(id, 50);
        dispatched(id); // action 1 passes the check ...
        undispatched(id); // ... and is taken back unsent
        assert!(lock(&OPEN).get(id).unwrap().dispatched.is_none());
        dispatched(id); // action 2 is the one that goes
        move_back(id, "dispatched", 25);
        verified(id, || true);
        let d = lines_of(id)
            .into_iter()
            .find(|l| l["stage"] == "dispatch")
            .unwrap();
        assert!(ms(&d) >= 25, "{d}");
        let v = lines_of(id)
            .into_iter()
            .find(|l| l["stage"] == "verification")
            .unwrap();
        assert!(ms(&v) >= 25, "what remained after the dispatch: {v}");
        finish(id);
    }

    #[test]
    fn the_writer_queue_keeps_order_drops_without_waiting_and_counts() {
        use std::sync::{mpsc, Arc, Mutex as StdMutex};
        // A sink that waits for the gate, so the queue fills.
        let gate = Arc::new(StdMutex::new(()));
        let (out_tx, out_rx) = mpsc::channel::<String>();
        let held = gate.lock().unwrap();
        let g2 = gate.clone();
        let tx = spawn_writer(move |line| {
            drop(g2.lock().unwrap());
            let _ = out_tx.send(line);
        });
        let mut dropped = 0;
        for i in 0..(QUEUE + 50) {
            if !enqueue(&tx, format!("l{i}")) {
                dropped += 1;
            }
        }
        // One line may be in the sink's hands, QUEUE are queued: the rest were refused at once.
        assert!((49..=50).contains(&dropped), "{dropped}");
        drop(held);
        let mut got = Vec::new();
        while got.len() < QUEUE {
            got.push(
                out_rx
                    .recv_timeout(Duration::from_secs(10))
                    .expect("the writer drains"),
            );
        }
        let n: Vec<usize> = got.iter().map(|l| l[1..].parse().unwrap()).collect();
        assert!(n.windows(2).all(|w| w[0] < w[1]), "in order");
        // A writer that is gone refuses and counts too.
        let (dead_tx, dead_rx) = mpsc::sync_channel::<String>(1);
        drop(dead_rx);
        assert!(!enqueue(&dead_tx, "x".into()));
        assert!(DROPPED.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn the_report_says_how_many_lines_were_lost() {
        let t = "{\"ts\":100,\"stage\":\"dropped\",\"ms\":7}\n";
        let out = report(t, "", 50, 7);
        assert!(out.contains("lost"), "{out}");
        assert!(out.contains(": 7"), "{out}");
    }

    #[cfg(unix)]
    #[test]
    fn a_loose_leftover_tmp_file_does_not_loosen_the_rotated_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("friday-timings-tmp-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("timings.jsonl");
        let tmp = p.with_extension("jsonl.tmp");
        std::fs::write(&tmp, "old").unwrap();
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o666)).unwrap();
        for n in 0..40 {
            write_line_in(
                &p,
                &format!("{{\"n\":{n},\"pad\":\"{}\"}}", "x".repeat(60)),
                1_000,
                5,
            );
        }
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The caller-side cost the technical-debt register (TD-19) quotes: the switch look and
    /// the private-marker look, per pair. `cargo test -p friday-mobile --lib timings::tests::cost
    /// -- --nocapture` prints the figures; the bound is loose on purpose.
    #[test]
    fn cost_of_the_switch_and_marker_looks_is_microseconds() {
        let dir =
            std::env::temp_dir().join(format!("friday-timings-cost-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        TEST_CONFIG.with(|c| *c.borrow_mut() = Some(dir.clone()));
        let per_pair = |n: u32| {
            let t = Instant::now();
            for _ in 0..n {
                std::hint::black_box((enabled(), private()));
            }
            t.elapsed().as_nanos() as f64 / f64::from(n) / 1000.0
        };
        let absent = per_pair(2000); // no marker file (the normal case)
                                     // A marker file written just now is read every time (its stamp is too fresh to trust).
        std::fs::write(dir.join("friday.env"), "FOO=1\n").unwrap();
        let fresh = per_pair(2000);
        eprintln!("enabled()+private(): {absent:.1} us with no marker file, {fresh:.1} us with a fresh one");
        TEST_CONFIG.with(|c| *c.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(absent < 500.0 && fresh < 500.0, "{absent} {fresh}");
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
        if cfg!(any(target_os = "linux", windows)) {
            let a = boot_ms_now().unwrap();
            let b = boot_ms_now().unwrap();
            assert!(b >= a && a > 0);
        }
    }

    #[test]
    fn a_card_drawn_counts_only_after_a_press_and_when_both_are_of_now() {
        assert_eq!(react_ms(1_000, 1_040, Some(1_500)), Some(40));
        assert_eq!(react_ms(1_000, 1_000, Some(1_500)), Some(0));
        assert_eq!(
            react_ms(1_040, 1_000, Some(1_500)),
            None,
            "drawn before the press"
        );
        assert_eq!(
            react_ms(1_000, 2_000, Some(1_500)),
            None,
            "drawn in the future"
        );
        assert_eq!(
            react_ms(1_000, 1_040, Some(200_000)),
            None,
            "both older than a minute"
        );
        assert_eq!(react_ms(1_000, 1_040, None), None, "no clock here");
        assert_eq!(
            react_ms(100_000, 160_000, Some(161_000)),
            None,
            "a press older than a minute"
        );
    }

    #[test]
    fn react_is_recorded_only_for_a_tracked_ask() {
        let now = boot_ms_now().unwrap_or(1_000_000);
        react("t-react-untracked", now, now);
        assert!(lines_of("t-react-untracked").is_empty());
    }

    #[test]
    fn a_garbage_or_future_stamp_makes_no_line_and_a_good_one_does() {
        let Some(now) = boot_ms_now() else { return };
        let id = "t-stamps";
        begin_ago(id, 5);
        // Garbage, the far future and a card before its press: nothing is invented.
        press(id, u64::MAX);
        press(id, now + 3_600_000);
        react(id, u64::MAX, u64::MAX);
        react(id, now, now.saturating_sub(10));
        react(id, now + 5_000, now + 6_000);
        assert!(lines_of(id).is_empty(), "{:?}", lines_of(id));
        // A press a moment ago and a card just after it are recorded, in milliseconds.
        let pressed = now.saturating_sub(30);
        press(id, pressed);
        react(id, pressed, pressed + 10);
        let l = lines_of(id);
        assert_eq!(l.len(), 2, "{l:?}");
        assert_eq!(l[0]["stage"], "press");
        assert!(ms(&l[0]) >= 30 && ms(&l[0]) < 60_000);
        assert_eq!(l[1]["stage"], "react");
        assert_eq!(ms(&l[1]), 10);
        // Nothing but a stage and milliseconds: no text.
        assert!(l.iter().all(|x| x.get("at").is_none()));
    }

    // The clock the Windows tray reads (`Environment.TickCount64`, GetTickCount64) and the
    // daemon's are one: a stamp taken, then the daemon's reading a moment later, gives an age
    // near the wait, and the age of a stamp in the future is refused.
    #[cfg(windows)]
    #[test]
    fn the_windows_clock_agrees_with_a_stamp_taken_before_it() {
        let stamp = boot_ms_now().unwrap();
        let t = Instant::now();
        std::thread::sleep(Duration::from_millis(120));
        let now = boot_ms_now().unwrap();
        let waited = t.elapsed().as_millis() as u64;
        let age = press_age_ms(stamp, Some(now)).expect("a stamp of now");
        // GetTickCount64 steps by the system timer (10 to 16 ms).
        assert!(
            age.abs_diff(waited) <= 40,
            "age {age} ms, waited {waited} ms"
        );
        assert_eq!(press_age_ms(now + 5_000, Some(now)), None);
        assert!(now > 0);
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
