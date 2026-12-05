//! `friday rehearse "<goal>"`: the steps the planner would take for a goal,
//! the files and commands they touch, and each step's risk class from the
//! risk table. Nothing runs: only the planner is asked, and it only builds a
//! list. A step that is a hard stop is marked "will ask". An estimate: the
//! real run may differ (the model may choose other steps).

use std::path::Path;

use friday_goal_execution::{Action, Capability, Goal, Planning, PlanningContext};

use crate::risk_table::Level;

const MAX_DIFF_CHANGED_LINES: usize = 12;
const DIFF_CONTEXT_LINES: usize = 2;
const MAX_DIFF_LINE_CHARS: usize = 100;
const MAX_PREVIEW_FILE_BYTES: u64 = 256 * 1024;
const MAX_COMMAND_ESTIMATE_LINES: usize = 3;

/// One planned step, ready to print.
pub struct Step {
    pub what: String,
    pub level: Option<Level>,
    /// Why the step is a hard stop, when it is one.
    pub stop: Option<&'static str>,
}

fn word(level: Option<Level>) -> &'static str {
    match level {
        Some(Level::Safe) => "runs",
        Some(Level::Watched) => "watched",
        Some(Level::Ask) => "asks",
        Some(Level::Block) => "never runs",
        None => "not in the risk table",
    }
}

/// The plan as lines, one per step, with its risk class.
pub fn render(steps: &[Step]) -> String {
    if steps.is_empty() {
        return "No steps: this looks like a plain answer, nothing would act.".into();
    }
    let mut out = String::from("Plan (estimate: the real run may differ). Nothing has run.\n");
    for (i, s) in steps.iter().enumerate() {
        let mark = match s.stop {
            Some(why) => format!("will ask: {why}"),
            None => word(s.level).to_string(),
        };
        out.push_str(&format!("{}. {} [{}]\n", i + 1, s.what, mark));
    }
    out
}

fn step_for(a: &Action) -> Step {
    let line = friday_goal_execution::planning::goal_segment(&a.instruction).to_string();
    let (what, level, stop) = match &a.capability {
        Capability::ExecuteCommand => {
            let cmd = crate::goal_runner::command_from_instruction(&a.instruction);
            let stop = crate::autonomy::hard_stop("terminal", &cmd);
            (
                format!("run the command: {cmd}"),
                crate::risk_table::level("terminal", "run a command"),
                stop,
            )
        }
        Capability::WriteFile => {
            let path = crate::goal_runner::filename_token(&a.instruction).unwrap_or_default();
            let stop = crate::autonomy::hard_stop("filesystem.write", &format!("write {path}"));
            (
                format!("write the file: {path}"),
                crate::risk_table::level("files", "write a file"),
                stop,
            )
        }
        Capability::DeleteFile => (
            format!("delete: {line}"),
            Some(Level::Ask),
            Some("it deletes something"),
        ),
        Capability::ReadFile => (
            format!("read a file: {line}"),
            crate::risk_table::level("files", "read a file"),
            None,
        ),
        Capability::ListDirectory => (
            format!("look at a folder: {line}"),
            crate::risk_table::level("files", "list a folder, show its tree, search files"),
            None,
        ),
        Capability::OpenBrowser => (
            format!("open a page: {line}"),
            crate::risk_table::level("browser", "open a web page in your browser"),
            None,
        ),
        Capability::SearchWeb => (format!("search the web: {line}"), Some(Level::Safe), None),
        Capability::SearchMemory => (
            format!("look in memory: {line}"),
            crate::risk_table::level("memory", "recall what was saved"),
            None,
        ),
        Capability::Custom(name) => {
            let level = if name.starts_with("agents") {
                crate::risk_table::level("agents", "start a coding agent run")
            } else if name.starts_with("memory") {
                crate::risk_table::level("memory", "remember a fact")
            } else if name == "windows.open" {
                // Opening an app by name asks (risk table row "apps").
                crate::risk_table::level("apps", "open an app you name (\"open notepad\")")
            } else {
                None
            };
            (format!("{name}: {line}"), level, None)
        }
    };
    Step { what, level, stop }
}

