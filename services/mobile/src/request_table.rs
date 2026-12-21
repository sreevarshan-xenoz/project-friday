//! The request table: every ask the runner admits, from admission to its end (K3).
//!
//! An ask gets its id when it is admitted, before anyone is told it was accepted, and
//! keeps it for good: queued, running, then one terminal outcome. The runner works one
//! goal at a time (one Executive), so the table holds one running request and a bounded
//! number of waiting ones (4 by default, `FRIDAY_GOAL_QUEUE` sets it); a request that
//! does not fit is `Busy` and never enters. A queued request can be cancelled and then
//! never starts. The table is in memory only: after a restart nothing is replayed, and
//! an id it does not know is `Unknown`.
//!
//! Each admitted request also gets a generation, a number that is never used twice in
//! this run (K4). A cancel or pause names the id and, when its sender knows it, the
//! generation; one that does not name this very request touches nothing and is told
//! `unknown` or `finished`.
//!
//! The state.json writer reads [`RequestTable::snapshot`] to rebuild `current` and
//! `queue` when it has lost events to lag.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Notify;

/// Waiting places behind the running goal.
pub const DEFAULT_WAITING: usize = 4;
const MAX_WAITING: usize = 64;
/// How long a finished request is remembered (its outcome, by id).
const KEEP_FINISHED: Duration = Duration::from_secs(600);

/// A new request id, made before the ask is accepted.
pub fn new_id() -> String {
    format!("goal-{}", uuid::Uuid::new_v4().simple())
}

/// The number of waiting places from `FRIDAY_GOAL_QUEUE` (0 to 64); anything else is
/// the default.
pub fn waiting_from_env() -> usize {
    waiting_from(std::env::var("FRIDAY_GOAL_QUEUE").ok().as_deref())
}

fn waiting_from(value: Option<&str>) -> usize {
    value
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| *n <= MAX_WAITING)
        .unwrap_or(DEFAULT_WAITING)
}

/// What admitting an ask came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    /// Nothing was ahead of it: it runs next.
    Running,
    /// This many requests are ahead of it (1 = it runs after the one now running).
    Queued(usize),
    /// 1 running and every waiting place are taken: it was not admitted.
    Busy,
}

/// What cancelling an id found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cancel {
    /// It had not started: it is gone and never will (the runner says so).
    Queued { goal: String, session_id: String },
    /// It is running: the runner stops it at its next boundary.
    Running,
    /// It had already ended with this outcome.
    Finished(String),
    /// Not an id this table knows (never admitted, expired, or from before a restart).
    Unknown,
}

/// Where an id stands, for a pause (it changes nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// It is running now.
    Running,
    /// It has not started.
    Queued,
    /// It had already ended with this outcome.
    Finished(String),
    /// Not this request: never admitted, expired, from before a restart, or another
    /// generation.
    Unknown,
}

/// The request that runs next, taken off the table.
#[derive(Debug)]
pub struct Started {
    pub id: String,
    pub payload: Value,
}

#[derive(Debug)]
struct Entry {
    id: String,
    generation: u64,
    goal: String,
    payload: Value,
    admitted_ms: u64,
    /// Made ready by [`RequestTable::make_ready`]: only then may the worker start it.
    ready: bool,
    started_ms: Option<u64>,
    /// How many actions were handed to the world under this request's final dispatch
    /// check (K6), not counting those that turned out never to have gone.
    dispatched: u32,
}

#[derive(Debug)]
struct Done {
    id: String,
    generation: u64,
    outcome: String,
    at: Instant,
    finished_ms: u64,
}

