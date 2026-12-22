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
//! `dispatch` (the first action let through), `verification` (from that
//! dispatch to the end of the cycle), `cancel_ack`, `termination` and `release`
//! (from the cancel). A line is `{ts, goal_id, stage, ms}` and, for the stages
//! kept on the ask's own clock, `at`: milliseconds since the daemon got the ask.
//! Only monotonic clocks make a duration (`ts` is for choosing days); no line
//! holds any text. With `ask-timings` off an ask is not even tracked.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// One timed thing (an ask by its request id, a screen capture) and the moments of it that
/// later stages are measured from. All of them are monotonic.
struct Ask {
    /// The daemon got the ask (`at` of every line is measured from here).
    received: Instant,
    /// The goal started running (`first_word` and `answer` are measured from here).
    started: Instant,
    /// The first action the final dispatch check let through.
    dispatched: Option<Instant>,
    /// A cancel for it arrived.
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

/// How long the `ask-timings` answer is reused: the switch is a file, and it is read
/// about once per ask rather than at every stage (no timer; a change shows from the next
/// ask after this).
const SWITCH_TTL: Duration = Duration::from_secs(2);
static SWITCH: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Whether `ask-timings` is on, from the last look at the switch if that was just now.
fn enabled() -> bool {
    let mut seen = SWITCH.lock().unwrap();
    if let Some((at, on)) = *seen {
        if at.elapsed() < SWITCH_TTL {
            return on;
        }
    }
    let on = crate::features::on("ask-timings");
    *seen = Some((Instant::now(), on));
    on
}

/// Something started now (an ask, by its goal id; a screen capture).
pub fn start(key: &str) {
    let now = Instant::now();
    let mut open = OPEN.lock().unwrap();
    if let Some(ask) = open.get_mut(key) {
        // The ask was seen at the door already: its goal starts now.
        ask.started = now;
        return;
    }
    if !enabled() {
        return;
    }
    // An ask that never finished isn't kept for ever.
    open.retain(|_, a| a.received.elapsed() < Duration::from_secs(600));
    open.insert(key.to_string(), Ask::new(now));
}

/// The daemon got ask `id` at `received` (taken first thing, before anything else is done
/// with it). Off, or in private mode, it is not tracked at all: later stages find nothing
/// to record and cost a map lookup.
pub fn begin_at(id: &str, received: Instant) {
    if !enabled() || crate::find_launch::private_live() {
        return;
    }
    let mut open = OPEN.lock().unwrap();
    open.retain(|_, a| a.received.elapsed() < Duration::from_secs(600));
    open.insert(id.to_string(), Ask::new(received));
}

#[cfg(test)]
fn begin_tracked(id: &str, received: Instant) {
    OPEN.lock()
        .unwrap()
        .insert(id.to_string(), Ask::new(received));
}

/// `stage` of `id` reached now, measured from when the ask was received.
pub fn mark(id: &str, stage: &str) {
    let at = OPEN.lock().unwrap().get(id).map(|a| a.received);
    if let Some(t) = at {
        let ms = t.elapsed().as_millis() as u64;
        record_at(id, stage, ms, Some(ms));
    }
}

/// How long the hotkey took to reach the daemon: the host said when it fired, in
/// milliseconds since boot (CLOCK_BOOTTIME, which only goes forward).
pub fn press(id: &str, press_boot_ms: u64) {
    if !OPEN.lock().unwrap().contains_key(id) {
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
    let at = OPEN.lock().unwrap().get(id).map(|a| a.received.elapsed());
    if let Some(at) = at {
        record_at(id, "context", ms, Some(at.as_millis() as u64));
    }
}

/// The first action of `id` passed the final dispatch check (later ones are not stages).
pub fn dispatched(id: &str) {
    let at = {
        let mut open = OPEN.lock().unwrap();
        match open.get_mut(id) {
            Some(a) if a.dispatched.is_none() => {
                a.dispatched = Some(Instant::now());
                Some(a.received.elapsed().as_millis() as u64)
            }
            _ => None,
        }
    };
    if let Some(ms) = at {
        record_at(id, "dispatch", ms, Some(ms));
    }
}

/// The cycle of `id` ended after an action was dispatched: how long its checking took.
pub fn verified(id: &str) {
    let ms = {
        let open = OPEN.lock().unwrap();
        open.get(id).and_then(|a| {
            Some((
                a.dispatched?.elapsed().as_millis() as u64,
                a.received.elapsed().as_millis() as u64,
            ))
        })
    };
    if let Some((ms, at)) = ms {
        record_at(id, "verification", ms, Some(at));
    }
}

/// A cancel for `id` arrived now.
pub fn cancel_received(id: &str) {
    if let Some(a) = OPEN.lock().unwrap().get_mut(id) {
        a.cancelled.get_or_insert_with(Instant::now);
    }
}

/// `stage` (`cancel_ack`, `termination` or `release`) of the cancel of `id`, measured from
/// when the cancel arrived. `release` is the last of an ask: it is done with after it.
pub fn since_cancel(id: &str, stage: &str) {
    let (ms, at) = {
        let mut open = OPEN.lock().unwrap();
        let Some(a) = open.get(id) else { return };
        let Some(c) = a.cancelled else { return };
        let out = (
            c.elapsed().as_millis() as u64,
            a.received.elapsed().as_millis() as u64,
        );
        if stage == "release" {
            open.remove(id);
        }
        out
    };
    record_at(id, stage, ms, Some(at));
}

/// `stage` took this long since `key` started; `key` stays open.
pub fn lap(key: &str, stage: &str) {
    let at = OPEN
        .lock()
        .unwrap()
        .get(key)
        .map(|a| (a.started, a.received));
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

/// Like [`end`], attributing the timing line to `goal_id` when known.
pub fn end_for(key: &str, goal_id: Option<&str>, stage: &str) {
    let at = OPEN.lock().unwrap().remove(key);
    if let Some(a) = at {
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

#[cfg(not(test))]
fn emit(obj: &serde_json::Value) {
    write_line(&obj.to_string());
}

// Tests never write to the person's own folder: they read what would have been written.
#[cfg(test)]
thread_local! {
    static WRITTEN: std::cell::RefCell<Vec<serde_json::Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn emit(obj: &serde_json::Value) {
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
    let _one = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let _ = crate::jsonl::append(p, line);
    if std::fs::metadata(p).is_ok_and(|m| m.len() > rotate_over) {
        if let Ok(text) = std::fs::read_to_string(p) {
            let lines: Vec<&str> = text.lines().collect();
            let keep = lines[lines.len().saturating_sub(keep_lines)..].join("\n") + "\n";
            // A reader never sees it half written.
            let tmp = p.with_extension("jsonl.tmp");
            if std::fs::write(&tmp, keep).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        }
    }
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

    #[test]
    fn an_ask_is_timed_from_its_start() {
        start("g1");
        std::thread::sleep(Duration::from_millis(5));
        lap("g1", "first_word");
        end("g1", "answer");
        assert!(!OPEN.lock().unwrap().contains_key("g1"));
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
        std::thread::sleep(Duration::from_millis(3));
        mark(id, "admission");
        context(id, 2);
        start(id);
        mark(id, "feedback");
        std::thread::sleep(Duration::from_millis(3));
        dispatched(id);
        dispatched(id); // only the first action is a stage
        lap(id, "first_word");
        std::thread::sleep(Duration::from_millis(3));
        verified(id);
        end(id, "answer");
        let lines = lines_of(id);
        let stages: Vec<&str> = lines.iter().map(|l| l["stage"].as_str().unwrap()).collect();
        assert_eq!(
            stages,
            [
                "admission",
                "context",
                "feedback",
                "dispatch",
                "first_word",
                "verification",
                "answer"
            ]
        );
        let ats: Vec<u64> = lines.iter().map(|l| l["at"].as_u64().unwrap()).collect();
        assert!(ats.windows(2).all(|w| w[0] <= w[1]), "monotonic: {ats:?}");
        assert!(
            ats[0] >= 3,
            "admission is measured from the receipt: {ats:?}"
        );
        // From the first action to the end of the cycle: not more than the whole ask.
        let ver = lines.iter().find(|l| l["stage"] == "verification").unwrap();
        assert!(ms(ver) >= 3 && ms(ver) <= *ats.last().unwrap());
        // Ids, stage names and milliseconds only.
        for l in &lines {
            for k in l.as_object().unwrap().keys() {
                assert!(
                    ["ts", "goal_id", "stage", "ms", "at"].contains(&k.as_str()),
                    "{k}"
                );
            }
        }
        assert!(
            !OPEN.lock().unwrap().contains_key(id),
            "ended asks are forgotten"
        );
    }

    #[test]
    fn a_cancel_is_acknowledged_then_terminated_then_released_in_that_order() {
        let id = "t-cancel";
        begin_tracked(id, Instant::now());
        start(id);
        cancel_received(id);
        since_cancel(id, "cancel_ack");
        std::thread::sleep(Duration::from_millis(3));
        since_cancel(id, "termination");
        std::thread::sleep(Duration::from_millis(3));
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
        assert!(got[1].1 >= 3 && got[2].1 >= 6, "{got:?}");
        assert!(
            !OPEN.lock().unwrap().contains_key(id),
            "released: done with"
        );
    }

    #[test]
    fn an_ask_that_was_never_tracked_records_nothing() {
        // The switch was off (or it was private) when it came in: no entry, no line.
        let id = "t-untracked";
        mark(id, "admission");
        context(id, 5);
        dispatched(id);
        verified(id);
        cancel_received(id);
        since_cancel(id, "cancel_ack");
        press(id, 1);
        assert!(lines_of(id).is_empty());
        assert!(!OPEN.lock().unwrap().contains_key(id));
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
