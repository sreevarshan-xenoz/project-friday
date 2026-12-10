//! "What did I miss?", the morning brief: what happened while the person
//! was away, from FRIDAY's own state only (nothing goes to a model). Coding
//! agents that finished, failed or wait for them; standing tasks that ran,
//! with the first line of their answer; reminders still to come today.
//! `friday-ctl brief` prints it (`--say` speaks it); asking "what did I
//! miss" answers with it on both platforms. Each brief starts where the last
//! one ended (`brief-seen`), at most a day back.

use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};

use crate::agent_runs::{Run, Status};
use crate::standing::{Store, Trigger};

/// The furthest back a brief looks.
const MAX_BACK: i64 = 24 * 3600;
/// Longest piece of an answer or a summary in one line.
const PIECE: usize = 140;

fn seen_file(state_dir: &Path) -> PathBuf {
    state_dir.join("brief-seen")
}

/// Where this brief starts: the last one, at most a day back.
pub fn since(state_dir: &Path, now: i64) -> i64 {
    std::fs::read_to_string(seen_file(state_dir))
        .ok()
        .and_then(|t| t.trim().parse::<i64>().ok())
        .filter(|&t| t <= now)
        .map_or(now - MAX_BACK, |t| t.max(now - MAX_BACK))
}

/// The next brief starts from `now`.
pub fn mark_seen(state_dir: &Path, now: i64) -> std::io::Result<()> {
    std::fs::write(seen_file(state_dir), now.to_string())
}

pub(crate) fn piece(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= PIECE {
        return one;
    }
    let mut out: String = one.chars().take(PIECE).collect();
    out.push('…');
    out
}

/// "08:30", or "yesterday at 15:00" for a time before today.
pub(crate) fn clock(ts: i64, now: i64) -> String {
    let (Some(t), Some(n)) = (
        Local.timestamp_opt(ts, 0).earliest(),
        Local.timestamp_opt(now, 0).earliest(),
    ) else {
        return String::new();
    };
    let hm = t.format("%H:%M").to_string();
    if t.date_naive() == n.date_naive() {
        hm
    } else if n.date_naive().pred_opt() == Some(t.date_naive()) {
        format!("yesterday at {hm}")
    } else {
        format!("{} at {hm}", t.format("%-d %b"))
    }
}

/// The first line of the answer `answers.md` kept for `goal` at or after
/// `after` (a standing task's run), if any.
fn answer_for(answers: &str, goal: &str, after: i64) -> Option<String> {
    let mut found = None;
    for block in answers.split("<!-- friday answer -->").skip(1) {
        let mut lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
        if lines.next().and_then(|l| l.strip_prefix("# ")) != Some(goal) {
            continue;
        }
        let Some(when) = lines
            .next()
            .and_then(|l| l.strip_prefix('_')?.strip_suffix('_'))
            .and_then(|d| chrono::NaiveDateTime::parse_from_str(d, "%Y-%m-%d %H:%M").ok())
            .and_then(|d| Local.from_local_datetime(&d).earliest())
        else {
            continue;
        };
        // answers.md keeps minutes: a run at 08:00:40 is kept as 08:00, and
        // one kept at 07:59 is an earlier run.
        if when.timestamp() + 60 <= after {
            continue;
        }
        if let Some(first) = lines.find(|l| {
            !l.starts_with('_') && !l.starts_with('>') && !l.starts_with('<') && *l != "---"
        }) {
            // The newest one: answers.md is oldest first.
            found = Some(piece(first));
        }
    }
    found
}

/// One finished or failed agent run line, shared by the morning brief and
/// the evening wrap-up (`friday daily`).
pub(crate) fn format_agent_run_line(r: &Run, with_capsule: bool, evidence: bool) -> Option<String> {
    let who = r.agent.name();
    match r.status {
        Status::Done => {
            let capsule = if with_capsule && crate::features::on("resume-capsule") {
                format!(" Where it got to: friday agents capsule {}", r.id)
            } else {
                String::new()
            };
            if evidence {
                let lbl = crate::agent_runs::run_status_label_with(r, true);
                let summary = if r.summary.trim().is_empty() {
                    String::new()
                } else {
                    format!(" — {}", piece(&r.summary))
                };
                Some(format!(
                    "{who} on \"{}\": {lbl}{summary}{capsule}",
                    piece(&r.request)
                ))
            } else {
                Some(
                    format!(
                        "{who} finished \"{}\"{}",
                        piece(&r.request),
                        if r.summary.trim().is_empty() {
                            ".".to_string()
                        } else {
                            format!(": {}", piece(&r.summary))
                        }
                    ) + &capsule,
                )
            }
        }
        Status::Failed => {
            if evidence {
                let lbl = crate::agent_runs::run_status_label_with(r, true);
                Some(format!("{who} on \"{}\": {lbl}", piece(&r.request)))
            } else {
                Some(format!("{who} couldn't finish \"{}\".", piece(&r.request)))
            }
        }
        _ => None,
    }
}

