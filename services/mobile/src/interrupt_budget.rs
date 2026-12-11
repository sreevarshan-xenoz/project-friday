//! One shared interruption budget and per-kind mute list (AW-17, A4; switch:
//! `interrupt-budget`).
//!
//! Every proactive "FRIDAY tells you" path asks [`allow`] before notifying:
//! at most [`HOUR_CAP`] (6) proactive notices in any rolling hour and
//! [`DAY_CAP`] (20) in any rolling 24 hours across all proactive kinds, plus a
//! per-kind mute list (`friday mute <kind>`). Counts and timestamps only are
//! kept in `interrupt-budget.json` inside FRIDAY's state folder (never titles,
//! unit names, or personal data).
//!
//! HARD STOPS ARE EXEMPT: approvals, hard-stop questions, `friday panic` and
//! private-mode notices, agent holds, and anything the person asked for
//! directly never go through the budget. Calls tagged as exempt (via
//! [`allow_tagged`] with `exempt = true`, or an exempt kind per [`is_exempt`])
//! always return `true` and are never counted.
//!
//! If the budget file is unreadable or corrupt, the budget fails OPEN (`true`)
//! for exempt calls and fails CLOSED (`false`, quiet) for proactive ones, and
//! writes a fresh empty budget file.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Proactive notices allowed per rolling hour across all kinds.
pub const HOUR_CAP: usize = 6;
/// Proactive notices allowed per rolling day (24 hours) across all kinds.
pub const DAY_CAP: usize = 20;

const HOUR_SECS: u64 = 3600;
const DAY_SECS: u64 = 86_400;
const FILE_NAME: &str = "interrupt-budget.json";

/// Proactive notice kinds that can be muted with `friday mute <kind>`.
pub const KINDS: &[&str] = &[
    "tell",
    "unit-watch",
    "crash-watch",
    "routine-offer",
    "decision-card",
    "earned-trust",
    "reflex",
    "digest",
    "pet",
    "stall",
    "voice-done",
    "voice-progress",
    "break-nudge",
];

static FILE_LOCK: Mutex<()> = Mutex::new(());

/// Stored interruption budget state: unix timestamps (seconds) of allowed
/// proactive notices and the muted proactive kinds. Counts and timestamps only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub timestamps: Vec<i64>,
    pub muted: Vec<String>,
}

/// Whether `kind` is a known proactive kind.
pub fn is_known_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// Whether `kind` is an exempt hard-stop, panic, private-mode, agent-hold,
/// or user-requested notice that must never be gated or muted.
pub fn is_exempt(kind: &str) -> bool {
    matches!(
        kind,
        "hard-stop" | "approval" | "panic" | "private-mode" | "private" | "agent-hold" | "asked"
    )
}

pub fn file(state_dir: &Path) -> PathBuf {
    state_dir.join(FILE_NAME)
}

impl Budget {
    fn prune(&mut self, now: i64) {
        self.timestamps.retain(|&t| t.abs_diff(now) < DAY_SECS);
    }

    /// `(this_hour, today)` counts of proactive notices around `now`.
    /// Uses `abs_diff` so a clock jumping backwards never underflows or panics.
    pub fn counts(&self, now: i64) -> (usize, usize) {
        let hour = self
            .timestamps
            .iter()
            .filter(|&&t| t.abs_diff(now) < HOUR_SECS)
            .count();
        let day = self
            .timestamps
            .iter()
            .filter(|&&t| t.abs_diff(now) < DAY_SECS)
            .count();
        (hour, day)
    }

    pub fn is_muted(&self, kind: &str) -> bool {
        self.muted.iter().any(|k| k == kind)
    }

    /// Mute a proactive kind. Exempt kinds cannot be muted and return `false`.
    pub fn mute(&mut self, kind: &str) -> bool {
        let kind = kind.trim();
        if kind.is_empty() || is_exempt(kind) {
            return false;
        }
        if !self.is_muted(kind) {
            self.muted.push(kind.to_string());
            self.muted.sort();
        }
        true
    }