/// Ask the planner for its steps for `goal`. Nothing is run.
pub fn plan_steps(goal: &str) -> Vec<Step> {
    let ctx = PlanningContext::new(Goal::new(goal));
    Planning::new().plan(&ctx).iter().map(step_for).collect()
}

fn format_step_line(i: usize, s: &Step) -> String {
    let mark = match s.stop {
        Some(why) => format!("will ask: {why}"),
        None => word(s.level).to_string(),
    };
    let line = format!("{}. {} [{}]", i + 1, s.what, mark);
    crate::stop_detail::mask_stop_text(&line)
}

/// Short estimate shown on a confirmation card before a command or window
/// action runs: up to 3 step lines from what `rehearsal` says it would do.
pub fn action_estimate(tool: &str, exact_action: &str) -> Option<String> {
    let steps = match tool {
        "terminal" => {
            let cmd = exact_action.trim();
            if cmd.is_empty() {
                return None;
            }
            let action = Action::single(format!("run {cmd}"), Capability::ExecuteCommand, "");
            vec![step_for(&action)]
        }
        "windows.open" => {
            let app = exact_action.trim();
            if app.is_empty() {
                return None;
            }
            let action = Action::single(app, Capability::Custom("windows.open".into()), "");
            vec![step_for(&action)]
        }
        "desktop" => {
            let trimmed = exact_action.trim();
            if trimmed.is_empty() {
                return None;
            }
            let stop = crate::autonomy::hard_stop("desktop", trimmed);
            let (what, level) = if let Some(task) = trimmed.strip_prefix("desktop task ") {
                (
                    format!("desktop: {task}"),
                    crate::risk_table::level(
                        "desktop",
                        "focus, move or place a window, switch workspace, open an app as a step of a task, media, volume, brightness, power profile",
                    ),
                )
            } else {
                let rest = trimmed.strip_prefix("desktop ").unwrap_or(trimmed);
                (
                    format!("desktop: {rest}"),
                    crate::risk_table::level("desktop", "close a window").or(Some(Level::Ask)),
                )
            };
            vec![Step { what, level, stop }]
        }
        _ => return None,
    };
    if steps.is_empty() {
        return None;
    }
    let mut out = String::from("Estimate:");
    for (i, s) in steps.iter().take(MAX_COMMAND_ESTIMATE_LINES).enumerate() {
        out.push('\n');
        out.push_str(&format_step_line(i, s));
    }
    Some(out)
}

/// Preview estimate for writing `new_content` over an existing file on disk.
/// Never writes anything. Secret paths, directories, files over 256 KB,
/// binary files, and non-UTF-8 files get `"can't show a preview of this file"`.
pub fn file_write_estimate(path: &Path, new_content: Option<&str>) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let cant = || Some("Estimate of the change:\ncan't show a preview of this file".to_string());
    if crate::autonomy::is_secret_path(path).is_some()
        || !meta.is_file()
        || meta.len() > MAX_PREVIEW_FILE_BYTES
    {
        return cant();
    }
    let new_text = new_content?;
    if new_text.len() as u64 > MAX_PREVIEW_FILE_BYTES || new_text.as_bytes().contains(&0) {
        return cant();
    }
    let Ok(old_bytes) = std::fs::read(path) else {
        return cant();
    };
    if old_bytes.len() as u64 > MAX_PREVIEW_FILE_BYTES || old_bytes.contains(&0) {
        return cant();
    }
    let Some(diff) = bounded_diff_bytes(&old_bytes, new_text) else {
        if std::str::from_utf8(&old_bytes).is_err() {
            return cant();
        }
        return None;
    };
    Some(format!("Estimate of the change:\n{diff}"))
}

#[derive(Clone, Copy)]
enum DiffOp {
    Equal(usize),
    Delete(usize),
    Insert(usize),
}

