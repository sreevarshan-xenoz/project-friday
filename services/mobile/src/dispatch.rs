//! The final dispatch check (K6): the last look before anything reaches the world.
//!
//! A model reply, a hold that was released, a plan made a moment ago: none of them is
//! permission to act once the person has said stop. Right before a desktop verb, a
//! shell command or any tool that changes something, the step asks [`DispatchGate::begin`].
//! It passes only if the request is still the one running (same id and generation), has
//! not been cancelled or paused, private mode has not been turned on since the plan was
//! made, and no earlier action is still running on the desktop.
//!
//! The check and the `dispatched` mark are one critical section on the request table's
//! lock, the same one a cancel takes: a cancel lands either before it (the step is
//! refused and nothing is sent: `prevented`) or after it (the action was sent:
//! `dispatched`), never in between. It is O(1): no model call, no process, one `stat`.
//!
//! The desktop, the terminal and music (through [`GatedAdapter`]) check right before each
//! adapter call and mark it. Other tools that change something are checked once, when the
//! tool starts, and are not marked: a cancel after that is `unknown`, not `dispatched`,
//! until each of their adapter calls has its own check.
//!
//! The desktop hold (an earlier desktop action still running) refuses only steps that need
//! the desktop; a file write, a browser action or music is not held up by it.
//!
//! The ticket is taken when the request starts ([`DispatchGate::request_started`]), so
//! "private turned on since the ask began" is what the check sees for every tool. Private
//! is the runner's startup flag, `FRIDAY_PRIVATE` or the marker in `friday.env` read live
//! (K10, [`crate::find_launch::private_live_in`]: one `stat`, the file read only when it
//! changed), the same source the approval epoch moves on.
//!
//! The yes a request carries (K8, [`crate::approvals`]) is used up in this same section:
//! after every other refusal above, so a cancel, a pause or a refusal never burns a good
//! yes, and before the mark, so an action that was let through always has. A checked step
//! that only looks does not use it. If the yes has expired or the epoch has moved on since
//! it was accepted, the step is refused here (nothing sent) and asks again.
//!
//! Not checked here, on purpose: a target fingerprint (it reads the screen or the shell,
//! which is I/O: the desktop and the terminal check it right before they come here, and
//! withdraw the yes when it does not match).
//!
//! A pause refuses the step (the goal ends as `goal.paused`); it does not wait, because
//! nothing resumes a paused goal (there is no `task.resume`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::json;

use crate::approvals::{Approvals, Refusal};
use crate::hold::Hold;
use crate::request_table::Requests;

/// What a step carries from when its tool started: the request it works for, and whether
/// private mode was already on then.
#[derive(Clone, Debug)]
pub struct Ticket {
    id: String,
    generation: u64,
    private: bool,
}

impl Ticket {
    /// A ticket for a test that has no gate.
    #[cfg(test)]
    pub(crate) fn for_test(id: &str, generation: u64) -> Self {
        Ticket {
            id: id.to_string(),
            generation,
            private: false,
        }
    }

    /// The request this ticket is for, and the generation it was admitted under.
    pub fn request(&self) -> (&str, u64) {
        (&self.id, self.generation)
    }
}

/// Why the final check refused a step. Nothing was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not the request running now (it ended, or another one runs).
    Superseded,
    Cancelled,
    Paused,
    /// Private mode was turned on after the step's tool started.
    PrivateOn,
    /// An earlier action is still running on the desktop.
    NotFinished,
    /// The yes this request carries is too old now (K8).
    ApprovalExpired,
    /// Panic, private mode or the autonomy level changed since the yes (K8).
    ApprovalEpoch,
    /// The yes is no longer a good one (K8).
    ApprovalGone,
}

impl Refused {
    /// The reason, as it is said and written to the audit log.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Superseded => "this ask is no longer the one running",
            Self::Cancelled => "it was cancelled",
            Self::Paused => "it was paused",
            Self::PrivateOn => "private mode was turned on",
            Self::NotFinished => "the last action hasn't finished",
            Self::ApprovalExpired => "the yes is too old",
            Self::ApprovalEpoch => {
                "panic, private mode or your autonomy level changed since you said yes"
            }
            Self::ApprovalGone => "that yes is no longer valid",
        }
    }

    fn from_refusal(why: Refusal) -> Self {
        match why {
            Refusal::Expired { .. } => Self::ApprovalExpired,
            Refusal::OtherEpoch => Self::ApprovalEpoch,
            _ => Self::ApprovalGone,
        }
    }

    /// The plain sentence a refused step ends with.
    pub fn sentence(self) -> String {
        format!("Stopped before acting: {}.", self.reason())
    }
}

