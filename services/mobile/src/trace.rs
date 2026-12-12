//! `friday trace [ask-id|last]`: what one past ask sent, to whom (host only),
//! byte sizes, and how long each stage took. Read-only, from local logs only.
//! Never prints question text, answer text, window titles, file paths, keys,
//! headers, or full URLs.

use std::path::Path;

use chrono::DateTime;
use friday_intelligence::egress::{url_host, EgressEntry};
use serde_json::Value;

pub const PRIVATE_ASK_LINE: &str = "a private ask: nothing about it is kept";

/// Inputs collected for formatting one ask's trace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TraceData {
    pub ask_id: Option<String>,
    pub private: bool,
    pub time_asked: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub endpoint_host: Option<String>,
    pub request_bytes: Option<usize>,
    pub response_bytes: Option<usize>,
    pub local: Option<bool>,
    pub screen_context: Option<bool>,
    pub selection_context: Option<bool>,
    pub context_ms: Option<u64>,
    pub first_byte_ms: Option<u64>,
    pub done_ms: Option<u64>,
    pub speak_ms: Option<u64>,
    /// Provider attempts in order (`(provider, ok)`). Empty means not recorded.
    pub attempts: Vec<(String, bool)>,
    /// Winning provider name when a hedged second candidate answered first.
    pub hedged_second: Option<String>,
}

fn non_empty(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

fn yes_no(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "yes",
        Some(false) => "no",
        None => "not recorded",
    }
}

fn fmt_ms(ms: Option<u64>) -> String {
    ms.map(|m| format!("{m} ms"))
        .unwrap_or_else(|| "not recorded".to_string())
}

fn format_retries(attempts: &[(String, bool)], hedged_second: Option<&str>) -> String {
    if attempts.is_empty() && hedged_second.is_none() {
        return "not recorded".to_string();
    }
    let has_ok = attempts.iter().any(|(_, ok)| *ok);
    if attempts.len() == 1 && has_ok && hedged_second.is_none() {
        return "none".to_string();
    }
    let mut chain: Vec<&str> = Vec::new();
    for (p, _) in attempts {
        let p = p.trim();
        if !p.is_empty() && chain.last().copied() != Some(p) {
            chain.push(p);
        }
    }
    if let Some(h) = non_empty(hedged_second) {
        if chain.last().copied() != Some(h) {
            chain.push(h);
        }
        return if chain.is_empty() {
            format!("hedged -> {h}")
        } else {
            format!("{} (hedged)", chain.join(" -> "))
        };
    }
    if chain.is_empty() {
        return "not recorded".to_string();
    }
    if has_ok {
        if attempts.len() > 1 {
            chain.join(" -> ")
        } else {
            "none".to_string()
        }
    } else {
        format!("{} (failed)", chain.join(", "))
    }
}

/// Pure formatter for one ask's trace. Never emits URLs with paths/queries,
/// keys, headers, question text, answer text, window titles, or file paths.
pub fn format_trace(data: &TraceData) -> String {
    if data.private {
        return PRIVATE_ASK_LINE.to_string();
    }
    let host = data
        .endpoint_host
        .as_deref()
        .and_then(url_host)
        .unwrap_or_else(|| "not recorded".to_string());
    let mut out = vec![
        format!(
            "Ask: {}",
            non_empty(data.ask_id.as_deref()).unwrap_or("not recorded")
        ),
        format!(
            "Time asked: {}",
            non_empty(data.time_asked.as_deref()).unwrap_or("not recorded")
        ),
        format!(
            "Where: {}",
            match data.local {
                Some(true) => "local",
                Some(false) => "online",
                None => "not recorded",
            }
        ),
        format!(
            "Provider: {}",
            non_empty(data.provider.as_deref()).unwrap_or("not recorded")
        ),
        format!(
            "Model: {}",
            non_empty(data.model.as_deref()).unwrap_or("not recorded")
        ),
        format!("Endpoint host: {host}"),
        format!(
            "Request size: {}",
            data.request_bytes
                .map(|b| format!("{b} bytes"))
                .unwrap_or_else(|| "not recorded".to_string())
        ),
        format!(
            "Response size: {}",
            data.response_bytes
                .map(|b| format!("{b} bytes"))
                .unwrap_or_else(|| "not recorded".to_string())
        ),
        format!("Screen context: {}", yes_no(data.screen_context)),
        format!("Selection context: {}", yes_no(data.selection_context)),
        format!(
            "Retries/fallbacks: {}",
            format_retries(&data.attempts, data.hedged_second.as_deref())
        ),
        "Stage timings:".to_string(),
        format!("  context: {}", fmt_ms(data.context_ms)),
        format!("  model first byte: {}", fmt_ms(data.first_byte_ms)),
        format!("  model done: {}", fmt_ms(data.done_ms)),
    ];
    if let Some(speak) = data.speak_ms {
        out.push(format!("  speak: {speak} ms"));
    }
    out.join("\n")
}