/// Unified diff of at most 12 changed lines (with 2 lines of context), each line
/// cut to 100 characters and secrets masked with `mask_secrets`. Returns `None`
/// when content is identical or contains NUL bytes.
pub fn bounded_diff(old: &str, new: &str) -> Option<String> {
    if old == new || old.contains('\0') || new.contains('\0') {
        return None;
    }
    let old_lines: Vec<String> = old.lines().map(|l| l.replace('\r', "")).collect();
    let new_lines: Vec<String> = new.lines().map(|l| l.replace('\r', "")).collect();
    let ops = diff_lines(&old_lines, &new_lines);
    let total_changed = ops
        .iter()
        .filter(|op| !matches!(op, DiffOp::Equal(_)))
        .count();
    if total_changed == 0 {
        return None;
    }

    let change_indices: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| (!matches!(op, DiffOp::Equal(_))).then_some(i))
        .collect();

    let mut groups: Vec<(usize, usize)> = Vec::new();
    for idx in change_indices {
        let start = idx.saturating_sub(DIFF_CONTEXT_LINES);
        let end = (idx + 1 + DIFF_CONTEXT_LINES).min(ops.len());
        if let Some(last) = groups.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        groups.push((start, end));
    }

    let (old_positions, new_positions) = op_positions(&ops);
    let mut out_lines: Vec<String> = Vec::new();
    let mut emitted_changed = 0usize;

    for (g_start, g_end) in groups {
        if emitted_changed >= MAX_DIFF_CHANGED_LINES {
            break;
        }
        let mut hunk_lines: Vec<String> = Vec::new();
        let mut old_count = 0usize;
        let mut new_count = 0usize;

        for op in &ops[g_start..g_end] {
            match *op {
                DiffOp::Equal(oi) => {
                    if emitted_changed >= MAX_DIFF_CHANGED_LINES {
                        break;
                    }
                    hunk_lines.push(format_diff_line(' ', &old_lines[oi]));
                    old_count += 1;
                    new_count += 1;
                }
                DiffOp::Delete(oi) => {
                    if emitted_changed >= MAX_DIFF_CHANGED_LINES {
                        break;
                    }
                    hunk_lines.push(format_diff_line('-', &old_lines[oi]));
                    old_count += 1;
                    emitted_changed += 1;
                }
                DiffOp::Insert(ni) => {
                    if emitted_changed >= MAX_DIFF_CHANGED_LINES {
                        break;
                    }
                    hunk_lines.push(format_diff_line('+', &new_lines[ni]));
                    new_count += 1;
                    emitted_changed += 1;
                }
            }
        }

        if hunk_lines.is_empty() {
            continue;
        }
        let old_pos = old_positions[g_start];
        let new_pos = new_positions[g_start];
        let old_start = if old_count == 0 { old_pos } else { old_pos + 1 };
        let new_start = if new_count == 0 { new_pos } else { new_pos + 1 };
        out_lines.push(format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@"
        ));
        out_lines.extend(hunk_lines);
    }

    if total_changed > emitted_changed {
        out_lines.push(format!(
            "… {} more changed lines",
            total_changed - emitted_changed
        ));
    }

    Some(out_lines.join("\n"))
}

/// Byte-slice wrapper around [`bounded_diff`]; non-UTF-8 or NUL bytes give `None`.
pub fn bounded_diff_bytes(old: &[u8], new: &str) -> Option<String> {
    if old.contains(&0) || new.as_bytes().contains(&0) {
        return None;
    }
    let old_str = std::str::from_utf8(old).ok()?;
    bounded_diff(old_str, new)
}

fn format_diff_line(prefix: char, raw: &str) -> String {
    let (masked, _) = friday_goal_execution::mask_secrets(raw);
    let full = format!("{prefix}{masked}");
    cap_line(&full, MAX_DIFF_LINE_CHARS)
}

fn cap_line(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let kept: String = s.chars().take(max_chars - 1).collect();
    format!("{}…", kept.trim_end())
}

fn op_positions(ops: &[DiffOp]) -> (Vec<usize>, Vec<usize>) {
    let mut old_pos = Vec::with_capacity(ops.len());
    let mut new_pos = Vec::with_capacity(ops.len());
    let (mut oi, mut ni) = (0usize, 0usize);
    for op in ops {
        old_pos.push(oi);
        new_pos.push(ni);
        match op {
            DiffOp::Equal(_) => {
                oi += 1;
                ni += 1;
            }
            DiffOp::Delete(_) => oi += 1,
            DiffOp::Insert(_) => ni += 1,
        }
    }
    (old_pos, new_pos)
}