    /// Unmute a kind; returns `true` if it was muted.
    pub fn unmute(&mut self, kind: &str) -> bool {
        let before = self.muted.len();
        self.muted.retain(|k| k != kind.trim());
        self.muted.len() != before
    }

    /// Ask whether a call may notify at `now` without mutating counts.
    pub fn can_allow_tagged(&self, kind: &str, exempt: bool, now: i64) -> bool {
        if exempt || is_exempt(kind) {
            return true;
        }
        if self.is_muted(kind) {
            return false;
        }
        let (hour, day) = self.counts(now);
        hour < HOUR_CAP && day < DAY_CAP
    }

    /// Ask whether a call may notify at `now`. Exempt calls always return
    /// `true` and never count against the hourly or daily cap.
    pub fn allow_tagged(&mut self, kind: &str, exempt: bool, now: i64) -> bool {
        if exempt || is_exempt(kind) {
            return true;
        }
        self.prune(now);
        if self.is_muted(kind) {
            return false;
        }
        let (hour, day) = self.counts(now);
        if hour >= HOUR_CAP || day >= DAY_CAP {
            return false;
        }
        self.timestamps.push(now);
        true
    }

    /// Ask whether `kind` may notify at `now` (`false` if muted or over cap;
    /// exempt kinds always return `true` without counting).
    pub fn allow(&mut self, kind: &str, now: i64) -> bool {
        self.allow_tagged(kind, false, now)
    }

    /// One-line summary (`"N of 6 this hour, M of 20 today, muted: ..."`),
    /// counts and muted kind names only.
    pub fn status_line(&self, now: i64) -> String {
        let (hour, day) = self.counts(now);
        let mut muted = self.muted.clone();
        muted.sort();
        muted.dedup();
        let muted_text = if muted.is_empty() {
            "none".to_string()
        } else {
            muted.join(", ")
        };
        format!("{hour} of {HOUR_CAP} this hour, {day} of {DAY_CAP} today, muted: {muted_text}")
    }
}

fn write_budget(state_dir: &Path, budget: &Budget) -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    let path = file(state_dir);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec(budget).unwrap_or_else(|_| b"{}".to_vec());
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts.open(&tmp)?;
    f.write_all(&data)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Read the budget file; returns `Err(())` if an existing file is unreadable or
/// corrupt (and writes a fresh empty budget file). Missing file (`NotFound`)
/// returns `Ok(Budget::default())`.
fn load_or_heal(state_dir: &Path) -> Result<Budget, ()> {
    let path = file(state_dir);
    match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice::<Budget>(&bytes) {
            Ok(b) => Ok(b),
            Err(_) => {
                let _ = write_budget(state_dir, &Budget::default());
                Err(())
            }
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Budget::default()),
        Err(_) => {
            let _ = write_budget(state_dir, &Budget::default());
            Err(())
        }
    }
}