fn rfc3339_ms(ts: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|d| d.timestamp_millis())
}

fn secs_to_rfc3339(secs: i64) -> Option<String> {
    DateTime::from_timestamp(secs, 0).map(|d| d.to_rfc3339())
}

fn millis_to_rfc3339(ms: u64) -> Option<String> {
    i64::try_from(ms)
        .ok()
        .and_then(DateTime::from_timestamp_millis)
        .map(|d| d.to_rfc3339())
}

/// Resolve and format `target` (`None` or `Some("last")` for the latest ask,
/// or a specific ask id) from raw file contents.
pub fn from_contents(
    egress: &str,
    timings: &str,
    state_json: &str,
    target: Option<&str>,
    env_private: bool,
) -> Result<String, String> {
    let egress_entries: Vec<EgressEntry> = egress
        .lines()
        .filter_map(|l| serde_json::from_str::<EgressEntry>(l).ok())
        .filter(|e| e.is_model_call())
        .collect();
    let timing_entries: Vec<Value> = timings
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    let state_val: Option<Value> = serde_json::from_str(state_json).ok();
    let state_private = state_val
        .as_ref()
        .and_then(|v| v["private"].as_bool())
        .unwrap_or(false);
    let state_last_id = state_val
        .as_ref()
        .and_then(|v| v["last_goal"]["id"].as_str())
        .map(str::to_string);
    let state_last_ms = state_val.as_ref().and_then(|v| {
        v["last_goal"]["completed_ms"]
            .as_u64()
            .or_else(|| v["last_goal"]["started_ms"].as_u64())
    });

    let is_last = target.is_none() || target == Some("last");
    let ask_id = if is_last {
        if env_private || state_private {
            return Ok(PRIVATE_ASK_LINE.to_string());
        }
        let mut best: Option<(i64, String)> = None;
        let mut consider = |ts_ms: i64, id: String| {
            if best.as_ref().is_none_or(|(b, _)| ts_ms >= *b) {
                best = Some((ts_ms, id));
            }
        };
        if let Some(id) = &state_last_id {
            consider(state_last_ms.map(|m| m as i64).unwrap_or(0), id.clone());
        }
        for t in &timing_entries {
            if let Some(id) = t["goal_id"].as_str().filter(|s| !s.is_empty()) {
                let ts_ms = t["ts"].as_i64().map(|s| s * 1000).unwrap_or(0);
                consider(ts_ms, id.to_string());
            }
        }
        for e in &egress_entries {
            if let Some(id) = e.goal_id.as_deref().filter(|s| !s.is_empty()) {
                let ts_ms = rfc3339_ms(&e.ts).unwrap_or(0);
                consider(ts_ms, id.to_string());
            }
        }
        // If a newer private egress entry has no goal_id, the last ask was private.
        if let Some(last_priv_ts) = egress_entries
            .iter()
            .rev()
            .find(|e| e.private == Some(true) && e.goal_id.is_none())
            .and_then(|e| rfc3339_ms(&e.ts))
        {
            if best.as_ref().is_none_or(|(b, _)| last_priv_ts >= *b) {
                return Ok(PRIVATE_ASK_LINE.to_string());
            }
        }
        match best {
            Some((_, id)) => id,
            None => return Ok("No asks recorded yet.".to_string()),
        }
    } else {
        let id = target.unwrap();
        if (env_private || state_private) && state_last_id.as_deref() == Some(id) {
            return Ok(PRIVATE_ASK_LINE.to_string());
        }
        let found = egress_entries
            .iter()
            .any(|e| e.goal_id.as_deref() == Some(id))
            || timing_entries
                .iter()
                .any(|t| t["goal_id"].as_str() == Some(id))
            || state_last_id.as_deref() == Some(id);
        if !found {
            return Err(format!("No trace found for ask '{id}'."));
        }
        id.to_string()
    };

    let matching_egress: Vec<&EgressEntry> = egress_entries
        .iter()
        .filter(|e| e.goal_id.as_deref() == Some(ask_id.as_str()))
        .collect();
    if matching_egress.iter().any(|e| e.private == Some(true)) {
        return Ok(PRIVATE_ASK_LINE.to_string());
    }
    let matching_timings: Vec<&Value> = timing_entries
        .iter()
        .filter(|t| t["goal_id"].as_str() == Some(ask_id.as_str()))
        .collect();
    let state_goal = state_val
        .as_ref()
        .filter(|_| state_last_id.as_deref() == Some(ask_id.as_str()))
        .map(|v| &v["last_goal"]);

    let answering = matching_egress
        .iter()
        .rev()
        .copied()
        .find(|e| e.outcome == "ok");
    let last_egress = answering.or_else(|| matching_egress.last().copied());

    let time_asked = matching_egress
        .first()
        .map(|e| e.ts.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            matching_timings
                .first()
                .and_then(|t| t["ts"].as_i64())
                .and_then(secs_to_rfc3339)
        })
        .or_else(|| {
            state_goal
                .and_then(|g| {
                    g["started_ms"]
                        .as_u64()
                        .or_else(|| g["completed_ms"].as_u64())
                })
                .and_then(millis_to_rfc3339)
        });

    let provider = answering.map(|e| e.provider.clone()).or_else(|| {
        state_goal
            .and_then(|g| g["served_by"]["provider"].as_str())
            .map(str::to_string)
    });
    let model = answering.map(|e| e.model.clone()).or_else(|| {
        state_goal
            .and_then(|g| g["served_by"]["model"].as_str())
            .map(str::to_string)
    });

    let stage_ms = |names: &[&str]| -> Option<u64> {
        matching_timings
            .iter()
            .rev()
            .find(|t| t["stage"].as_str().is_some_and(|s| names.contains(&s)))
            .and_then(|t| t["ms"].as_u64())
    };

    let screen_context = matching_timings
        .iter()
        .rev()
        .find_map(|t| t["screen"].as_bool())
        .or_else(|| {
            matching_egress
                .iter()
                .any(|e| e.image_bytes > 0 || e.kinds.iter().any(|k| k == "image"))
                .then_some(true)
        });
    let selection_context = matching_timings
        .iter()
        .rev()
        .find_map(|t| t["selection"].as_bool());

    let hedged_second = matching_timings
        .iter()
        .rev()
        .find_map(|t| {
            t["stage"]
                .as_str()
                .and_then(|s| s.strip_prefix("hedge:second:"))
        })
        .map(str::to_string);

    let data = TraceData {
        ask_id: Some(ask_id),
        private: false,
        time_asked,
        provider,
        model,
        endpoint_host: last_egress.and_then(|e| e.host.clone()),
        request_bytes: last_egress.and_then(|e| e.request_bytes),
        response_bytes: answering.and_then(|e| e.response_bytes),
        local: last_egress.map(|e| e.local == Some(true)),
        screen_context,
        selection_context,
        context_ms: stage_ms(&["context", "capture"]),
        first_byte_ms: stage_ms(&["first_word"]).or_else(|| answering.and_then(|e| e.first_ms)),
        done_ms: stage_ms(&["answer"])
            .or_else(|| answering.and_then(|e| e.ms))
            .or_else(|| state_goal.and_then(|g| g["served_by"]["ms"].as_u64())),
        speak_ms: stage_ms(&["speak"]),
        attempts: matching_egress
            .iter()
            .map(|e| (e.provider.clone(), e.outcome == "ok"))
            .collect(),
        hedged_second,
    };
    Ok(format_trace(&data))
}

