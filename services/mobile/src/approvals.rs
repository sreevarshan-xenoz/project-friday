//! Issued approvals (K8): a "yes" is a card FRIDAY issued, not a matching string.
//!
//! Every question FRIDAY stops on (the hard stops, text from outside, a first send, an
//! ask-all question, a changed screen) becomes a record here with a random id. A yes
//! counts only when it presents that id and the record is still good: unused, at most
//! 30 minutes old, issued in the same epoch (panic, private mode and the autonomy level
//! have not changed since), for the same action text, and answered by someone the record
//! allows (an automatic "act" answer never counts for a hard stop, quoted text or a first
//! send). Anything else is refused with a plain reason and the question is asked again.
//!
//! The record has three steps. `accept` claims it for the request that carries the yes
//! (nothing can claim it twice). The final dispatch check ([`crate::dispatch`]) then
//! `consume`s it, in the same critical section that marks an action sent, so a cancel,
//! a pause or a refusal never uses it up. `release` hands a claim that was never consumed
//! back when the request ends. A consumed record is spent for good.
//!
//! The table lives in memory only: after a restart it is empty, so every old id is unknown
//! and refused. It is capped ([`CAP`]); the oldest record goes first. One std `Mutex`,
//! short sections, no I/O and no await under it: every call is O(1) apart from the
//! eviction at the cap.
//!
//! What an id proves: "a card FRIDAY issued, unused, unexpired and unchanged", not that a
//! person pressed yes. Any process of the same user that can read the 0600 ingress token
//! and `state.json` can read an issued id and present it (`specs/mobile-console.md`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// A yes older than this does not run what was asked (30 minutes).
pub const MAX_AGE_MS: u64 = 30 * 60 * 1000;
/// Most records kept; the oldest go first.
pub const CAP: usize = 256;

fn mono_ms() -> u64 {
    static BASE: OnceLock<Instant> = OnceLock::new();
    BASE.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Why FRIDAY asked, and who may answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Authority {
    /// The hard stop it hit (spending, sending as you, deleting or overwriting,
    /// installing or running as another user), in the words `autonomy::hard_stop` gives.
    pub hard_stop: Option<&'static str>,
    /// The goal carried text from outside the request.
    pub quoted: bool,
    /// The first request to a new provider host.
    pub first_send: bool,
    /// The autonomy level when it asked (`ask-all`, `ask-risky`, `act`).
    pub level: &'static str,
    /// Why this card is never answered automatically though it is not a hard stop: the
    /// screen changed under the step, the step has no undo, or FRIDAY is not sure it is
    /// the right one (`autonomy.md`: no inverse, no autonomy; a changed plan never runs on
    /// its own; the confidence gate never turns an ask into a run).
    pub no_auto: Option<&'static str>,
}

impl Authority {
    /// Whether the owner's "act" level may answer for a person: only a step that is not a
    /// hard stop, carries no text from outside, is not a first send and is not one of the
    /// cards that always wait for a person ([`Authority::no_auto`]).
    fn act_may_answer(&self) -> bool {
        self.hard_stop.is_none() && !self.quoted && !self.first_send && self.no_auto.is_none()
    }
}

/// Who answered the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answerer {
    /// A person said yes (a click, a typed or spoken yes, the phone, the pet).
    Person,
    /// The host answered by itself because the owner's autonomy level is "act".
    Act,
}

/// What a card was about, as the gate hands it over.
pub struct Issue<'a> {
    pub request: &'a str,
    pub session: &'a str,
    pub tool: &'a str,
    pub action: &'a str,
    /// What the card is bound to besides its text, where something can be read: the window
    /// in front (desktop), the working folder (terminal). `None` where nothing is.
    pub target: Option<String>,
    pub authority: Authority,
}

