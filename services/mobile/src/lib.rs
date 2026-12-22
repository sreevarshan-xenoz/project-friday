//! FRIDAY Mobile Transport + Live Daemon Integration (M6.1 + M6.2a).
//!
//! The single phone-facing surface of FRIDAY. The Android launcher (M6.2b+) talks
//! only to this service over WebSocket: it performs QR-pair auth, and — via the live
//! integration — **subscribes** to the FRIDAY event bus to stream real planner,
//! capability, recovery and telemetry state, and issues structured commands that
//! are translated into real bus events (never free text, never internal knowledge).
//! All intelligence stays on the Windows PC.

pub mod about;
pub mod action_log;
pub mod activity;
pub mod agent_allow;
pub mod agent_claude;
pub mod agent_desktop;
pub mod agent_hooks;
pub mod agent_opencode;
pub mod agent_policy;
pub mod agent_runs;
pub mod agent_sandbox;
pub mod agent_steer;
pub mod approvals;
pub mod attention;
pub mod auth;
pub mod auto_disable;
pub mod autonomy;
pub mod backup;
pub mod battery_sched;
#[cfg(target_os = "linux")]
pub mod boot_time;
pub mod breaks;
pub mod bridge;
pub mod brief;
pub mod browser_host;
pub mod cal_cloud;
pub mod cal_cloud_run;
pub mod caldav;
pub mod caldav_caps;
pub mod caldav_run;
pub mod calendar;
pub mod character;
pub mod chat_bridge;
pub mod chat_caps;
pub mod chat_guard;
pub mod chat_reads;
pub mod chat_run;
pub mod chat_telegram;
pub mod check;
pub mod commands;
pub mod confidence;
pub mod contacts;
pub mod context_card;
pub mod context_read;
pub mod crash_watch;
pub mod decision_cards;
pub mod decisions;
pub mod desktop_tool;
pub mod desktop_windows;
pub mod diagnose;
pub mod digest;
pub mod disk_full;
#[cfg(target_os = "linux")]
pub mod disk_health;
pub mod dispatch;
pub mod downgrade;
pub mod earned_trust;
pub mod egress_receipt;
pub mod error;
pub mod evidence_labels;
pub mod export;
pub mod failures;
pub mod features;
pub mod file_undo;
pub mod find_launch;
#[cfg(target_os = "linux")]
pub mod first_hour;
pub mod first_send;
pub mod fix_policy;
pub mod forge;
pub mod forge_caps;
pub mod forge_guard;
pub mod forge_run;
pub mod forget;
pub mod goal_runner;
pub mod hard_switches;
#[cfg(test)]
mod hardstop_matrix;
pub mod hear;
pub mod hold;
pub mod identity;
pub mod import;
pub mod interrupt_budget;
pub mod jsonl;
pub mod know;
pub mod label_fast_path;
#[cfg(unix)]
pub mod launch_seen;
pub mod ledger;
pub mod lessons;
pub mod letter;
pub mod listen;
pub mod local_ai;
pub mod local_docs;
pub mod mail_accounts;
pub mod mail_caps;
pub mod mail_draft;
pub mod mail_draft_run;
pub mod mail_guard;
pub mod mail_imap;
pub mod mail_message;
pub mod mail_triage;
pub mod mail_triage_run;
pub mod mcp_caps;
pub mod mcp_guard;
pub mod mcp_run;
pub mod mcp_serve;
pub mod mcp_servers;
pub mod meeting_speakers;
pub mod memory_refusals;
pub mod model_jobs;
pub mod music;
pub mod net_ladder;
pub mod notes;
pub mod notes_caps;
pub mod notes_guard;
pub mod notes_run;
pub mod notify;
pub mod offline_proof;
pub mod page_read;
pub mod page_watch;
pub mod panic_drill;
pub mod pet_life;
#[cfg(target_os = "linux")]
pub mod power_profile;
pub mod presence;
pub mod pressure_watch;
pub mod probe;
pub mod project;
pub mod promises;
pub mod protocol;
pub mod provider_status;
pub mod proxy;
pub mod quiet_hours;
pub mod recall;
pub mod recall_meaning;
pub mod reflex;
pub mod reflex_kit;
pub mod reflex_propose;
pub mod reflex_run;
pub mod reflex_sources;
pub mod reflex_trust;
pub mod rehearsal;
pub mod request_table;
pub mod research;
pub mod research_inbox;
pub mod retention;
pub mod risk_table;
pub mod routine;
pub mod screen_rank;
pub mod secrets;
pub mod self_card;
pub mod sent_log;
pub mod session;
pub mod shell_state;
pub mod show_me;
pub mod show_me_uia;
pub mod slow;
pub mod speech;
pub mod spending;
pub mod stale_plan;
pub mod standing;
pub mod start_menu;
pub mod stop_detail;
pub mod subscriptions;
pub mod system_tool;
pub mod thoughts;
pub mod tidy;
pub mod timeline;
pub mod timings;
pub mod tinyvoca;
pub mod trace;
pub mod transform;
pub mod transport;
pub mod trust;
pub mod undo_feed;
pub mod uninstall;
pub mod unit_watch;
pub mod upgrade;
pub mod usage;
pub mod voice;
pub mod voice_task;
pub mod wait_park;
pub mod wake_spotter;
pub mod watch;
pub mod web_search;
pub mod why;
pub mod win_insert;
pub mod win_watch;
pub mod wishes;
pub mod workspace;
pub mod wrapup;