#[derive(Clone)]
pub struct DispatchGate {
    requests: Requests,
    abort: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    hold: Arc<Hold>,
    private: Arc<AtomicBool>,
    audit_dir: Option<PathBuf>,
    /// Where `friday.env` (the private-mode marker) is.
    config_dir: PathBuf,
    /// The running request's ticket, taken when it started.
    started: Arc<std::sync::Mutex<Option<Ticket>>>,
    /// The issued approvals (K8): the yes a request carries is used up here.
    approvals: Approvals,
}

impl DispatchGate {
    pub fn new(
        requests: Requests,
        abort: Arc<AtomicBool>,
        pause: Arc<AtomicBool>,
        hold: Arc<Hold>,
        private: Arc<AtomicBool>,
    ) -> Self {
        Self {
            requests,
            abort,
            pause,
            hold,
            private,
            audit_dir: crate::desktop_tool::audit_dir(),
            config_dir: crate::features::config_dir(),
            started: Arc::default(),
            approvals: Approvals::default(),
        }
    }

    /// The table the yes a request carries lives in (the runner's, shared with its
    /// confirmation gate).
    pub fn with_approvals(mut self, approvals: Approvals) -> Self {
        self.approvals = approvals;
        self
    }

    /// Where `friday.env` is looked for (a test's own folder instead of the shared one).
    #[cfg(test)]
    pub(crate) fn with_config_dir(mut self, dir: PathBuf) -> Self {
        self.config_dir = dir;
        self
    }

