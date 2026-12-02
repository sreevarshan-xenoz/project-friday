//! The Windows twin of the failure watchers (switch: `win-watch`).
//!
//! Every ten minutes the daemon asks the Windows event log for application
//! crashes (Application Error and Windows Error Reporting, events 1000 and
//! 1001) and for services that stopped unexpectedly (Service Control Manager,
//! events 7031 and 7034), and keeps the new ones in `incidents.jsonl`, the
//! file `friday incidents` reads. Only the program or service name is kept,
//! never a path. Reading only; nothing is restarted. No notice is shown: the
//! incident file is the record.
#![cfg_attr(not(windows), allow(dead_code))]

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incident {
    pub ts: i64,
    /// The program file name or the service name.
    pub name: String,
    /// `crash` for an application, `failed` for a service.
    pub kind: &'static str,
}

/// The text between `<tag ...>` and `</tag>` for the first such tag in `s`.
fn first_tag<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let mut at = 0;
    while let Some(i) = s[at..].find(&open) {
        let start = at + i + open.len();
        // `<EventID` must not match `<EventIDx`.
        if matches!(s.as_bytes().get(start), Some(b' ' | b'>' | b'/')) {
            let gt = s[start..].find('>')? + start;
            if s[..gt].ends_with('/') {
                return Some("");
            }
            let end = s[gt + 1..].find(&format!("</{tag}>"))? + gt + 1;
            return Some(&s[gt + 1..end]);
        }
        at = start;
    }
    None
}

/// The value of `attr='...'` (or with double quotes) inside the first `<tag ...>`.
fn tag_attr<'a>(s: &'a str, tag: &str, attr: &str) -> Option<&'a str> {
    let i = s.find(&format!("<{tag} "))?;
    let head = &s[i..i + s[i..].find('>')?];
    let a = head.find(&format!("{attr}="))? + attr.len() + 1;
    let q = *head.as_bytes().get(a)?;
    if q != b'\'' && q != b'"' {
        return None;
    }
    let rest = &head[a + 1..];
    Some(&rest[..rest.find(q as char)?])
}

/// Every `<Data ...>text</Data>` of one event, in order.
fn data_items(ev: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = ev;
    while let Some(i) = rest.find("<Data") {
        let after = &rest[i + 5..];
        let Some(gt) = after.find('>') else { break };
        if after
            .as_bytes()
            .first()
            .is_some_and(|b| *b != b' ' && *b != b'>')
        {
            rest = after;
            continue;
        }
        if after[..gt].ends_with('/') {
            out.push(String::new());
            rest = &after[gt + 1..];
            continue;
        }
        let Some(end) = after[gt + 1..].find("</Data>") else {
            break;
        };
        out.push(unescape(after[gt + 1..gt + 1 + end].trim()));
        rest = &after[gt + 1 + end..];
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// A name with any folder in front of it removed (both slash kinds).
fn base_name(s: &str) -> String {
    s.rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Each `<Event ...> ... </Event>` of wevtutil's output (the text between its
/// tags). A longer tag name such as `<EventData>` or `<EventID>` is not one.
fn events(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<Event") {
        let after = &rest[i + 6..];
        if !matches!(after.as_bytes().first(), Some(b' ' | b'>')) {
            rest = after;
            continue;
        }
        let Some(end) = after.find("</Event>") else {
            break;
        };
        out.push(&after[..end]);
        rest = &after[end + 8..];
    }
    out
}

/// The incidents in `wevtutil ... /f:xml` output that happened after `since`
/// (unix seconds). An event that lacks a field is skipped, never guessed.
pub fn parse_events(xml: &str, since: i64) -> Vec<Incident> {
    let mut out: Vec<Incident> = Vec::new();
    for ev in events(xml) {
        let Some(id) = first_tag(ev, "EventID").and_then(|t| t.trim().parse::<u32>().ok()) else {
            continue;
        };
        let Some(ts) = tag_attr(ev, "TimeCreated", "SystemTime")
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .map(|d| d.timestamp())
        else {
            continue;
        };
        if ts <= since {
            continue;
        }
        let data = data_items(ev);
        let (name, kind) = match id {
            1000 => (data.first().map(|n| base_name(n)), "crash"),
            // The error reporting record of the same crash: the event name
            // (APPCRASH) is the third item and the program the sixth.
            1001 if data.get(2).is_some_and(|e| e == "APPCRASH") => {
                (data.get(5).map(|n| base_name(n)), "crash")
            }
            7031 | 7034 => (data.first().map(|n| n.trim().to_string()), "failed"),
            _ => continue,
        };
        let Some(name) = name.filter(|n| !n.is_empty() && n.len() <= 200) else {
            continue;
        };
        // 1000 and 1001 both report one crash: keep the first.
        if out.iter().any(|i| {
            i.kind == kind && i.name.eq_ignore_ascii_case(&name) && (i.ts - ts).abs() <= 120
        }) {
            continue;
        }
        out.push(Incident { ts, name, kind });
    }
    out.sort_by_key(|i| i.ts);
    out
}

#[cfg(windows)]
const APP_QUERY: &str = "*[System[Provider[@Name='Application Error' or @Name='Windows Error Reporting'] and (EventID=1000 or EventID=1001)]]";
#[cfg(windows)]
const SERVICE_QUERY: &str =
    "*[System[Provider[@Name='Service Control Manager'] and (EventID=7031 or EventID=7034)]]";

/// One wevtutil query as text, or nothing if it fails or takes over 10 s.
#[cfg(windows)]
async fn query(log: &str, q: &str) -> Option<String> {
    let mut cmd = tokio::process::Command::new("wevtutil");
    cmd.args(["qe", log])
        .arg(format!("/q:{q}"))
        .args(["/c:30", "/rd:true", "/f:xml"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .creation_flags(0x0800_0000); // no console window
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output())
        .await
        .ok()?
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(windows)]
async fn check(state_dir: &std::path::Path) {
    let seen_file = state_dir.join("win_watch_seen");
    let now = chrono::Utc::now().timestamp();
    // The first run starts from now minus one interval, not from the whole log.
    let since = std::fs::read_to_string(&seen_file)
        .ok()
        .and_then(|t| t.trim().parse::<i64>().ok())
        .unwrap_or(now - 600);
    let mut found = Vec::new();
    if let Some(x) = query("Application", APP_QUERY).await {
        found.extend(parse_events(&x, since));
    }
    if let Some(x) = query("System", SERVICE_QUERY).await {
        found.extend(parse_events(&x, since));
    }
    found.sort_by_key(|i| i.ts);
    for i in &found {
        let scope = if i.kind == "crash" { "app" } else { "system" };
        crate::unit_watch::append_event(state_dir, &i.name, scope, i.kind, i.ts);
        tracing::info!("[win-watch] {} ({})", i.name, i.kind);
    }
    if let Some(last) = found.last() {
        let _ = std::fs::create_dir_all(state_dir);
        let _ = std::fs::write(&seen_file, last.ts.to_string());
    }
}

/// Starts the ten-minute check (switch: `win-watch`, read each time).
#[cfg(windows)]
pub fn start(state_dir: std::path::PathBuf) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(600));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if crate::features::on("win-watch") {
                check(&state_dir).await;
            }
        }
    });
}