/// Why a yes was not taken. Each says so in plain words ([`Refusal::sentence`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The yes came with no card id (a bare confirm string).
    NoId,
    /// No such card: never issued, evicted, or issued before a restart.
    Unknown,
    /// The card was already used (or is being used by another request).
    Replayed,
    /// More than 30 minutes since the card was issued.
    Expired { mins: u64 },
    /// The yes is for other words than the card's action.
    ChangedAction,
    /// Panic, private mode or the autonomy level changed since the card was issued.
    OtherEpoch,
    /// An automatic "act" answer for a hard stop.
    ActHardStop(&'static str),
    /// An automatic "act" answer for a card that always waits for a person (a changed
    /// screen, a step with no undo, a step FRIDAY is not sure about).
    ActHeld(&'static str),
    /// An automatic "act" answer for text from outside or a first send.
    ActNotAllowed,
    /// The yes came from another conversation than the one that asked.
    OtherSession,
    /// What the card was about is not the same any more.
    ChangedTarget,
}

impl Refusal {
    /// A short fixed word for the action log.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoId => "no_id",
            Self::Unknown => "unknown",
            Self::Replayed => "replayed",
            Self::Expired { .. } => "expired",
            Self::ChangedAction => "changed_action",
            Self::OtherEpoch => "other_epoch",
            Self::ActHardStop(_) => "act_hard_stop",
            Self::ActHeld(_) => "act_held",
            Self::ActNotAllowed => "act_not_allowed",
            Self::OtherSession => "other_session",
            Self::ChangedTarget => "changed_target",
        }
    }

    /// What FRIDAY says when it asks again.
    pub fn sentence(self) -> String {
        match self {
            Self::NoId => "That yes did not come with the question it answers, so I did not do it. Here it is again.".into(),
            Self::Unknown => "I have no question with that id (FRIDAY may have restarted since), so I did not do it. Here it is again.".into(),
            Self::Replayed => "That question was already answered once, so I did not do it again. Here it is again.".into(),
            Self::Expired { mins } => format!(
                "That question is from {mins} minutes ago, so I did not do it. Ask again if you still want it."
            ),
            Self::ChangedAction => "That yes was for a different action than the one now asked, so I did not do it. Here it is again.".into(),
            Self::OtherEpoch => "Panic, private mode or your autonomy level changed since I asked, so I did not do it. Here it is again.".into(),
            Self::ActHardStop(why) => format!(
                "This needs your own yes ({why}); an automatic OK can't answer it. Here it is again."
            ),
            Self::ActHeld(why) => format!(
                "This needs your own yes ({why}); an automatic OK can't answer it. Here it is again."
            ),
            Self::OtherSession => "That question was asked in another conversation, so I did not do it. Here it is again.".into(),
            Self::ActNotAllowed => "This one always needs your own yes (it carries text from outside, or it is a first send); an automatic OK can't answer it. Here it is again.".into(),
            Self::ChangedTarget => "What it was about is not the same any more (another window or folder), so I did not do it. Here it is again.".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Issued,
    /// Claimed by this request; not yet used.
    Accepted(String),
    /// Used by this request: spent for any other.
    Consumed(String),
    /// Withdrawn (what it was about changed).
    Invalidated,
}

#[derive(Debug)]
struct Record {
    request: String,
    session: String,
    tool: String,
    action: String,
    target: Option<String>,
    authority: Authority,
    epoch: u64,
    issued_mono: u64,
    issued_wall: u64,
    seq: u64,
    state: State,
}

/// What was accepted: the action the yes covers, and what it is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub id: String,
    pub tool: String,
    pub action: String,
    pub target: Option<String>,
}

/// What can change the epoch: private mode, panic or the autonomy level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posture {
    pub panic: bool,
    pub private: bool,
    pub level: &'static str,
}

#[derive(Default)]
struct Table {
    by_id: HashMap<String, Record>,
    seq: u64,
    epoch: u64,
    posture: Option<Posture>,
    /// The record the running request holds (request id, card id): one request runs at a
    /// time.
    held: Option<(String, String)>,
}

/// The shared approval table (one per daemon).
#[derive(Clone, Default)]
pub struct Approvals {
    table: Arc<Mutex<Table>>,
    /// Added to the clock: a test moves time on without sleeping.
    skew: Arc<AtomicU64>,
}

impl std::fmt::Debug for Approvals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Approvals").finish_non_exhaustive()
    }
}

impl Approvals {
    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn skew(&self) -> u64 {
        self.skew.load(Ordering::SeqCst)
    }

