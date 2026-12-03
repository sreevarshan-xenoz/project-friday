//! Plain-English stage and proof labels for completion summaries (`evidence-labels`).
//!
//! Every finished or pending mission, agent run, trust row, and multi-step goal
//! states its stage and what checked it:
//! - `planned, not run`
//! - `reported done by the agent, nothing checked it`
//! - `checked: <what passed>` (only when a real recorded check passed)
//! - `failed: <what failed>`
//!
//! A claim with no recorded check is never upgraded to `checked`.

use serde::{Deserialize, Serialize};

/// The stage of a mission, agent run, trust row, or goal step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Planned or queued, nothing has run yet.
    Planned,
    /// The agent or run reported done, with no recorded check.
    Claimed,
    /// A real check (test, build, review, or supervisor gate) passed.
    Checked,
    /// A step, run, or check failed.
    Failed,
}

/// Whether the `evidence-labels` feature switch is enabled (default ON).
pub fn enabled() -> bool {
    crate::features::on("evidence-labels")
}

/// Collapses whitespace to one line and clips to `max_chars` without breaking
/// mid-character.
pub fn short(text: &str, max_chars: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max_chars {
        return one;
    }
    let mut out: String = one.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// Formats `(stage, proof)` as a short plain-English status sentence.
///
/// `Stage::Checked` requires a non-empty `proof` naming what passed; if `proof`
/// is missing or blank, it refuses to call the result checked and falls back to
/// `reported done by the agent, nothing checked it`.
pub fn label(stage: Stage, proof: Option<&str>) -> String {
    let clean = proof.map(|p| short(p, 120)).filter(|p| !p.is_empty());
    match stage {
        Stage::Planned => "planned, not run".to_string(),
        Stage::Claimed => "reported done by the agent, nothing checked it".to_string(),
        Stage::Checked => match clean {
            Some(what) => format!("checked: {what}"),
            None => "reported done by the agent, nothing checked it".to_string(),
        },
        Stage::Failed => match clean {
            Some(what) => format!("failed: {what}"),
            None => "failed: stopped before finishing".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planned_says_planned_not_run() {
        assert_eq!(label(Stage::Planned, None), "planned, not run");
        assert_eq!(label(Stage::Planned, Some("ignored")), "planned, not run");
    }

    #[test]
    fn claimed_never_says_checked() {
        let s = label(Stage::Claimed, None);
        assert_eq!(s, "reported done by the agent, nothing checked it");
        assert!(!s.contains("checked:"));
        // Even if someone passes a string on Claimed, it stays a claim.
        assert_eq!(
            label(Stage::Claimed, Some("agent says all tests pass")),
            "reported done by the agent, nothing checked it"
        );
    }

    #[test]
    fn checked_requires_recorded_proof_and_never_upgrades_empty_claim() {
        assert_eq!(
            label(Stage::Checked, Some("cargo test --quiet passed")),
            "checked: cargo test --quiet passed"
        );
        // Empty or missing proof must never produce "checked:".
        assert_eq!(
            label(Stage::Checked, None),
            "reported done by the agent, nothing checked it"
        );
        assert_eq!(
            label(Stage::Checked, Some("   \n\t ")),
            "reported done by the agent, nothing checked it"
        );
    }

    #[test]
    fn failed_names_what_failed() {
        assert_eq!(
            label(Stage::Failed, Some("cargo test failed (2 failures)")),
            "failed: cargo test failed (2 failures)"
        );
        assert_eq!(
            label(Stage::Failed, None),
            "failed: stopped before finishing"
        );
    }
}