/// What the state.json writer needs, copied out so no lock is held while it writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The request running now, or the one admitted to run next.
    pub current: Option<CurrentRequest>,
    /// Waiting behind it, in order. No goal text.
    pub queue: Vec<QueuedRequest>,
    /// The last few that ended (outcome only), newest last.
    pub recent: Vec<FinishedRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentRequest {
    pub id: String,
    pub goal: String,
    /// `None` while it is admitted but not yet picked up.
    pub started_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedRequest {
    pub id: String,
    pub admitted_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedRequest {
    pub id: String,
    pub outcome: String,
    pub finished_ms: u64,
}

/// Admitted requests in order (the first is running or next) plus the recently ended.
#[derive(Debug)]
pub struct RequestTable {
    entries: VecDeque<Entry>,
    recent: VecDeque<Done>,
    waiting: usize,
    /// The generation the next admitted request gets (1, 2, 3, ...).
    next_generation: u64,
}

impl RequestTable {
    pub fn new(waiting: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            recent: VecDeque::new(),
            waiting: waiting.min(MAX_WAITING),
            next_generation: 1,
        }
    }

    /// Admit an ask under its id. `payload` is the `plan.goal` payload the runner will
    /// run. A full table changes nothing. The ask cannot start until it is made ready
    /// ([`Self::make_ready`]), so its `plan.goal` can be published first.
    pub fn admit(&mut self, id: String, payload: Value) -> Admission {
        let ahead = self.entries.len();
        if ahead > self.waiting {
            return Admission::Busy;
        }
        let goal = payload
            .get("goal")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let generation = self.next_generation;
        self.next_generation += 1;
        self.entries.push_back(Entry {
            id,
            generation,
            goal,
            payload,
            admitted_ms: crate::shell_state::now_ms(),
            ready: false,
            started_ms: None,
            dispatched: 0,
        });
        if ahead == 0 {
            Admission::Running
        } else {
            Admission::Queued(ahead)
        }
    }

    /// Let the worker start `id` (its `plan.goal` has been published).
    pub fn make_ready(&mut self, id: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.ready = true;
        }
    }

    /// Take the next request to run: the first one, if it is ready and has not started
    /// (the runner works one goal at a time, in the order admitted, so a first one that
    /// is not ready yet holds the others back).
    pub fn start_next(&mut self) -> Option<Started> {
        let first = self
            .entries
            .front_mut()
            .filter(|e| e.ready && e.started_ms.is_none())?;
        first.started_ms = Some(crate::shell_state::now_ms());
        Some(Started {
            id: first.id.clone(),
            payload: first.payload.clone(),
        })
    }

    /// The generation `id` was admitted under, while it is running or waiting.
    pub fn generation(&self, id: &str) -> Option<u64> {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.generation)
    }

    /// The generation of `id`, whether it is running, waiting or recently ended.
    pub fn known_generation(&self, id: &str) -> Option<u64> {
        let now = Instant::now();
        self.generation(id).or_else(|| {
            self.recent
                .iter()
                .find(|d| d.id == id && now.duration_since(d.at) < KEEP_FINISHED)
                .map(|d| d.generation)
        })
    }

    /// The running request's id and generation, if one is running.
    pub fn running(&self) -> Option<(String, u64)> {
        self.entries
            .front()
            .filter(|e| e.started_ms.is_some())
            .map(|e| (e.id.clone(), e.generation))
    }

    /// The final dispatch check passed for the running request `id` of `generation`
    /// (K6): from now on it counts as dispatched. `false` and nothing marked when that
    /// is not the request running now. Called under the table's lock with the flag
    /// reads, so a cancel lands either before it or after it.
    pub fn mark_dispatched(&mut self, id: &str, generation: u64) -> bool {
        match self
            .entries
            .front_mut()
            .filter(|e| e.id == id && e.generation == generation && e.started_ms.is_some())
        {
            Some(e) => {
                e.dispatched += 1;
                true
            }
            None => false,
        }
    }

    /// A call that was marked turned out never to have been sent (its program was not
    /// there to take it): it no longer counts.
    pub fn unmark_dispatched(&mut self, id: &str, generation: u64) {
        if let Some(e) = self
            .entries
            .front_mut()
            .filter(|e| e.id == id && e.generation == generation)
        {
            e.dispatched = e.dispatched.saturating_sub(1);
        }
    }

    /// How many calls were let through for `id` by the final dispatch check (K6).
    pub fn dispatch_marks(&self, id: &str) -> u32 {
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map_or(0, |e| e.dispatched)
    }

    /// Whether an action was handed to the world under `id`'s final dispatch check.
    pub fn dispatched(&self, id: &str) -> bool {
        self.entries.iter().any(|e| e.id == id && e.dispatched > 0)
    }

    /// Cancel by id (and by generation when the sender knows it: one that is not this
    /// request's is `Unknown`, and nothing changes). A request that had not started is
    /// removed on the spot.
    pub fn cancel(&mut self, id: &str, generation: Option<u64>) -> Cancel {
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.id == id && generation.is_none_or(|g| g == e.generation))
        {
            if self.entries[i].started_ms.is_some() {
                return Cancel::Running;
            }
            let gone = self.entries.remove(i).expect("position is in range");
            let session_id = gone
                .payload
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            self.note_done(gone.id, gone.generation, "cancelled");
            return Cancel::Queued {
                goal: gone.goal,
                session_id,
            };
        }
        match self.finished(id, generation) {
            Some(outcome) => Cancel::Finished(outcome),
            None => Cancel::Unknown,
        }
    }

    /// Where `id` (and `generation`, when the sender knows it) stands. Nothing changes.
    pub fn place(&self, id: &str, generation: Option<u64>) -> Place {
        if let Some(e) = self
            .entries
            .iter()
            .find(|e| e.id == id && generation.is_none_or(|g| g == e.generation))
        {
            return if e.started_ms.is_some() {
                Place::Running
            } else {
                Place::Queued
            };
        }
        match self.finished(id, generation) {
            Some(outcome) => Place::Finished(outcome),
            None => Place::Unknown,
        }
    }

    /// How a recently ended request ended.
    fn finished(&self, id: &str, generation: Option<u64>) -> Option<String> {
        let now = Instant::now();
        self.recent
            .iter()
            .find(|d| {
                d.id == id
                    && generation.is_none_or(|g| g == d.generation)
                    && now.duration_since(d.at) < KEEP_FINISHED
            })
            .map(|d| d.outcome.clone())
    }

    /// Whether `id` is the request running now.
    pub fn is_running(&self, id: &str) -> bool {
        self.entries
            .front()
            .is_some_and(|e| e.id == id && e.started_ms.is_some())
    }

    /// The running request has ended with `outcome` (`completed`, `failed`,
    /// `cancelled`, `paused`, `recoverable`).
    pub fn finish(&mut self, id: &str, outcome: &str) {
        let generation = match self.entries.iter().position(|e| e.id == id) {
            Some(i) => self.entries.remove(i).map_or(0, |e| e.generation),
            None => 0,
        };
        self.note_done(id.to_string(), generation, outcome);
    }

    /// Nothing is running, waiting or about to run.
    pub fn is_idle(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_at(Instant::now())
    }

    fn snapshot_at(&self, now: Instant) -> Snapshot {
        Snapshot {
            current: self.entries.front().map(|e| CurrentRequest {
                id: e.id.clone(),
                goal: e.goal.clone(),
                started_ms: e.started_ms,
            }),
            queue: self
                .entries
                .iter()
                .skip(1)
                .map(|e| QueuedRequest {
                    id: e.id.clone(),
                    admitted_ms: e.admitted_ms,
                })
                .collect(),
            recent: self
                .recent
                .iter()
                .filter(|d| now.duration_since(d.at) < KEEP_FINISHED)
                .map(|d| FinishedRequest {
                    id: d.id.clone(),
                    outcome: d.outcome.clone(),
                    finished_ms: d.finished_ms,
                })
                .collect(),
        }
    }

    /// Remember an ended request; the table keeps the last `waiting + 1`.
    fn note_done(&mut self, id: String, generation: u64, outcome: &str) {
        self.recent.push_back(Done {
            id,
            generation,
            outcome: outcome.to_string(),
            at: Instant::now(),
            finished_ms: crate::shell_state::now_ms(),
        });
        while self.recent.len() > self.waiting + 1 {
            self.recent.pop_front();
        }
    }
}