    /// Moves the clock on (tests only: no sleeping).
    #[cfg(test)]
    pub(crate) fn advance(&self, ms: u64) {
        self.skew.fetch_add(ms, Ordering::SeqCst);
    }

    /// Records what the posture is now; when it differs from the last one seen the epoch
    /// is bumped, so every card issued before it stops counting. Called when a card is
    /// issued and when a yes arrives (K10 will bump at the transition itself).
    pub fn observe(&self, posture: Posture) {
        let mut t = self.lock();
        if t.posture.as_ref().is_some_and(|p| *p != posture) {
            t.epoch += 1;
        }
        t.posture = Some(posture);
    }

    /// Private mode as the daemon sees it right now (K10): when it differs from the last
    /// posture seen the epoch is bumped, so a yes given before the change stops counting.
    /// Called wherever the daemon reads the marker live, so it moves at the first boundary
    /// after the transition (the ask in flight, the cancel that follows `private on`), not
    /// only at the next card. Nothing is recorded before a posture was seen: no card exists.
    pub fn observe_private(&self, private: bool) {
        let mut t = self.lock();
        if let Some(p) = t.posture.as_mut().filter(|p| p.private != private) {
            p.private = private;
            t.epoch += 1;
        }
    }

    /// Bumps the epoch: panic, a private-mode change or an autonomy change.
    pub fn bump_epoch(&self) {
        self.lock().epoch += 1;
    }

    pub fn epoch(&self) -> u64 {
        self.lock().epoch
    }

