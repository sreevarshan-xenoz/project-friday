//! The Scheduler: promotes ready tasks and dispatching them as `exec.action`
//! events. It is the **only** module that touches the action runtime on behalf
//! of a goal, and it does so purely by emitting events — it never executes work
//! itself.
//!
//! The worker pool is a bounded set of concurrent slots. Ready tasks are
//! dispatched up to `pool_size` at a time; when results arrive the supervisor
//! calls [`Scheduler::collect_ready`] again to fill the pool. This keeps the
//! design parallel-ready without baking in "single worker" assumptions.

use friday_core::event::Event;

use crate::events;
use crate::execution::dispatcher;
use crate::execution::lifecycle::GoalRuntime;

/// Default concurrent worker slots. Small today; the pool is the seam where
/// specialized agents later attach.
pub const DEFAULT_POOL_SIZE: usize = 4;

/// The paths a step writes, from its capability and parameters: `path`, or
/// `from` and `to` for a move or copy. A step that can write anywhere (a
/// terminal command, a git change) returns the root, which overlaps every
/// other writer. Read-only steps return nothing.
pub fn write_scope(task: &crate::planning::task_graph::Task) -> Vec<std::path::PathBuf> {
    let param = |k: &str| {
        task.params
            .get(k)
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
    };
    match task.capability.as_str() {
        "filesystem.write_file" | "filesystem.create_file" | "filesystem.delete_file" => {
            // A write with no path can't be told apart from any other: root.
            vec![param("path").unwrap_or_else(|| "/".into())]
        }
        "filesystem.rename" | "filesystem.move" => [param("from"), param("to")]
            .into_iter()
            .map(|p| p.unwrap_or_else(|| "/".into()))
            .collect(),
        "filesystem.copy" => vec![param("to").unwrap_or_else(|| "/".into())],
        "terminal.run" | "terminal.exec" | "git.add" | "git.checkout" | "git.merge"
        | "git.pull" | "git.commit" | "git.clone" | "git.init" | "git.branch" => {
            vec!["/".into()]
        }
        _ => Vec::new(),
    }
}

/// Two write scopes overlap when any path of one is the same as, inside, or
/// holds a path of the other.
pub fn scopes_overlap(a: &[std::path::PathBuf], b: &[std::path::PathBuf]) -> bool {
    a.iter()
        .any(|x| b.iter().any(|y| x.starts_with(y) || y.starts_with(x)))
}

/// Emit `task.ready` + `task.started` + `exec.action` for the next batch of
/// ready tasks, respecting the worker pool size and the goal's remaining
/// budget. Returns the events to publish (the supervisor appends them to the
/// bus). Mutates `rt` to mark the tasks `Running`.
pub fn schedule_batch(rt: &mut GoalRuntime, pool_size: usize) -> Vec<Event> {
    let mut out = Vec::new();
    let ready = rt.ready_tasks();

    // Respect the in-flight pool: don't start more than `pool_size` running.
    let in_flight = rt.running.len();
    let slots = pool_size.saturating_sub(in_flight);
    if slots == 0 {
        return out;
    }

    // Respect the step budget.
    let max_steps = rt.budget.max_steps.unwrap_or(u32::MAX);

    // Steps that are running, or picked in this batch, own what they write: a
    // ready step that writes the same place waits for the next batch, so two
    // parallel steps never write one file (or one folder and a file in it).
    let mut owned: Vec<Vec<std::path::PathBuf>> = rt
        .running
        .iter()
        .filter_map(|id| rt.graph.task(*id).map(write_scope))
        .filter(|s| !s.is_empty())
        .collect();
    let mut started = 0;

    for tid in ready {
        if started >= slots || rt.steps_taken >= max_steps {
            break;
        }
        if let Some(task) = rt.graph.task(tid).cloned() {
            let scope = write_scope(&task);
            if !scope.is_empty() {
                if owned.iter().any(|o| scopes_overlap(o, &scope)) {
                    continue;
                }
                owned.push(scope);
            }
            started += 1;
            out.push(events::event(
                events::TASK_READY,
                "supervisor",
                serde_json::json!({
                    "goal_id": rt.goal_id.to_string(),
                    "plan_id": rt.graph.plan_id.to_string(),
                    "task_id": tid.to_string(),
                    "capability": task.capability,
                }),
                rt.trace_id,
            ));
            rt.mark_running(tid);
            out.push(events::event(
                events::TASK_STARTED,
                "supervisor",
                serde_json::json!({
                    "goal_id": rt.goal_id.to_string(),
                    "plan_id": rt.graph.plan_id.to_string(),
                    "task_id": tid.to_string(),
                    "state": "running",
                    "intent": rt.intent,
                }),
                rt.trace_id,
            ));
            out.push(dispatcher::dispatch_event(
                &task,
                rt.graph.plan_id,
                "supervisor",
                rt.trace_id,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::lifecycle::GoalRuntime;
    use crate::planning::task_graph::TaskGraph;
    use serde_json::json;

    fn started(events: &[Event]) -> usize {
        events
            .iter()
            .filter(|e| e.kind == events::TASK_STARTED)
            .count()
    }

    fn runtime(graph: TaskGraph) -> GoalRuntime {
        {
            let mut rt = GoalRuntime::new(
                uuid::Uuid::new_v4(),
                uuid::Uuid::new_v4(),
                "t",
                Default::default(),
            );
            rt.graph = graph;
            rt
        }
    }

    #[test]
    fn two_writers_of_one_file_run_one_after_the_other() {
        let mut g = TaskGraph::new("t");
        g.add_task(
            "a",
            "filesystem.write_file",
            json!({"path": "/w/notes.md"}),
            &[],
        );
        g.add_task(
            "b",
            "filesystem.write_file",
            json!({"path": "/w/notes.md"}),
            &[],
        );
        let mut rt = runtime(g);
        assert_eq!(started(&schedule_batch(&mut rt, 4)), 1);
        assert_eq!(rt.running.len(), 1);
        // The second stays ready until the first finishes.
        assert_eq!(started(&schedule_batch(&mut rt, 4)), 0);
    }

    #[test]
    fn writers_of_different_files_and_readers_run_together() {
        let mut g = TaskGraph::new("t");
        g.add_task(
            "a",
            "filesystem.write_file",
            json!({"path": "/w/a.md"}),
            &[],
        );
        g.add_task(
            "b",
            "filesystem.write_file",
            json!({"path": "/w/b.md"}),
            &[],
        );
        g.add_task("c", "filesystem.read_file", json!({"path": "/w/a.md"}), &[]);
        let mut rt = runtime(g);
        assert_eq!(started(&schedule_batch(&mut rt, 4)), 3);
    }

    #[test]
    fn a_folder_overlaps_the_files_in_it_and_a_terminal_overlaps_everything() {
        let p = |s: &str| vec![std::path::PathBuf::from(s)];
        assert!(scopes_overlap(&p("/w"), &p("/w/a.md")));
        assert!(!scopes_overlap(&p("/w/a.md"), &p("/w/ab.md")));
        let mut g = TaskGraph::new("t");
        g.add_task("a", "terminal.run", json!({"command": "make"}), &[]);
        g.add_task(
            "b",
            "filesystem.write_file",
            json!({"path": "/w/a.md"}),
            &[],
        );
        let mut rt = runtime(g);
        assert_eq!(started(&schedule_batch(&mut rt, 4)), 1);
    }
}