/// The brief since `since`, one line each, plainly worded to be read or said.
/// With the morning digest on, its text comes first (so it is not lost when the
/// card is dismissed).
pub fn text(state_dir: &Path, standing: &Path, since: i64, now: i64) -> String {
    let brief = text_with(
        state_dir,
        standing,
        since,
        now,
        crate::evidence_labels::enabled(),
    );
    match crate::digest::report_text(state_dir, now) {
        Some(d) => format!("{d}\n\n{brief}"),
        None => brief,
    }
}

pub(crate) fn text_with(
    state_dir: &Path,
    standing: &Path,
    since: i64,
    now: i64,
    evidence: bool,
) -> String {
    text_with_quiet(
        state_dir,
        standing,
        since,
        now,
        evidence,
        crate::features::on("quiet-delivery"),
    )
}

pub(crate) fn text_with_quiet(
    state_dir: &Path,
    standing: &Path,
    since: i64,
    now: i64,
    evidence: bool,
    quiet_delivery: bool,
) -> String {
    let mut lines = Vec::new();

    if let Some(line) = crate::identity::note(state_dir, &crate::speech::voice_dir()) {
        lines.push(line);
    }

    lines.extend(crate::auto_disable::brief_lines(state_dir));

    let mut runs: Vec<Run> = crate::agent_runs::list(&state_dir.join("agents"));
    runs.sort_by_key(|r| r.ended.unwrap_or(r.started));
    for r in &runs {
        let who = r.agent.name();
        match r.status {
            Status::WaitingForYou => lines.push(format!(
                "{who} is waiting for you on \"{}\"{}.",
                piece(&r.request),
                r.pending
                    .as_ref()
                    .map(|p| format!(": {}", piece(&p.why)))
                    .unwrap_or_default()
            )),
            Status::Done | Status::Failed if r.ended.is_some_and(|e| e >= since) => {
                if let Some(line) = format_agent_run_line(r, true, evidence) {
                    lines.push(line);
                }
            }
            _ => {}
        }
    }

    if let Some(line) =
        crate::agent_runs::held_doubts_brief_line_with(state_dir, since, now, quiet_delivery)
    {
        lines.push(line);
    }

    if crate::features::on("ledger") {
        if let Some(line) = crate::ledger::brief_line(state_dir, since) {
            lines.push(line);
        }
    }

    if crate::features::on("research-inbox") {
        if let Some(line) = crate::research_inbox::brief_line(state_dir, since, now) {
            lines.push(line);
        }
    }

    #[cfg(target_os = "linux")]
    if let Some(line) = crate::boot_time::brief_line(state_dir) {
        lines.push(line);
    }

    if crate::features::on("letter-reader") {
        if let Some(line) = crate::letter::brief_line(state_dir, chrono::Local::now().date_naive())
        {
            lines.push(line);
        }
    }

    #[cfg(target_os = "linux")]
    if let Some(line) = crate::first_hour::brief_line(state_dir) {
        lines.push(line);
    }

    if let Some(line) = crate::notify::brief_line(state_dir) {
        lines.push(line);
    }

    if let Some(line) = crate::disk_full::brief_line(state_dir) {
        lines.push(line);
    }

    #[cfg(target_os = "linux")]
    if let Some(line) = crate::disk_health::brief_line(state_dir, now) {
        lines.push(line);
    }

    if let Some(line) = crate::promises::brief_line(state_dir, now) {
        lines.push(line);
    }

    if let Some(line) = crate::wishes::brief_line(state_dir, now) {
        lines.push(line);
    }

    if let Some(line) = crate::know::brief_line(state_dir, now) {
        lines.push(line);
    }

    if let Some(line) = Local
        .timestamp_opt(now, 0)
        .single()
        .and_then(|d| crate::calendar::brief_line(d.naive_local()))
    {
        lines.push(line);
    }

    if let Some(line) = crate::quiet_hours::suggestion(state_dir) {
        lines.push(line);
    }

    let store = Store::load(standing);
    let answers = std::fs::read_to_string(state_dir.join("answers.md")).unwrap_or_default();
    let mut ran: Vec<_> = store
        .tasks
        .iter()
        .filter(|t| t.last_run.is_some_and(|r| r >= since && r <= now))
        .collect();
    ran.sort_by_key(|t| t.last_run);
    for t in ran {
        let at = t.last_run.unwrap_or_default();
        lines.push(match answer_for(&answers, &t.goal, at) {
            Some(a) => format!("\"{}\" ran at {}: {a}", piece(&t.goal), clock(at, now)),
            None => format!("\"{}\" ran at {}.", piece(&t.goal), clock(at, now)),
        });
    }

    let end_of_day = Local
        .timestamp_opt(now, 0)
        .single()
        .and_then(|d| d.date_naive().and_hms_opt(23, 59, 59))
        .and_then(|d| Local.from_local_datetime(&d).earliest())
        // A clock change at midnight: today ends within a day anyway.
        .map_or(now + 24 * 3600, |d| d.timestamp());
    let mut later: Vec<(i64, &str)> = store
        .tasks
        .iter()
        .filter(|t| !t.paused)
        .filter_map(|t| match t.trigger {
            Trigger::Once { at } if at > now && at <= end_of_day => Some((at, t.goal.as_str())),
            _ => None,
        })
        .collect();
    later.sort();
    for (at, goal) in later {
        lines.push(format!("Reminder at {}: {}", clock(at, now), piece(goal)));
    }

    if lines.is_empty() {
        return format!("Nothing new since {}.", clock(since, now));
    }
    lines.join("\n")
}