    /// Issues a card and returns its id (128-bit random). At the cap the oldest record
    /// goes (never the one a running request holds).
    pub fn issue(&self, card: Issue<'_>) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let skew = self.skew();
        let mut t = self.lock();
        if t.by_id.len() >= CAP {
            let held = t.held.as_ref().map(|(_, id)| id.clone());
            let oldest = t
                .by_id
                .iter()
                .filter(|(k, _)| Some(*k) != held.as_ref())
                .min_by_key(|(_, r)| r.seq)
                .map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                t.by_id.remove(&oldest);
            }
        }
        t.seq += 1;
        let record = Record {
            request: card.request.to_string(),
            session: card.session.to_string(),
            tool: card.tool.to_string(),
            action: card.action.trim().to_string(),
            target: card.target,
            authority: card.authority,
            epoch: t.epoch,
            issued_mono: mono_ms() + skew,
            issued_wall: wall_ms() + skew,
            seq: t.seq,
            state: State::Issued,
        };
        t.by_id.insert(id.clone(), record);
        id
    }

    /// Whether the card is older than [`MAX_AGE_MS`] (on the monotonic clock, and on the
    /// wall clock too, which keeps counting while the machine sleeps).
    fn age_mins(&self, r: &Record) -> Option<u64> {
        let skew = self.skew();
        let mono = (mono_ms() + skew).saturating_sub(r.issued_mono);
        let wall = (wall_ms() + skew).saturating_sub(r.issued_wall);
        let age = mono.max(wall);
        (age > MAX_AGE_MS).then_some(age / 60_000)
    }

    /// A yes arrives for `request`, asked in `session`: takes it only if the card is
    /// known, unused, asked in this same session (conversation), young enough, from this
    /// epoch, for the same action and answered by someone it allows. The card is then
    /// claimed for `request`; nothing else can claim it.
    pub fn accept(
        &self,
        id: Option<&str>,
        action: &str,
        by: Answerer,
        request: &str,
        session: &str,
    ) -> Result<Accepted, Refusal> {
        let id = id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(Refusal::NoId)?;
        let mut t = self.lock();
        let epoch = t.epoch;
        let Some(r) = t.by_id.get(id) else {
            return Err(Refusal::Unknown);
        };
        if r.state != State::Issued {
            return Err(Refusal::Replayed);
        }
        if r.session != session {
            return Err(Refusal::OtherSession);
        }
        if let Some(mins) = self.age_mins(r) {
            return Err(Refusal::Expired { mins });
        }
        if r.epoch != epoch {
            return Err(Refusal::OtherEpoch);
        }
        if r.action != action.trim() {
            return Err(Refusal::ChangedAction);
        }
        if by == Answerer::Act && !r.authority.act_may_answer() {
            return Err(match (r.authority.hard_stop, r.authority.no_auto) {
                (Some(why), _) => Refusal::ActHardStop(why),
                (None, Some(why)) => Refusal::ActHeld(why),
                (None, None) => Refusal::ActNotAllowed,
            });
        }
        let accepted = Accepted {
            id: id.to_string(),
            tool: r.tool.clone(),
            action: r.action.clone(),
            target: r.target.clone(),
        };
        // Whatever a request still held (never, in practice: one runs at a time) goes back.
        if let Some((_, old)) = t.held.take() {
            if let Some(o) = t.by_id.get_mut(&old) {
                if matches!(o.state, State::Accepted(_)) {
                    o.state = State::Issued;
                }
            }
        }
        if let Some(r) = t.by_id.get_mut(id) {
            r.state = State::Accepted(request.to_string());
        }
        t.held = Some((request.to_string(), id.to_string()));
        Ok(accepted)
    }

    /// The request ended. A claim it never used goes back to being a card that can be
    /// answered (it was not sent); a consumed one stays spent.
    pub fn release(&self, request: &str) {
        let mut t = self.lock();
        let Some((held_by, id)) = t.held.clone() else {
            return;
        };
        if held_by != request {
            return;
        }
        t.held = None;
        if let Some(r) = t.by_id.get_mut(&id) {
            if r.state == State::Accepted(request.to_string()) {
                r.state = State::Issued;
            }
        }
    }

    /// The final dispatch check calls this where it marks an action sent (and for a
    /// tool-level check of a tool that changes something): the request's claimed card is
    /// used up, once; the same request's later calls pass while it still holds. `Ok` also
    /// when the request holds no card (what ran needed none). Refused when the card has
    /// expired or the epoch moved on since it was accepted.
    pub fn consume(&self, request: &str) -> Result<(), Refusal> {
        let mut t = self.lock();
        let epoch = t.epoch;
        let Some((held_by, id)) = t.held.clone() else {
            return Ok(());
        };
        if held_by != request {
            return Ok(());
        }
        let Some(r) = t.by_id.get(&id) else {
            return Err(Refusal::Unknown);
        };
        if r.epoch != epoch {
            return Err(Refusal::OtherEpoch);
        }
        match &r.state {
            State::Consumed(by) if by == request => Ok(()),
            State::Accepted(by) if by == request => {
                if let Some(mins) = self.age_mins(r) {
                    return Err(Refusal::Expired { mins });
                }
                if let Some(r) = t.by_id.get_mut(&id) {
                    r.state = State::Consumed(request.to_string());
                }
                Ok(())
            }
            _ => Err(Refusal::Replayed),
        }
    }

    /// The gate of the tool a yes was for accepted it: where that tool is not checked
    /// again right before each call it sends (the dispatch check consumes for the terminal
    /// and the desktop), the yes is used up here, once. Only for the tool the card was
    /// issued for: any other is refused, and the card is left as it was. `Ok` when the
    /// request holds no card (what runs needed none). As [`Self::consume`] otherwise.
    pub fn use_up(&self, request: &str, tool: &str) -> Result<(), Refusal> {
        {
            let t = self.lock();
            let Some((held_by, id)) = t.held.as_ref() else {
                return Ok(());
            };
            if held_by != request {
                return Ok(());
            }
            if t.by_id.get(id).is_some_and(|r| r.tool != tool) {
                return Err(Refusal::ChangedAction);
            }
        }
        self.consume(request)
    }

    /// Whether the request holds a card it has not used yet.
    pub fn holds_unused(&self, request: &str) -> bool {
        let t = self.lock();
        t.held.as_ref().is_some_and(|(by, id)| {
            by == request
                && t.by_id
                    .get(id)
                    .is_some_and(|r| r.state == State::Accepted(request.to_string()))
        })
    }

    /// The tool refused after its gate used the yes, and says nothing was sent
    /// (`pre_dispatch`): the card goes back to being claimed, not used. Never for a call
    /// that may have acted.
    pub fn give_back(&self, request: &str) {
        let mut t = self.lock();
        let Some((held_by, id)) = t.held.clone() else {
            return;
        };
        if held_by != request {
            return;
        }
        if let Some(r) = t.by_id.get_mut(&id) {
            if r.state == State::Consumed(request.to_string()) {
                r.state = State::Accepted(request.to_string());
            }
        }
    }

    /// Binds a card that is still waiting to what it is about (read after it was issued:
    /// the shell's folder). A card with a target is checked against it before the action
    /// runs.
    pub fn bind_target(&self, id: &str, target: String) {
        let mut t = self.lock();
        if let Some(r) = t.by_id.get_mut(id) {
            if r.state == State::Issued && r.target.is_none() {
                r.target = Some(target);
            }
        }
    }

    /// What the claimed card was about did not match at dispatch: it is withdrawn, so it
    /// cannot be used again; the question is asked anew.
    pub fn invalidate(&self, id: &str) {
        let mut t = self.lock();
        if t.held.as_ref().is_some_and(|(_, h)| h == id) {
            t.held = None;
        }
        if let Some(r) = t.by_id.get_mut(id) {
            r.state = State::Invalidated;
        }
    }

    /// How many records are kept.
    pub fn len(&self) -> usize {
        self.lock().by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Where a card was asked (request, session, tool): for the action log, never the
    /// action text.
    pub(crate) fn origin(&self, id: &str) -> Option<(String, String, String)> {
        self.lock()
            .by_id
            .get(id)
            .map(|r| (r.request.clone(), r.session.clone(), r.tool.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card<'a>(action: &'a str, authority: Authority) -> Issue<'a> {
        Issue {
            request: "goal-1",
            session: "s1",
            tool: "terminal",
            action,
            target: None,
            authority,
        }
    }

    fn plain() -> Authority {
        Authority {
            level: "ask-risky",
            ..Default::default()
        }
    }

    fn hard() -> Authority {
        Authority {
            hard_stop: Some("it would delete files"),
            level: "act",
            ..Default::default()
        }
    }

    #[test]
    fn a_fresh_card_is_accepted_once_for_its_own_action() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        assert_eq!(id.len(), 32, "128 bits in hex");
        let ok = a
            .accept(Some(&id), " touch a ", Answerer::Person, "goal-2", "s1")
            .unwrap();
        assert_eq!(ok.action, "touch a");
        assert_eq!(a.origin(&id).unwrap().0, "goal-1");
        // A second try, whoever makes it, is a replay.
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Person, "goal-3", "s1"),
            Err(Refusal::Replayed)
        );
    }

    #[test]
    fn unknown_bare_and_other_text_are_asked_again() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        assert_eq!(
            a.accept(None, "touch a", Answerer::Person, "g", "s1"),
            Err(Refusal::NoId)
        );
        assert_eq!(
            a.accept(Some("  "), "touch a", Answerer::Person, "g", "s1"),
            Err(Refusal::NoId)
        );
        assert_eq!(
            a.accept(Some("deadbeef"), "touch a", Answerer::Person, "g", "s1"),
            Err(Refusal::Unknown)
        );
        assert_eq!(
            a.accept(Some(&id), "touch b", Answerer::Person, "g", "s1"),
            Err(Refusal::ChangedAction)
        );
        // None of those used the card up.
        assert!(a
            .accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .is_ok());
    }

    #[test]
    fn a_restart_leaves_an_empty_table_so_every_old_id_is_unknown() {
        let before = Approvals::default();
        let id = before.issue(card("touch a", plain()));
        let after = Approvals::default();
        assert!(after.is_empty());
        assert_eq!(
            after.accept(Some(&id), "touch a", Answerer::Person, "g", "s1"),
            Err(Refusal::Unknown)
        );
    }

    #[test]
    fn a_card_expires_after_thirty_minutes_on_a_fake_clock() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.advance(MAX_AGE_MS - 1_000);
        assert!(a
            .accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .is_ok());
        a.release("g");
        a.advance(2_000);
        let Err(Refusal::Expired { mins }) =
            a.accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
        else {
            panic!("expected expiry");
        };
        assert_eq!(mins, 30);
        assert!(Refusal::Expired { mins }
            .sentence()
            .contains("30 minutes ago, so I did not do it"));
    }

    #[test]
    fn another_epoch_refuses_and_a_posture_change_bumps_it() {
        let a = Approvals::default();
        let p = |private| Posture {
            panic: false,
            private,
            level: "act",
        };
        a.observe(p(false));
        let id = a.issue(card("touch a", plain()));
        a.observe(p(false));
        assert_eq!(a.epoch(), 0, "the same posture is not a change");
        a.observe(p(true));
        assert_eq!(a.epoch(), 1);
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Person, "g", "s1"),
            Err(Refusal::OtherEpoch)
        );
        // A card issued in the new epoch is fine, and a bump (panic) ends it.
        let id2 = a.issue(card("touch a", plain()));
        a.bump_epoch();
        assert_eq!(
            a.accept(Some(&id2), "touch a", Answerer::Person, "g", "s1"),
            Err(Refusal::OtherEpoch)
        );
    }

    #[test]
    fn act_may_answer_only_what_is_not_a_hard_stop() {
        let a = Approvals::default();
        for (name, authority) in [
            ("hard stop", hard()),
            (
                "quoted",
                Authority {
                    quoted: true,
                    ..plain()
                },
            ),
            (
                "first send",
                Authority {
                    first_send: true,
                    ..plain()
                },
            ),
        ] {
            let id = a.issue(card("do it", authority));
            let r = a.accept(Some(&id), "do it", Answerer::Act, "g", "s1");
            assert!(
                matches!(r, Err(Refusal::ActHardStop(_) | Refusal::ActNotAllowed)),
                "{name}: {r:?}"
            );
            // A person's yes to the same card still works.
            assert!(
                a.accept(Some(&id), "do it", Answerer::Person, "g", "s1")
                    .is_ok(),
                "{name}"
            );
            a.release("g");
        }
        let id = a.issue(card("do it", plain()));
        assert!(a
            .accept(Some(&id), "do it", Answerer::Act, "g", "s1")
            .is_ok());
    }

    #[test]
    fn act_is_refused_for_each_hard_stop_kind_and_says_which() {
        let a = Approvals::default();
        for why in [
            "it would spend money",
            "it would send mail as you",
            "it would delete or overwrite files",
            "it would install software",
        ] {
            let id = a.issue(card(
                "x",
                Authority {
                    hard_stop: Some(why),
                    ..plain()
                },
            ));
            let r = a
                .accept(Some(&id), "x", Answerer::Act, "g", "s1")
                .unwrap_err();
            assert_eq!(r, Refusal::ActHardStop(why));
            assert!(r.sentence().contains(why));
        }
    }

    #[test]
    fn consume_is_once_and_a_released_claim_can_be_answered_again() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.accept(Some(&id), "touch a", Answerer::Person, "goal-2", "s1")
            .unwrap();
        // The request ends before anything was sent: the card is good again.
        a.release("goal-2");
        a.accept(Some(&id), "touch a", Answerer::Person, "goal-3", "s1")
            .unwrap();
        // Used: spent for good, and the same request's later calls still pass.
        assert!(a.consume("goal-3").is_ok());
        assert!(a.consume("goal-3").is_ok());
        a.release("goal-3");
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Person, "goal-4", "s1"),
            Err(Refusal::Replayed)
        );
    }

    #[test]
    fn a_request_with_no_card_consumes_nothing() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.accept(Some(&id), "touch a", Answerer::Person, "goal-2", "s1")
            .unwrap();
        // Another request's dispatch does not touch it.
        assert!(a.consume("goal-9").is_ok());
        a.release("goal-9");
        assert!(a.consume("goal-2").is_ok(), "still held by goal-2");
    }

    #[test]
    fn consume_refuses_after_expiry_or_a_new_epoch_without_using_it() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .unwrap();
        a.advance(MAX_AGE_MS + 60_000);
        assert!(matches!(a.consume("g"), Err(Refusal::Expired { .. })));
        let b = Approvals::default();
        let id = b.issue(card("touch a", plain()));
        b.accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .unwrap();
        b.bump_epoch();
        assert_eq!(b.consume("g"), Err(Refusal::OtherEpoch));
    }

    #[test]
    fn an_invalidated_card_is_gone() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .unwrap();
        a.invalidate(&id);
        a.release("g");
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Person, "g2", "s1"),
            Err(Refusal::Replayed)
        );
    }

    #[test]
    fn the_table_is_capped_and_the_oldest_goes_first() {
        let a = Approvals::default();
        let first = a.issue(card("first", plain()));
        let mut last = String::new();
        for i in 0..CAP {
            last = a.issue(card(&format!("card {i}"), plain()));
        }
        assert_eq!(a.len(), CAP);
        assert_eq!(
            a.accept(Some(&first), "first", Answerer::Person, "g", "s1"),
            Err(Refusal::Unknown),
            "the oldest was evicted"
        );
        assert!(a
            .accept(
                Some(&last),
                &format!("card {}", CAP - 1),
                Answerer::Person,
                "g",
                "s1"
            )
            .is_ok());
    }

    #[test]
    fn the_claimed_card_is_not_the_one_evicted() {
        let a = Approvals::default();
        let first = a.issue(card("first", plain()));
        a.accept(Some(&first), "first", Answerer::Person, "g", "s1")
            .unwrap();
        for i in 0..CAP + 3 {
            a.issue(card(&format!("card {i}"), plain()));
        }
        assert!(a.consume("g").is_ok(), "the held card survived the flood");
    }

    #[test]
    fn two_threads_presenting_one_id_one_wins() {
        for _ in 0..50 {
            let a = Approvals::default();
            let id = a.issue(card("touch a", plain()));
            let wins: usize = std::thread::scope(|s| {
                let hs: Vec<_> = (0..8)
                    .map(|n| {
                        let a = a.clone();
                        let id = id.clone();
                        s.spawn(move || {
                            a.accept(
                                Some(&id),
                                "touch a",
                                Answerer::Person,
                                &format!("r{n}"),
                                "s1",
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
    fn a_yes_counts_only_in_the_conversation_that_asked() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Person, "g", "other"),
            Err(Refusal::OtherSession)
        );
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Act, "g", "other"),
            Err(Refusal::OtherSession)
        );
        assert!(
            Refusal::OtherSession
                .sentence()
                .contains("another conversation"),
            "a plain sentence"
        );
        // Refused before anything was claimed: the asking conversation can still answer.
        assert!(a
            .accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .is_ok());
    }

    #[test]
    fn a_yes_is_used_up_only_by_the_tool_it_was_issued_for() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .unwrap();
        assert_eq!(a.use_up("g", "mcp"), Err(Refusal::ChangedAction));
        assert!(a.holds_unused("g"), "another tool left it as it was");
        assert_eq!(a.use_up("g", "terminal"), Ok(()));
        assert!(!a.holds_unused("g"));
        a.release("g");
        assert_eq!(
            a.accept(Some(&id), "touch a", Answerer::Person, "h", "s1"),
            Err(Refusal::Replayed)
        );
    }

    #[test]
    fn a_yes_used_up_is_given_back_only_to_the_request_that_used_it() {
        let a = Approvals::default();
        let id = a.issue(card("touch a", plain()));
        a.accept(Some(&id), "touch a", Answerer::Person, "g", "s1")
            .unwrap();
        a.use_up("g", "terminal").unwrap();
        a.give_back("other");
        assert!(!a.holds_unused("g"), "another request cannot give it back");
        a.give_back("g");
        assert!(a.holds_unused("g"), "claimed again, not used");
        a.release("g");
        assert!(
            a.accept(Some(&id), "touch a", Answerer::Person, "h", "s1")
                .is_ok(),
            "not spent: it can be answered again"
        );
    }

    #[test]
    fn act_is_refused_for_a_card_that_always_waits_for_a_person() {
        let a = Approvals::default();
        let held = Authority {
            no_auto: Some("it cannot be undone"),
            ..plain()
        };
        let id = a.issue(card("do it", held));
        assert_eq!(
            a.accept(Some(&id), "do it", Answerer::Act, "g", "s1"),
            Err(Refusal::ActHeld("it cannot be undone"))
        );
        assert!(a
            .accept(Some(&id), "do it", Answerer::Person, "g", "s1")
            .is_ok());
    }
}