    /// Where refusals are written (a test's own folder instead of the shared one).
    #[cfg(test)]
    pub(crate) fn with_audit_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.audit_dir = dir;
        self
    }

    /// The request that is running now has just started: its ticket (and whether private
    /// mode was on) is taken here, once, and every tool of it reuses it.
    pub fn request_started(&self) {
        let ticket = self.fresh_ticket();
        *self.started.lock().unwrap() = Some(ticket);
    }

    /// Private mode right now, read live (K10), and the approval epoch told about it: the
    /// first boundary that sees a change moves the epoch.
    fn private_now(&self) -> bool {
        let private = self.private.load(Ordering::SeqCst)
            || crate::find_launch::private_live_in(&self.config_dir);
        self.approvals.observe_private(private);
        private
    }

    fn fresh_ticket(&self) -> Ticket {
        let (id, generation) = self.requests.lock().running().unwrap_or_default();
        Ticket {
            id,
            generation,
            private: self.private_now(),
        }
    }

    /// The ticket for a step: the one taken when the running request started; one made
    /// now when that is not the request running (a run outside the daemon's worker).
    pub fn ticket(&self) -> Ticket {
        let started = self.started.lock().unwrap().clone();
        let running = self.requests.lock().running();
        match started {
            Some(t) if running == Some((t.id.clone(), t.generation)) => t,
            _ => self.fresh_ticket(),
        }
    }

    /// The final check for a step that acts on the desktop, and the mark that it now
    /// counts as dispatched. On `Err` nothing was marked and nothing may be sent.
    pub fn begin(&self, ticket: &Ticket) -> Result<(), Refused> {
        self.check(ticket, true, true)
    }

    /// The same check. `acts`: passing it counts as an action sent (a step that only
    /// looks is checked, so a cancel stops it too, but is not marked). `desktop`: the step
    /// needs the desktop, so an earlier desktop action still running refuses it.
    pub fn check(&self, ticket: &Ticket, acts: bool, desktop: bool) -> Result<(), Refused> {
        self.check_then(ticket, acts, desktop, || ())
    }

    /// [`Self::check`], and `on_pass` runs inside the same critical section when it
    /// passes (the desktop takes its hold there, so a cancel never sees a step that is
    /// marked but not yet holding the desktop).
    pub fn check_then<T>(
        &self,
        ticket: &Ticket,
        acts: bool,
        desktop: bool,
        on_pass: impl FnOnce() -> T,
    ) -> Result<T, Refused> {
        let passed = self.check_locked(ticket, acts, desktop, acts, on_pass);
        // The first action let through is a stage of the ask (after the lock is let go).
        if acts && passed.is_ok() {
            crate::timings::dispatched(&ticket.id);
        }
        passed
    }

    /// The check itself. `uses_approval`: passing it uses up the yes the request carries
    /// (K8), inside the same section, after every other refusal: a cancel, a pause or a
    /// refusal never burns a good yes, and an action that was let through always has.
    /// It is the same moment the action counts as sent. The tool-level check of a tool
    /// that changes something (`check_or_refuse`) does not use it: that tool's own gate
    /// does, where it accepts the yes for the very action it was issued for.
    fn check_locked<T>(
        &self,
        ticket: &Ticket,
        acts: bool,
        desktop: bool,
        uses_approval: bool,
        on_pass: impl FnOnce() -> T,
    ) -> Result<T, Refused> {
        let private = self.private_now();
        let mut table = self.requests.lock();
        if table.running().as_ref() != Some(&(ticket.id.clone(), ticket.generation)) {
            return Err(Refused::Superseded);
        }
        if self.abort.load(Ordering::SeqCst) {
            return Err(Refused::Cancelled);
        }
        if self.pause.load(Ordering::SeqCst) {
            return Err(Refused::Paused);
        }
        if private && !ticket.private {
            return Err(Refused::PrivateOn);
        }
        if desktop && self.hold.busy() {
            return Err(Refused::NotFinished);
        }
        if uses_approval {
            self.approvals
                .consume(&ticket.id)
                .map_err(Refused::from_refusal)?;
        }
        if acts {
            table.mark_dispatched(&ticket.id, ticket.generation);
        }
        Ok(on_pass())
    }

    /// A call that passed the check turned out never to have been sent (its program was
    /// not there): it is not counted as dispatched. Only a call whose failure is certain
    /// to be pre-send comes here; an uncertain one (a shell that failed to take a command)
    /// stays dispatched, because an uncertain effect is never reported as `prevented`.
    /// Once a cancel has been answered the mark stays: the reply may already have said
    /// `dispatched`.
    pub fn unmark(&self, ticket: &Ticket) {
        let mut table = self.requests.lock();
        if !self.abort.load(Ordering::SeqCst) {
            table.unmark_dispatched(&ticket.id, ticket.generation);
            // Nothing is counted as sent any more: `dispatch` must not show this call.
            if !table.dispatched(&ticket.id) {
                crate::timings::undispatched(&ticket.id);
            }
        }
    }

    /// How many calls the check has let through for the running request (K7 reads it
    /// before and after an attempt: a rise means something was sent).
    pub fn marks(&self) -> u32 {
        let table = self.requests.lock();
        match table.running() {
            Some((id, _)) => table.dispatch_marks(&id),
            None => 0,
        }
    }

    /// One line in `actions.jsonl` for a step the check refused: what was not sent and
    /// why, never its content.
    pub fn record_refused(&self, tool: &str, action: &str, why: Refused) {
        let Some(dir) = &self.audit_dir else { return };
        crate::action_log::append(
            dir,
            &json!({
                "ts": chrono::Utc::now().to_rfc3339(),
                "verb": "not_started",
                "tool": tool,
                "action": action,
                "why": why.reason(),
                "ok": false,
            }),
        );
    }

    /// Whether the request holds a yes it has not used yet (a wrapped tool's own gate uses
    /// it up, then [`Self::give_back`] returns it if the tool says nothing was sent).
    pub fn holds_unused_yes(&self, ticket: &Ticket) -> bool {
        self.approvals.holds_unused(&ticket.id)
    }

    /// The tool behind the tool-level check refused after its gate used the yes, and says
    /// nothing was sent: the yes goes back to being claimed, not used.
    pub fn give_back_yes(&self, ticket: &Ticket) {
        self.approvals.give_back(&ticket.id);
    }

    /// The check for a call that acts, from code whose own gate already took the yes
    /// (`yes_was_unused`: the request held one it had not used before that gate ran): a
    /// refusal is logged, and the yes goes back, because nothing was sent.
    pub fn check_acting_after_gate(
        &self,
        ticket: &Ticket,
        yes_was_unused: bool,
        tool: &str,
        action: &str,
    ) -> Result<(), Refused> {
        self.check(ticket, true, false).inspect_err(|&why| {
            self.record_refused(tool, action, why);
            if yes_was_unused {
                self.give_back_yes(ticket);
            }
        })
    }

    /// [`Self::check`] for a tool as a whole (not marked; `desktop`: it drives the
    /// desktop): on a refusal it is written to the audit log
    /// and the error result carries the sentence, `final` so the Executive does not try
    /// again.
    pub fn check_or_refuse(
        &self,
        ticket: &Ticket,
        tool: &str,
        action: &str,
        desktop: bool,
    ) -> Result<(), friday_goal_execution::ToolResult> {
        self.check_locked(ticket, false, desktop, false, || ())
            .map_err(|why| {
                self.record_refused(tool, action, why);
                let mut r = friday_goal_execution::ToolResult::error(why.sentence())
                    .with_dispatch(friday_goal_execution::DispatchClass::PreDispatch);
                r.metadata["final"] = json!(true);
                r
            })
    }
}

