//! `friday rehearse "<goal>"`: the steps the planner would take for a goal,
//! the files and commands they touch, and each step's risk class from the
//! risk table. Nothing runs: only the planner is asked, and it only builds a
//! list. A step that is a hard stop is marked "will ask". An estimate: the
//! real run may differ (the model may choose other steps).

use friday_goal_execution::{Action, Capability, Goal, Planning, PlanningContext};

use crate::risk_table::Level;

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
}