/// When an `answers.md` block was kept (its `_YYYY-MM-DD HH:MM_` line).
fn kept_at(block: &str) -> Option<i64> {
    block.lines().map(str::trim).find_map(|l| {
        let inner = l.strip_prefix('_')?.strip_suffix('_')?;
        let d = chrono::NaiveDateTime::parse_from_str(inner, "%Y-%m-%d %H:%M").ok()?;
        Some(Local.from_local_datetime(&d).earliest()?.timestamp())
    })
}

/// The week in numbers, from FRIDAY's own files (nothing goes to a model):
/// questions answered, agent runs, standing tasks, thoughts kept, AI calls.
/// `friday week`; a line with nothing in it is left out.
pub fn week(state_dir: &Path, standing: &Path, egress: &str, now: i64) -> String {
    let since = now - 7 * 86_400;
    let mut lines = Vec::new();

    let answers = std::fs::read_to_string(state_dir.join("answers.md")).unwrap_or_default();
    let asked = answers
        .split("<!-- friday answer -->")
        .skip(1)
        .filter_map(kept_at)
        .filter(|&t| t >= since && t <= now)
        .count();
    if asked > 0 {
        lines.push(format!("{asked} questions answered."));
    }

    let runs = crate::agent_runs::list(&state_dir.join("agents"));
    let ended = |s: Status| {
        runs.iter()
            .filter(|r| r.status == s && r.ended.is_some_and(|e| e >= since && e <= now))
            .collect::<Vec<_>>()
    };
    let (mut done, failed) = (ended(Status::Done), ended(Status::Failed));
    done.sort_by_key(|r| r.ended);
    let waiting = runs
        .iter()
        .filter(|r| r.status == Status::WaitingForYou)
        .count();
    if !done.is_empty() || !failed.is_empty() || waiting > 0 {
        let mut parts = Vec::new();
        if !done.is_empty() {
            let names: Vec<String> = done
                .iter()
                .rev()
                .take(3)
                .map(|r| format!("\"{}\"", piece(&r.request)))
                .collect();
            parts.push(format!("{} finished ({})", done.len(), names.join(", ")));
        }
        if !failed.is_empty() {
            parts.push(format!("{} couldn't finish", failed.len()));
        }
        if waiting > 0 {
            parts.push(format!("{waiting} waiting for you"));
        }
        lines.push(format!("Coding agents: {}.", parts.join(", ")));
    }

    let ran = Store::load(standing)
        .tasks
        .iter()
        .filter(|t| t.last_run.is_some_and(|r| r >= since && r <= now))
        .count();
    if ran > 0 {
        lines.push(format!("{ran} standing tasks ran."));
    }

    let kept = crate::thoughts::load(state_dir)
        .iter()
        .filter(|t| t.ts >= since && t.ts <= now)
        .count();
    if kept > 0 {
        lines.push(format!("{kept} thoughts kept."));
    }

    let (mut calls, mut calls_failed) = (0, 0);
    for line in egress.lines() {
        let Ok(e) = serde_json::from_str::<friday_intelligence::EgressEntry>(line) else {
            continue;
        };
        let Ok(ts) = chrono::DateTime::parse_from_rfc3339(&e.ts) else {
            continue;
        };
        if ts.timestamp() >= since && ts.timestamp() <= now {
            calls += 1;
            calls_failed += usize::from(e.outcome != "ok");
        }
    }
    if calls > 0 {
        lines.push(format!(
            "{calls} AI calls, {calls_failed} failed (friday usage for each provider)."
        ));
    }

    if lines.is_empty() {
        return "A quiet week: nothing to look back on yet.".to_string();
    }
    format!(
        "The week since {}:\n{}",
        clock(since, now),
        lines.join("\n")
    )
}

/// The evening wrap-up (`friday daily`): ledger entries, finished/failed
/// (or waiting) agent runs, answers, and open promises from the last 24 hours.
/// Returns `None` on empty days unless `force` is true.
/// With the morning digest on, its text is the first section (and an otherwise
/// empty day is not skipped while the digest has something to say).
pub fn daily(state_dir: &Path, now: i64, force: bool) -> Option<String> {
    let report = daily_with(state_dir, now, force, crate::evidence_labels::enabled());
    with_digest(report, crate::digest::report_text(state_dir, now))
}

const DAILY_TITLE: &str = "Your day with FRIDAY";
const NOTHING_TODAY: &str = "Nothing to report today.";

/// The daily report with the digest as its first section.
pub(crate) fn with_digest(report: Option<String>, digest: Option<String>) -> Option<String> {
    let Some(digest) = digest else {
        return report;
    };
    let rest = report
        .as_deref()
        .and_then(|r| r.strip_prefix(DAILY_TITLE))
        .map(|r| r.trim_start().to_string())
        .filter(|r| r != NOTHING_TODAY && !r.is_empty());
    Some(match rest {
        Some(r) => format!("{DAILY_TITLE}\n\n{digest}\n\n{r}"),
        None => format!("{DAILY_TITLE}\n\n{digest}"),
    })
}