/// Where FRIDAY keeps its small runtime files (pid files, recordings):
/// `$XDG_RUNTIME_DIR`, which is this user's own; without one, `run` in
/// FRIDAY's state folder (`~/.local/state/friday/run`), never a shared
/// `/tmp` where another user could plant a pid file FRIDAY would then stop.
/// The CLI's `friday_run` picks the same folder. (Windows' temp folder is
/// already per user.)
pub fn runtime_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return std::path::PathBuf::from(d);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let state = std::env::var_os("XDG_STATE_HOME")
            .filter(|d| !d.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/state"))
            })
            .unwrap_or_else(std::env::temp_dir);
        let d = state.join("friday").join("run");
        let _ = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&d);
        d
    }
    #[cfg(not(unix))]
    std::env::temp_dir()
}

/// Where `egress.jsonl` is kept. A test never writes the person's own log:
/// unless it points the state folder somewhere itself, it gets a temporary file.
pub fn egress_path() -> std::path::PathBuf {
    // `cargo test` sets CARGO_MANIFEST_DIR for the integration tests too, which
    // are not `cfg(test)` builds of this crate.
    if (cfg!(test) || std::env::var_os("CARGO_MANIFEST_DIR").is_some())
        && std::env::var_os("FRIDAY_STATE_FILE").is_none()
        && std::env::var_os("FRIDAY_EGRESS_FILE").is_none()
    {
        return std::env::temp_dir()
            .join(format!("friday-test-egress-{}.jsonl", std::process::id()));
    }
    friday_intelligence::default_egress_path()
}

/// The next message from a broadcast receiver, or `None` once it is closed. A receiver
/// that fell behind skips what it missed and carries on: `while let Ok(..) = rx.recv()`
/// would end the loop (and with it the goal runner) the first time the bus overflowed.
pub async fn next_event<T: Clone>(rx: &mut tokio::sync::broadcast::Receiver<T>) -> Option<T> {
    use tokio::sync::broadcast::error::RecvError;
    loop {
        match rx.recv().await {
            Ok(v) => return Some(v),
            Err(RecvError::Lagged(skipped)) => {
                tracing::warn!(skipped, "fell behind the event bus; skipping ahead")
            }
            Err(RecvError::Closed) => return None,
        }
    }
}

pub use auth::{sign_pairing, AuthError, AuthRegistry};
pub use bridge::{translate, BusBridge};
pub use commands::{method, CommandGateway};
pub use error::MobileError;
pub use goal_runner::{GoalRunner, GoalRunnerHandle};
pub use probe::{SystemProbe, SystemSample};
pub use protocol::{
    ClientInfo, ClientMessage, Health, ServerMessage, ServiceStatus, SystemHealth, Telemetry,
};
pub use session::{MobileSession, PhoneCapabilities, SessionRegistry};
pub use transport::{Command, WsServer};
pub use upgrade::{is_executable_replaced, is_self_replaced, ExeSnapshot};
pub use voice::{VoiceConfig, VoiceIntake};

#[cfg(test)]
mod tests {
    use super::next_event;

    #[tokio::test]
    async fn a_receiver_that_fell_behind_skips_ahead_and_keeps_going() {
        let (tx, mut rx) = tokio::sync::broadcast::channel(2);
        for n in 0..5 {
            tx.send(n).unwrap();
        }
        // Three were lost; the two newest are still there.
        assert_eq!(next_event(&mut rx).await, Some(3));
        assert_eq!(next_event(&mut rx).await, Some(4));
        drop(tx);
        assert_eq!(next_event(&mut rx).await, None);
    }
}