/// Dry-run check of the shared interruption budget in `state_dir` for `kind`
/// at `now` without recording a notice or modifying `interrupt-budget.json`.
pub fn can_allow(state_dir: &Path, kind: &str, now: i64) -> bool {
    if is_exempt(kind) {
        return true;
    }
    // A mode that holds or drops this kind is a no; nothing is counted.
    if crate::attention::kind_of(kind)
        .is_some_and(|a| !crate::attention::would_admit(state_dir, a, now))
    {
        return false;
    }
    if !crate::features::on("interrupt-budget") {
        return true;
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = file(state_dir);
    let budget = match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice::<Budget>(&bytes) {
            Ok(b) => b,
            Err(_) => return false,
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Budget::default(),
        Err(_) => return false,
    };
    budget.can_allow_tagged(kind, false, now)
}

/// Check the shared interruption budget in `state_dir` for `kind` at `now`.
pub fn allow(state_dir: &Path, kind: &str, now: i64) -> bool {
    allow_tagged(state_dir, kind, is_exempt(kind), now)
}

/// Check the shared interruption budget in `state_dir`, with an explicit
/// `exempt` flag for hard stops, panic/private-mode notices, agent holds, and
/// user-asked actions.
pub fn allow_tagged(state_dir: &Path, kind: &str, exempt: bool, now: i64) -> bool {
    allow_for(
        state_dir,
        kind,
        crate::attention::kind_of(kind),
        exempt,
        now,
    )
}

/// [`allow_tagged`] with the attention kind named by the caller (a reflex
/// event from the mail source is `Mail`, not `Reflex`). The budget kind is
/// still what is counted and muted. Exempt calls never reach the modes.
pub fn allow_for(
    state_dir: &Path,
    kind: &str,
    attention: Option<crate::attention::Kind>,
    exempt: bool,
    now: i64,
) -> bool {
    if exempt || is_exempt(kind) {
        // Still heal a corrupt file if present, but ALWAYS fail open for exempt calls.
        let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = load_or_heal(state_dir);
        return true;
    }
    // The active mode's policy (switch: modes): a notice it holds for the
    // brief or drops is not shown, and is not counted against the budget.
    if attention.is_some_and(|a| !crate::attention::admit(state_dir, a, now)) {
        return false;
    }
    if !crate::features::on("interrupt-budget") {
        return true;
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(mut budget) = load_or_heal(state_dir) else {
        // Corrupt or unreadable budget file: fail CLOSED (quiet) for proactive calls.
        return false;
    };
    let prev_len = budget.timestamps.len();
    let allowed = budget.allow_tagged(kind, false, now);
    if (allowed || budget.timestamps.len() != prev_len) && write_budget(state_dir, &budget).is_err()
    {
        return false;
    }
    allowed
}

/// Mute `kind` in `state_dir`'s budget file.
pub fn mute_in(state_dir: &Path, kind: &str) -> std::io::Result<bool> {
    if is_exempt(kind) {
        return Ok(false);
    }
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut budget = load_or_heal(state_dir).unwrap_or_default();
    let ok = budget.mute(kind);
    if ok {
        write_budget(state_dir, &budget)?;
    }
    Ok(ok)
}

/// Unmute `kind` in `state_dir`'s budget file.
pub fn unmute_in(state_dir: &Path, kind: &str) -> std::io::Result<bool> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut budget = load_or_heal(state_dir).unwrap_or_default();
    let changed = budget.unmute(kind);
    if changed {
        write_budget(state_dir, &budget)?;
    }
    Ok(changed)
}

/// Whether `kind` is currently muted in `state_dir`'s budget file.
pub fn is_muted_in(state_dir: &Path, kind: &str) -> bool {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_or_heal(state_dir).is_ok_and(|b| b.is_muted(kind))
}

/// Format the one-line budget and mute status for `friday budget` and
/// `friday mute list`.
pub fn status_line_in(state_dir: &Path, now: i64) -> String {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let budget = load_or_heal(state_dir).unwrap_or_default();
    budget.status_line(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: i64 = 1_800_000_000;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "friday-budget-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn hourly_cap_and_rollover() {
        let mut b = Budget::default();
        for i in 0..HOUR_CAP {
            let kind = if i % 2 == 0 { "tell" } else { "unit-watch" };
            assert!(b.allow(kind, T + i as i64 * 10), "slot {i}");
        }
        assert_eq!(b.counts(T + 100), (6, 6));
        // 7th proactive notice within the hour is blocked across all kinds.
        assert!(!b.allow("crash-watch", T + 100));
        assert!(!b.allow("tell", T + 3599));
        // Exactly 1 hour after the first timestamp, one slot opens.
        assert!(b.allow("crash-watch", T + 3600));
        // And the 7th in this rolling window is blocked again.
        assert!(!b.allow("tell", T + 3605));
    }

    #[test]
    fn daily_cap_and_rollover() {
        let mut b = Budget::default();
        // 5 per hour across 4 hours = 20 in the day, 5 in the last hour.
        for h in 0..4 {
            for i in 0..5 {
                let ts = T + h * 3600 + i * 60;
                assert!(b.allow("tell", ts));
            }
        }
        assert_eq!(b.counts(T + 5 * 3600), (0, DAY_CAP));
        // Hour budget is 0, but daily cap (20) is reached.
        assert!(!b.allow("unit-watch", T + 5 * 3600));
        // 24 hours after the first batch, slots reopen one by one.
        assert!(b.allow("unit-watch", T + 86_400));
        assert_eq!(b.counts(T + 86_400), (1, 20));
    }

    #[test]
    fn mute_and_unmute_filter_only_that_kind() {
        let mut b = Budget::default();
        assert!(b.mute("unit-watch"));
        assert!(!b.allow("unit-watch", T));
        assert_eq!(b.counts(T), (0, 0));
        // Other proactive kinds are unaffected.
        assert!(b.allow("tell", T));
        assert_eq!(b.counts(T), (1, 1));
        assert_eq!(
            b.status_line(T),
            "1 of 6 this hour, 1 of 20 today, muted: unit-watch"
        );

        assert!(b.unmute("unit-watch"));
        assert!(b.allow("unit-watch", T + 1));
        assert_eq!(
            b.status_line(T + 1),
            "2 of 6 this hour, 2 of 20 today, muted: none"
        );
    }

    #[test]
    fn pet_and_routine_offer_are_counted_and_mutable() {
        assert!(is_known_kind("pet") && is_known_kind("routine-offer"));
        let mut b = Budget::default();
        assert!(b.allow("pet", T));
        assert!(b.mute("routine-offer"));
        assert!(!b.allow("routine-offer", T));
        assert_eq!(b.counts(T), (1, 1));
    }

    #[test]
    fn exempt_always_passes_and_is_not_counted() {
        let mut b = Budget::default();
        assert!(!b.mute("hard-stop"));
        for i in 0..HOUR_CAP {
            assert!(b.allow("tell", T + i as i64));
        }
        // Budget is full and tell is muted, yet exempt calls always pass and never count.
        assert!(b.mute("tell"));
        assert!(!b.allow("tell", T + 10));
        assert!(b.allow_tagged("tell", true, T + 10));
        for kind in [
            "hard-stop",
            "approval",
            "panic",
            "private-mode",
            "agent-hold",
            "asked",
        ] {
            assert!(b.allow(kind, T + 10), "{kind} must be exempt");
        }
        assert_eq!(b.counts(T + 10), (HOUR_CAP, HOUR_CAP));
    }

    #[test]
    fn clock_going_backwards_does_not_panic() {
        let mut b = Budget::default();
        assert!(b.allow("tell", 10_000));
        // Small backward step.
        assert!(b.allow("tell", 9_950));
        assert_eq!(b.counts(9_950), (2, 2));
        // Large backward step (> 1 day) prunes cleanly without underflow.
        assert!(b.allow("tell", -100_000));
        assert_eq!(b.counts(-100_000), (1, 1));
        // Extreme i64 values do not panic.
        let mut extreme = Budget {
            timestamps: vec![i64::MAX],
            muted: vec![],
        };
        assert!(extreme.allow("tell", i64::MIN));
    }

    #[test]
    fn corrupt_and_unreadable_file_fails_closed_for_proactive_and_open_for_exempt() {
        let d = temp_dir("corrupt");
        let p = file(&d);

        // Corrupt JSON: proactive fails closed and heals with a fresh file.
        std::fs::write(&p, b"{not valid json").unwrap();
        assert!(!allow(&d, "tell", T));
        let healed: Budget = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(healed, Budget::default());
        // Subsequent call on healed file succeeds.
        assert!(allow(&d, "tell", T + 1));

        // Corrupt JSON (empty object missing required fields): exempt fails open and heals.
        std::fs::write(&p, b"{}").unwrap();
        assert!(allow(&d, "hard-stop", T + 2));
        assert!(allow_tagged(&d, "tell", true, T + 2));
        let healed2: Budget = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(healed2, Budget::default());

        // Unreadable path (a directory where the file should be): proactive fails closed, exempt fails open.
        let d2 = temp_dir("unreadable");
        std::fs::create_dir_all(file(&d2)).unwrap();
        assert!(!allow(&d2, "unit-watch", T));
        assert!(allow(&d2, "hard-stop", T));
        assert!(allow_tagged(&d2, "unit-watch", true, T));

        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }
}
