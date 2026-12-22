//! Execution context: the immutable envelope every action executes inside.
//!
//! A context binds an action to its session, working directory, environment,
//! permissions, trace, and — crucially — a [`CancellationToken`] for
//! propagation. Contexts are immutable after creation; the only mutable handles
//! are the cancellation token (shared, interior-mutable) and progress, which
//! lives outside the context. Nested plans derive child contexts that inherit
//! the parent's session/identity but are isolated for their own variables; a
//! later [`ExecutionContext::merge`] folds parallel branches back together.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use chrono::{DateTime, Utc};
use friday_agent_runtime::SecurityScope;
use serde_json::Value;
use tokio::sync::Notify;
use uuid::Uuid;

/// A cancellation signal that propagates to children.
///
/// Cloning yields a token observing the same underlying state, so a parent and
/// all its descendants share one cancellation decision. Cancelling the parent
/// cancels every child automatically.
#[derive(Clone)]
pub struct CancellationToken {
    inner: Arc<TokenInner>,
}

impl std::fmt::Debug for CancellationToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancellationToken")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

struct TokenInner {
    cancelled: AtomicBool,
    notify: Notify,
    /// Downward links are weak, so a dropped child (or merged token) is not
    /// kept alive by its sources and nothing runs on its behalf.
    children: std::sync::Mutex<Vec<Weak<TokenInner>>>,
    /// Upward links are strong and fixed at creation: a live token keeps every
    /// token it follows alive, so a dropped middle token cannot break the chain
    /// from an ancestor down to it. Up strong and down weak leaves no cycle.
    _follows: Vec<CancellationToken>,
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::following(&[])
    }

    /// A token cancelled when any of `sources` is, or at once if one already
    /// was. It is registered with every source before any flag is read, and
    /// `cancel` sets the flag before walking the list, so one of the two
    /// always sees the other.
    fn following(sources: &[&CancellationToken]) -> Self {
        let token = Self {
            inner: Arc::new(TokenInner {
                cancelled: AtomicBool::new(false),
                notify: Notify::new(),
                children: std::sync::Mutex::new(Vec::new()),
                _follows: sources.iter().map(|s| (*s).clone()).collect(),
            }),
        };
        for source in sources {
            let mut children = source
                .inner
                .children
                .lock()
                .expect("token children poisoned");
            children.retain(|c| c.strong_count() > 0);
            children.push(Arc::downgrade(&token.inner));
        }
        if sources.iter().any(|s| s.is_cancelled()) {
            token.cancel();
        }
        token
    }

    /// Derive a child token that is cancelled together with (and after) this one.
    /// A child of an already-cancelled token is born cancelled.
    pub fn child(&self) -> CancellationToken {
        Self::following(&[self])
    }

    /// Cancel this token and every descendant. Each token's list is taken once
    /// and its lock released before anything is woken, so a waker may use the
    /// tokens, and below a token reached by several paths is walked only once.
    /// A token added later sees the flag (`following`).
    pub fn cancel(&self) {
        let mut pending = vec![self.clone()];
        while let Some(token) = pending.pop() {
            token.inner.cancelled.store(true, Ordering::SeqCst);
            token.inner.notify.notify_waiters();
            let children = std::mem::take(
                &mut *token
                    .inner
                    .children
                    .lock()
                    .expect("token children poisoned"),
            );
            pending.extend(
                children
                    .iter()
                    .filter_map(Weak::upgrade)
                    .map(|inner| CancellationToken { inner }),
            );
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    /// Resolve as soon as this token (or an ancestor) is cancelled.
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

/// The immutable envelope carried by every action.
#[derive(Debug, Clone)]
pub struct ExecutionContext {
    pub execution_id: Uuid,
    pub session_id: Uuid,
    pub parent_execution: Option<Uuid>,
    pub user_id: String,
    pub cwd: PathBuf,
    pub environment: HashMap<String, String>,
    pub variables: HashMap<String, Value>,
    pub permissions: Vec<String>,
    pub trace_id: Uuid,
    pub deadline: Option<DateTime<Utc>>,
    pub cancellation_token: CancellationToken,
    pub metadata: HashMap<String, Value>,
    /// Security authority attached to this execution. `None` means no boundary
    /// has been attached yet (the egress policy is not enforced for the
    /// request); `Some` grants/denies egress destinations at the kernel
    /// boundary. Children inherit the parent's scope.
    pub security_scope: Option<SecurityScope>,
}

impl ExecutionContext {
    /// Begin building a context with sensible defaults.
    pub fn builder() -> ExecutionContextBuilder {
        ExecutionContextBuilder::default()
    }

    /// Derive an isolated child context that inherits this one's session and
    /// identity but is cancelled together with it. The child's
    /// `parent_execution` points back at this context.
    pub fn child(&self, execution_id: Uuid) -> ExecutionContext {
        ExecutionContext {
            execution_id,
            session_id: self.session_id,
            parent_execution: Some(self.execution_id),
            user_id: self.user_id.clone(),
            cwd: self.cwd.clone(),
            environment: self.environment.clone(),
            variables: self.variables.clone(),
            permissions: self.permissions.clone(),
            trace_id: self.trace_id,
            deadline: self.deadline,
            cancellation_token: self.cancellation_token.child(),
            metadata: self.metadata.clone(),
            security_scope: self.security_scope.clone(),
        }
    }

    /// Fold parallel child branches back into a single continuation context.
    /// Child variable/metadata entries override the parent's; identity (session,
    /// trace, permissions) is inherited from `parent`. The earliest deadline
    /// among the parent and branches wins, and a cancel of the parent or of any
    /// branch cancels the merged context.
    pub fn merge(parent: &ExecutionContext, children: &[ExecutionContext]) -> ExecutionContext {
        let mut variables = parent.variables.clone();
        let mut metadata = parent.metadata.clone();
        for child in children {
            for (k, v) in &child.variables {
                variables.insert(k.clone(), v.clone());
            }
            for (k, v) in &child.metadata {
                metadata.insert(k.clone(), v.clone());
            }
        }
        let deadline = std::iter::once(parent)
            .chain(children)
            .filter_map(|c| c.deadline)
            .min();
        let token = CancellationToken::following(
            &std::iter::once(parent)
                .chain(children)
                .map(|c| &c.cancellation_token)
                .collect::<Vec<_>>(),
        );
        let mut merged = ExecutionContext::builder()
            .execution_id(Uuid::new_v4())
            .session_id(parent.session_id)
            .parent_execution(parent.parent_execution)
            .user_id(parent.user_id.clone())
            .cwd(parent.cwd.clone())
            .environment(parent.environment.clone())
            .variables(variables)
            .permissions(parent.permissions.clone())
            .trace_id(parent.trace_id)
            .metadata(metadata)
            .security_scope(parent.security_scope.clone())
            .build();
        merged.deadline = deadline;
        merged.cancellation_token = token;
        merged
    }

    /// True if a deadline is set and already passed.
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        match self.deadline {
            Some(d) => now > d,
            None => false,
        }
    }

    /// Remaining time until the deadline, if any.
    pub fn remaining(&self, now: DateTime<Utc>) -> Option<Duration> {
        self.deadline.map(|d| {
            let secs = (d - now).num_milliseconds();
            Duration::from_millis(secs.max(0) as u64)
        })
    }
}

/// Ergonomic builder for [`ExecutionContext`]. All fields have safe defaults;
/// only `execution_id` and `session_id` are required (generated if not set).
pub struct ExecutionContextBuilder {
    execution_id: Uuid,
    session_id: Uuid,
    parent_execution: Option<Uuid>,
    user_id: String,
    cwd: PathBuf,
    environment: HashMap<String, String>,
    variables: HashMap<String, Value>,
    permissions: Vec<String>,
    trace_id: Uuid,
    deadline: Option<DateTime<Utc>>,
    metadata: HashMap<String, Value>,
    security_scope: Option<SecurityScope>,
}

impl Default for ExecutionContextBuilder {
    fn default() -> Self {
        Self {
            execution_id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            parent_execution: None,
            user_id: "user".to_string(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            environment: std::env::vars().collect(),
            variables: HashMap::new(),
            permissions: Vec::new(),
            trace_id: Uuid::new_v4(),
            deadline: None,
            metadata: HashMap::new(),
            security_scope: None,
        }
    }
}

impl ExecutionContextBuilder {
    pub fn execution_id(mut self, id: Uuid) -> Self {
        self.execution_id = id;
        self
    }
    pub fn session_id(mut self, id: Uuid) -> Self {
        self.session_id = id;
        self
    }
    pub fn parent_execution(mut self, id: Option<Uuid>) -> Self {
        self.parent_execution = id;
        self
    }
    pub fn user_id(mut self, u: impl Into<String>) -> Self {
        self.user_id = u.into();
        self
    }
    pub fn cwd(mut self, cwd: PathBuf) -> Self {
        self.cwd = cwd;
        self
    }
    pub fn environment(mut self, env: HashMap<String, String>) -> Self {
        self.environment = env;
        self
    }
    pub fn variable(mut self, k: impl Into<String>, v: Value) -> Self {
        self.variables.insert(k.into(), v);
        self
    }
    pub fn variables(mut self, vars: HashMap<String, Value>) -> Self {
        self.variables = vars;
        self
    }
    pub fn permissions(mut self, p: Vec<String>) -> Self {
        self.permissions = p;
        self
    }
    pub fn trace_id(mut self, t: Uuid) -> Self {
        self.trace_id = t;
        self
    }
    pub fn deadline(mut self, d: DateTime<Utc>) -> Self {
        self.deadline = Some(d);
        self
    }
    pub fn metadata(mut self, m: HashMap<String, Value>) -> Self {
        self.metadata = m;
        self
    }
    pub fn security_scope(mut self, scope: Option<SecurityScope>) -> Self {
        self.security_scope = scope;
        self
    }
    pub fn build(self) -> ExecutionContext {
        ExecutionContext {
            execution_id: self.execution_id,
            session_id: self.session_id,
            parent_execution: self.parent_execution,
            user_id: self.user_id,
            cwd: self.cwd,
            environment: self.environment,
            variables: self.variables,
            permissions: self.permissions,
            trace_id: self.trace_id,
            deadline: self.deadline,
            cancellation_token: CancellationToken::new(),
            metadata: self.metadata,
            security_scope: self.security_scope,
        }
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

    /// F07: a dropped merged context is not kept alive by its sources, and
    /// merging starts no task or timer (this test has no runtime).
    #[test]
    fn dropped_merged_token_is_not_retained() {
        let parent = ExecutionContext::builder().build();
        let a = parent.child(Uuid::new_v4());
        let merged = ExecutionContext::merge(&parent, std::slice::from_ref(&a));
        drop(merged);
        let live = |t: &CancellationToken| {
            let children = t.inner.children.lock().unwrap();
            children.iter().filter(|c| c.strong_count() > 0).count()
        };
        assert_eq!(live(&a.cancellation_token), 0);
        assert_eq!(live(&parent.cancellation_token), 1); // only `a` itself
    }

    /// A dropped middle token must not break the chain from the root down.
    #[test]
    fn cancel_reaches_a_leaf_whose_middle_token_was_dropped() {
        let root = CancellationToken::new();
        let leaf = root.child().child();
        root.cancel();
        assert!(leaf.is_cancelled());
    }

    /// Same for a merged token whose branch context is gone while the token
    /// it came from (a different tree from the merge parent) is cancelled.
    #[test]
    fn cancel_reaches_a_merged_token_whose_branches_were_dropped() {
        let parent = ExecutionContext::builder().build();
        let other = ExecutionContext::builder().build();
        let branch = other.child(Uuid::new_v4()).child(Uuid::new_v4());
        let merged = ExecutionContext::merge(&parent, &[branch]);
        other.cancellation_token.cancel();
        assert!(merged.cancellation_token.is_cancelled());
    }

    /// Waking a waiter must not happen under a token's lock: a waker may use
    /// the same tokens at once.
    #[test]
    fn a_waker_may_use_the_tokens_while_they_are_cancelled() {
        struct Reenter(CancellationToken, std::sync::atomic::AtomicBool);
        impl std::task::Wake for Reenter {
            fn wake(self: Arc<Self>) {
                let born_cancelled = self.0.child().is_cancelled();
                self.1.store(born_cancelled, Ordering::SeqCst);
            }
        }
        let root = CancellationToken::new();
        let leaf = root.child();
        let seen = Arc::new(Reenter(root.clone(), false.into()));
        let waker = Waker::from(seen.clone());
        let mut fut = std::pin::pin!(leaf.cancelled());
        assert!(fut
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending());
        // On another thread, so a deadlock fails the test instead of hanging it.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            root.cancel();
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("cancel deadlocked in a waker");
        assert!(seen.1.load(Ordering::SeqCst));
        assert!(leaf.is_cancelled());
    }

    /// Dropping the leaf frees the whole chain above it.
    #[test]
    fn dropping_the_leaf_frees_the_chain() {
        let root = CancellationToken::new();
        let leaf = root.child().child();
        drop(leaf);
        let live = root
            .inner
            .children
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.strong_count() > 0)
            .count();
        assert_eq!(live, 0);
    }
}
