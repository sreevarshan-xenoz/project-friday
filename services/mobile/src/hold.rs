//! Who still holds the desktop (K5): the one place that knows an action the runner
//! handed to an adapter is still running after its request ended.
//!
//! Dropping a future does not stop what it started (a spawned thread running
//! `hyprctl`, a host that finishes the request it was sent), so a cancelled step
//! cannot be called finished. The desktop tool runs each adapter call as its own task
//! holding a [`Busy`] guard; a cancel ends the request at once, the task goes on, and
//! the hold says so until the adapter returns (`terminating`, then released). The next
//! request's first dispatch waits for the release up to a bound, and is refused with
//! a plain sentence when it does not come. It is state in a small struct (a count and
//! a wake), not a lock anyone queues on.
//!
//! It also counts what was handed to an OS or a shell, so a cancelled request can say
//! whether anything had been dispatched (`dispatched`) or nothing had (`prevented`).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;

/// How long a dispatch waits for the previous request's action to return.
pub const RELEASE_WAIT: Duration = Duration::from_secs(5);

/// The sentence for a step refused because the last action has not returned.
pub const NOT_FINISHED: &str = "the last action hasn't finished; I didn't act";

#[derive(Default)]
pub struct Hold {
    /// Actions handed to an adapter that has not returned.
    running: AtomicUsize,
    /// Every action handed to an OS, app or shell in this run.
    dispatched: AtomicU64,
    released: Notify,
    /// The request the runner is running now: a call that begins is that request's.
    current: Mutex<String>,
    /// The request whose call is running; cleared when it returns.
    owner: Mutex<Option<String>>,
}

impl Hold {
    /// An action is being handed to an adapter; the guard says it is still running
    /// until it drops (when the adapter returns, whoever stopped waiting for it).
    pub fn begin(self: &Arc<Self>) -> Busy {
        self.dispatched.fetch_add(1, Ordering::SeqCst);
        self.begin_read()
    }

    /// [`Self::begin`] for a call that only looks (listing windows): it holds the
    /// desktop while it runs, but nothing was changed, so it is not counted as sent.
    pub fn begin_read(self: &Arc<Self>) -> Busy {
        *self.owner.lock().unwrap() = Some(self.current.lock().unwrap().clone());
        self.running.fetch_add(1, Ordering::SeqCst);
        Busy(self.clone())
    }

    /// The runner starts request `id`: calls that begin from now on are its.
    pub fn set_current(&self, id: &str) {
        *self.current.lock().unwrap() = id.to_string();
    }

    /// Whether a call that request `id` sent is still running (a call of another
    /// request is not its business: its cancel says nothing about it).
    pub fn busy_for(&self, id: &str) -> bool {
        self.busy() && self.owner.lock().unwrap().as_deref() == Some(id)
    }

    /// An action handed over that cannot be waited on (a shell command, killed on a
    /// cancel): counted, never "still running".
    pub fn note_dispatch(&self) {
        self.dispatched.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether an action is still running.
    pub fn busy(&self) -> bool {
        self.running.load(Ordering::SeqCst) > 0
    }

    /// How many actions have been handed over so far (compare two readings).
    pub fn dispatches(&self) -> u64 {
        self.dispatched.load(Ordering::SeqCst)
    }

    /// Resolves when nothing is running. It registers for the wake before it looks, so
    /// a release between the look and the wait is not missed.
    pub async fn released(&self) {
        loop {
            let rung = self.released.notified();
            tokio::pin!(rung);
            rung.as_mut().enable();
            if !self.busy() {
                return;
            }
            rung.await;
        }
    }

    /// Waits for the release for at most `bound`; `false` when it did not come.
    pub async fn released_within(&self, bound: Duration) -> bool {
        tokio::time::timeout(bound, self.released()).await.is_ok()
    }
}

/// An action that has been handed to an adapter and has not returned.
pub struct Busy(Arc<Hold>);

impl Drop for Busy {
    fn drop(&mut self) {
        if self.0.running.fetch_sub(1, Ordering::SeqCst) == 1 {
            *self.0.owner.lock().unwrap() = None;
        }
        self.0.released.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Paused time: the bounded wait below ends by the clock jumping, not by waiting.
    #[tokio::test(start_paused = true)]
    async fn busy_until_the_guard_drops_and_then_released() {
        let hold = Arc::new(Hold::default());
        assert!(!hold.busy());
        let before = hold.dispatches();
        let guard = hold.begin();
        assert!(hold.busy());
        assert_eq!(hold.dispatches(), before + 1);
        let waiter = tokio::spawn({
            let hold = hold.clone();
            async move { hold.released().await }
        });
        // Not released while the guard lives: a bounded wait says so.
        assert!(!hold.released_within(Duration::from_millis(50)).await);
        drop(guard);
        waiter.await.unwrap();
        assert!(!hold.busy());
        assert!(hold.released_within(Duration::from_secs(5)).await);
    }

    #[test]
    fn a_running_call_belongs_to_the_request_that_sent_it() {
        let hold = Arc::new(Hold::default());
        hold.set_current("a");
        let guard = hold.begin();
        hold.set_current("b");
        assert!(hold.busy() && hold.busy_for("a") && !hold.busy_for("b"));
        drop(guard);
        assert!(!hold.busy_for("a"));
    }

    #[test]
    fn a_noted_dispatch_is_counted_and_never_busy() {
        let hold = Hold::default();
        hold.note_dispatch();
        assert_eq!(hold.dispatches(), 1);
        assert!(!hold.busy());
    }
}