/// The table and the wake-up for the runner's worker, shared by the runner, its handle
/// and the control subscriber.
#[derive(Clone, Debug)]
pub struct Requests {
    table: Arc<Mutex<RequestTable>>,
    wake: Arc<Notify>,
}

impl Requests {
    pub fn new(waiting: usize) -> Self {
        Self {
            table: Arc::new(Mutex::new(RequestTable::new(waiting))),
            wake: Arc::new(Notify::new()),
        }
    }

    /// The table, for a short critical section (never held across an await).
    pub fn lock(&self) -> MutexGuard<'_, RequestTable> {
        self.table.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Make `id` startable and tell the worker. A wake-up that comes while the worker
    /// is busy is kept, so it is never missed.
    pub fn wake(&self, id: &str) {
        self.lock().make_ready(id);
        self.wake.notify_one();
    }

    /// Wait for a [`Self::wake`] (no timer).
    pub async fn woken(&self) {
        self.wake.notified().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ask(goal: &str) -> Value {
        json!({ "goal": goal, "session_id": "s1" })
    }

    /// Admit and make startable at once (what the bus path does).
    fn admit_ready(t: &mut RequestTable, id: String, payload: Value) -> Admission {
        let admission = t.admit(id.clone(), payload);
        t.make_ready(&id);
        admission
    }

    /// An ask is not startable between `admit` and being made ready: the gateway
    /// publishes `plan.goal` in that gap, and `goal.started` must not come before it.
    #[test]
    fn an_ask_cannot_start_before_it_is_made_ready() {
        let mut t = RequestTable::new(4);
        t.admit("a".into(), ask("a"));
        assert!(t.start_next().is_none(), "not ready: not startable");
        // A later ask that is ready does not jump the one in front.
        admit_ready(&mut t, "b".into(), ask("b"));
        assert!(t.start_next().is_none());
        t.make_ready("a");
        assert_eq!(t.start_next().unwrap().id, "a");
        t.finish("a", "completed");
        assert_eq!(t.start_next().unwrap().id, "b");
    }

    #[test]
    fn one_runs_four_wait_and_the_sixth_is_busy() {
        let mut t = RequestTable::new(4);
        assert_eq!(
            admit_ready(&mut t, "a".into(), ask("a")),
            Admission::Running
        );
        for (n, id) in ["b", "c", "d", "e"].iter().enumerate() {
            assert_eq!(
                admit_ready(&mut t, (*id).into(), ask(id)),
                Admission::Queued(n + 1)
            );
        }
        assert_eq!(admit_ready(&mut t, "f".into(), ask("f")), Admission::Busy);
        // The busy one never entered.
        let s = t.snapshot();
        assert_eq!(s.current.unwrap().id, "a");
        assert_eq!(
            s.queue.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
            ["b", "c", "d", "e"]
        );
        assert_eq!(t.cancel("f", None), Cancel::Unknown);
    }

    #[test]
    fn the_waiting_places_follow_the_setting() {
        assert_eq!(waiting_from(None), 4);
        assert_eq!(waiting_from(Some("7")), 7);
        assert_eq!(waiting_from(Some(" 0 ")), 0);
        assert_eq!(waiting_from(Some("65")), 4);
        assert_eq!(waiting_from(Some("many")), 4);
        let mut t = RequestTable::new(0);
        assert_eq!(
            admit_ready(&mut t, "a".into(), ask("a")),
            Admission::Running
        );
        assert_eq!(admit_ready(&mut t, "b".into(), ask("b")), Admission::Busy);
    }

    #[test]
    fn requests_run_in_order_one_at_a_time() {
        let mut t = RequestTable::new(4);
        admit_ready(&mut t, "a".into(), ask("a"));
        admit_ready(&mut t, "b".into(), ask("b"));
        t.make_ready("a");
        t.make_ready("b");
        assert_eq!(t.start_next().unwrap().id, "a");
        assert!(t.is_running("a"));
        // Nothing else starts while one runs.
        assert!(t.start_next().is_none());
        assert!(!t.is_running("b"));
        t.finish("a", "completed");
        assert!(!t.is_idle());
        assert_eq!(t.start_next().unwrap().id, "b");
        t.finish("b", "failed");
        assert!(t.is_idle());
        assert!(t.start_next().is_none());
    }

    #[test]
    fn a_queued_cancel_removes_it_so_it_never_starts() {
        let mut t = RequestTable::new(4);
        admit_ready(&mut t, "a".into(), ask("first"));
        admit_ready(&mut t, "b".into(), ask("second"));
        admit_ready(&mut t, "c".into(), ask("third"));
        assert_eq!(t.start_next().unwrap().id, "a");
        assert_eq!(
            t.cancel("b", None),
            Cancel::Queued {
                goal: "second".into(),
                session_id: "s1".into()
            }
        );
        // It is not in the order any more, and its outcome is kept by id.
        assert_eq!(t.cancel("b", None), Cancel::Finished("cancelled".into()));
        t.finish("a", "completed");
        assert_eq!(t.start_next().unwrap().id, "c");
    }

    #[test]
    fn a_running_request_is_cancelled_by_the_runner_not_removed() {
        let mut t = RequestTable::new(4);
        admit_ready(&mut t, "a".into(), ask("a"));
        // Admitted to run next but not picked up yet: it has not started, so it goes.
        assert!(matches!(t.cancel("a", None), Cancel::Queued { .. }));
        admit_ready(&mut t, "b".into(), ask("b"));
        t.start_next();
        assert_eq!(t.cancel("b", None), Cancel::Running);
        assert!(t.is_running("b"), "still there until the runner ends it");
    }

    #[test]
    fn an_id_the_table_does_not_know_is_unknown() {
        let mut t = RequestTable::new(4);
        assert_eq!(
            t.cancel("goal-from-before-a-restart", None),
            Cancel::Unknown
        );
        admit_ready(&mut t, "a".into(), ask("a"));
        t.start_next();
        t.finish("a", "completed");
        assert_eq!(t.cancel("a", None), Cancel::Finished("completed".into()));
    }

    #[test]
    fn finished_requests_are_kept_for_a_while_and_a_few() {
        let mut t = RequestTable::new(2);
        for n in 0..5 {
            let id = format!("g{n}");
            admit_ready(&mut t, id.clone(), ask(&id));
            t.start_next();
            t.finish(&id, "completed");
        }
        let s = t.snapshot();
        // waiting + 1 = 3, the newest.
        assert_eq!(
            s.recent.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["g2", "g3", "g4"]
        );
        // Past ten minutes they are gone from the snapshot.
        let later = Instant::now() + KEEP_FINISHED + Duration::from_secs(1);
        assert!(t.snapshot_at(later).recent.is_empty());
    }

    #[test]
    fn the_snapshot_holds_no_goal_text_for_the_queue() {
        let mut t = RequestTable::new(4);
        admit_ready(&mut t, "a".into(), ask("run"));
        admit_ready(&mut t, "b".into(), ask("secret words"));
        let s = t.snapshot();
        assert_eq!(s.queue.len(), 1);
        assert!(!format!("{:?}", s.queue).contains("secret"));
    }

    /// K4: every request has its own generation; a cancel or pause that names another
    /// one touches nothing, whether the request is waiting, running or ended.
    #[test]
    fn a_generation_that_is_not_the_requests_touches_nothing() {
        let mut t = RequestTable::new(4);
        admit_ready(&mut t, "a".into(), ask("a"));
        admit_ready(&mut t, "b".into(), ask("b"));
        let (ga, gb) = (t.generation("a").unwrap(), t.generation("b").unwrap());
        assert_ne!(ga, gb);
        t.start_next();
        // Running or waiting: the wrong generation is not this request.
        assert_eq!(t.cancel("a", Some(gb)), Cancel::Unknown);
        assert_eq!(t.cancel("b", Some(ga)), Cancel::Unknown);
        assert_eq!(t.place("a", Some(gb)), Place::Unknown);
        assert_eq!(t.place("a", Some(ga)), Place::Running);
        assert_eq!(t.place("b", None), Place::Queued);
        assert!(
            t.is_running("a") && t.generation("b") == Some(gb),
            "unchanged"
        );
        // The right one (or none named) works.
        assert!(matches!(t.cancel("b", Some(gb)), Cancel::Queued { .. }));
        t.finish("a", "completed");
        // Ended: only its own generation finds it.
        assert_eq!(
            t.cancel("a", Some(ga)),
            Cancel::Finished("completed".into())
        );
        assert_eq!(t.cancel("a", Some(ga + 100)), Cancel::Unknown);
        assert_eq!(t.place("a", None), Place::Finished("completed".into()));
        assert_eq!(t.place("b", Some(gb)), Place::Finished("cancelled".into()));
        // A generation is never used twice, even after the table has emptied.
        admit_ready(&mut t, "c".into(), ask("c"));
        let gc = t.generation("c").unwrap();
        assert!(gc > ga && gc > gb);
        // Late cancels for a and b never reach c.
        assert_eq!(t.cancel("a", None), Cancel::Finished("completed".into()));
        assert_eq!(t.place("c", None), Place::Queued);
    }

    #[tokio::test]
    async fn a_wake_before_the_wait_is_not_lost() {
        let r = Requests::new(4);
        r.lock().admit("a".into(), ask("a"));
        r.wake("a");
        assert!(r.lock().start_next().is_some(), "wake makes it ready");
        tokio::time::timeout(Duration::from_secs(5), r.woken())
            .await
            .expect("the kept wake-up ends the wait at once");
    }
}