pub(crate) fn daily_with(
    state_dir: &Path,
    now: i64,
    force: bool,
    evidence: bool,
) -> Option<String> {
    daily_with_quiet(
        state_dir,
        now,
        force,
        evidence,
        crate::features::on("quiet-delivery"),
    )
}

pub(crate) fn daily_with_quiet(
    state_dir: &Path,
    now: i64,
    force: bool,
    evidence: bool,
    quiet_delivery: bool,
) -> Option<String> {
    let since = now - 86_400;
    let mut sections = Vec::new();

    if crate::features::on("ledger") && !crate::ledger::unasked(state_dir, since).is_empty() {
        let report = crate::ledger::report_in(state_dir, 1, now);
        sections.push(crate::ledger::attach_undo_hints(state_dir, 1, now, &report));
    }

    let mut runs: Vec<Run> = crate::agent_runs::list(&state_dir.join("agents"));
    runs.sort_by_key(|r| r.ended.unwrap_or(r.started));
    let mut finished_or_failed = Vec::new();
    let mut waiting = Vec::new();
    for r in &runs {
        let who = r.agent.name();
        match r.status {
            Status::Done | Status::Failed if r.ended.is_some_and(|e| e >= since && e <= now) => {
                if let Some(mut line) = format_agent_run_line(r, false, evidence) {
                    if crate::agent_runs::can_discard(&runs, r) {
                        line.push_str(&format!(" (undo: friday agents discard {})", r.id));
                    }
                    finished_or_failed.push(line);
                }
            }
            Status::WaitingForYou => {
                waiting.push(format!(
                    "{who} is waiting for you on \"{}\".",
                    piece(&r.request)
                ));
            }
            _ => {}
        }
    }
    if !finished_or_failed.is_empty() {
        sections.push(finished_or_failed.join("\n"));
    }

    if let Some(line) =
        crate::agent_runs::held_doubts_brief_line_with(state_dir, since, now, quiet_delivery)
    {
        sections.push(line);
    }

    let answers = std::fs::read_to_string(state_dir.join("answers.md")).unwrap_or_default();
    let asked = answers
        .split("<!-- friday answer -->")
        .skip(1)
        .filter_map(kept_at)
        .filter(|&t| t >= since && t <= now)
        .count();
    if asked > 0 {
        sections.push(format!(
            "{asked} {} answered today.",
            if asked == 1 { "question" } else { "questions" }
        ));
    }

    let open_promises = crate::promises::open(state_dir, now);
    if !open_promises.is_empty() {
        sections.push(
            open_promises
                .into_iter()
                .map(|w| format!("Open promise: {w}."))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }

    if sections.is_empty() {
        if !force {
            return None;
        }
        return Some(format!("{DAILY_TITLE}\n\n{NOTHING_TODAY}"));
    }
    if !waiting.is_empty() {
        sections.push(waiting.join("\n"));
    }
    if let Some(q) = crate::wrapup::one_question(state_dir, now) {
        sections.push(q);
    }
    Some(format!("{DAILY_TITLE}\n\n{}", sections.join("\n\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("friday-brief-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("agents")).unwrap();
        // The first-hour card is shown once; these tests are about the rest.
        std::fs::write(d.join("first-hour-done"), "").unwrap();
        d
    }

    #[test]
    fn a_brief_says_what_finished_ran_and_is_still_to_come() {
        let d = dir("all");
        let now = Local
            .with_ymd_and_hms(2026, 11, 23, 9, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        let run = |id: &str, status: &str, ended: i64, extra: &str| {
            format!(
                r#"{{"id":"{id}","agent":"opencode","folder":"/w","request":"fix the tests","task":"t","status":"{status}","started":{},"ended":{ended},"summary":"All 12 tests pass now."{extra}}}"#,
                ended - 60
            )
        };
        std::fs::write(d.join("agents/a.json"), run("a", "done", now - 3600, "")).unwrap();
        std::fs::write(
            d.join("agents/b.json"),
            run("b", "done", now - 3 * 86400, ""),
        )
        .unwrap();
        std::fs::write(
            d.join("agents/c.json"),
            run(
                "c",
                "waiting_for_you",
                now - 60,
                r#","pending":{"step":"rm -rf build","why":"it deletes the build folder"}"#,
            ),
        )
        .unwrap();
        let ran_at = now - 1800;
        let standing = d.join("standing.json");
        std::fs::write(
            &standing,
            format!(
                r#"{{"tasks":[
                {{"id":"t1","goal":"summarise the news","trigger":{{"kind":"daily","hour":8,"minute":30}},"created":0,"last_run":{ran_at},"runs":3}},
                {{"id":"t2","goal":"call the bank","trigger":{{"kind":"once","at":{}}},"created":0}},
                {{"id":"t3","goal":"tomorrow's thing","trigger":{{"kind":"once","at":{}}},"created":0}}]}}"#,
                now + 3600,
                now + 86400
            ),
        )
        .unwrap();
        std::fs::write(
            d.join("answers.md"),
            "<!-- friday answer -->\n# summarise the news\n_2026-11-23 08:30_\n\nRates held; markets up.\nMore lines.\n",
        )
        .unwrap();
        let said = text(&d, &standing, now - MAX_BACK, now);
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(
            lines,
            vec![
                "opencode on \"fix the tests\": reported done by the agent, nothing checked it — All 12 tests pass now. Where it got to: friday agents capsule a",
                "opencode is waiting for you on \"fix the tests\": it deletes the build folder.",
                "\"summarise the news\" ran at 08:30: Rates held; markets up.",
                "Reminder at 10:00: call the bank",
            ],
            "{said}"
        );
        let off = text_with(&d, &standing, now - MAX_BACK, now, false);
        assert!(
            off.contains("opencode finished \"fix the tests\": All 12 tests pass now."),
            "{off}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn each_brief_starts_where_the_last_ended_at_most_a_day_back() {
        let d = dir("since");
        assert_eq!(since(&d, 100_000), 100_000 - MAX_BACK);
        mark_seen(&d, 99_000).unwrap();
        assert_eq!(since(&d, 100_000), 99_000);
        assert_eq!(since(&d, 99_000 + 2 * MAX_BACK), 99_000 + MAX_BACK);
        let quiet = text(&d, &d.join("none.json"), 99_000, 100_000);
        assert!(quiet.starts_with("Nothing new since "), "{quiet}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_runs_answer_is_its_own_and_yesterday_says_so() {
        let at = |h: u32, m: u32, s: u32| {
            Local
                .with_ymd_and_hms(2026, 11, 23, h, m, s)
                .single()
                .unwrap()
                .timestamp()
        };
        let answers = "<!-- friday answer -->\n# news\n_failed_\nno date\n\
            <!-- friday answer -->\n# news\n_2026-11-23 07:59_\n\nOld answer\n\
            <!-- friday answer -->\n# news\n_2026-11-23 08:00_\n\nNew answer\n";
        assert_eq!(
            answer_for(answers, "news", at(8, 0, 0)).as_deref(),
            Some("New answer")
        );
        assert_eq!(
            answer_for(answers, "news", at(8, 0, 40)).as_deref(),
            Some("New answer")
        );
        assert_eq!(answer_for(answers, "news", at(8, 5, 0)), None);
        assert_eq!(clock(at(8, 30, 0), at(9, 0, 0)), "08:30");
        assert_eq!(
            clock(at(8, 30, 0) - 86400, at(9, 0, 0)),
            "yesterday at 08:30"
        );
    }
    #[test]
    fn a_week_counts_what_happened_in_the_last_seven_days() {
        let d = dir("week");
        let now = Local
            .with_ymd_and_hms(2026, 11, 30, 18, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        assert_eq!(
            week(&d, &d.join("none.json"), "", now),
            "A quiet week: nothing to look back on yet."
        );
        let at = |ts: i64| Local.timestamp_opt(ts, 0).unwrap().format("%Y-%m-%d %H:%M");
        std::fs::write(
            d.join("answers.md"),
            format!(
                "<!-- friday answer -->\n# old one\n_{}_\n\nx\n<!-- friday answer -->\n# a\n_an italic line_\n_{}_\n\ny\n<!-- friday answer -->\n# b\n_{}_\n\nz\n",
                at(now - 9 * 86400),
                at(now - 86400),
                at(now - 3600)
            ),
        )
        .unwrap();
        let run = |id: &str, status: &str, ended: i64| {
            format!(
                r#"{{"id":"{id}","agent":"opencode","folder":"/w","request":"job {id}","task":"t","status":"{status}","started":{},"ended":{ended},"summary":""}}"#,
                ended - 60
            )
        };
        std::fs::write(d.join("agents/a.json"), run("a", "done", now - 2 * 86400)).unwrap();
        std::fs::write(d.join("agents/b.json"), run("b", "done", now - 10 * 86400)).unwrap();
        std::fs::write(d.join("agents/c.json"), run("c", "failed", now - 600)).unwrap();
        std::fs::write(
            d.join("thoughts.jsonl"),
            format!(
                "{{\"ts\":{},\"project\":null,\"kind\":\"idea\",\"text\":\"t\"}}\n{{\"ts\":{},\"project\":null,\"kind\":\"idea\",\"text\":\"old\"}}\n",
                now - 100,
                now - 8 * 86400
            ),
        )
        .unwrap();
        let utc = |ts: i64| {
            chrono::DateTime::from_timestamp(ts, 0)
                .unwrap()
                .to_rfc3339()
        };
        let egress = format!(
            "{{\"ts\":\"{}\",\"provider\":\"p\",\"model\":\"m\",\"kinds\":[\"text\"],\"text_chars\":1,\"outcome\":\"ok\"}}\n{{\"ts\":\"{}\",\"provider\":\"p\",\"model\":\"m\",\"kinds\":[\"text\"],\"text_chars\":1,\"outcome\":\"error\"}}\n{{\"ts\":\"{}\",\"provider\":\"p\",\"model\":\"m\",\"kinds\":[\"text\"],\"text_chars\":1,\"outcome\":\"ok\"}}",
            utc(now - 60),
            utc(now - 120),
            utc(now - 30 * 86400)
        );
        let w = week(&d, &d.join("none.json"), &egress, now);
        assert!(w.starts_with("The week since "), "{w}");
        assert!(w.contains("2 questions answered."), "{w}");
        assert!(
            w.contains("Coding agents: 1 finished (\"job a\"), 1 couldn't finish."),
            "{w}"
        );
        assert!(w.contains("1 thoughts kept."), "{w}");
        assert!(w.contains("2 AI calls, 1 failed"), "{w}");
        assert!(!w.contains("standing"), "{w}");
    }

    #[test]
    fn daily_skips_empty_days_unless_forced_and_includes_activity() {
        let d = dir("daily");
        let now = Local
            .with_ymd_and_hms(2026, 12, 2, 18, 0, 0)
            .single()
            .unwrap()
            .timestamp();

        // Empty day: skipped unless forced.
        assert_eq!(daily(&d, now, false), None);
        let forced = daily(&d, now, true).expect("forced report");
        assert!(forced.contains("Your day with FRIDAY"), "{forced}");
        assert!(forced.contains("Nothing to report today."), "{forced}");

        // Old items (>24h ago) still leave today empty.
        let old = now - 2 * 86_400;
        std::fs::write(
            d.join("agents/old.json"),
            format!(
                r#"{{"id":"old","agent":"opencode","folder":"/w","request":"old job","task":"t","status":"done","started":{},"ended":{old},"summary":""}}"#,
                old - 60
            ),
        )
        .unwrap();
        assert_eq!(daily(&d, now, false), None);

        // Today's answer in answers.md triggers the report.
        let today_str = Local
            .timestamp_opt(now - 3600, 0)
            .single()
            .unwrap()
            .format("%Y-%m-%d %H:%M");
        std::fs::write(
            d.join("answers.md"),
            format!("<!-- friday answer -->\n# q\n_{today_str}_\n\nanswer\n"),
        )
        .unwrap();
        let with_ans = daily(&d, now, false).expect("report with answer");
        assert!(
            with_ans.contains("1 question answered today."),
            "{with_ans}"
        );

        // Finished or failed run triggers the report.
        let d2 = dir("daily-run");
        std::fs::write(
            d2.join("agents/a.json"),
            format!(
                r#"{{"id":"a","agent":"opencode","folder":"/w","request":"fix tests","task":"t","status":"failed","started":{},"ended":{}}}"#,
                now - 120,
                now - 60
            ),
        )
        .unwrap();
        let with_run = daily(&d2, now, false).expect("report with failed run");
        assert!(
            with_run.contains("opencode on \"fix tests\": failed: stopped before finishing"),
            "{with_run}"
        );

        // Checked vs claimed runs in the evening wrap-up.
        let d_ev = dir("daily-evidence");
        std::fs::write(
            d_ev.join("agents/claimed.json"),
            format!(
                r#"{{"id":"claimed","agent":"opencode","folder":"/w","request":"tidy","task":"t","status":"done","started":{},"ended":{},"summary":"All tests pass."}}"#,
                now - 120,
                now - 60
            ),
        )
        .unwrap();
        std::fs::write(
            d_ev.join("agents/checked.json"),
            format!(
                r#"{{"id":"checked","agent":"opencode","folder":"/w","request":"build","task":"t","status":"done","started":{},"ended":{},"summary":"Done.","verified_check":"cargo test --quiet passed"}}"#,
                now - 100,
                now - 30
            ),
        )
        .unwrap();
        let ev_rep = daily(&d_ev, now, false).expect("evening report");
        assert!(
            ev_rep.contains("opencode on \"tidy\": reported done by the agent, nothing checked it"),
            "{ev_rep}"
        );
        assert!(
            !ev_rep.contains("\"tidy\": checked:"),
            "a claim without a check must never be worded as checked: {ev_rep}"
        );
        assert!(
            ev_rep.contains("opencode on \"build\": checked: cargo test --quiet passed"),
            "{ev_rep}"
        );
        let _ = std::fs::remove_dir_all(&d_ev);

        // Open promise triggers the report.
        let d3 = dir("daily-promise");
        crate::promises::make(&d3, "p1", "look into \"rust\"", now + 900);
        let with_prom = daily(&d3, now, false).expect("report with promise");
        assert!(
            with_prom.contains("Open promise: look into \"rust\"."),
            "{with_prom}"
        );

        // Ledger entry triggers the report.
        let d4 = dir("daily-ledger");
        let ts = chrono::DateTime::from_timestamp(now - 600, 0)
            .unwrap()
            .to_rfc3339();
        crate::action_log::append(
            &d4,
            &serde_json::json!({"ts": ts, "verb": "did_without_asking", "tool": "files", "action": "tidied folder"}),
        );
        let with_led = daily(&d4, now, false).expect("report with ledger");
        assert!(with_led.contains("tidied folder"), "{with_led}");

        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
        let _ = std::fs::remove_dir_all(&d3);
        let _ = std::fs::remove_dir_all(&d4);
    }

    #[test]
    fn brief_includes_one_know_question_after_first_day() {
        let d = dir("know-brief");
        let day1 = Local
            .with_ymd_and_hms(2026, 12, 1, 9, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        let day2 = day1 + 86_400;

        // First day: nothing asked.
        let b1 = text(&d, &d.join("none.json"), day1 - 3600, day1);
        assert!(!b1.contains("A question, only if you want:"), "{b1}");

        // Second day: asks once.
        let b2 = text(&d, &d.join("none.json"), day2 - 3600, day2);
        assert!(
            b2.contains("A question, only if you want: ")
                && b2.contains("(friday know answer name ...)"),
            "{b2}"
        );
        // Same day again: not asked a second time.
        let b2b = text(&d, &d.join("none.json"), day2 - 60, day2 + 60);
        assert!(!b2b.contains("A question, only if you want:"), "{b2b}");

        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn brief_and_daily_surface_held_doubts_and_respect_switch() {
        let d = dir("held-doubts");
        let now = Local
            .with_ymd_and_hms(2026, 12, 6, 9, 0, 0)
            .single()
            .unwrap()
            .timestamp();
        let standing = d.join("none.json");
        let secret = "sk-abcdefghijklmnopqrstuvwxyz0123456789ABCD";

        // Old doubt (> 24h back) must not surface in today's brief or daily summary.
        crate::agent_runs::record_held_doubt_with(
            &d,
            "opencode",
            "old check",
            "fetches from the web",
            "quiet is on",
            now - 2 * 86_400,
            true,
        );
        crate::agent_runs::record_held_doubt_with(
            &d,
            "opencode",
            &format!("curl https://example.com?token={secret}"),
            "fetches from the web",
            "on a call",
            now - 600,
            true,
        );
        crate::agent_runs::record_held_doubt_with(
            &d,
            "claude",
            "Which license do you want?",
            "has a question for you",
            "it is your quiet hours",
            now - 300,
            true,
        );

        let b = text_with(&d, &standing, now - MAX_BACK, now, true);
        assert!(b.contains("2 doubts held while quiet:"), "{b}");
        assert!(b.contains("Which license do you want?"), "{b}");
        assert!(b.contains("[secret masked]"), "{b}");
        assert!(!b.contains(secret), "{b}");
        assert!(!b.contains("old check"), "{b}");

        let day = daily_with(&d, now, false, true).expect("daily summary with held doubts");
        assert!(day.contains("2 doubts held while quiet:"), "{day}");
        assert!(!day.contains(secret), "{day}");
        assert!(!day.contains("old check"), "{day}");

        // Switch off keeps old behaviour: held doubts are hidden in both brief and daily.
        let b_off = text_with_quiet(&d, &standing, now - MAX_BACK, now, true, false);
        assert!(!b_off.contains("held while quiet"), "{b_off}");
        assert_eq!(daily_with_quiet(&d, now, false, true, false), None);

        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn daily_report_matches_ledger_counts_and_attaches_undo_hints() {
        let d = dir("daily-undo");
        let now = Local
            .with_ymd_and_hms(2026, 12, 6, 18, 0, 0)
            .single()
            .unwrap()
            .timestamp();

        // Empty day is skipped unless forced.
        assert_eq!(daily_with_quiet(&d, now, false, true, true), None);

        // Old ledger/undo activity (> 24h ago) still counts as an empty day.
        let old_ts = chrono::DateTime::from_timestamp(now - 2 * 86_400, 0)
            .unwrap()
            .to_rfc3339();
        crate::action_log::append(
            &d,
            &serde_json::json!({
                "ts": old_ts,
                "verb": "did_without_asking",
                "tool": "terminal",
                "action": "old mkdir"
            }),
        );
        assert_eq!(daily_with_quiet(&d, now, false, true, true), None);
        let _ = std::fs::remove_dir_all(&d);

        // Clean state dir for today's activity with fake clock `now`.
        let d = dir("daily-undo-active");
        let undoable_file = d.join("kept.txt");
        std::fs::write(&undoable_file, "before").unwrap();
        let before1 = crate::file_undo::before_write(&d, &undoable_file).unwrap();
        std::fs::write(&undoable_file, "after").unwrap();
        let u1 = crate::file_undo::entry(&undoable_file, &before1).unwrap();
        crate::desktop_tool::append_undo(&d, &u1);

        // A second write whose file changed afterwards: no longer undoable.
        let edited_file = d.join("edited.txt");
        std::fs::write(&edited_file, "v1").unwrap();
        let before2 = crate::file_undo::before_write(&d, &edited_file).unwrap();
        std::fs::write(&edited_file, "v2").unwrap();
        let u2 = crate::file_undo::entry(&edited_file, &before2).unwrap();
        crate::desktop_tool::append_undo(&d, &u2);
        std::fs::write(&edited_file, "user edit").unwrap();

        let ts_at = |offset: i64| {
            chrono::DateTime::from_timestamp(now - offset, 0)
                .unwrap()
                .to_rfc3339()
        };
        crate::action_log::append(
            &d,
            &serde_json::json!({
                "ts": ts_at(3600),
                "verb": "did_without_asking",
                "tool": "filesystem.write",
                "action": format!("write {}", undoable_file.display()),
                "by": "secret goal text should not leak"
            }),
        );
        crate::action_log::append(
            &d,
            &serde_json::json!({
                "ts": ts_at(2400),
                "verb": "did_without_asking",
                "tool": "filesystem.write",
                "action": format!("write {}", edited_file.display()),
                "by": "your ask"
            }),
        );
        crate::action_log::append(
            &d,
            &serde_json::json!({
                "ts": ts_at(1800),
                "verb": "did_without_asking",
                "tool": "terminal",
                "action": "rm-ish failed"
            }),
        );
        crate::action_log::append(
            &d,
            &serde_json::json!({
                "ts": ts_at(1800),
                "verb": "did_not_complete",
                "tool": "terminal",
                "action": "rm-ish failed"
            }),
        );

        // Agent runs: one with an active worktree, one failed with worktree,
        // one without worktree, one whose worktree dir is already gone, and one
        // whose worktree is still busy with a running follow-up.
        let wt1 = d.join("worktrees/r1");
        let wt2 = d.join("worktrees/r2");
        let wt_busy = d.join("worktrees/r5");
        let wt_gone = d.join("worktrees/r4");
        std::fs::create_dir_all(&wt1).unwrap();
        std::fs::create_dir_all(&wt2).unwrap();
        std::fs::create_dir_all(&wt_busy).unwrap();

        let write_run =
            |id: &str, status: &str, ended: Option<i64>, wt: Option<&Path>, task: &str| {
                let mut v = serde_json::json!({
                    "id": id,
                    "agent": "opencode",
                    "folder": "/private/repo/secret-project",
                    "request": format!("job {id}"),
                    "task": task,
                    "status": status,
                    "started": now - 900,
                    "summary": "Done."
                });
                if let Some(e) = ended {
                    v["ended"] = serde_json::json!(e);
                }
                if let Some(w) = wt {
                    v["worktree"] = serde_json::json!(w.display().to_string());
                }
                std::fs::write(d.join(format!("agents/{id}.json")), v.to_string()).unwrap();
            };
        write_run(
            "r1",
            "done",
            Some(now - 600),
            Some(&wt1),
            "internal goal sk-secret1234567890abcd",
        );
        write_run("r2", "failed", Some(now - 500), Some(&wt2), "t");
        write_run("r3", "done", Some(now - 400), None, "t");
        write_run("r4", "done", Some(now - 300), Some(&wt_gone), "t");
        write_run("r5", "done", Some(now - 200), Some(&wt_busy), "t");
        write_run("r6", "running", None, Some(&wt_busy), "t");

        let ledger = crate::ledger::report_in(&d, 1, now);
        let ledger_header = ledger.lines().next().unwrap();
        assert_eq!(
            ledger_header,
            "3 things done without asking in the last day, 1 failed, 1 can be undone:"
        );

        let report = daily_with_quiet(&d, now, false, true, true).expect("daily report");
        assert!(report.contains(ledger_header), "{report}");
        assert!(
            !report.contains("secret goal text should not leak"),
            "non-BY trigger text must not leak: {report}"
        );
        assert!(
            !report.contains("/private/repo/secret-project"),
            "agent folder path must not leak: {report}"
        );
        assert!(
            !report.contains("sk-secret1234567890abcd"),
            "agent task goal text must not leak: {report}"
        );
        assert!(
            !report.contains(&wt1.display().to_string()),
            "worktree path must not leak: {report}"
        );

        let kept_line = report
            .lines()
            .find(|l| l.contains("kept.txt"))
            .expect("kept.txt line");
        assert!(kept_line.contains("friday undo"), "{kept_line}");

        let edited_line = report
            .lines()
            .find(|l| l.contains("edited.txt"))
            .expect("edited.txt line");
        assert!(!edited_line.contains("friday undo"), "{edited_line}");

        let failed_line = report
            .lines()
            .find(|l| l.contains("rm-ish failed"))
            .expect("failed line");
        assert!(!failed_line.contains("friday undo"), "{failed_line}");

        let r1_line = report.lines().find(|l| l.contains("\"job r1\"")).unwrap();
        assert!(r1_line.contains("friday agents discard r1"), "{r1_line}");
        let r2_line = report.lines().find(|l| l.contains("\"job r2\"")).unwrap();
        assert!(r2_line.contains("friday agents discard r2"), "{r2_line}");
        let r3_line = report.lines().find(|l| l.contains("\"job r3\"")).unwrap();
        assert!(!r3_line.contains("friday agents discard"), "{r3_line}");
        let r4_line = report.lines().find(|l| l.contains("\"job r4\"")).unwrap();
        assert!(!r4_line.contains("friday agents discard"), "{r4_line}");
        let r5_line = report.lines().find(|l| l.contains("\"job r5\"")).unwrap();
        assert!(!r5_line.contains("friday agents discard"), "{r5_line}");

        let _ = std::fs::remove_dir_all(&d);
    }
}
