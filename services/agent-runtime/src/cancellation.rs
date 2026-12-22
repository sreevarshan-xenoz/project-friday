//! A minimal cancellation token for worker agents.
//!
//! Mirrors the semantics of the action-runtime's token without importing it
//! (this crate stays dependency-light): a shared flag plus a `Notify` so a
//! worker can `await` cancellation. Cloning yields a token observing the same
//! state, so an orchestrator cancelling one handle cancels every worker that
//! shares it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::sync::Notify;

/// A shared cancellation signal.
#[derive(Clone, Default)]
pub struct CancellationToken {
    inner: Arc<TokenInner>,
}

struct TokenInner {
    cancelled: AtomicBool,
    notify: Notify,
}

impl Default for TokenInner {
    fn default() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }
}

impl std::fmt::Debug for CancellationToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancellationToken")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark the token cancelled and wake every waiter.
    pub fn cancel(&self) {
        self.inner.cancelled.store(true, Ordering::SeqCst);
        self.inner.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Resolve as soon as the token is cancelled.
    pub async fn cancelled(&self) {
        self.cancelled_with(|| {}).await;
    }

    /// `between` runs after the flag check and before the wait, the exact spot
    /// where a cancel used to be lost; tests use it to land a cancel there.
    async fn cancelled_with(&self, between: impl FnOnce()) {
        // Register interest before checking the flag: `notify_waiters` stores
        // no permit, so a cancel between check and wait would otherwise be lost.
        let notified = self.inner.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.is_cancelled() {
            return;
        }
        between();
        notified.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    /// F06: a cancel landing between the flag check and the wait must not be lost.
    #[test]
    fn cancel_between_check_and_wait_is_not_lost() {
        let token = CancellationToken::new();
        let mut fut = std::pin::pin!(token.cancelled_with(|| token.cancel()));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Ready(())));
    }
}