#[cfg(not(windows))]
pub fn start(_state_dir: std::path::PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = "xmlns='http://schemas.microsoft.com/win/2004/08/events/event'";

    fn event(id: u32, time: &str, data: &[&str]) -> String {
        let d: String = data.iter().map(|x| format!("<Data>{x}</Data>")).collect();
        format!(
            "<Event {NS}><System><Provider Name='X'/><EventID Qualifiers='0'>{id}</EventID>\
             <TimeCreated SystemTime='{time}'/></System><EventData>{d}</EventData></Event>"
        )
    }

    // 2026-12-02T10:00:00Z
    const T0: i64 = 1_796_205_600;

    #[test]
    fn an_application_crash_keeps_the_program_name_only() {
        let xml = event(
            1000,
            "2026-12-02T10:00:00.1234567Z",
            &["C:\\Users\\someone\\apps\\foo.exe", "1.0"],
        );
        let got = parse_events(&xml, 0);
        assert_eq!(
            got,
            vec![Incident {
                ts: T0,
                name: "foo.exe".into(),
                kind: "crash"
            }]
        );
        assert!(!format!("{got:?}").contains("Users"));
    }

    #[test]
    fn a_service_stop_and_old_events_and_the_double_report() {
        let xml = format!(
            "<Events>{}{}{}{}</Events>",
            event(7034, "2026-12-02T10:05:00.0Z", &["Example Service", "1"]),
            event(7031, "2026-12-02T09:00:00.0Z", &["Old Service", "1"]),
            event(1000, "2026-12-02T10:01:00.0Z", &["bar.exe"]),
            event(
                1001,
                "2026-12-02T10:01:05.0Z",
                &["1", "2", "APPCRASH", "3", "4", "BAR.EXE"]
            ),
        );
        let got = parse_events(&xml, T0 - 1800);
        let names: Vec<_> = got.iter().map(|i| (i.name.as_str(), i.kind)).collect();
        assert_eq!(
            names,
            vec![("bar.exe", "crash"), ("Example Service", "failed")]
        );
        // Newer than the last seen one only.
        let got = parse_events(&xml, T0 + 120);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "Example Service");
    }

    #[test]
    fn missing_fields_and_junk_are_skipped() {
        let no_time = format!("<Event {NS}><System><EventID>1000</EventID></System></Event>");
        let no_data = event(1000, "2026-12-02T10:00:00Z", &[]);
        let other = event(4624, "2026-12-02T10:00:00Z", &["x"]);
        for x in [no_time, no_data, other, String::new(), "<Event".to_string()] {
            assert!(parse_events(&x, 0).is_empty());
        }
    }
}