/// An adapter whose every call passes the final check right before it is sent; a verb in
/// `reads` only looks, so it is checked but not marked as an action sent.
pub struct GatedAdapter {
    inner: Arc<dyn friday_actions::ActionAdapter>,
    gate: DispatchGate,
    reads: &'static [&'static str],
    /// Whether a result says the call never went anywhere (nobody was there to take it).
    not_sent: fn(&friday_actions::ActionResult) -> bool,
}

impl GatedAdapter {
    pub fn new(
        inner: Arc<dyn friday_actions::ActionAdapter>,
        gate: DispatchGate,
        reads: &'static [&'static str],
        not_sent: fn(&friday_actions::ActionResult) -> bool,
    ) -> Self {
        Self {
            inner,
            gate,
            reads,
            not_sent,
        }
    }
}

#[async_trait::async_trait]
impl friday_actions::ActionAdapter for GatedAdapter {
    fn tool(&self) -> &str {
        self.inner.tool()
    }

    fn actions(&self) -> Vec<&str> {
        self.inner.actions()
    }

    async fn execute(&self, req: friday_actions::ActionRequest) -> friday_actions::ActionResult {
        let ticket = self.gate.ticket();
        let acts = !self.reads.contains(&req.action.as_str());
        match self.gate.check(&ticket, acts, false) {
            Ok(()) => {
                let res = self.inner.execute(req).await;
                if acts && (self.not_sent)(&res) {
                    self.gate.unmark(&ticket);
                }
                res
            }
            Err(why) => {
                self.gate
                    .record_refused(self.inner.tool(), &req.action, why);
                // Refused before anything was sent.
                friday_actions::ActionResult::error(why.sentence())
                    .with_metadata("dispatch", json!("pre_dispatch"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        gate: DispatchGate,
        requests: Requests,
        abort: Arc<AtomicBool>,
        pause: Arc<AtomicBool>,
        hold: Arc<Hold>,
        private: Arc<AtomicBool>,
        approvals: Approvals,
        /// This rig's own config folder: `friday.env` goes here.
        config: PathBuf,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.config);
        }
    }

    /// A table with `id` running, and a gate over it.
    fn rig(id: &str) -> Rig {
        let requests = Requests::new(4);
        let abort = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let hold = Arc::new(Hold::default());
        let private = Arc::new(AtomicBool::new(false));
        start(&requests, id);
        let approvals = Approvals::default();
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let config = std::env::temp_dir().join(format!(
            "friday-gate-config-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&config).unwrap();
        let gate = DispatchGate::new(
            requests.clone(),
            abort.clone(),
            pause.clone(),
            hold.clone(),
            private.clone(),
        )
        .with_approvals(approvals.clone())
        .with_config_dir(config.clone());
        gate.request_started();
        Rig {
            gate,
            requests,
            abort,
            pause,
            hold,
            private,
            approvals,
            config,
        }
    }

    fn start(requests: &Requests, id: &str) {
        let mut t = requests.lock();
        t.admit(id.to_string(), json!({ "goal": "g" }));
        t.make_ready(id);
        t.start_next().expect("starts");
    }

    /// What `ControlHandle::cancel` does to the table and the flag, in its one section.
    fn cancel(rig: &Rig, id: &str) {
        let mut t = rig.requests.lock();
        t.cancel(id, None);
        rig.abort.store(true, Ordering::SeqCst);
    }

    /// A claimed approval for the request `id`, as the goal runner leaves it.
    fn claim(rig: &Rig, id: &str) -> String {
        use crate::approvals::{Answerer, Authority, Issue};
        let card = rig.approvals.issue(Issue {
            request: "earlier",
            session: "s",
            tool: "terminal",
            action: "touch a",
            target: None,
            authority: Authority::default(),
        });
        rig.approvals
            .accept(Some(&card), "touch a", Answerer::Person, id, "s")
            .expect("accepted");
        card
    }

    fn spent(rig: &Rig, card: &str) -> bool {
        use crate::approvals::{Answerer, Refusal};
        // A spent card is refused as a replay; a good one is accepted (and given back).
        match rig
            .approvals
            .accept(Some(card), "touch a", Answerer::Person, "probe", "s")
        {
            Err(Refusal::Replayed) => true,
            Ok(_) => {
                rig.approvals.release("probe");
                false
            }
            Err(other) => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_dispatch_that_passes_uses_up_the_yes_the_request_carries() {
        let rig = rig("a");
        let card = claim(&rig, "a");
        let t = rig.gate.ticket();
        rig.gate.begin(&t).expect("passes");
        // The same request's next step still passes while it holds the card.
        rig.gate.begin(&t).expect("passes again");
        rig.approvals.release("a");
        assert!(
            spent(&rig, &card),
            "the check that marked it sent used it up"
        );
    }

    #[test]
    fn a_refused_dispatch_never_burns_a_good_yes() {
        // Cancelled, paused, private turned on, the desktop still busy: nothing is sent and
        // the yes is still good (the request ending gives the claim back).
        type Make = fn(&Rig);
        let cases: [(&str, Make); 4] = [
            ("cancelled", |r| cancel(r, "a")),
            ("paused", |r| r.pause.store(true, Ordering::SeqCst)),
            ("private", |r| r.private.store(true, Ordering::SeqCst)),
            ("busy", |r| std::mem::forget(r.hold.begin())),
        ];
        for (name, make) in cases {
            let rig = rig("a");
            let card = claim(&rig, "a");
            let t = rig.gate.ticket();
            make(&rig);
            assert!(rig.gate.begin(&t).is_err(), "{name}");
            rig.approvals.release("a");
            assert!(!spent(&rig, &card), "{name}: the yes must survive");
        }
    }

    #[test]
    fn an_expired_or_other_epoch_yes_is_refused_at_dispatch_and_nothing_is_sent() {
        let rig = rig("a");
        claim(&rig, "a");
        let t = rig.gate.ticket();
        rig.approvals.advance(crate::approvals::MAX_AGE_MS + 1_000);
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::ApprovalExpired);
        assert!(!rig.requests.lock().dispatched("a"), "not marked");

        let rig = self::rig("a");
        claim(&rig, "a");
        let t = rig.gate.ticket();
        rig.approvals.bump_epoch();
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::ApprovalEpoch);
        assert!(!rig.requests.lock().dispatched("a"));
        assert!(Refused::ApprovalEpoch
            .sentence()
            .starts_with("Stopped before acting"));
    }

    #[test]
    fn neither_a_look_nor_the_tool_level_check_uses_the_yes() {
        let rig = rig("a");
        let card = claim(&rig, "a");
        let t = rig.gate.ticket();
        rig.gate.check(&t, false, false).expect("a look passes");
        rig.gate
            .check_or_refuse(&t, "filesystem.write", "write x", false)
            .expect("passes");
        // The tool's own gate uses it where it takes the yes for the action it was
        // issued for; the wrapper that checks a tool as a whole leaves it alone.
        assert!(rig.gate.holds_unused_yes(&t));
        rig.approvals.release("a");
        assert!(!spent(&rig, &card));
    }

    #[test]
    fn a_refused_call_after_its_gate_took_the_yes_gives_it_back() {
        for refuse in [
            |rig: &Rig| cancel(rig, "a"),
            |rig: &Rig| rig.pause.store(true, Ordering::SeqCst),
        ] {
            let rig = rig("a");
            let card = claim(&rig, "a");
            let t = rig.gate.ticket();
            let unused = rig.gate.holds_unused_yes(&t);
            assert!(unused);
            // The tool's own gate takes the yes (as the MCP path's does)...
            rig.approvals.use_up("a", "terminal").unwrap();
            // ...then the final check refuses: nothing was sent, so the yes is not spent.
            refuse(&rig);
            assert!(rig
                .gate
                .check_acting_after_gate(&t, unused, "mcp", "call")
                .is_err());
            assert!(rig.gate.holds_unused_yes(&t), "given back");
            rig.approvals.release("a");
            assert!(!spent(&rig, &card));
        }
        // A yes the request did not hold before is not invented by a refusal.
        let rig = rig("a");
        let t = rig.gate.ticket();
        cancel(&rig, "a");
        assert!(rig
            .gate
            .check_acting_after_gate(&t, false, "mcp", "call")
            .is_err());
        assert!(!rig.gate.holds_unused_yes(&t));
    }

    #[test]
    fn two_requests_racing_for_one_yes_one_sends() {
        use crate::approvals::{Answerer, Authority, Issue};
        for _ in 0..50 {
            let approvals = Approvals::default();
            let card = approvals.issue(Issue {
                request: "earlier",
                session: "s",
                tool: "terminal",
                action: "touch a",
                target: None,
                authority: Authority::default(),
            });
            let wins: usize = std::thread::scope(|s| {
                let hs: Vec<_> = (0..6)
                    .map(|n| {
                        let approvals = approvals.clone();
                        let card = card.clone();
                        s.spawn(move || {
                            approvals
                                .accept(
                                    Some(&card),
                                    "touch a",
                                    Answerer::Person,
                                    &format!("r{n}"),
                                    "s",
                                )
                                .is_ok()
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| usize::from(h.join().unwrap())).sum()
            });
            assert_eq!(wins, 1);
        }
    }

    #[test]
    fn a_step_that_passes_is_marked_dispatched() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        assert!(!rig.requests.lock().dispatched("a"));
        rig.gate.begin(&t).expect("passes");
        assert!(rig.requests.lock().dispatched("a"));
    }

    #[test]
    fn a_cancel_before_the_dispatch_refuses_it_and_marks_nothing() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        // The model replied; the cancel lands before the step is sent.
        cancel(&rig, "a");
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::Cancelled);
        assert!(
            !rig.requests.lock().dispatched("a"),
            "prevented: not marked"
        );
    }

    #[test]
    fn a_cancel_after_the_mark_leaves_the_step_dispatched() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        rig.gate.begin(&t).expect("passes");
        cancel(&rig, "a");
        assert!(rig.requests.lock().dispatched("a"));
        // And the next step of the same request is refused.
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::Cancelled);
    }

    /// A cancel and a begin racing on two threads: whichever the lock admits first, the
    /// outcome is one of the two exact ones, never "sent but not marked" or "marked but
    /// refused".
    #[test]
    fn a_cancel_racing_the_check_lands_on_one_side_of_it() {
        for _ in 0..200 {
            let rig = rig("a");
            let t = rig.gate.ticket();
            let go = Arc::new(std::sync::Barrier::new(2));
            let canceller = std::thread::spawn({
                let (requests, abort, go) = (rig.requests.clone(), rig.abort.clone(), go.clone());
                move || {
                    go.wait();
                    let mut t = requests.lock();
                    t.cancel("a", None);
                    abort.store(true, Ordering::SeqCst);
                }
            });
            go.wait();
            let passed = rig.gate.begin(&t).is_ok();
            canceller.join().unwrap();
            assert_eq!(passed, rig.requests.lock().dispatched("a"));
        }
    }

    #[test]
    fn a_pause_before_the_dispatch_refuses_it() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        rig.pause.store(true, Ordering::SeqCst);
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::Paused);
        assert!(!rig.requests.lock().dispatched("a"));
    }