/// Read `egress.jsonl`, `timings.jsonl`, and `state.json` from disk and format
/// the trace for `target` (`None` / `Some("last")` or a specific ask id).
pub fn from_state_dir(
    state_dir: &Path,
    state_file: &Path,
    target: Option<&str>,
    env_private: bool,
) -> Result<String, String> {
    let egress_path = std::env::var("FRIDAY_EGRESS_FILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| state_dir.join("egress.jsonl"));
    let egress = std::fs::read_to_string(egress_path).unwrap_or_default();
    let timings = std::fs::read_to_string(state_dir.join("timings.jsonl")).unwrap_or_default();
    let state_json = std::fs::read_to_string(state_file).unwrap_or_default();
    from_contents(&egress, &timings, &state_json, target, env_private)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_fields_present_formats_every_line() {
        let data = TraceData {
            ask_id: Some("goal-42".into()),
            private: false,
            time_asked: Some("2026-12-05T01:00:00Z".into()),
            provider: Some("opencode".into()),
            model: Some("kimi-k2-free".into()),
            endpoint_host: Some("opencode.ai".into()),
            request_bytes: Some(1420),
            response_bytes: Some(512),
            local: Some(false),
            screen_context: Some(false),
            selection_context: Some(true),
            context_ms: Some(18),
            first_byte_ms: Some(410),
            done_ms: Some(1620),
            speak_ms: Some(850),
            attempts: vec![("opencode".into(), false), ("kilo".into(), true)],
            hedged_second: None,
        };
        let out = format_trace(&data);
        for want in [
            "Ask: goal-42",
            "Time asked: 2026-12-05T01:00:00Z",
            "Where: online",
            "Provider: opencode",
            "Model: kimi-k2-free",
            "Endpoint host: opencode.ai",
            "Request size: 1420 bytes",
            "Response size: 512 bytes",
            "Screen context: no",
            "Selection context: yes",
            "Retries/fallbacks: opencode -> kilo",
            "context: 18 ms",
            "model first byte: 410 ms",
            "model done: 1620 ms",
            "speak: 850 ms",
        ] {
            assert!(out.contains(want), "missing '{want}' in:\n{out}");
        }
    }

    #[test]
    fn missing_fields_say_not_recorded_rather_than_inventing() {
        let data = TraceData {
            ask_id: Some("goal-old".into()),
            ..Default::default()
        };
        let out = format_trace(&data);
        for want in [
            "Ask: goal-old",
            "Time asked: not recorded",
            "Where: not recorded",
            "Provider: not recorded",
            "Model: not recorded",
            "Endpoint host: not recorded",
            "Request size: not recorded",
            "Response size: not recorded",
            "Screen context: not recorded",
            "Selection context: not recorded",
            "Retries/fallbacks: not recorded",
            "context: not recorded",
            "model first byte: not recorded",
            "model done: not recorded",
        ] {
            assert!(out.contains(want), "missing '{want}' in:\n{out}");
        }
        assert!(!out.contains("speak:"), "unexpected speak line:\n{out}");
    }

    #[test]
    fn planted_fake_key_and_url_query_string_never_appear_in_output() {
        let fake_key = format!("sk-test-{}", "x9y8z7w6".repeat(2));
        let full_url = format!(
            "https://user:{fake_key}@api.example.invalid:8443/v1/chat/completions?api_key={fake_key}&token=abc"
        );
        let data = TraceData {
            ask_id: Some("goal-url".into()),
            endpoint_host: Some(full_url),
            ..Default::default()
        };
        let out = format_trace(&data);
        assert!(out.contains("Endpoint host: api.example.invalid"), "{out}");
        assert!(!out.contains(&fake_key), "key leaked: {out}");
        assert!(!out.contains("api_key="), "query leaked: {out}");
        assert!(!out.contains("/v1/chat"), "path leaked: {out}");
        assert!(!out.contains("https://"), "scheme leaked: {out}");
    }

    #[test]
    fn private_ask_prints_only_the_one_line() {
        let data = TraceData {
            ask_id: Some("goal-priv".into()),
            private: true,
            provider: Some("ollama".into()),
            model: Some("gemma4".into()),
            request_bytes: Some(99),
            ..Default::default()
        };
        assert_eq!(
            format_trace(&data),
            "a private ask: nothing about it is kept"
        );

        let out = from_contents(
            "",
            "",
            r#"{"private":true,"last_goal":{"id":"goal-1"}}"#,
            None,
            false,
        )
        .unwrap();
        assert_eq!(out, "a private ask: nothing about it is kept");
    }

    #[test]
    fn from_contents_reads_last_and_specific_ask_without_leaking_text() {
        let egress = [
            r#"{"ts":"2026-12-05T00:10:00Z","goal_id":"g1","provider":"opencode","model":"m1","kinds":["text"],"text_chars":40,"image_bytes":0,"outcome":"error","error":"timeout","host":"opencode.ai","request_bytes":44}"#,
            r#"{"ts":"2026-12-05T00:10:02Z","goal_id":"g1","provider":"kilo","model":"m2","kinds":["text"],"text_chars":40,"image_bytes":0,"outcome":"ok","ms":1200,"first_ms":300,"host":"api.kilo.invalid","request_bytes":44,"response_bytes":256}"#,
            r#"{"ts":"2026-12-05T00:20:00Z","goal_id":"g2","provider":"llamacpp","model":"gemma","kinds":["text","image"],"text_chars":20,"image_bytes":2048,"outcome":"ok","local":true,"ms":900,"first_ms":200,"host":"localhost","request_bytes":2070,"response_bytes":128}"#,
        ]
        .join("\n");
        let timings = [
            r#"{"ts":1796429400,"goal_id":"g1","stage":"ask","ms":0,"screen":false,"selection":true}"#,
            r#"{"ts":1796429400,"goal_id":"g1","stage":"context","ms":15}"#,
            r#"{"ts":1796429401,"goal_id":"g1","stage":"first_word","ms":310}"#,
            r#"{"ts":1796429402,"goal_id":"g1","stage":"answer","ms":1210}"#,
            r#"{"ts":1796430000,"goal_id":"g2","stage":"capture","ms":45}"#,
        ]
        .join("\n");
        let state = r#"{"private":false,"last_goal":{"id":"g2","goal":"SECRET QUESTION TEXT","result":"SECRET ANSWER TEXT","completed_ms":1796430001000}}"#;

        let last = from_contents(&egress, &timings, state, None, false).unwrap();
        assert!(last.contains("Ask: g2"), "{last}");
        assert!(last.contains("Where: local"), "{last}");
        assert!(last.contains("Screen context: yes"), "{last}");
        assert!(last.contains("Selection context: not recorded"), "{last}");
        assert!(last.contains("context: 45 ms"), "{last}");
        assert!(last.contains("Retries/fallbacks: none"), "{last}");
        assert!(!last.contains("SECRET QUESTION TEXT"), "{last}");
        assert!(!last.contains("SECRET ANSWER TEXT"), "{last}");

        let g1 = from_contents(&egress, &timings, state, Some("g1"), false).unwrap();
        assert!(g1.contains("Ask: g1"), "{g1}");
        assert!(g1.contains("Provider: kilo"), "{g1}");
        assert!(g1.contains("Endpoint host: api.kilo.invalid"), "{g1}");
        assert!(g1.contains("Retries/fallbacks: opencode -> kilo"), "{g1}");
        assert!(g1.contains("Selection context: yes"), "{g1}");
        assert!(g1.contains("Screen context: no"), "{g1}");
    }
}