fn diff_lines(old: &[String], new: &[String]) -> Vec<DiffOp> {
    let mut prefix = 0usize;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }
    let mut old_end = old.len();
    let mut new_end = new.len();
    while old_end > prefix && new_end > prefix && old[old_end - 1] == new[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let mut ops = Vec::with_capacity(old.len() + new.len());
    for i in 0..prefix {
        ops.push(DiffOp::Equal(i));
    }

    let om = old_end - prefix;
    let nm = new_end - prefix;
    if om == 0 {
        for j in prefix..new_end {
            ops.push(DiffOp::Insert(j));
        }
    } else if nm == 0 {
        for i in prefix..old_end {
            ops.push(DiffOp::Delete(i));
        }
    } else if om * nm <= 160_000 {
        lcs_diff(
            &old[prefix..old_end],
            &new[prefix..new_end],
            prefix,
            &mut ops,
        );
    } else if let Some(mid_ops) = myers_diff(&old[prefix..old_end], &new[prefix..new_end], prefix) {
        ops.extend(mid_ops);
    } else {
        for i in prefix..old_end {
            ops.push(DiffOp::Delete(i));
        }
        for j in prefix..new_end {
            ops.push(DiffOp::Insert(j));
        }
    }

    let suffix = old.len() - old_end;
    for k in 0..suffix {
        ops.push(DiffOp::Equal(old_end + k));
    }
    ops
}