    #[test]
    fn a_stale_step_of_an_ended_request_is_refused_while_another_runs() {
        let rig = rig("a");
        let stale = rig.gate.ticket();
        rig.requests.lock().finish("a", "cancelled");
        start(&rig.requests, "b");
        assert_eq!(rig.gate.begin(&stale).unwrap_err(), Refused::Superseded);
        assert!(!rig.requests.lock().dispatched("b"), "B is not marked by A");
        // B's own step passes.
        rig.gate.request_started();
        rig.gate.begin(&rig.gate.ticket()).expect("B passes");
    }

    #[test]
    fn a_step_with_no_request_running_is_refused() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        rig.requests.lock().finish("a", "completed");
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::Superseded);
    }

    #[test]
    fn private_turned_on_after_the_ticket_refuses_but_private_all_along_does_not() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        rig.private.store(true, Ordering::SeqCst);
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::PrivateOn);
        // A request that started in private mode may act locally, as it always could.
        rig.gate.request_started();
        let t = rig.gate.ticket();
        rig.gate.begin(&t).expect("private from the start");
    }

    /// K10: the marker `friday private on` writes is seen by a daemon that started without
    /// it. A step whose ticket was taken before it refuses; one taken after it may act
    /// locally; taking the marker away ends it, and a marker that cannot be read counts as on.
    #[test]
    fn the_private_marker_written_after_start_refuses_the_next_dispatch() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        rig.gate.begin(&t).expect("no marker: passes");
        std::fs::write(rig.config.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::PrivateOn);
        // A request that starts with the marker on is private all along.
        rig.gate.request_started();
        let t2 = rig.gate.ticket();
        rig.gate.begin(&t2).expect("private from the start");
        std::fs::remove_file(rig.config.join("friday.env")).unwrap();
        rig.gate
            .begin(&t)
            .expect("the marker is gone: egress and actions are back");
    }

    #[test]
    fn a_marker_that_cannot_be_read_counts_as_private() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        // A folder where the file should be: it exists, it cannot be read.
        std::fs::create_dir(rig.config.join("friday.env")).unwrap();
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::PrivateOn);
    }

    #[test]
    fn the_approval_epoch_moves_when_the_gate_first_sees_the_marker() {
        use crate::approvals::Posture;
        let rig = rig("a");
        rig.approvals.observe(Posture {
            panic: false,
            private: false,
            level: "ask-risky",
        });
        let card = claim(&rig, "a");
        let t = rig.gate.ticket();
        assert_eq!(rig.approvals.epoch(), 0);
        std::fs::write(rig.config.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        // Any boundary that reads the marker moves it, a refused dispatch included.
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::PrivateOn);
        assert_eq!(rig.approvals.epoch(), 1, "bumped at the transition");
        // Seeing it again is not another change.
        let _ = rig.gate.begin(&t);
        assert_eq!(rig.approvals.epoch(), 1);
        rig.approvals.release("a");
        assert!(matches!(
            rig.approvals.accept(
                Some(&card),
                "touch a",
                crate::approvals::Answerer::Person,
                "b",
                "s"
            ),
            Err(crate::approvals::Refusal::OtherEpoch)
        ));
        // A yes that was accepted before the change does not pass the final check after it.
        let rig2 = self::rig("a");
        rig2.approvals.observe(Posture {
            panic: false,
            private: false,
            level: "ask-risky",
        });
        claim(&rig2, "a");
        let t = rig2.gate.ticket();
        std::fs::write(rig2.config.join("friday.env"), "FRIDAY_PRIVATE=1\n").unwrap();
        rig2.gate.request_started();
        let t2 = rig2.gate.ticket();
        let _ = t;
        assert_eq!(rig2.gate.begin(&t2).unwrap_err(), Refused::ApprovalEpoch);
    }

    #[test]
    fn an_earlier_action_still_running_holds_the_desktop() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        let busy = rig.hold.begin();
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::NotFinished);
        drop(busy);
        rig.gate.begin(&t).expect("free again");
    }

    /// A hold released after a cancel (the late response) authorises nothing.
    #[tokio::test]
    async fn a_hold_released_after_a_cancel_authorises_nothing() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        let busy = rig.hold.begin();
        let waiter = tokio::spawn({
            let hold = rig.hold.clone();
            async move { hold.released().await }
        });
        cancel(&rig, "a");
        drop(busy);
        waiter.await.unwrap();
        assert_eq!(rig.gate.begin(&t).unwrap_err(), Refused::Cancelled);
        assert!(!rig.requests.lock().dispatched("a"));
    }

    struct Counting(std::sync::atomic::AtomicUsize);

    #[async_trait::async_trait]
    impl friday_actions::ActionAdapter for Counting {
        fn tool(&self) -> &str {
            "music"
        }
        fn actions(&self) -> Vec<&str> {
            vec!["pause", "now_playing"]
        }
        async fn execute(
            &self,
            req: friday_actions::ActionRequest,
        ) -> friday_actions::ActionResult {
            self.0.fetch_add(1, Ordering::SeqCst);
            if req.action == "stop" {
                return friday_actions::ActionResult::error("nobody home");
            }
            friday_actions::ActionResult::success(json!("ok"))
        }
    }

    /// Music: every call to the adapter passes the check; one that acts is marked, one that
    /// only looks is not, and after a cancel nothing reaches the adapter.
    #[tokio::test]
    async fn a_gated_adapter_sends_nothing_after_a_cancel() {
        use friday_actions::{ActionAdapter, ActionRequest};
        let rig = rig("a");
        let inner = Arc::new(Counting(Default::default()));
        let gated = GatedAdapter::new(inner.clone(), rig.gate.clone(), &["now_playing"], |r| {
            r.error.as_deref() == Some("nobody home")
        });
        let calls = || inner.0.load(Ordering::SeqCst);

        assert!(
            gated
                .execute(ActionRequest::new("music", "now_playing", json!({})))
                .await
                .success
        );
        assert_eq!(calls(), 1);
        assert!(!rig.requests.lock().dispatched("a"), "a read is not marked");
        // A call nobody took (its program was not there) is not an action sent.
        assert!(
            !gated
                .execute(ActionRequest::new("music", "stop", json!({})))
                .await
                .success
        );
        assert_eq!(calls(), 2);
        assert!(!rig.requests.lock().dispatched("a"), "not sent: not marked");
        assert!(
            gated
                .execute(ActionRequest::new("music", "pause", json!({})))
                .await
                .success
        );
        assert_eq!(calls(), 3);
        assert!(rig.requests.lock().dispatched("a"));

        cancel(&rig, "a");
        let r = gated
            .execute(ActionRequest::new("music", "pause", json!({})))
            .await;
        assert!(!r.success);
        assert_eq!(
            r.error.as_deref(),
            Some("Stopped before acting: it was cancelled.")
        );
        assert_eq!(calls(), 3, "0 adapter calls after the cancel");
    }

    /// The hold of a hung desktop action refuses a step that needs the desktop, and
    /// nothing else: a command, a file write or music of the next request still passes.
    #[test]
    fn a_hung_desktop_action_holds_up_only_what_needs_the_desktop() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        let busy = rig.hold.begin();
        assert_eq!(
            rig.gate.check(&t, true, true).unwrap_err(),
            Refused::NotFinished
        );
        rig.gate.check(&t, true, false).expect("a command passes");
        rig.gate.check(&t, false, false).expect("a check passes");
        drop(busy);
    }

    /// Un-marking a call that never went is refused once a cancel has been answered: the
    /// reply may already have said `dispatched`.
    #[test]
    fn a_mark_stays_once_a_cancel_has_been_answered() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        rig.gate.begin(&t).unwrap();
        rig.gate.unmark(&t);
        assert!(
            !rig.requests.lock().dispatched("a"),
            "not cancelled: unmarked"
        );
        rig.gate.begin(&t).unwrap();
        cancel(&rig, "a");
        rig.gate.unmark(&t);
        assert!(rig.requests.lock().dispatched("a"), "cancel answered: kept");
    }

    /// The on-pass work runs inside the check, and not at all on a refusal.
    #[test]
    fn the_on_pass_work_runs_only_when_the_check_passes() {
        let rig = rig("a");
        let t = rig.gate.ticket();
        let ran = std::cell::Cell::new(0);
        rig.gate.check_then(&t, true, true, || ran.set(1)).unwrap();
        assert_eq!(ran.get(), 1);
        cancel(&rig, "a");
        assert!(rig.gate.check_then(&t, true, true, || ran.set(2)).is_err());
        assert_eq!(ran.get(), 1);
    }

    #[test]
    fn a_refusal_is_one_plain_sentence() {
        assert_eq!(
            Refused::Cancelled.sentence(),
            "Stopped before acting: it was cancelled."
        );
    }
}