fn lcs_diff(old: &[String], new: &[String], offset: usize, ops: &mut Vec<DiffOp>) {
    let m = old.len();
    let n = new.len();
    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if old[i] == new[j] {
                1 + dp[(i + 1) * cols + j + 1]
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < m || j < n {
        if i < m && j < n && old[i] == new[j] {
            ops.push(DiffOp::Equal(offset + i));
            i += 1;
            j += 1;
        } else if i < m && (j == n || dp[(i + 1) * cols + j] >= dp[i * cols + j + 1]) {
            ops.push(DiffOp::Delete(offset + i));
            i += 1;
        } else {
            ops.push(DiffOp::Insert(offset + j));
            j += 1;
        }
    }
}

fn myers_diff(old: &[String], new: &[String], offset: usize) -> Option<Vec<DiffOp>> {
    let om = old.len();
    let nm = new.len();
    let max_d = 400usize.min(om + nm);
    let off = max_d as isize;
    let mut v = vec![0isize; 2 * max_d + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found_d: Option<isize> = None;

    'outer: for d in 0..=max_d as isize {
        trace.push(v.clone());
        for k in (-d..=d).step_by(2) {
            let idx = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while (x as usize) < om && (y as usize) < nm && old[x as usize] == new[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x as usize >= om && y as usize >= nm {
                found_d = Some(d);
                break 'outer;
            }
        }
    }

    let d_end = found_d?;
    let mut ops = Vec::new();
    let mut x = om as isize;
    let mut y = nm as isize;
    for d in (0..=d_end).rev() {
        let prev_v = &trace[d as usize];
        let k = x - y;
        if d == 0 {
            while x > 0 && y > 0 {
                x -= 1;
                y -= 1;
                ops.push(DiffOp::Equal(offset + x as usize));
            }
            break;
        }
        let prev_k = if k == -d
            || (k != d && prev_v[(k - 1 + off) as usize] < prev_v[(k + 1 + off) as usize])
        {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev_v[(prev_k + off) as usize];
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            ops.push(DiffOp::Equal(offset + x as usize));
        }
        if x == prev_x {
            y -= 1;
            ops.push(DiffOp::Insert(offset + y as usize));
        } else {
            x -= 1;
            ops.push(DiffOp::Delete(offset + x as usize));
        }
    }
    ops.reverse();
    Some(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(what: &str, level: Option<Level>, stop: Option<&'static str>) -> Step {
        Step {
            what: what.into(),
            level,
            stop,
        }
    }

    #[test]
    fn the_plan_shows_each_step_with_its_class_and_marks_hard_stops() {
        let text = render(&[
            step("look at a folder: ~/code", Some(Level::Safe), None),
            step("read a file: notes.txt", Some(Level::Watched), None),
            step(
                "run the command: sudo pacman -Syu",
                Some(Level::Ask),
                Some("it runs as another user"),
            ),
            step("odd", None, None),
        ]);
        assert!(text.contains("estimate: the real run may differ"));
        assert!(text.contains("1. look at a folder: ~/code [runs]"));
        assert!(text.contains("2. read a file: notes.txt [watched]"));
        assert!(text
            .contains("3. run the command: sudo pacman -Syu [will ask: it runs as another user]"));
        assert!(text.contains("4. odd [not in the risk table]"));
    }

    #[test]
    fn no_steps_is_said_plainly() {
        assert!(render(&[]).contains("nothing would act"));
    }

    #[test]
    fn a_command_goal_is_planned_but_never_run() {
        let marker = std::env::temp_dir().join(format!("friday-rehearse-{}", std::process::id()));
        let goal = format!("run touch {}", marker.display());
        let steps = plan_steps(&goal);
        assert!(steps
            .iter()
            .any(|s| s.what.starts_with("run the command: touch")));
        assert!(steps.iter().all(|s| s.stop.is_some() || s.level.is_some()));
        assert!(!marker.exists());
        let stops = plan_steps("run sudo pacman -Syu");
        assert!(render(&stops).contains("will ask: it runs as another user"));
    }

    #[test]
    fn bounded_diff_identical_gives_none() {
        assert_eq!(bounded_diff("hello\nworld\n", "hello\nworld\n"), None);
        assert_eq!(bounded_diff("", ""), None);
        assert_eq!(bounded_diff("a\r\nb\r\n", "a\nb\n"), None);
    }

    #[test]
    fn bounded_diff_small_change_shows_context_and_hunk() {
        let old = "one\ntwo\nthree\nfour\nfive\nsix\n";
        let new = "one\ntwo\nTHREE\nfour\nfive\nsix\n";
        let diff = bounded_diff(old, new).expect("small change produces diff");
        assert!(diff.contains("@@ -1,5 +1,5 @@"), "{diff}");
        assert!(diff.contains(" one"), "{diff}");
        assert!(diff.contains(" two"), "{diff}");
        assert!(diff.contains("-three"), "{diff}");
        assert!(diff.contains("+THREE"), "{diff}");
        assert!(diff.contains(" four"), "{diff}");
        assert!(diff.contains(" five"), "{diff}");
        assert!(!diff.contains(" six"), "only 2 lines of context: {diff}");
    }

    #[test]
    fn bounded_diff_big_change_is_cut_with_remaining_count() {
        let old = (1..=20)
            .map(|i| format!("old {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let new = (1..=20)
            .map(|i| format!("new {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let diff = bounded_diff(&old, &new).expect("big change produces diff");
        let changed_count = diff
            .lines()
            .filter(|l| l.starts_with('-') || l.starts_with('+'))
            .count();
        assert_eq!(changed_count, MAX_DIFF_CHANGED_LINES, "{diff}");
        assert!(
            diff.lines().any(|l| l == "… 28 more changed lines"),
            "{diff}"
        );
    }

    #[test]
    fn bounded_diff_cuts_long_lines_to_100_chars() {
        let old = format!("{}\n", "x".repeat(150));
        let new = format!("{}\n", "y".repeat(150));
        let diff = bounded_diff(&old, &new).expect("diff");
        for line in diff.lines() {
            assert!(
                line.chars().count() <= MAX_DIFF_LINE_CHARS,
                "line too long ({}): {line}",
                line.chars().count()
            );
            if line.starts_with('-') || line.starts_with('+') {
                assert!(line.ends_with('…'), "expected ellipsis on {line}");
            }
        }
    }

    #[test]
    fn bounded_diff_masks_planted_secret() {
        let fake_secret = ["sk", "ant", "api03", "PlantedTestSecret012345"].join("-");
        let old = "api_key=old\n";
        let new = format!("api_key={fake_secret}\n");
        let diff = bounded_diff(old, &new).expect("diff");
        assert!(!diff.contains(&fake_secret), "secret leaked: {diff}");
        assert!(diff.contains("[secret masked]"), "expected mask: {diff}");
    }

    #[test]
    fn bounded_diff_handles_crlf_lf_mixes_without_panicking() {
        let old = "line1\r\nline2\nline3\r\nline4\n";
        let new = "line1\nchanged\r\nline3\nline4\r\n";
        let diff = bounded_diff(old, new).expect("diff");
        assert!(diff.contains("-line2"), "{diff}");
        assert!(diff.contains("+changed"), "{diff}");
    }

    #[test]
    fn bounded_diff_handles_empty_old_file() {
        let diff = bounded_diff("", "alpha\nbeta\n").expect("diff");
        assert!(diff.contains("@@ -0,0 +1,2 @@"), "{diff}");
        assert!(diff.contains("+alpha"), "{diff}");
        assert!(diff.contains("+beta"), "{diff}");
    }

    #[test]
    fn bounded_diff_non_utf8_and_binary_give_none() {
        assert_eq!(bounded_diff_bytes(&[0xff, 0xfe, 0xfd], "hello"), None);
        assert_eq!(bounded_diff_bytes(b"abc\x00def", "hello"), None);
        assert_eq!(bounded_diff("abc\0def", "hello"), None);
    }

    #[test]
    fn bounded_diff_handles_large_file_with_distant_edits_via_myers() {
        let mut old_vec: Vec<String> = (1..=600).map(|i| format!("same {i}")).collect();
        let mut new_vec = old_vec.clone();
        old_vec[5] = "old_early".into();
        new_vec[5] = "new_early".into();
        old_vec[590] = "old_late".into();
        new_vec[590] = "new_late".into();
        let diff = bounded_diff(&old_vec.join("\n"), &new_vec.join("\n")).expect("diff");
        assert!(diff.contains("-old_early"), "{diff}");
        assert!(diff.contains("+new_early"), "{diff}");
        assert!(diff.contains("-old_late"), "{diff}");
        assert!(diff.contains("+new_late"), "{diff}");
        assert!(!diff.contains("more changed lines"), "{diff}");
    }

    #[test]
    fn file_write_estimate_skips_binary_large_and_secret_paths() {
        let dir = std::env::temp_dir().join(format!(
            "friday-rehearse-file-{}-{}",
            std::process::id(),
            rand::random::<u32>()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let text = dir.join("note.txt");
        std::fs::write(&text, "a\nb\nc\n").unwrap();
        let est = file_write_estimate(&text, Some("a\nB\nc\n")).unwrap();
        assert!(est.starts_with("Estimate of the change:\n"), "{est}");
        assert!(est.contains("-b") && est.contains("+B"), "{est}");
        assert_eq!(file_write_estimate(&text, Some("a\nb\nc\n")), None);

        let missing = dir.join("fresh.txt");
        assert_eq!(file_write_estimate(&missing, Some("hi")), None);

        let bin = dir.join("data.bin");
        std::fs::write(&bin, b"\x00\x01\xff\xfe").unwrap();
        assert_eq!(
            file_write_estimate(&bin, Some("hi")).as_deref(),
            Some("Estimate of the change:\ncan't show a preview of this file")
        );

        let big = dir.join("big.txt");
        std::fs::write(&big, vec![b'a'; 257 * 1024]).unwrap();
        assert_eq!(
            file_write_estimate(&big, Some("small")).as_deref(),
            Some("Estimate of the change:\ncan't show a preview of this file")
        );

        let secret = dir.join(".env");
        std::fs::write(&secret, "KEY=old\n").unwrap();
        assert_eq!(
            file_write_estimate(&secret, Some("KEY=new\n")).as_deref(),
            Some("Estimate of the change:\ncan't show a preview of this file")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn action_estimate_covers_commands_and_window_actions() {
        let cmd = action_estimate("terminal", "git status").unwrap();
        assert!(cmd.starts_with("Estimate:\n"), "{cmd}");
        assert!(cmd.contains("run the command: git status [asks]"), "{cmd}");

        let win = action_estimate("windows.open", "notepad.exe").unwrap();
        assert!(win.starts_with("Estimate:\n"), "{win}");
        assert!(win.contains("windows.open: notepad.exe [asks]"), "{win}");

        let fake = ["sk", "ant", "api03", "PlantedCmdSecret999"].join("-");
        let masked = action_estimate("terminal", &format!("echo {fake}")).unwrap();
        assert!(!masked.contains(&fake), "{masked}");
        assert!(masked.contains("[secret masked]"), "{masked}");
    }
}
