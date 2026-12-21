use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::evidence::{is_evidence_action, parse_evidence_id, EvidenceActionRecord, EvidenceTrail};
use crate::evidence_pipeline::{evidence_episode, EvidenceBody, EvidenceSet, EvidenceVerifier};
use crate::perception::{fold_observation, Observer};
use crate::simulation::{DefaultSimulator, Simulator};
use crate::verification::{effect_of, effect_proof};
use crate::Action;
use crate::AdmissionSignal;
use crate::AdmissionVerdict;
use crate::AttentionItem;
use crate::AttentionItemKind;
use crate::AttentionManager;
use crate::AttentionScore;
use crate::Capability;
use crate::CognitiveBlackboard;
use crate::CognitiveEpisode;
use crate::CognitiveTrace;
use crate::Confidence;
use crate::DispatchClass;
use crate::EpisodeOutcome;
use crate::EpisodeStore;
use crate::ExecutionContext;
use crate::Expectation;
use crate::FocusTarget;
use crate::Goal;
use crate::GoalEngine;
use crate::GoalReport;
use crate::GoalResult;
use crate::MemoryAdmissionController;
use crate::Plan;
use crate::PlanEvaluator;
use crate::PlanSource;
use crate::Planning;
use crate::PlanningContext;
use crate::RankedPlan;
use crate::SemanticMemory;
use crate::Tool;
use crate::ToolRegistry;
use crate::ToolResult;
use crate::TraceNode;
use crate::TraceNodeKind;
use crate::Verification;
use crate::VerifiedResult;
use crate::WorldState;
use friday_investigation::{InvestigationEngine, InvestigationResult};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ── Executive ─────────────────────────────────────────────────────

/// Phase of the executive cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutivePhase {
    /// Observing the workspace and attention queue.
    Observe,
    /// Selecting the next focus target.
    Attend,
    /// The evidence gate (M7): what the focused goal requires knowing before
    /// planning. Runs investigation and hands the always-present result to
    /// the Plan phase. Only Goal/Observation targets enter this phase;
    /// Idle and continuing states skip it (nothing to investigate).
    Investigate,
    /// Generating and evaluating plans.
    Plan,
    /// Simulating candidate plans.
    Simulate,
    /// Executing the chosen plan.
    Execute,
    /// Verifying the execution result.
    Verify,
    /// Reflecting on the outcome.
    Reflect,
    /// Storing as an episode.
    Consolidate,
    /// Deriving patterns and knowledge.
    Learn,
    /// Cycle complete, waiting for next tick.
    Idle,
}

impl std::fmt::Display for ExecutivePhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Observe => write!(f, "observe"),
            Self::Attend => write!(f, "attend"),
            Self::Investigate => write!(f, "investigate"),
            Self::Plan => write!(f, "plan"),
            Self::Simulate => write!(f, "simulate"),
            Self::Execute => write!(f, "execute"),
            Self::Verify => write!(f, "verify"),
            Self::Reflect => write!(f, "reflect"),
            Self::Consolidate => write!(f, "consolidate"),
            Self::Learn => write!(f, "learn"),
            Self::Idle => write!(f, "idle"),
        }
    }
}

/// Why a cycle stopped before reaching its natural end (S3 human control).
/// `None` = the cycle runs to completion. The runner holds the executive's
/// lock across the whole cycle, so a control request is never a dropped
/// future — it is a cooperative flag the cycle checks at phase/action
/// boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlStop {
    /// A human cancelled the running goal (`task.cancel` → `goal.cancelled`).
    Cancelled,
    /// A human paused the running goal (`task.pause` → `goal.paused`).
    Paused,
}

impl std::fmt::Display for ControlStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "cancelled"),
            Self::Paused => write!(f, "paused"),
        }
    }
}

/// Result of one executive cycle.
#[derive(Debug, Clone, Default)]
pub struct ExecutiveReport {
    pub phases_completed: Vec<ExecutivePhase>,
    pub goal_created: bool,
    pub plan_executed: bool,
    pub episode_stored: bool,
    pub patterns_promoted: usize,
    /// S7 learning receipts. `policies_derived` — how many promoted policies
    /// semantic memory holds after this cycle's Learn phase (learning
    /// happened). `policies_applied` — how many of those passed the relevance
    /// gate for THIS goal's planning and actually competed for the plan
    /// (learning reached the plan). `0` on a cycle whose learned policy does
    /// not match the goal is honest, not failure.
    pub policies_derived: usize,
    pub policies_applied: usize,
    pub duration_ms: u64,
    pub error: Option<String>,
    /// The memory admission gate (Phase 1b): what the Consolidate phase decided
    /// for the episode — Store / Reject(reason) / Pending(reason). None when
    /// the cycle never reached consolidation.
    pub admission_verdict: Option<AdmissionVerdict>,
    /// The five admission signals (importance/novelty/reliability/sensitivity/
    /// evidence) that produced the verdict — the *why*, recorded for audit.
    pub admission_signal: Option<AdmissionSignal>,
    /// The evidence trail of the executed plan (M7): one Prepared → Observed →
    /// Verified | Failed record per evidence action. Empty for plans with no
    /// evidence actions.
    pub evidence_trail: EvidenceTrail,
    /// The blended, verified research body of an evidence-gated plan
    /// (MasterPlan #6): every evidence action's normalized output merged into
    /// one `Evidence[]` and verified behind the `Verifier` seam. `None` for
    /// plans with no evidence actions or nothing parseable.
    pub evidence: Option<EvidenceBody>,
    /// The goal's canonical result — the actual output the executed plan
    /// produced (Text/Tool/…), or an explicit Empty state when the execution
    /// produced nothing. Sourced from the raw tool output in the Execute
    /// phase, never reconstructed from phase/evidence metadata. `None` only
    /// when the cycle never executed a plan (those goals publish `failed`).
    pub result: Option<GoalResult>,
    /// The cycle stopped before its natural end because a human cancelled the
    /// running goal ([`ControlStop::Cancelled`]). A cancelled cycle records no
    /// terminal episode — the runner publishes `goal.cancelled`.
    pub cancelled: bool,
    /// The cycle stopped because a human paused the running goal
    /// ([`ControlStop::Paused`]). Same cooperative stop as cancellation; the
    /// runner publishes `goal.paused`.
    pub paused: bool,
    /// The id of an episode the Consolidate phase held for human confirmation
    /// (admission `Pending`). This is the handle a `task.approve` command
    /// targets — `None` when nothing was held.
    pub held_episode_id: Option<String>,
    /// The goal's own action recovered (S5): it failed once or more, the
    /// Executive re-observed reality, and a bounded retry then succeeded.
    /// `false` for a first-try success, a no-recovery plan, or an exhausted
    /// recovery.
    pub recovered: bool,
    /// Total execute attempts of the goal's own action (1 = no recovery ran).
    pub recovery_attempts: u32,
    /// The recovery bound was exhausted: the goal action failed every bounded
    /// attempt and the goal is a genuine, retryable failure (S5-B). `false`
    /// for structural failures (no tool resolved), successes, and plans with a
    /// zero retry budget.
    pub recoverable: bool,
    /// The goal action failed and was not tried again because it may already have acted
    /// (K7): the failure's `metadata.dispatch` class (`dispatched`, `partial`, `uncertain`;
    /// a failure no tool classified reads as `uncertain`). Only `pre_dispatch` and
    /// `read_only` failures are retried. `None` when nothing was withheld.
    pub retry_withheld: Option<String>,
    /// What the goal action did to the world as far as FRIDAY observed it (K9): `dispatched`,
    /// `verified` (only with an independent check), `partial`, `failed` or `unknown`; `None`
    /// for a tool that only reads and for a cycle that ran no action. Never read from
    /// `verified`, which only says a tool returned.
    pub effect: Option<String>,
    /// What the independent check that made `effect` `verified` looked at, in words.
    pub effect_proof: Option<String>,
    /// Why the goal action ultimately failed, when [`Self::recoverable`] — the
    /// final tool error (never a reconstruction).
    pub failed_reason: Option<String>,
    /// The last world state FRIDAY observed before giving up (S5-B) — the
    /// reality a follow-up goal can re-enter from instead of starting cold.
    pub last_observed_state: Option<WorldState>,
    /// How many real sensor observations the Observe phase folded into the
    /// world state this cycle (S6). `0` when no observer is attached or
    /// nothing observable fired — never a guessed count.
    pub observations_folded: usize,
}

/// Resolves once `flag` is set. The setter stores the flag and then rings `wake`
/// (`notify_waiters`); the waiter registers for the ring before it reads the flag, so a
/// stop is never missed and nothing polls (K5).
pub async fn wait_until_set(flag: &AtomicBool, wake: &Notify) {
    loop {
        let rung = wake.notified();
        tokio::pin!(rung);
        rung.as_mut().enable();
        if flag.load(Ordering::SeqCst) {
            return;
        }
        rung.await;
    }
}

/// Record a control stop on a report: which stop fired and the elapsed time.
/// Shared by the cycle's control checkpoints so a cancelled/paused cycle
/// returns the same well-formed shape from every phase.
fn mark_stopped(report: &mut ExecutiveReport, started_ms: u64, stop: ControlStop) {
    report.cancelled = stop == ControlStop::Cancelled;
    report.paused = stop == ControlStop::Paused;
    report.duration_ms = chrono::Utc::now().timestamp_millis() as u64 - started_ms;
}

/// The Executive — orchestrates the cognitive cycle.
///
/// The Executive does not implement planning, execution, or learning.
/// It **coordinates** existing components in the correct order.
///
/// ```text
/// Blackboard
///     │
///     ▼
/// Observe
///     │
///     ▼
/// Attend (AttentionManager → FocusTarget)
///     │
///     ▼
/// Investigate (M7 evidence gate — what must the goal know before acting?)
///     │
///     ▼
/// Plan (Planning → PlanEvaluator → RankedPlan)
///     │
///     ▼
/// Simulate (Simulator → SimulationResult)
///     │
///     ▼
/// Execute (GoalEngine → GoalReport)
///     │
///     ▼
/// Verify (Verification → VerifiedResult)
///     │
///     ▼
/// Reflect (ReflectionEngine → Insight)
///     │
///     ▼
/// Consolidate (EpisodeStore)
///     │
///     ▼
/// Learn (SemanticMemory → Knowledge/Policies)
///     │
///     ▼
/// Blackboard (updated)
/// ```
pub struct Executive {
    phase: ExecutivePhase,
    planner: Planning,
    /// Decides what a goal requires knowing before planning (M7). The
    /// executive runs investigation on every focused goal and hands the plan
    /// to `PlanningContext` so the planner can gate execution on evidence.
    investigation_engine: InvestigationEngine,
    evaluator: PlanEvaluator,
    simulator: DefaultSimulator,
    goal_engine: GoalEngine,
    verification: Verification,
    /// Evidence verification (MasterPlan #6): the concrete `EvidenceVerifier`
    /// that gates the blended research body behind the frozen `Verifier` seam.
    evidence_verification: EvidenceVerifier,
    semantic_memory: SemanticMemory,
    episode_store: EpisodeStore,
    /// The gate between experience and episodic memory (Phase 1b): every
    /// episode must clear importance/novelty/reliability/evidence gates to be
    /// stored; sensitive episodes are held for human confirmation.
    admission: MemoryAdmissionController,
    attention_manager: AttentionManager,
    /// Tick counter.
    cycle_count: u64,
    /// Human-control flags (S3): the runner flips these on `task.cancel` /
    /// `task.pause`, and the cycle checks them cooperatively at phase/action
    /// boundaries. Both are `Arc<AtomicBool>` so the runner holds its own
    /// clones while the cycle awaits inside the executive lock.
    abort: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    /// Woken when either flag is set (K5), so a stop ends what the cycle awaits at once
    /// instead of at the next boundary. One per runner: one request runs at a time.
    wake: Arc<Notify>,
    /// The laptop observation seam (S6): an optional [`Observer`] that polls
    /// the real sensor loop during the Observe phase and folds what it sees
    /// into the blackboard's WorldState. `None` = the exact pre-S6 behavior.
    observer: Option<Observer>,
    /// How many tool calls the final dispatch check has let through for the request that
    /// is running (K6), when the runner has one: a failure tagged `pre_dispatch` while
    /// that count rose during the attempt is at least `dispatched`.
    dispatch_marks: Option<Arc<dyn Fn() -> u32 + Send + Sync>>,
}

impl Executive {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn cycle(&mut self, workspace: &Arc<CognitiveBlackboard>) -> ExecutiveReport {
        let started_ms = chrono::Utc::now().timestamp_millis() as u64;
        let mut report = ExecutiveReport::default();
        self.cycle_count += 1;

        self.phase = ExecutivePhase::Observe;
        report.phases_completed.push(ExecutivePhase::Observe);
        workspace.push_thought("executive: observing workspace");

        // S6: the laptop path perceives the machine. Poll the attached sensor
        // loop and fold real observations into the existing WorldState, then
        // surface each observable change as an attention item. No observer
        // attached → the exact pre-S6 behavior.
        if let Some(observer) = &mut self.observer {
            let events = observer.poll().await;
            if !events.is_empty() {
                let current = workspace.get_world_state().unwrap_or_default();
                let (updated, descriptions) = fold_observation(current, &events);
                report.observations_folded = descriptions.len();
                workspace.set_world_state(updated);
                workspace.push_thought(format!(
                    "executive: observed {} change(s) from sensors",
                    report.observations_folded
                ));
                for description in descriptions {
                    self.attention_manager.add(AttentionItem::new(
                        AttentionItemKind::Observation,
                        description,
                        AttentionScore::builder()
                            .importance(0.5)
                            .urgency(0.4)
                            .novelty(0.5)
                            .build(),
                    ));
                }
            }
        }

        if let Some(world) = workspace.get_world_state() {
            if world.confidence < Confidence::medium() {
                let item = AttentionItem::new(
                    AttentionItemKind::Observation,
                    "world state confidence is low",
                    AttentionScore::builder()
                        .importance(0.5)
                        .urgency(0.4)
                        .confidence(world.confidence.into())
                        .build(),
                );
                self.attention_manager.add(item);
            }
        }

        if let Some(episode) = workspace.get_current_episode() {
            if episode.is_complete() {
                workspace
                    .push_thought("executive: previous episode complete, ready to consolidate");
            }
        }

        self.phase = ExecutivePhase::Attend;
        report.phases_completed.push(ExecutivePhase::Attend);

        self.attention_manager.decay_novelty();
        workspace.set_attention(
            self.attention_manager
                .ranked()
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
        );

        let focus_item = self.attention_manager.focus();
        let focus_target = match &focus_item {
            Some(item) => {
                workspace.push_thought(format!("executive: focusing on: {}", item.description));
                match &item.kind {
                    AttentionItemKind::Goal => FocusTarget::Goal(item.id.clone()),
                    AttentionItemKind::Observation => {
                        FocusTarget::Observation(item.description.clone())
                    }
                    AttentionItemKind::Belief => FocusTarget::Observation(item.description.clone()),
                    _ => FocusTarget::Planning,
                }
            }
            None => FocusTarget::Idle,
        };

        // M7: the evidence gate is its own cycle phase — think before acting.
        // Resolve the focused goal and run investigation before planning. Only
        // Goal/Observation targets enter the phase (Idle and continuing states
        // have nothing to investigate), so the audit trail records the gate
        // exactly when it fires.
        let focus = match &focus_target {
            FocusTarget::Goal(goal_id) => {
                self.phase = ExecutivePhase::Investigate;
                report.phases_completed.push(ExecutivePhase::Investigate);
                // The focus target carries the attention item's id; resolve the
                // real goal text from the workspace (the item's description) so
                // investigation and planning see the goal, not a uuid.
                let goal = workspace
                    .get_active_goal()
                    .or_else(|| {
                        workspace
                            .get_attention()
                            .into_iter()
                            .find(|i| i.id == *goal_id)
                            .map(|i| Goal::new(i.description))
                    })
                    .unwrap_or_else(|| Goal::new(goal_id.clone()));
                let investigation = self.investigate_or_stop(&goal, workspace).await;
                investigation.map(|i| (goal, i))
            }
            FocusTarget::Observation(desc) => {
                self.phase = ExecutivePhase::Investigate;
                report.phases_completed.push(ExecutivePhase::Investigate);
                let goal = Goal::new(desc.clone());
                workspace.set_active_goal(goal.clone());
                let investigation = self.investigate_or_stop(&goal, workspace).await;
                investigation.map(|i| (goal, i))
            }
            _ => None,
        };

        // Human control: a cancel/pause that arrived during investigation stops
        // the cycle before anything is planned or executed — no plan, no
        // simulated future, no action. The report records the stop and the
        // phases actually completed (never a terminal episode).
        if let Some(stop) = self.control_stop() {
            self.phase = ExecutivePhase::Idle;
            workspace.clear_execution();
            mark_stopped(&mut report, started_ms, stop);
            return report;
        }

        self.phase = ExecutivePhase::Plan;
        report.phases_completed.push(ExecutivePhase::Plan);

        // The third element is the planning segment of the cognitive trace
        // (investigation → chosen plan); the GoalEngine's execution nodes are
        // merged in later so the full trace reads top-down.
        let (goal, plan, planning_trace) = match &focus_target {
            FocusTarget::Idle => {
                self.phase = ExecutivePhase::Idle;
                workspace.push_thought("executive: no focus target, idling");
                report.phases_completed.push(ExecutivePhase::Idle);
                report.duration_ms = chrono::Utc::now().timestamp_millis() as u64 - started_ms;
                return report;
            }
            // Goal carries the attention-item id, Observation the raw text —
            // both resolve to a real goal + evidence gate, so they share one
            // investigate → plan path.
            FocusTarget::Goal(desc) | FocusTarget::Observation(desc) => {
                workspace.push_thought(format!("executive: planning for: {desc}"));
                let (goal, investigation) =
                    focus.expect("goal/observation focus always investigates");
                let world = workspace.get_world_state().unwrap_or_default();
                // S7: feed the cycle's consolidated learning into planning —
                // the promoted policies from semantic memory. The relevance
                // gate in the planner decides which (if any) actually compete,
                // so a workflow learned for one task can never hijack another.
                let ctx = PlanningContext::new(goal.clone())
                    .with_investigation(investigation)
                    .with_policies(self.semantic_memory.knowledge().to_vec());
                report.policies_applied = self.planner.qualifying_policy_count(&ctx);
                let candidates = self.planner.think(&ctx);
                let ranked = self.evaluator.evaluate(&candidates, &world);

                let plan = ranked.plan.clone();
                let planning_trace = match &ctx.investigation {
                    InvestigationResult::Complete(inv) => {
                        Some(self.planning_trace(&goal, inv, &ranked))
                    }
                    _ => None,
                };
                workspace.set_active_plan(plan.clone());
                workspace.push_thought(format!(
                    "executive: plan created: {} (score: {:.2})",
                    plan.strategy, ranked.score
                ));
                (goal, Some(plan), planning_trace)
            }
            _ => {
                workspace.push_thought("executive: continuing current cognitive state");
                let goal = workspace
                    .get_active_goal()
                    .unwrap_or_else(|| Goal::new("continue"));
                let plan = workspace.get_active_plan();
                (goal, plan, None)
            }
        };

        self.phase = ExecutivePhase::Simulate;
        report.phases_completed.push(ExecutivePhase::Simulate);

        let simulation_result = if let Some(ref p) = plan {
            let world = workspace.get_world_state().unwrap_or_default();
            let sim_result = self.simulator.simulate(p, &world);
            workspace.set_predictions(vec![sim_result.clone()]);
            workspace.push_thought(format!(
                "executive: simulation {} (confidence: {:.2}, risks: {})",
                if sim_result.feasible {
                    "feasible"
                } else {
                    "infeasible"
                },
                sim_result.confidence,
                sim_result.risks.len(),
            ));
            Some(sim_result)
        } else {
            None
        };

        self.phase = ExecutivePhase::Execute;
        report.phases_completed.push(ExecutivePhase::Execute);

        // A fresh cycle never inherits a previous cycle's evidence trail: only
        // the evidence-gated path below publishes one, so a direct-plan cycle
        // (or a self-contained goal) leaves the workspace slot empty.
        workspace.clear_evidence_trail();

        let goal_report = if let (Some(g), Some(ref p)) = (Some(&goal), &plan) {
            if let Some(sim) = &simulation_result {
                if !sim.feasible {
                    workspace.push_thought("executive: skipping execution — simulation infeasible");
                    None
                } else if p.source == PlanSource::Investigation {
                    // M7 evidence-gated plan: EVERY evidence action executes
                    // through the evidence lifecycle — each carries its own
                    // Prepared → Observed → Verified | Failed trail — then the
                    // goal's own action executes as the main result. The trail
                    // is published to the report and the workspace.
                    let mut evidence_trail = EvidenceTrail {
                        goal: g.description.clone(),
                        records: Vec::new(),
                    };
                    let mut merged_nodes: Vec<TraceNode> = Vec::new();
                    if let Some(t) = &planning_trace {
                        merged_nodes.extend(t.nodes.iter().cloned());
                    }
                    let mut main_report: Option<GoalReport> = None;
                    // Raw outputs of every evidence action (MasterPlan #6):
                    // blended into one `Evidence[]` and verified below.
                    let mut evidence_outputs: Vec<String> = Vec::new();

                    for (step, action) in p.actions.iter().enumerate() {
                        // Human control checkpoint: a cancel/pause that landed
                        // during a previous action stops the run HERE — no
                        // further evidence or goal actions execute.
                        if let Some(stop) = self.control_stop() {
                            workspace.push_thought(format!(
                                "executive: {stop} by human — skipping remaining actions"
                            ));
                            break;
                        }
                        workspace
                            .push_thought(format!("executive: executing: {}", action.instruction));
                        if is_evidence_action(action) {
                            let expectation = Expectation::success(&action.instruction);
                            let exec_ctx = ExecutionContext::for_goal(&g.id);
                            let gr = self
                                .goal_engine
                                .execute(g, action, &expectation, &exec_ctx)
                                .await;
                            merged_nodes.extend(gr.cognitive_trace.nodes.iter().cloned());
                            // An evidence action — record its own lifecycle.
                            // is_evidence_action guarantees the parse succeeds.
                            let (channel, _verb) = parse_evidence_id(&action.instruction)
                                .expect("evidence action carries a parseable id");
                            evidence_trail.records.push(EvidenceActionRecord {
                                step,
                                instruction: action.instruction.clone(),
                                capability: action.capability.to_string(),
                                channel,
                                execution_state: gr.execution_state,
                                verified: gr.verification.verified,
                                independent: gr.verification.independent(),
                                tool_success: gr.verification.tool_success,
                                duration_ms: gr.trace.duration_ms(),
                            });
                            // Keep the observed output for the blended body —
                            // only a genuinely succeeded tool's raw output;
                            // `execution_output()` would fall back to the goal
                            // description for a failed tool, and the goal text
                            // is not evidence.
                            if gr.verification.tool_success {
                                if let Some(tr) = &gr.execution_result {
                                    evidence_outputs.push(tr.output.clone());
                                }
                            }
                        } else {
                            // The goal's own action — the main execution result,
                            // running through the same bounded in-cycle recovery
                            // seam as a direct plan (S5).
                            let (main_gr, main_nodes) = self
                                .execute_action_with_recovery(
                                    g,
                                    action,
                                    p.max_retries,
                                    workspace,
                                    &mut report,
                                )
                                .await;
                            merged_nodes.extend(main_nodes);
                            main_report = Some(main_gr);
                        }
                    }

                    report.evidence_trail = evidence_trail.clone();
                    workspace.set_evidence_trail(evidence_trail);

                    // Evidence pipeline (MasterPlan #6): blend every evidence
                    // action's observed output into one research body and
                    // verify it behind the frozen `Verifier` seam — AnyDoc +
                    // Web → Evidence[] → Verification. The verified body
                    // rides the episode into episodic memory (Consolidate).
                    if !evidence_outputs.is_empty() {
                        let set = EvidenceSet::from_outputs(&g.description, &evidence_outputs);
                        if !set.is_empty() {
                            let action = Action::single(
                                "verify research evidence",
                                Capability::Custom("evidence.verify".into()),
                                &g.id,
                            );
                            let body = serde_json::to_string(&set.items)
                                .unwrap_or_else(|_| "[]".to_string());
                            let result = ToolResult::success(body);
                            let verified = self.evidence_verification.verify(&action, &result);
                            report.evidence = Some(EvidenceBody { set, verified });
                            workspace.push_thought(format!(
                                "executive: blended {} evidence items across {} (verified={})",
                                report.evidence.as_ref().map(|b| b.set.len()).unwrap_or(0),
                                report
                                    .evidence
                                    .as_ref()
                                    .map(|b| b.set.channels().join(", "))
                                    .unwrap_or_default(),
                                report
                                    .evidence
                                    .as_ref()
                                    .map(|b| b.verified.verified)
                                    .unwrap_or(false)
                            ));
                        }
                    }

                    if let Some(gr) = &main_report {
                        // The canonical result is the raw output the tool
                        // produced (Observed) — `execution_result` — never the
                        // goal description or a reconstruction from metadata.
                        // The captured result is present on every real run; the
                        // fallback is purely defensive for hand-built reports.
                        let tool_result =
                            gr.execution_result.clone().unwrap_or_else(|| ToolResult {
                                success: gr.success(),
                                output: gr.execution_output(),
                                error: if gr.success() {
                                    None
                                } else {
                                    Some(gr.outcome.context.clone())
                                },
                                duration_ms: gr.trace.duration_ms(),
                                metadata: serde_json::json!({}),
                            });
                        workspace.set_execution(tool_result.clone());
                        report.result = Some(
                            GoalResult::from_tool_result(&tool_result).with_tool(gr.tool.clone()),
                        );
                        report.effect =
                            effect_of(&tool_result, &gr.verification).map(str::to_string);
                        report.effect_proof = effect_proof(&gr.verification);
                        // Full trail top-down: investigation → chosen plan →
                        // every evidence action's lifecycle → the goal action.
                        let mut trace = CognitiveTrace::new(&g.id);
                        trace.nodes = merged_nodes;
                        workspace.set_current_trace(trace);

                        workspace.push_thought(format!(
                            "executive: verified (verified={}, confidence={:.2})",
                            gr.verification.verified,
                            gr.verification.confidence.value()
                        ));
                        report.plan_executed = true;
                    }
                    main_report
                } else if let Some(action) = p.actions.first() {
                    workspace.push_thought(format!("executive: executing: {}", action.instruction));

                    let (gr, exec_nodes) = self
                        .execute_action_with_recovery(
                            g,
                            action,
                            p.max_retries,
                            workspace,
                            &mut report,
                        )
                        .await;

                    let tool_result = gr.execution_result.clone().unwrap_or_else(|| ToolResult {
                        success: gr.success(),
                        output: gr.execution_output(),
                        error: if gr.success() {
                            None
                        } else {
                            Some(gr.outcome.context.clone())
                        },
                        duration_ms: gr.trace.duration_ms(),
                        metadata: serde_json::json!({}),
                    });
                    workspace.set_execution(tool_result.clone());
                    report.result =
                        Some(GoalResult::from_tool_result(&tool_result).with_tool(gr.tool.clone()));
                    report.effect = effect_of(&tool_result, &gr.verification).map(str::to_string);
                    report.effect_proof = effect_proof(&gr.verification);
                    // Surface the full decision trail top-down: investigation →
                    // chosen plan (from this cycle) followed by the GoalEngine's
                    // execution → verification → reflection nodes.
                    let mut trace = planning_trace
                        .clone()
                        .unwrap_or_else(|| CognitiveTrace::new(&g.id));
                    trace.nodes.extend(exec_nodes);
                    workspace.set_current_trace(trace);

                    workspace.push_thought(format!(
                        "executive: verified (verified={}, confidence={:.2})",
                        gr.verification.verified,
                        gr.verification.confidence.value()
                    ));

                    report.plan_executed = true;
                    Some(gr)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        // Even when execution is skipped (e.g. simulation judged the plan
        // infeasible), the planning decision itself must stay inspectable.
        if goal_report.is_none() {
            if let Some(trace) = planning_trace {
                workspace.set_current_trace(trace);
            }
        }

        // Human control: a cancel/pause that arrived during execution stops the
        // cycle here — the report records exactly what ran before the stop
        // (partial evidence trail, phases), and the cycle skips verification,
        // reflection, consolidation and learning. A cancelled goal produces no
        // terminal episode; the runner publishes `goal.cancelled`/`goal.paused`.
        if let Some(stop) = self.control_stop() {
            self.phase = ExecutivePhase::Idle;
            workspace.clear_execution();
            mark_stopped(&mut report, started_ms, stop);
            return report;
        }

        self.phase = ExecutivePhase::Verify;
        report.phases_completed.push(ExecutivePhase::Verify);

        if goal_report.is_some() {
            if let Some(ref p) = plan {
                if let Some(action) = p.actions.first() {
                    let tool_result = ToolResult::success("verify ok");
                    let verified = self.verification.verify(action, &tool_result);
                    workspace.push_thought(format!(
                        "executive: verification {} ({} checks)",
                        if verified.verified {
                            "passed"
                        } else {
                            "failed"
                        },
                        verified.checks.len()
                    ));
                }
            }
        }

        self.phase = ExecutivePhase::Reflect;
        report.phases_completed.push(ExecutivePhase::Reflect);

        if let Some(ref gr) = goal_report {
            // S7: reflect from what ACTUALLY happened. The GoalEngine already
            // produced real, KnowledgeEngine-backed insights during execution
            // (`GoalReport.insights`) — prefer the strongest one. Never
            // fabricate a reflection from a hardcoded knowledge record: a
            // cycle that learns from an invented reflection would be learning
            // from fiction. When a goal produced no insight, no reflection is
            // recorded (the episode keeps the honest empty string).
            if let Some(insight) = gr.insights.iter().max_by(|a, b| {
                a.confidence
                    .partial_cmp(&b.confidence)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) {
                workspace.push_thought(format!(
                    "executive: reflection — {} (confidence: {:.2})",
                    insight.statement, insight.confidence
                ));
                workspace.set_reflection(insight.statement.clone());
            }
        }

        self.phase = ExecutivePhase::Consolidate;
        report.phases_completed.push(ExecutivePhase::Consolidate);

        let world_before = workspace.get_world_state().unwrap_or_default();
        let world_after = workspace.get_world_state().unwrap_or_default();
        // MasterPlan #6: an evidence-gated plan with a blended research body
        // consolidates the EVIDENCE — its execution result is the blended
        // Evidence[], its verification is the evidence verification, tagged
        // `research`. The admission gate below still decides what enters
        // episodic memory. Plans without evidence keep the generic episode.
        let episode = match &report.evidence {
            Some(body) if !body.set.is_empty() => evidence_episode(goal, &body.set, &body.verified)
                // Preserve the same surfaces the generic path carries — the
                // plan and reflection are part of the episodic record and feed
                // the admission sensitivity scan.
                .with_plan(plan.clone().unwrap_or(Plan::from_action(
                    Action::single("no-op", Capability::ExecuteCommand, "default"),
                    "fallback",
                )))
                .with_reflection(workspace.get_reflection().unwrap_or_default())
                .with_world_before(world_before)
                .with_world_after(world_after),
            _ => {
                let ver = goal_report.as_ref().map(|gr| &gr.verification);
                CognitiveEpisode::begin(goal)
                    .with_world_before(world_before)
                    .with_plan(plan.clone().unwrap_or(Plan::from_action(
                        Action::single("no-op", Capability::ExecuteCommand, "default"),
                        "fallback",
                    )))
                    .with_execution_result(ToolResult::success("completed"))
                    .with_verification(VerifiedResult {
                        verified: ver.is_some_and(|v| v.verified),
                        tool_success: ver.is_some_and(|v| v.tool_success),
                        checks: ver.map_or(vec![], |v| v.checks.clone()),
                        confidence: ver.map_or(Confidence::low(), |v| v.confidence),
                    })
                    .with_reflection(workspace.get_reflection().unwrap_or_default())
                    .with_world_after(world_after)
                    .finish(if goal_report.as_ref().is_some_and(|gr| gr.success()) {
                        EpisodeOutcome::Success
                    } else {
                        EpisodeOutcome::Failure
                    })
            }
        };

        // Phase 1b admission gate: nothing enters episodic memory without
        // clearing importance / novelty / reliability / evidence (and no
        // sensitive episode is ever silently stored — it is held for a human).
        let (verdict, signal) = self.admission.admit(&episode, &self.episode_store);
        report.admission_verdict = Some(verdict.clone());
        report.admission_signal = Some(signal);
        match verdict {
            AdmissionVerdict::Store => {
                self.episode_store.store(episode.clone());
                workspace.set_current_episode(episode);
                report.episode_stored = true;
                workspace.push_thought("executive: episode admitted to episodic memory");
            }
            AdmissionVerdict::Reject(reason) => {
                report.episode_stored = false;
                workspace.push_thought(format!("executive: episode rejected — {reason}"));
            }
            AdmissionVerdict::Pending(reason) => {
                let held_id = self.admission.hold(episode, reason);
                // Surface the held episode's handle so the runner can offer a
                // `task.approve` path for it (S3).
                report.held_episode_id = Some(held_id);
                report.episode_stored = false;
                workspace.push_thought(format!(
                    "executive: episode held for human confirmation — {reason}"
                ));
            }
        }

        self.phase = ExecutivePhase::Learn;
        report.phases_completed.push(ExecutivePhase::Learn);

        let learning_result = self.semantic_memory.process_episodes(&self.episode_store);
        report.patterns_promoted = learning_result.patterns_promoted;
        // S7 receipt: how much consolidated knowledge the cycle now holds.
        report.policies_derived = self.semantic_memory.knowledge_count();
        if learning_result.patterns_promoted > 0 {
            workspace.push_thought(format!(
                "executive: learned {} new patterns, {} policies proposed",
                learning_result.patterns_detected, learning_result.policies_proposed,
            ));
        }

        self.phase = ExecutivePhase::Idle;
        workspace.clear_execution();

        report.duration_ms = chrono::Utc::now().timestamp_millis() as u64 - started_ms;
        report
    }

    // ── Accessors ────────────────────────────────────────────────

    pub fn phase(&self) -> ExecutivePhase {
        self.phase
    }

    pub fn cycle_count(&self) -> u64 {
        self.cycle_count
    }

    pub fn episode_store(&self) -> &EpisodeStore {
        &self.episode_store
    }

    pub fn episode_store_mut(&mut self) -> &mut EpisodeStore {
        &mut self.episode_store
    }

    pub fn admission(&self) -> &MemoryAdmissionController {
        &self.admission
    }

    pub fn admission_mut(&mut self) -> &mut MemoryAdmissionController {
        &mut self.admission
    }

    /// The wake the runner rings after it sets either flag (K5): what the cycle awaits
    /// (the model's investigation) ends then, not at the next boundary.
    pub fn wake_token(&self) -> Arc<Notify> {
        self.wake.clone()
    }

    /// The investigation, or `None` when a cancel or pause arrives while it is awaited:
    /// the request is dropped (the prompt, if it was sent, was sent) and the checkpoint
    /// after it ends the cycle as cancelled or paused.
    async fn investigate_or_stop(
        &self,
        goal: &Goal,
        workspace: &Arc<CognitiveBlackboard>,
    ) -> Option<friday_investigation::InvestigationResult> {
        tokio::select! {
            r = self.investigate_for(goal, workspace) => Some(r),
            _ = async {
                tokio::select! {
                    _ = wait_until_set(&self.abort, &self.wake) => {}
                    _ = wait_until_set(&self.pause, &self.wake) => {}
                }
            } => None,
        }
    }

    /// A clone of the cancellation flag — the runner flips it on `task.cancel`.
    /// The cycle checks it at phase/action boundaries and stops cooperatively.
    pub fn abort_token(&self) -> Arc<AtomicBool> {
        self.abort.clone()
    }

    /// A clone of the pause flag — the runner flips it on `task.pause`.
    pub fn pause_token(&self) -> Arc<AtomicBool> {
        self.pause.clone()
    }

    /// Cancel the current cycle: the next phase/action boundary stops it and
    /// the report records `cancelled = true`. Safe to call while the cycle is
    /// not running (the next cycle picks it up — the runner clears both flags
    /// when a goal starts).
    pub fn cancel(&self) {
        self.abort.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }

    /// Pause the current cycle: same cooperative stop as [`Self::cancel`],
    /// reported as `paused = true`.
    pub fn pause(&self) {
        self.pause.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }

    /// Clear the pause flag so a paused cycle may run again.
    pub fn resume(&self) {
        self.pause.store(false, Ordering::SeqCst);
    }

    /// Whether a human control stop is pending at this checkpoint.
    fn control_stop(&self) -> Option<ControlStop> {
        if self.abort.load(Ordering::SeqCst) {
            Some(ControlStop::Cancelled)
        } else if self.pause.load(Ordering::SeqCst) {
            Some(ControlStop::Paused)
        } else {
            None
        }
    }

    /// Human approves a held episode (admission `Pending`) into episodic
    /// memory. `Err` when no episode is held under that id — the runner
    /// publishes nothing for a miss.
    pub fn approve_pending(&mut self, id: &str) -> Result<(), String> {
        self.admission.approve(id, &mut self.episode_store)
    }

    pub fn semantic_memory(&self) -> &SemanticMemory {
        &self.semantic_memory
    }

    pub fn attention_manager(&self) -> &AttentionManager {
        &self.attention_manager
    }

    pub fn attention_manager_mut(&mut self) -> &mut AttentionManager {
        &mut self.attention_manager
    }

    /// In-cycle recovery seam (S5): execute the goal's own action, and when it
    /// fails unexpectedly (tool or verification), **re-observe reality**, then
    /// re-execute and re-verify — up to the plan's `max_retries` bound. Every
    /// attempt's execution → verification → reflection nodes stay in the audit
    /// trail, joined by a [`TraceNodeKind::Recovery`] re-observation per retry.
    /// The report records how many attempts ran, whether the goal recovered,
    /// and — when the bound was exhausted — that it is `recoverable`, why it
    /// failed, and the last observed world state.
    ///
    /// Structural failures are never retried: when no tool resolved for the
    /// capability the registry decision is final. A human control stop landing
    /// mid-recovery halts further retries so the cycle can stop cooperatively.
    async fn execute_action_with_recovery(
        &self,
        g: &Goal,
        action: &Action,
        max_retries: u32,
        workspace: &CognitiveBlackboard,
        report: &mut ExecutiveReport,
    ) -> (GoalReport, Vec<TraceNode>) {
        let expectation = Expectation::success(&action.instruction);
        let exec_ctx = ExecutionContext::for_goal(&g.id);
        let mut nodes: Vec<TraceNode> = Vec::new();
        let mut attempt: u32 = 0;
        let current: Option<GoalReport>;
        let mut stopped = false;
        let mut withheld: Option<DispatchClass> = None;

        loop {
            attempt += 1;
            let marks_before = self.dispatch_marks.as_ref().map(|m| m());
            let gr = self
                .goal_engine
                .execute(g, action, &expectation, &exec_ctx)
                .await;
            nodes.extend(gr.cognitive_trace.nodes.iter().cloned());
            report.recovery_attempts = attempt;

            let structural = gr.tool.is_empty();
            // A tool can say its failure is final: it stopped on purpose (the
            // screen changed under a click) and a second attempt would act on
            // the screen as it is now, not as the person meant.
            let final_failure = failure_is_final(&gr);
            if structural || gr.success() {
                current = Some(gr);
                break;
            }
            // A failure the tool ended on purpose is not retried either, but the report
            // still says when it may already have acted.
            if final_failure {
                let class = failure_class(&gr);
                if !class.retryable() {
                    withheld = Some(class);
                }
                current = Some(gr);
                break;
            }
            // Only a failure that proves nothing happened (nothing sent, or a tool that only
            // reads) is run again. A timeout, an adapter error or an untagged failure never
            // proves that; a second attempt could act twice (K7).
            let mut class = failure_class(&gr);
            // The final dispatch check let a call through during this attempt: whatever the
            // tool says, it is not a failure that proves nothing happened.
            let marked = matches!(
                (&self.dispatch_marks, marks_before),
                (Some(now), Some(before)) if now() > before
            );
            if marked && class == DispatchClass::PreDispatch {
                class = DispatchClass::Dispatched;
            }
            if !class.retryable() {
                withheld = Some(class);
                current = Some(gr);
                break;
            }
            if attempt > max_retries {
                current = Some(gr);
                break;
            }

            // About to retry: a cancel/pause that landed during the failed
            // attempt halts further retries — no re-observe, no re-execute.
            // The post-Execute checkpoint reports the cooperative stop.
            if self.control_stop().is_some() {
                stopped = true;
                current = Some(gr);
                break;
            }

            // Re-observe reality before the next attempt: snapshot the current
            // world state and record the recovery decision in the audit trail.
            let observed = workspace.get_world_state();
            report.last_observed_state = observed.clone();
            workspace.push_thought(format!(
                "executive: recovery — re-observing before retry {attempt}/{max_retries}"
            ));
            nodes.push(
                TraceNode::new(
                    TraceNodeKind::Recovery,
                    serde_json::json!({
                        "attempt": attempt,
                        "outcome_kind": format!("{:?}", gr.outcome.kind),
                        "tool_success": gr.verification.tool_success,
                        "verified": gr.verification.verified,
                        "error": gr
                            .execution_result
                            .as_ref()
                            .and_then(|r| r.error.clone())
                            .unwrap_or_else(|| gr.outcome.context.clone()),
                    }),
                    serde_json::json!({
                        "decision": "retry",
                        "observed_state": observed,
                    }),
                )
                .with_world_state(workspace.get_world_state().unwrap_or_default()),
            );
        }

        let gr = current.expect("one attempt always ran");
        report.recovered = report.recovery_attempts > 1 && gr.success();
        report.retry_withheld = withheld.map(|c| c.as_str().to_string());
        report.recoverable = !stopped
            && withheld.is_none()
            && !gr.tool.is_empty()
            && !gr.success()
            && !failure_is_final(&gr)
            && max_retries > 0;
        if report.recoverable {
            report.failed_reason = Some(
                gr.execution_result
                    .as_ref()
                    .and_then(|r| r.error.clone())
                    .unwrap_or_else(|| gr.outcome.context.clone()),
            );
            // The last observed state at exhaustion — the reality FRIDAY saw
            // before giving up.
            report.last_observed_state = workspace.get_world_state();
        }
        (gr, nodes)
    }

    /// Build the planning segment of the cognitive trace: an Investigation
    /// node (what the goal required knowing first, with the evidence channels)
    /// and a Planning node (the chosen plan's source and score). The
    /// GoalEngine's execution nodes are appended by the caller, so the full
    /// trace reads investigation → planning → execution → verification →
    /// reflection.
    fn planning_trace(
        &self,
        goal: &Goal,
        investigation: &friday_investigation::InvestigationPlan,
        ranked: &RankedPlan,
    ) -> CognitiveTrace {
        let now = chrono::Utc::now().timestamp_millis() as u64;
        let mut trace = CognitiveTrace::new(&goal.id);

        let channels: Vec<&str> = investigation
            .requirements
            .iter()
            .map(|r| r.channel.label())
            .collect();
        let mean_confidence = if investigation.requirements.is_empty() {
            0.0
        } else {
            investigation
                .requirements
                .iter()
                .map(|r| r.confidence)
                .sum::<f32>()
                / investigation.requirements.len() as f32
        };

        let mut investigation_node = TraceNode::new(
            TraceNodeKind::Investigation,
            serde_json::json!({ "goal": goal.description }),
            serde_json::json!({
                "self_contained": !investigation.needs_investigation(),
                "requirement_count": investigation.requirements.len(),
                "channels": channels,
            }),
        )
        .with_timing(now, now);
        // Confidence only carries meaning when requirements exist.
        investigation_node.confidence = if investigation.requirements.is_empty() {
            None
        } else {
            Some(mean_confidence.clamp(0.0, 1.0))
        };
        trace.push(investigation_node);

        let plan_node = TraceNode::new(
            TraceNodeKind::Planning,
            serde_json::json!({ "candidate_count": ranked.all_candidates.len() + 1 }),
            serde_json::json!({
                "source": format!("{:?}", ranked.plan.source),
                "strategy": ranked.plan.strategy,
                "score": ranked.score,
            }),
        )
        .with_confidence(ranked.score)
        .with_timing(now, now);
        trace.push(plan_node);

        trace
    }

    /// Run investigation for a goal and narrate the outcome (M7). Shared by
    /// both focus branches so the "think before acting" story stays consistent.
    /// Returns the always-present [`InvestigationResult`] so the planning
    /// context never carries an `Option`. Async because the strategy seam is
    /// async (an LLM-backed strategy is a drop-in for the deterministic
    /// heuristic).
    async fn investigate_for(
        &self,
        goal: &Goal,
        workspace: &Arc<CognitiveBlackboard>,
    ) -> friday_investigation::InvestigationResult {
        let investigation = self
            .investigation_engine
            .investigate(&goal.description)
            .await;
        let result = InvestigationResult::Complete(investigation);
        // Publish the gate outcome to the workspace so observers (the bridge's
        // live InvestigationGraph, audits) read the exact plan that gated
        // planning — never a re-derivation from the goal string.
        if let InvestigationResult::Complete(plan) = &result {
            workspace.set_investigation(goal.description.clone(), plan.clone());
        }
        if result.needs_investigation() {
            workspace.push_thought(format!(
                "executive: investigation required before planning: {}",
                result.describe()
            ));
        } else {
            // `Skipped`/`Failed` cannot originate from today's engine (the
            // heuristic always produces a plan; the LLM strategy falls back to
            // it), but the narration covers them so a future strategy that
            // can genuinely skip or fail stays observable.
            let note = match &result {
                InvestigationResult::Complete(_) => {
                    "executive: no investigation required — goal is self-contained".to_string()
                }
                InvestigationResult::Skipped => "executive: investigation skipped".to_string(),
                InvestigationResult::Failed { reason } => {
                    format!("executive: investigation failed: {reason}")
                }
            };
            workspace.push_thought(note);
        }
        result
    }

    /// Swap the investigation strategy (e.g. an LLM-backed engine whose model
    /// derives the requirements and the heuristic catches failures). Defaults
    /// to the deterministic heuristic.
    pub fn with_investigation_engine(mut self, engine: InvestigationEngine) -> Self {
        self.investigation_engine = engine;
        self
    }

    /// Attach a durable memory journal. The journal's history is replayed into
    /// the episode store at startup and every admitted episode is persisted to
    /// it, so memory survives process restarts (S2 memory write + recall).
    pub fn with_episode_journal(mut self, journal: Arc<crate::journal::MemoryJournal>) -> Self {
        self.episode_store = EpisodeStore::with_journal(journal);
        self
    }

    /// Attach the laptop observation seam (S6): the Executive polls the
    /// observer's sensor loop during the Observe phase and folds what it sees
    /// into the blackboard's WorldState, surfacing each change as an attention
    /// item. Default: no observer — cycles observe exactly as before.
    pub fn with_observer(mut self, observer: Observer) -> Self {
        self.observer = Some(observer);
        self
    }

    /// Give the Executive the dispatch count of the request it runs (K6), so a failure a
    /// tool called `pre_dispatch` is not tried again when the check saw it act.
    pub fn with_dispatch_marks(mut self, marks: Arc<dyn Fn() -> u32 + Send + Sync>) -> Self {
        self.dispatch_marks = Some(marks);
        self
    }

    /// Register a tool with the executive's goal engine.
    pub fn register_tool(&mut self, tool: Box<dyn Tool>) {
        self.goal_engine.registry.register(tool);
    }

    /// Every registered tool (the registry test of K7 walks them to prove each has a class).
    pub fn tools(&self) -> impl Iterator<Item = &dyn Tool> {
        self.goal_engine.registry.tools()
    }

    /// The tool a planned action would run, without running it (what the
    /// registry resolves for it, evidence channels first).
    pub fn tool_for(&self, action: &Action) -> Option<&dyn Tool> {
        self.goal_engine.registry.resolve_action(action)
    }

    /// Manually inject a goal into the attention queue.
    pub fn add_goal(&mut self, description: impl Into<String>, importance: f32) {
        let goal = Goal::new(description);
        let item = AttentionItem::new(
            AttentionItemKind::Goal,
            goal.description.clone(),
            AttentionScore::builder()
                .importance(importance)
                .urgency(0.5)
                .build(),
        );
        self.attention_manager.add(item);
    }

    /// Directly set an observation in the attention queue.
    pub fn add_observation(&mut self, description: impl Into<String>, importance: f32) {
        let item = AttentionItem::new(
            AttentionItemKind::Observation,
            description,
            AttentionScore::builder()
                .importance(importance)
                .novelty(0.8)
                .build(),
        );
        self.attention_manager.add(item);
    }
}

impl Default for Executive {
    fn default() -> Self {
        Self {
            phase: ExecutivePhase::Idle,
            planner: Planning::new(),
            investigation_engine: InvestigationEngine::heuristic(),
            evaluator: PlanEvaluator::new(),
            simulator: DefaultSimulator::new(),
            goal_engine: GoalEngine::new()
                .with_registry(ToolRegistry::new())
                .with_verification(Verification::new()),
            verification: Verification::new(),
            evidence_verification: EvidenceVerifier::new(),
            semantic_memory: SemanticMemory::new(),
            episode_store: EpisodeStore::new(),
            admission: MemoryAdmissionController::new(),
            attention_manager: AttentionManager::new(),
            cycle_count: 0,
            abort: Arc::new(AtomicBool::new(false)),
            pause: Arc::new(AtomicBool::new(false)),
            wake: Arc::new(Notify::new()),
            observer: None,
            dispatch_marks: None,
        }
    }
}

/// What a failed attempt proves about whether it acted: the class its tool tagged
/// (`metadata.dispatch`), `uncertain` when none did.
fn failure_class(gr: &GoalReport) -> DispatchClass {
    gr.execution_result
        .as_ref()
        .and_then(|r| r.dispatch())
        .unwrap_or(DispatchClass::Uncertain)
}

/// Whether the tool said its failure is final (`metadata.final`): a second
/// attempt must not run.
fn failure_is_final(gr: &GoalReport) -> bool {
    gr.execution_result
        .as_ref()
        .is_some_and(|r| r.metadata.get("final").and_then(|v| v.as_bool()) == Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AdmissionReason, ExecutionState, GoalResultKind, MockTool, PlanSource, WorldState,
    };
    use async_trait::async_trait;
    use std::sync::Mutex;
    use tokio::sync::{oneshot, watch};

    /// A test tool whose execution parks until the test releases the gate, so a
    /// test can deterministically land a cancel WHILE the action is "running" —
    /// proving the cooperative checkpoint stops the cycle mid-execution.
    struct GatedTool {
        capabilities: Vec<Capability>,
        began: Mutex<Option<oneshot::Sender<()>>>,
        gate_rx: watch::Receiver<bool>,
    }

    #[async_trait]
    impl Tool for GatedTool {
        fn name(&self) -> &str {
            "gated"
        }
        fn description(&self) -> &str {
            "test gate tool"
        }
        fn capabilities(&self) -> Vec<Capability> {
            self.capabilities.clone()
        }
        async fn execute(&self, _action: &Action, _context: &ExecutionContext) -> ToolResult {
            if let Some(sender) = self.began.lock().unwrap().take() {
                let _ = sender.send(());
            }
            if !*self.gate_rx.borrow() {
                let mut rx = self.gate_rx.clone();
                let _ = rx.changed().await;
            }
            ToolResult::success("gated output")
        }
    }

    #[tokio::test]
    async fn executive_investigates_before_planning_and_executes_evidence() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("web", "search results").with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        // The legacy infer_capability classifies the goal as execute_command
        // ("Rust" contains "run") — give the world that tool too so the
        // evidence-gated plan is fully feasible.
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::ReadFile)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into())),
        );

        // "Search the web for the latest Rust async docs" fires web (1.0) and
        // docs (0.6) → the evidence-gated plan must win and its first action
        // (gather evidence: web) must actually execute.
        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        let plan = workspace.get_active_plan().expect("a plan was produced");
        assert_eq!(
            plan.source,
            PlanSource::Investigation,
            "evidence-gated plan should win: {}",
            plan.strategy
        );
        assert!(
            plan.actions[0].instruction.contains("web.search"),
            "first action gathers web evidence: {}",
            plan.actions[0].instruction
        );
        assert!(
            report.plan_executed,
            "the evidence action executed — thoughts: {:?} predictions: {:?}",
            workspace.get_thoughts(),
            workspace.get_predictions()
        );
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("investigation required")),
            "executive narrated the investigation: {:?}",
            workspace.get_thoughts()
        );
    }

    #[tokio::test]
    async fn goal_branch_investigates_the_real_goal_description() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        // `add_goal` never sets the active goal — the Goal branch must resolve
        // the real description from the attention item, not the item's uuid.
        executive.add_goal("Search the web for the latest Rust async docs", 0.9);
        let _report = executive.cycle(&workspace).await;

        let plan = workspace.get_active_plan().expect("a plan was produced");
        assert_eq!(
            plan.source,
            PlanSource::Investigation,
            "goal branch must investigate the real description, not the attention id: {}",
            plan.strategy
        );
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("investigation required")),
            "{:?}",
            workspace.get_thoughts()
        );
    }

    #[tokio::test]
    async fn investigate_phase_is_recorded_in_the_audit_trail_for_goals() {
        // The evidence gate is its own cycle phase: a goal that requires
        // evidence records `Investigate` in phases_completed, before Plan.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        assert!(
            report
                .phases_completed
                .contains(&ExecutivePhase::Investigate),
            "evidence goal must record the Investigate phase: {:?}",
            report.phases_completed
        );
        let inv_idx = report
            .phases_completed
            .iter()
            .position(|p| *p == ExecutivePhase::Investigate)
            .unwrap();
        let plan_idx = report
            .phases_completed
            .iter()
            .position(|p| *p == ExecutivePhase::Plan)
            .unwrap();
        assert!(inv_idx < plan_idx, "investigate precedes plan");

        // The cognitive trace carries the Investigation node for the gate.
        let trace = workspace.get_current_trace().expect("trace was recorded");
        assert!(
            trace
                .nodes
                .iter()
                .any(|n| n.kind == TraceNodeKind::Investigation),
            "trace must carry the Investigation node"
        );
    }

    #[tokio::test]
    async fn workspace_records_the_investigation_snapshot_for_evidence_goals() {
        // The evidence gate is published to the workspace: the same plan that
        // gated planning is what the bridge renders as the live graph.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.add_goal("Search the web for the latest Rust async docs", 0.9);
        let _report = executive.cycle(&workspace).await;

        let snap = workspace
            .get_investigation()
            .expect("the executive must record its investigation decision");
        assert_eq!(snap.goal, "Search the web for the latest Rust async docs");
        assert!(snap.plan.needs_investigation(), "web + docs required");
        let channels: Vec<&str> = snap.plan.channels().iter().map(|c| c.label()).collect();
        assert!(channels.contains(&"web"), "web branch: {channels:?}");
    }

    #[tokio::test]
    async fn workspace_records_an_empty_plan_for_self_contained_goals() {
        // A self-contained goal still records its gate: empty plan, so the
        // rendered graph is `plan → execute` (no investigate phase).
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.add_goal("Open notepad and start writing a note", 0.9);
        let _report = executive.cycle(&workspace).await;

        let snap = workspace
            .get_investigation()
            .expect("the executive must record its investigation decision");
        assert_eq!(snap.goal, "Open notepad and start writing a note");
        assert!(
            !snap.plan.needs_investigation(),
            "self-contained goal has no evidence branches"
        );
    }

    #[tokio::test]
    async fn investigate_phase_is_absent_for_idle_cycles() {
        // An idle cycle has nothing to investigate — the phase must not be
        // recorded (the audit trail never claims a gate that did not fire).
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        let report = executive.cycle(&workspace).await;

        assert!(
            !report
                .phases_completed
                .contains(&ExecutivePhase::Investigate),
            "idle cycles must not record the Investigate phase: {:?}",
            report.phases_completed
        );
        // The cycle's early return must still land on Idle — the internal
        // phase must never be left claiming "plan" after an idle cycle.
        assert_eq!(
            executive.phase(),
            ExecutivePhase::Idle,
            "idle cycle must end in the Idle phase"
        );
    }

    #[tokio::test]
    async fn observe_folds_sensor_events_into_world_state_and_attention() {
        // S6-A (kernel): a real sensor loop attached to the Executive must —
        // through one Observe phase — land the observation in the blackboard
        // WorldState and surface it as an attention item. The sensor is a real
        // SensorLoop/MockSensor; only the platform sensor is mocked.
        let workspace = CognitiveBlackboard::new();
        workspace.set_world_state(WorldState::new().with_tool(Capability::ReadFile));

        let mut loop_ = friday_sensors::SensorLoop::new();
        loop_.add(Box::new(friday_sensors::MockSensor::new(
            "mock_screen",
            vec![friday_cognitive::WorkspaceEvent::new(
                friday_cognitive::workspace::Topic::Screen,
                serde_json::json!({
                    "title": "Terminal",
                    "process": "terminal",
                    "change": "content",
                }),
            )],
        )));

        let mut executive = Executive::new().with_observer(Observer::new(loop_));
        let report = executive.cycle(&workspace).await;

        assert_eq!(
            report.observations_folded, 1,
            "the Executive must report exactly the observations it folded"
        );
        let world = workspace.get_world_state().expect("world state");
        assert_eq!(
            world.variables["screen"]["process"], "terminal",
            "the folded screen observation must reach the WorldState"
        );
        assert!(
            world.has_tool(&Capability::ReadFile),
            "folding observations must never drop existing world capabilities"
        );

        let attention = workspace.get_attention();
        assert!(
            attention.iter().any(|i| {
                i.kind == AttentionItemKind::Observation && i.description.contains("terminal")
            }),
            "the observed screen change must surface as an attention item: {:?}",
            attention
        );
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("observed 1 change")),
            "the cycle must narrate the observation it consumed"
        );
    }

    #[tokio::test]
    async fn cycle_without_observer_is_unchanged() {
        // Regression: no observer → no observation, no invented variables, no
        // ghost attention item. The pre-S6 cycle behavior is exactly preserved.
        let workspace = CognitiveBlackboard::new();
        workspace.set_world_state(WorldState::new().with_tool(Capability::ReadFile));

        let mut executive = Executive::new();
        let report = executive.cycle(&workspace).await;

        assert_eq!(report.observations_folded, 0);
        let world = workspace.get_world_state().expect("world state");
        assert!(
            world.variables.is_empty(),
            "no observer must inject no variables"
        );
        let attention = workspace.get_attention();
        assert!(
            attention.iter().all(|i| {
                !i.description.contains("screen:") && !i.description.contains("window focus:")
            }),
            "no observer must surface no sensor-derived attention item: {:?}",
            attention
        );
    }

    #[tokio::test]
    async fn executive_skips_investigation_for_self_contained_goals() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.add_observation("Open notepad", 0.9);
        let _report = executive.cycle(&workspace).await;

        let plan = workspace.get_active_plan().expect("a plan was produced");
        assert_ne!(plan.source, PlanSource::Investigation);
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("no investigation required")),
            "{:?}",
            workspace.get_thoughts()
        );
    }

    #[tokio::test]
    async fn cognitive_trace_surfaces_investigation_and_planning_decision() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("web", "search results").with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::ReadFile)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into())),
        );

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let _report = executive.cycle(&workspace).await;

        let trace = workspace.get_current_trace().expect("trace was recorded");
        let kinds: Vec<TraceNodeKind> = trace.nodes.iter().map(|n| n.kind.clone()).collect();
        assert!(kinds.contains(&TraceNodeKind::Investigation), "{kinds:?}");
        assert!(kinds.contains(&TraceNodeKind::Planning), "{kinds:?}");

        // Investigation precedes execution in the trace.
        let inv_idx = trace
            .nodes
            .iter()
            .position(|n| n.kind == TraceNodeKind::Investigation)
            .expect("investigation node");
        let exec_idx = trace
            .nodes
            .iter()
            .position(|n| n.kind == TraceNodeKind::Execution)
            .expect("execution node");
        assert!(inv_idx < exec_idx, "investigation precedes execution");

        // The investigation node records the required channels (strongest
        // first): "Search the web for the latest Rust async docs" fires web
        // and docs heuristically.
        let inv = &trace.nodes[inv_idx];
        assert_eq!(inv.output["requirement_count"], serde_json::json!(2));
        assert_eq!(inv.output["channels"][0], serde_json::json!("web"));
        assert_eq!(inv.output["channels"][1], serde_json::json!("docs"));

        // The planning node records the chosen source.
        let plan_idx = trace
            .nodes
            .iter()
            .position(|n| n.kind == TraceNodeKind::Planning)
            .expect("planning node");
        assert_eq!(
            trace.nodes[plan_idx].output["source"],
            serde_json::json!("Investigation")
        );
    }

    #[tokio::test]
    async fn evidence_plan_runs_every_evidence_action_with_its_own_trail() {
        // A two-channel evidence plan (web + docs) must execute BOTH evidence
        // actions — each carrying its own Prepared → Observed → Verified trail
        // — and then the goal's own action.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("web", "search results").with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::ReadFile)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into())),
        );

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        // Every evidence action ran with its own verified trail.
        let trail = &report.evidence_trail;
        assert_eq!(
            trail.records.len(),
            2,
            "both evidence channels ran: {trail:?}"
        );
        assert!(trail.all_verified(), "both verified: {trail:?}");
        let channels: Vec<&str> = trail.records.iter().map(|r| r.channel.as_str()).collect();
        assert!(channels.contains(&"web"), "channels: {channels:?}");
        assert!(channels.contains(&"docs"), "channels: {channels:?}");
        assert!(
            trail
                .records
                .iter()
                .all(|r| r.execution_state == ExecutionState::Verified),
            "every evidence action verified: {trail:?}"
        );

        // The trail is published to the workspace (bridge observability).
        let published = workspace.get_evidence_trail().expect("published trail");
        assert_eq!(published.records.len(), 2);
        assert_eq!(
            published.goal,
            "Search the web for the latest Rust async docs"
        );

        // The goal's own action still executed.
        assert!(report.plan_executed);

        // The merged trace carries BOTH evidence actions' lifecycle nodes
        // (execution → verification per evidence action), not just the first.
        let trace = workspace.get_current_trace().expect("trace");
        let evidence_execs: Vec<_> = trace
            .nodes
            .iter()
            .filter(|n| {
                n.kind == TraceNodeKind::Execution
                    && n.input["instruction"]
                        .as_str()
                        .map(|s| s.starts_with("gather evidence"))
                        .unwrap_or(false)
            })
            .collect();
        assert_eq!(evidence_execs.len(), 2, "two evidence executions in trace");
        // Both evidence actions ended verified in their own trace nodes.
        for node in evidence_execs {
            assert_eq!(node.output["state"], serde_json::json!("observed"));
        }
        let evidence_verifies: Vec<_> = trace
            .nodes
            .iter()
            .filter(|n| n.kind == TraceNodeKind::Verification)
            .collect();
        assert!(
            evidence_verifies.len() >= 2,
            "verification per evidence action"
        );
    }

    #[tokio::test]
    async fn failed_evidence_action_is_recorded_as_failed_not_verified() {
        // One evidence channel fails: its trail record must say Failed (the
        // evidence lifecycle never claims verified on a failed tool), while the
        // healthy channel and the goal action still run.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::failure("web", "search engine unreachable").with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::ReadFile)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into())),
        );

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        let trail = &report.evidence_trail;
        assert_eq!(trail.records.len(), 2);
        assert!(!trail.all_verified(), "web failed: {trail:?}");
        assert_eq!(trail.verified_count(), 1, "only docs verified: {trail:?}");
        let web = trail
            .records
            .iter()
            .find(|r| r.channel == "web")
            .expect("web record");
        assert_eq!(web.execution_state, ExecutionState::Failed);
        assert!(!web.verified);
        assert!(!web.tool_success);
        let docs = trail
            .records
            .iter()
            .find(|r| r.channel == "docs")
            .expect("docs record");
        assert_eq!(docs.execution_state, ExecutionState::Verified);
    }

    #[tokio::test]
    async fn direct_plan_has_empty_evidence_trail() {
        // A goal with no evidence requirements takes the direct plan — no
        // evidence actions, so the trail must be empty (never a phantom
        // "no channels verified" trail).
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.add_observation("Open notepad and write a note", 0.9);
        let report = executive.cycle(&workspace).await;

        assert!(report.evidence_trail.is_empty());
        assert!(workspace.get_evidence_trail().is_none());
    }

    #[tokio::test]
    async fn direct_plan_after_evidence_plan_clears_the_stale_trail() {
        // A direct-plan cycle must not render the *previous* goal's evidence
        // trail: the workspace slot is cleared at the start of every Execute
        // phase and only republished by the evidence-gated path.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("web", "search results").with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::ReadFile)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into())),
        );

        // Cycle 1: evidence-gated (web + docs fire) → trail published.
        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let _r1 = executive.cycle(&workspace).await;
        assert!(
            workspace.get_evidence_trail().is_some(),
            "evidence cycle publishes a trail"
        );

        // Cycle 2: self-contained goal → the stale trail must be gone.
        executive.add_observation("Open notepad", 0.9);
        let r2 = executive.cycle(&workspace).await;
        assert!(r2.evidence_trail.is_empty());
        assert!(
            workspace.get_evidence_trail().is_none(),
            "direct cycle must not render the previous goal's evidence trail"
        );
    }

    #[tokio::test]
    async fn sensitive_episode_is_held_pending_not_stored() {
        // Phase 1b admission gate: an episode whose goal carries sensitive
        // content never enters episodic memory — it is held on the controller
        // for a human to approve or reject.
        let workspace = CognitiveBlackboard::new();
        let mut exec = Executive::new();
        exec.add_goal("rotate my api_key and reset the password", 0.9);
        let report = exec.cycle(&workspace).await;

        assert_eq!(
            report.admission_verdict,
            Some(AdmissionVerdict::Pending(AdmissionReason::Sensitive)),
            "sensitive episode must be held, not stored"
        );
        assert!(
            !report.episode_stored,
            "held episode is not reported as stored"
        );
        assert_eq!(exec.admission().pending_count(), 1);
        assert!(
            workspace.get_current_episode().is_none(),
            "held episode is not published as the current (stored) episode"
        );
        // The signal behind the verdict is recorded for audit.
        let signal = report.admission_signal.expect("signal recorded");
        assert!(
            signal.sensitivity >= exec.admission().sensitivity_pending_at,
            "sensitivity forced the hold: {signal:?}"
        );
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("held for human confirmation")),
            "executive narrated the hold: {:?}",
            workspace.get_thoughts()
        );
    }

    #[tokio::test]
    async fn rejected_episode_is_not_stored_but_verdict_is_recorded() {
        // A cycle whose execution failed verification produces an unreliable
        // episode: the gate rejects it (no memory pollution), but the report
        // still records the verdict + signal so the decision is auditable.
        let workspace = CognitiveBlackboard::new();
        let mut exec = Executive::new();
        // No tools registered → execution fails → unreliable episode.
        exec.add_goal("flaky unverified step", 0.9);
        let report = exec.cycle(&workspace).await;

        let verdict = report
            .admission_verdict
            .expect("admission verdict recorded");
        assert!(
            matches!(verdict, AdmissionVerdict::Reject(_)),
            "unverified episode must be rejected: {verdict}"
        );
        assert!(!report.episode_stored);
        assert!(exec.episode_store().count() == 0);
        assert!(report.admission_signal.is_some());
    }

    /// A tool that fails the first `fail_times` calls (recording a "partial
    /// side effect") then succeeds — the deterministic shape of a transient,
    /// recoverable failure (S5-A).
    struct FlakyTool {
        capabilities: Vec<Capability>,
        calls: Mutex<u32>,
        fail_times: u32,
    }

    impl FlakyTool {
        fn new(fail_times: u32, capabilities: Vec<Capability>) -> Self {
            Self {
                capabilities,
                calls: Mutex::new(0),
                fail_times,
            }
        }
    }

    #[async_trait]
    impl Tool for FlakyTool {
        fn name(&self) -> &str {
            "flaky"
        }
        fn description(&self) -> &str {
            "test tool that fails transiently then succeeds"
        }
        fn capabilities(&self) -> Vec<Capability> {
            self.capabilities.clone()
        }
        fn dispatch_class(&self, _action: &Action) -> Option<DispatchClass> {
            Some(DispatchClass::ReadOnly)
        }
        async fn execute(&self, _action: &Action, _context: &ExecutionContext) -> ToolResult {
            let mut calls = self.calls.lock().unwrap();
            *calls += 1;
            if *calls <= self.fail_times {
                ToolResult::error("transient failure after partial side effect")
            } else {
                ToolResult::success("done after retry")
            }
        }
    }

    /// S5-A (kernel level): the goal's action fails once after a partial side
    /// effect, the Executive re-observes reality, retries, verifies, and marks
    /// the goal `recovered` — FRIDAY does not blindly repeat the original
    /// action nor fail it; the re-observation is part of the audit trail.
    #[tokio::test]
    async fn goal_action_recovers_after_a_transient_failure() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(FlakyTool::new(
            1,
            vec![Capability::Custom("windows.open".into())],
        )));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );

        executive.add_goal("Open notepad", 0.9);
        let report = executive.cycle(&workspace).await;

        assert!(report.plan_executed, "the goal action ran");
        assert!(
            report.recovered,
            "recovered after re-observe + retry: attempts={} result={:?}",
            report.recovery_attempts, report.result
        );
        assert_eq!(report.recovery_attempts, 2, "fail once, succeed once");
        assert!(!report.recoverable, "no exhaustion on a recovered goal");
        assert_eq!(
            report.result.as_ref().map(|r| r.success),
            Some(true),
            "the retried execution succeeded"
        );
        // The re-observation is in the audit trail, not just the outcome.
        let trace = workspace.get_current_trace().expect("trace published");
        assert!(
            trace
                .nodes
                .iter()
                .any(|n| n.kind == TraceNodeKind::Recovery),
            "a Recovery node records the retry: {:?}",
            trace.nodes.iter().map(|n| &n.kind).collect::<Vec<_>>()
        );
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("recovery — re-observing")),
            "the executive narrated the re-observation: {:?}",
            workspace.get_thoughts()
        );
    }

    /// K7: a failure the tool ended on purpose is not retried, and when it had already acted
    /// the report says so; one that sent nothing says nothing.
    #[tokio::test]
    async fn a_final_failure_after_the_tool_acted_is_reported_as_withheld() {
        for (class, expect) in [
            (DispatchClass::Partial, Some("partial")),
            (DispatchClass::PreDispatch, None),
        ] {
            struct FinalTagged(DispatchClass);
            #[async_trait]
            impl Tool for FinalTagged {
                fn name(&self) -> &str {
                    "final-tagged"
                }
                fn description(&self) -> &str {
                    "stops on purpose"
                }
                fn capabilities(&self) -> Vec<Capability> {
                    vec![Capability::Custom("windows.open".into())]
                }
                async fn execute(&self, _a: &Action, _c: &ExecutionContext) -> ToolResult {
                    let mut r = ToolResult::error("stopped").with_dispatch(self.0);
                    r.metadata["final"] = serde_json::json!(true);
                    r
                }
            }
            let workspace = CognitiveBlackboard::new();
            let mut executive = Executive::new();
            executive.register_tool(Box::new(FinalTagged(class)));
            workspace.set_world_state(
                WorldState::new().with_tool(Capability::Custom("windows.open".into())),
            );
            executive.add_goal("Open notepad", 0.9);
            let report = executive.cycle(&workspace).await;
            assert_eq!(report.recovery_attempts, 1);
            assert_eq!(report.retry_withheld.as_deref(), expect, "{class:?}");
            assert!(!report.recoverable);
        }
    }

    /// A tool can say its failure is final (it stopped on purpose): the recovery
    /// loop then runs it once, and the goal is not marked retryable.
    #[tokio::test]
    async fn a_final_failure_is_not_retried() {
        struct Final(Arc<Mutex<u32>>);
        #[async_trait]
        impl Tool for Final {
            fn name(&self) -> &str {
                "final"
            }
            fn description(&self) -> &str {
                "stops on purpose"
            }
            fn capabilities(&self) -> Vec<Capability> {
                vec![Capability::Custom("windows.open".into())]
            }
            async fn execute(&self, _a: &Action, _c: &ExecutionContext) -> ToolResult {
                *self.0.lock().unwrap() += 1;
                let mut r = ToolResult::error("the screen changed, so I stopped");
                r.metadata = serde_json::json!({ "final": true });
                r
            }
        }
        let runs = Arc::new(Mutex::new(0));
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(Final(runs.clone())));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );
        executive.add_goal("Open notepad", 0.9);
        let report = executive.cycle(&workspace).await;
        assert_eq!(*runs.lock().unwrap(), 1, "one attempt, no retry");
        assert_eq!(report.recovery_attempts, 1);
        assert!(!report.recoverable);
        assert!(!report.result.as_ref().unwrap().success);
    }

    /// S5-B (kernel level): a tool that fails every attempt — the recovery loop
    /// hits its hard ceiling (1 + max_retries total attempts), the goal fails,
    /// and the report carries the recovery evidence: why it failed, how many
    /// attempts ran, and the last observed world state.
    #[tokio::test]
    async fn goal_action_exhausts_recovery_and_fails_recoverable() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::failure("windows", "host unreachable")
                .with_dispatch(DispatchClass::PreDispatch)
                .with_capabilities(vec![Capability::Custom("windows.open".into())]),
        ));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );

        executive.add_goal("Open notepad", 0.9);
        let report = executive.cycle(&workspace).await;

        assert!(report.plan_executed, "the goal action ran");
        assert!(
            report.recoverable,
            "exhausted recovery is a retryable failure: attempts={}",
            report.recovery_attempts
        );
        assert_eq!(
            report.recovery_attempts,
            1 + crate::DEFAULT_RECOVERY_MAX_ATTEMPTS,
            "one initial attempt plus the bounded retries"
        );
        let reason = report.failed_reason.as_deref().expect("failed_reason set");
        assert!(
            reason.contains("host unreachable"),
            "failed_reason is the final tool error, not a reconstruction: {reason}"
        );
        assert!(
            report.last_observed_state.is_some(),
            "the last observed state rides the report for a follow-up goal"
        );
        assert_eq!(
            report.result.as_ref().map(|r| r.success),
            Some(false),
            "the goal action ultimately failed"
        );
        assert!(!report.recovered, "an exhausted goal never claims recovery");
    }

    /// A tool that counts its calls and always fails, tagged (or not) with a class.
    struct Counting {
        calls: Arc<Mutex<u32>>,
        class: Option<DispatchClass>,
        /// Tags the result itself instead of leaving it to the tool's declared class.
        tag_result: bool,
    }

    #[async_trait]
    impl Tool for Counting {
        fn name(&self) -> &str {
            "counting"
        }
        fn description(&self) -> &str {
            "acts, then fails"
        }
        fn capabilities(&self) -> Vec<Capability> {
            vec![Capability::Custom("windows.open".into())]
        }
        fn dispatch_class(&self, _a: &Action) -> Option<DispatchClass> {
            if self.tag_result {
                None
            } else {
                self.class
            }
        }
        async fn execute(&self, _a: &Action, _c: &ExecutionContext) -> ToolResult {
            *self.calls.lock().unwrap() += 1;
            let r = ToolResult::error("it broke after it acted");
            match (self.tag_result, self.class) {
                (true, Some(c)) => r.with_dispatch(c),
                _ => r,
            }
        }
    }

    /// Runs one cycle for a tool that always fails; returns how many times it ran.
    async fn run_failing(class: Option<DispatchClass>, tag_result: bool) -> (u32, ExecutiveReport) {
        let calls = Arc::new(Mutex::new(0));
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(Counting {
            calls: calls.clone(),
            class,
            tag_result,
        }));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );
        executive.add_goal("Open notepad", 0.9);
        let report = executive.cycle(&workspace).await;
        let n = *calls.lock().unwrap();
        (n, report)
    }

    /// A tool that returns a prepared result, tagged (or not) with a class.
    struct Fixed(ToolResult, Option<DispatchClass>);

    #[async_trait]
    impl Tool for Fixed {
        fn name(&self) -> &str {
            "fixed"
        }
        fn description(&self) -> &str {
            "returns what it was given"
        }
        fn capabilities(&self) -> Vec<Capability> {
            vec![Capability::Custom("windows.open".into())]
        }
        fn dispatch_class(&self, _a: &Action) -> Option<DispatchClass> {
            self.1
        }
        async fn execute(&self, _a: &Action, _c: &ExecutionContext) -> ToolResult {
            self.0.clone()
        }
    }

    async fn effect_of_run(result: ToolResult, class: Option<DispatchClass>) -> ExecutiveReport {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(Fixed(result, class)));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );
        executive.add_goal("Open notepad", 0.9);
        executive.cycle(&workspace).await
    }

    /// K9: what the goal's end says it did. A call that succeeded is `dispatched` (the
    /// tool's own say-so is not evidence), `verified` only with a check that passed, and a
    /// tool that only reads claims no effect at all.
    #[tokio::test]
    async fn the_effect_of_a_goal_action_is_dispatched_until_a_check_proves_it() {
        use DispatchClass::*;
        let ok = || ToolResult::success("launched");
        let report = effect_of_run(ok(), Some(Dispatched)).await;
        assert_eq!(report.effect.as_deref(), Some("dispatched"), "{report:?}");
        assert_eq!(report.effect_proof, None);
        assert!(
            report.result.as_ref().unwrap().success,
            "its state is unchanged"
        );

        let report = effect_of_run(
            ok().with_post_check("the window is in the list"),
            Some(Dispatched),
        )
        .await;
        assert_eq!(report.effect.as_deref(), Some("verified"));
        assert_eq!(
            report.effect_proof.as_deref(),
            Some("the window is in the list")
        );

        // A post-check the tool did not pass is never claimed: it says nothing.
        let report = effect_of_run(ok(), Some(ReadOnly)).await;
        assert_eq!(report.effect, None, "a read has no effect to claim");

        for (class, effect) in [
            (Some(Dispatched), "failed"),
            (Some(PreDispatch), "failed"),
            (Some(Partial), "partial"),
            (Some(Uncertain), "unknown"),
            (None, "unknown"),
        ] {
            let report = effect_of_run(ToolResult::error("it broke"), class).await;
            assert_eq!(report.effect.as_deref(), Some(effect), "{class:?}");
            assert_eq!(report.effect_proof, None);
        }
    }

    /// K7: a tool that acts and then errors runs once (it ran three times before), whatever
    /// class it says: dispatched, partial or uncertain.
    #[tokio::test]
    async fn a_failure_after_the_tool_acted_is_not_retried() {
        for class in [
            DispatchClass::Dispatched,
            DispatchClass::Partial,
            DispatchClass::Uncertain,
        ] {
            let (runs, report) = run_failing(Some(class), false).await;
            assert_eq!(runs, 1, "{class:?}: one call, no retry");
            assert_eq!(report.recovery_attempts, 1);
            assert!(!report.recoverable, "{class:?}: not offered as retryable");
            assert_eq!(
                report.retry_withheld.as_deref(),
                Some(class.as_str()),
                "the report says why it was not tried again"
            );
            assert!(!report.result.as_ref().unwrap().success);
        }
    }

    /// K7: a failure no tool classified is `uncertain`: one call.
    #[tokio::test]
    async fn an_untagged_failure_is_uncertain_and_runs_once() {
        let (runs, report) = run_failing(None, false).await;
        assert_eq!(runs, 1);
        assert_eq!(report.retry_withheld.as_deref(), Some("uncertain"));
        assert!(!report.recoverable);
    }

    /// K7: a failure that proves nothing happened, or that only read, is still tried again
    /// up to the bound; the result's own tag counts as much as the tool's declared class.
    #[tokio::test]
    async fn pre_dispatch_and_read_only_failures_are_retried_to_the_bound() {
        for class in [DispatchClass::PreDispatch, DispatchClass::ReadOnly] {
            for tag_result in [false, true] {
                let (runs, report) = run_failing(Some(class), tag_result).await;
                assert_eq!(
                    runs,
                    1 + crate::DEFAULT_RECOVERY_MAX_ATTEMPTS,
                    "{class:?} (tagged by the result: {tag_result}): one attempt plus the bound"
                );
                assert!(report.recoverable, "exhausted: a genuine retryable failure");
                assert_eq!(report.retry_withheld, None);
            }
        }
    }

    /// K7 with K6's mark: a failure a tool calls `pre_dispatch` is not retried when the
    /// final dispatch check let a call through during that attempt.
    #[tokio::test]
    async fn a_marked_dispatch_makes_a_pre_dispatch_failure_dispatched() {
        let marks = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let calls = Arc::new(Mutex::new(0));
        struct Marking(Arc<std::sync::atomic::AtomicU32>, Arc<Mutex<u32>>);
        #[async_trait]
        impl Tool for Marking {
            fn name(&self) -> &str {
                "marking"
            }
            fn description(&self) -> &str {
                "is let through, then says it did nothing"
            }
            fn capabilities(&self) -> Vec<Capability> {
                vec![Capability::Custom("windows.open".into())]
            }
            async fn execute(&self, _a: &Action, _c: &ExecutionContext) -> ToolResult {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                *self.1.lock().unwrap() += 1;
                ToolResult::error("nothing happened").with_dispatch(DispatchClass::PreDispatch)
            }
        }
        let workspace = CognitiveBlackboard::new();
        let seen = marks.clone();
        let mut executive = Executive::new().with_dispatch_marks(Arc::new(move || {
            seen.load(std::sync::atomic::Ordering::SeqCst)
        }));
        executive.register_tool(Box::new(Marking(marks, calls.clone())));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );
        executive.add_goal("Open notepad", 0.9);
        let report = executive.cycle(&workspace).await;
        assert_eq!(*calls.lock().unwrap(), 1, "one call");
        assert_eq!(report.retry_withheld.as_deref(), Some("dispatched"));
    }

    /// The class a tool puts on its own result wins over its declared default.
    #[tokio::test]
    async fn a_class_on_the_result_wins_over_the_tools_default() {
        struct Both;
        #[async_trait]
        impl Tool for Both {
            fn name(&self) -> &str {
                "both"
            }
            fn description(&self) -> &str {
                "reads by default, but this time it acted"
            }
            fn capabilities(&self) -> Vec<Capability> {
                vec![Capability::Custom("windows.open".into())]
            }
            fn dispatch_class(&self, _a: &Action) -> Option<DispatchClass> {
                Some(DispatchClass::ReadOnly)
            }
            async fn execute(&self, _a: &Action, _c: &ExecutionContext) -> ToolResult {
                ToolResult::error("x").with_dispatch(DispatchClass::Dispatched)
            }
        }
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(Both));
        workspace.set_world_state(
            WorldState::new().with_tool(Capability::Custom("windows.open".into())),
        );
        executive.add_goal("Open notepad", 0.9);
        let report = executive.cycle(&workspace).await;
        assert_eq!(report.recovery_attempts, 1);
        assert_eq!(report.retry_withheld.as_deref(), Some("dispatched"));
    }

    /// The LLM-backed strategy is a drop-in for the heuristic: the executive
    /// runs the model-derived requirements through the same plan → simulate →
    /// execute path, and the model-only channel reaches the plan.
    #[tokio::test]
    async fn llm_strategy_is_a_drop_in_and_model_channels_reach_the_plan() {
        use async_trait::async_trait;
        use friday_investigation::{InvestigationEngine, LlmStrategyClient};

        struct ScriptedLlmClient;
        #[async_trait]
        impl LlmStrategyClient for ScriptedLlmClient {
            async fn complete(&self, _prompt: &str) -> Result<String, String> {
                // `memory` would NOT fire for this goal heuristically — its
                // presence in the plan proves the model's judgment was used.
                Ok(r#"{"requirements":[
                    {"channel":"web","rationale":"search the web","confidence":1.0},
                    {"channel":"memory","rationale":"recall prior research","confidence":0.9}
                ]}"#
                .to_string())
            }
        }

        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new()
            .with_investigation_engine(InvestigationEngine::llm(Box::new(ScriptedLlmClient)));
        executive.register_tool(Box::new(
            MockTool::success("web", "search results")
                .with_capabilities(vec![Capability::SearchWeb]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("memory", "prior research").with_capabilities(vec![
                Capability::SearchMemory,
                Capability::Custom("memory.recall".into()),
            ]),
        ));
        // infer_capability classifies the goal's own action ("Rust" → the
        // legacy "run" heuristic) as execute_command — cover it for feasibility.
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::SearchMemory)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("memory.recall".into())),
        );

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        let plan = workspace.get_active_plan().expect("a plan was produced");
        assert_eq!(
            plan.source,
            PlanSource::Investigation,
            "model-derived plan should win: {}",
            plan.strategy
        );
        assert!(
            plan.actions[0].instruction.contains("web.search"),
            "strongest evidence first: {}",
            plan.actions[0].instruction
        );
        assert!(
            plan.actions
                .iter()
                .any(|a| a.instruction.contains("memory.recall")),
            "model-only channel reaches the plan: {:?}",
            plan.actions
                .iter()
                .map(|a| &a.instruction)
                .collect::<Vec<_>>()
        );
        assert!(
            report.plan_executed,
            "the evidence action executed — thoughts: {:?}",
            workspace.get_thoughts()
        );
    }

    // ── Evidence pipeline (MasterPlan #6): Web + Docs → Verify → Memory ──

    fn web_evidence_json() -> String {
        serde_json::json!({
            "query": "rust async docs",
            "evidence": [
                {
                    "source": "duckduckgo",
                    "title": "The Rust Book",
                    "url": "https://doc.rust-lang.org/book/",
                    "content": "Learn async Rust with the official book. This page is long enough to count as substance for the pipeline.",
                    "retrieved_at": "2026-08-10T00:00:00Z",
                    "confidence": 1.0,
                },
            ],
        })
        .to_string()
    }

    fn docs_evidence_json() -> String {
        serde_json::json!({
            "id": "d1",
            "source": "/repo/spec.md",
            "title": "spec",
            "mime_type": "text/markdown",
            "markdown": "# FRIDAY\nA trustworthy research pipeline with real content across the document body.",
            "metadata": {
                "filename": "spec.md",
                "size_bytes": 90,
                "format": "md",
                "parser": "passthrough",
                "chars": 70,
                "paragraphs": 2,
                "parsed_at_ms": 1_700_000_000_000u64,
            },
            "assets": [],
        })
        .to_string()
    }

    fn register_research_tools(executive: &mut Executive) {
        executive.register_tool(Box::new(
            MockTool::success("web", web_evidence_json()).with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", docs_evidence_json()).with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
    }

    fn research_world() -> WorldState {
        WorldState::new()
            .with_tool(Capability::SearchWeb)
            .with_tool(Capability::ReadFile)
            .with_tool(Capability::ExecuteCommand)
            .with_tool(Capability::Custom("web.search".into()))
            .with_tool(Capability::Custom("docs.search".into()))
    }

    #[tokio::test]
    async fn evidence_pipeline_blends_web_and_docs_into_verified_memory() {
        // The MasterPlan #6 acceptance: AnyDoc + Web → Evidence[] →
        // Verification → Memory. Both organs run as evidence actions; the
        // executive blends their outputs into one body, verifies it behind the
        // seam, and the verified episode enters episodic memory.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        register_research_tools(&mut executive);
        workspace.set_world_state(research_world());

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        // Every evidence action ran verified (as before).
        assert!(
            report.evidence_trail.all_verified(),
            "{trail:?}",
            trail = report.evidence_trail
        );
        // The blended body carries BOTH organs, channel-labeled.
        let body = report.evidence.expect("evidence body published");
        assert_eq!(body.set.len(), 2, "web + docs blended: {:?}", body.set);
        assert_eq!(body.set.channels(), vec!["web", "docs"]);
        assert!(body.verified.verified, "checks: {:?}", body.verified.checks);
        // Verified evidence reached episodic memory through the admission gate.
        assert!(report.episode_stored, "verified evidence must be admitted");
        let stored = executive.episode_store().recent(1);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].outcome, crate::EpisodeOutcome::Success);
        assert!(
            stored[0].tags.contains(&"research".to_string()),
            "evidence episode is tagged research: {:?}",
            stored[0].tags
        );
    }

    #[tokio::test]
    async fn unparseable_evidence_yields_no_blended_evidence_body() {
        // An evidence tool that returns garbage (not parseable evidence) is
        // recorded in the trail as tool-success but the blended body is empty
        // → no evidence body is published (nothing to verify or persist as
        // research evidence).
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("web", "search results").with_capabilities(vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(research_world());

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);
        let report = executive.cycle(&workspace).await;

        assert!(
            report.evidence.is_none(),
            "garbage evidence output yields no evidence body"
        );
        assert!(
            report.evidence_trail.all_verified(),
            "tool-level success still verified (nothing to gate)"
        );
    }

    // ── S7 learning reuse ─────────────────────────────────────────

    /// Seed `count` completed multi-step `ExecuteCommand → ReadFile` episodes
    /// directly into the executive's episodic memory (bypassing the admission
    /// gate — these are historical memory, the S7 kernel's prerequisite).
    fn seed_workflow_episodes(executive: &mut Executive, count: usize) {
        let plan = Plan::from_actions(
            vec![
                Action::step("build", Capability::ExecuteCommand, "seed", 0, 2),
                Action::step("read output", Capability::ReadFile, "seed", 1, 2),
            ],
            "build then read",
            PlanSource::Direct,
        );
        for _ in 0..count {
            let episode = CognitiveEpisode::begin(Goal::new("build then read the output"))
                .with_plan(plan.clone())
                .with_execution_result(ToolResult::success("done"))
                .with_verification(VerifiedResult {
                    verified: true,
                    tool_success: true,
                    checks: vec![],
                    confidence: Confidence::high(),
                })
                .finish(EpisodeOutcome::Success);
            executive.episode_store.store(episode);
        }
    }

    #[tokio::test]
    async fn learning_closes_the_loop_into_policy_driven_planning() {
        // S7-A reuse: episodes → promoted Sequence policy → a LATER matching
        // goal plans PolicyDriven through the live cycle. Cycle 1 can't use a
        // policy (planning precedes that cycle's Learn); cycle 2 can.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("terminal", "Build complete")
                .with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("reader", "read the output")
                .with_capabilities(vec![Capability::ReadFile]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::ReadFile),
        );

        // 3 completed multi-step episodes sharing the ExecuteCommand → ReadFile
        // transition (>= default min_support of 3) so the workflow promotes.
        seed_workflow_episodes(&mut executive, 3);

        // Cycle 1: planning runs BEFORE this cycle's Learn → no policy applies
        // yet; the promotion lands in `policies_derived`.
        executive.add_observation("cargo build", 0.9);
        let report1 = executive.cycle(&workspace).await;
        assert_eq!(
            report1.policies_applied, 0,
            "no policy existed before cycle 1's Learn"
        );
        assert!(
            report1.patterns_promoted >= 1,
            "seeded episodes must promote a pattern"
        );
        assert!(
            report1.policies_derived >= 1,
            "cycle 1 consolidated learning"
        );

        // Cycle 2, same goal: the ExecuteCommand → ReadFile sequence policy is
        // now eligible (the goal classifies as ExecuteCommand) and its plan wins
        // the ranking, executes, and verifies.
        executive.add_observation("cargo build", 0.9);
        let report2 = executive.cycle(&workspace).await;
        assert!(
            report2.policies_applied >= 1,
            "learned policy reached planning: {report2:?}"
        );
        assert!(report2.plan_executed, "the policy-driven plan executed");
        let plan2 = workspace.get_active_plan().expect("cycle 2 chose a plan");
        assert_eq!(plan2.source, PlanSource::PolicyDriven, "{plan2:?}");
        assert_eq!(plan2.actions.len(), 2);
        assert_eq!(plan2.actions[0].capability, Capability::ExecuteCommand);
        assert_eq!(plan2.actions[1].capability, Capability::ReadFile);
    }

    #[tokio::test]
    async fn unrelated_goal_is_not_hijacked_by_a_learned_policy() {
        // S7-A guard (mandatory): a workflow learned for one capability must
        // NOT compete for a goal of a different capability — otherwise learned
        // behavior becomes an accidental global override.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("writer", "wrote the note")
                .with_capabilities(vec![Capability::WriteFile]),
        ));
        workspace.set_world_state(WorldState::new().with_tool(Capability::WriteFile));

        // Promote an ExecuteCommand → ReadFile workflow policy via seed memory.
        seed_workflow_episodes(&mut executive, 3);

        // Cycle 1 (unrelated WriteFile goal): Learn still runs and promotes the
        // seeded workflow → `policies_derived` receipt fills.
        executive.add_observation("write a note to notes.txt", 0.9);
        let report1 = executive.cycle(&workspace).await;
        assert!(
            report1.policies_derived >= 1,
            "cycle 1 consolidated the seeded workflow"
        );

        // Cycle 2, same unrelated goal, with the ExecuteCommand policy now in
        // memory: the relevance gate must reject it (WriteFile ≠ ExecuteCommand)
        // and the plan must stay Direct — no hijack.
        executive.add_observation("write a note to notes.txt", 0.9);
        let report2 = executive.cycle(&workspace).await;
        assert_eq!(
            report2.policies_applied, 0,
            "a WriteFile goal must not qualify the ExecuteCommand policy: {report2:?}"
        );
        let plan2 = workspace.get_active_plan().expect("cycle 2 chose a plan");
        assert_eq!(plan2.source, PlanSource::Direct, "{plan2:?}");
        assert_eq!(plan2.actions.len(), 1);
        assert_eq!(plan2.actions[0].capability, Capability::WriteFile);
    }

    /// Seed `count` completed multi-step `web.search → docs.search` evidence
    /// episodes into the executive's episodic memory (the S7 channel-vocabulary
    /// sibling of [`seed_workflow_episodes`]).
    fn seed_web_workflow_episodes(executive: &mut Executive, count: usize) {
        let plan = Plan::from_actions(
            vec![
                Action::step(
                    "search the web",
                    Capability::Custom("web.search".into()),
                    "seed",
                    0,
                    2,
                ),
                Action::step(
                    "read the docs",
                    Capability::Custom("docs.search".into()),
                    "seed",
                    1,
                    2,
                ),
            ],
            "search then read docs",
            PlanSource::Direct,
        );
        for _ in 0..count {
            let episode =
                CognitiveEpisode::begin(Goal::new("search the web for the Rust async docs"))
                    .with_plan(plan.clone())
                    .with_execution_result(ToolResult::success("done"))
                    .with_verification(VerifiedResult {
                        verified: true,
                        tool_success: true,
                        checks: vec![],
                        confidence: Confidence::high(),
                    })
                    .finish(EpisodeOutcome::Success);
            executive.episode_store.store(episode);
        }
    }

    #[tokio::test]
    async fn web_workflow_policy_qualifies_only_matching_web_goals() {
        // S7 safety triangle: the channel⇄verb equivalence is scoped to the
        // locked mappings. A learned `web.search → docs.search` workflow must
        // (1) qualify a matching web goal — `SearchWeb ⇄ Custom("web.search")`
        // is the real channel/verb bridge FRIDAY already uses elsewhere — but
        // (2) never compete for a desktop-open goal (`windows.open` is not in
        // the mapping set) nor (3) for a shell goal (`git.*`/`codeintel.*`/
        // `external.*` are deliberately unmapped, so a web workflow can never
        // become eligible for an arbitrary command goal).
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("web", "web results")
                .with_capabilities(vec![Capability::Custom("web.search".into())]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs results")
                .with_capabilities(vec![Capability::Custom("docs.search".into())]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("searcher", "web results")
                .with_capabilities(vec![Capability::SearchWeb]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("opener", "opened")
                .with_capabilities(vec![Capability::Custom("windows.open".into())]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "built")
                .with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into()))
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::Custom("windows.open".into()))
                .with_tool(Capability::ExecuteCommand),
        );

        // A web workflow promotes from seed memory (Learn runs even on a goal
        // that does not qualify it — the receipts stay honest).
        seed_web_workflow_episodes(&mut executive, 3);
        executive.add_observation("open notepad", 0.9);
        let report0 = executive.cycle(&workspace).await;
        assert!(
            report0.policies_derived >= 1,
            "seeded web workflow must promote"
        );
        assert_eq!(
            report0.policies_applied, 0,
            "open notepad must not qualify the web policy: {report0:?}"
        );

        // (1) A matching web goal: `SearchWeb ⇄ Custom("web.search")` → the
        // learned policy competes and wins (same confidence, one fewer action).
        executive.add_observation("search the web for the Rust async docs", 0.9);
        let report1 = executive.cycle(&workspace).await;
        assert!(
            report1.policies_applied >= 1,
            "the web goal must qualify the web policy: {report1:?}"
        );
        assert!(report1.plan_executed, "the policy-driven plan executed");
        let plan1 = workspace.get_active_plan().expect("web plan");
        assert_eq!(plan1.source, PlanSource::PolicyDriven, "{plan1:?}");
        assert_eq!(plan1.actions.len(), 2);
        assert_eq!(
            plan1.actions[0].capability,
            Capability::Custom("web.search".into())
        );
        assert_eq!(
            plan1.actions[1].capability,
            Capability::Custom("docs.search".into())
        );

        // (2) A desktop-open goal stays Direct — `windows.open` is not bridged.
        executive.add_observation("open notepad", 0.9);
        let report2 = executive.cycle(&workspace).await;
        assert_eq!(
            report2.policies_applied, 0,
            "open notepad must not qualify the web policy: {report2:?}"
        );
        let plan2 = workspace.get_active_plan().expect("notepad plan");
        assert_eq!(plan2.source, PlanSource::Direct, "{plan2:?}");
        assert_eq!(
            plan2.actions[0].capability,
            Capability::Custom("windows.open".into())
        );

        // (3) A shell goal stays Direct too — never hijacked by a web workflow.
        executive.add_observation("cargo build", 0.9);
        let report3 = executive.cycle(&workspace).await;
        assert_eq!(
            report3.policies_applied, 0,
            "a shell goal must not qualify the web policy: {report3:?}"
        );
        let plan3 = workspace.get_active_plan().expect("build plan");
        assert_eq!(plan3.source, PlanSource::Direct, "{plan3:?}");
        assert_eq!(plan3.actions[0].capability, Capability::ExecuteCommand);
    }

    #[tokio::test]
    async fn report_carries_the_real_execution_result() {
        // The report's `result` is the executed tool's actual output — the
        // answer the portal should show — never the goal text or a
        // reconstruction from phase/evidence metadata.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("terminal", "Build complete")
                .with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(WorldState::new().with_tool(Capability::ExecuteCommand));

        // "run the build" classifies as ExecuteCommand via infer_capability.
        executive.add_observation("run the build", 0.9);
        let report = executive.cycle(&workspace).await;

        assert!(report.plan_executed);
        let result = report.result.expect("a completed execution has a result");
        assert_eq!(result.kind, GoalResultKind::Text);
        assert_eq!(result.text, "Build complete");
        assert!(result.success);
        // The metadata trail survives alongside the result.
        assert!(
            report.phases_completed.len() >= 10,
            "the full cognitive cycle still runs: {:?}",
            report.phases_completed
        );
        assert!(report.evidence_trail.records.is_empty());
    }

    // ── S3 human control ─────────────────────────────────────────

    #[tokio::test]
    async fn cancelled_cycle_stops_before_executing_and_records_no_episode() {
        // A cancel that lands before/at the cycle start stops the cycle at the
        // first checkpoint: nothing executes, no terminal episode is recorded,
        // and the report carries the cancellation.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ran")
                .with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(WorldState::new().with_tool(Capability::ExecuteCommand));

        executive.add_observation("run the build", 0.9);
        executive.cancel();
        let report = executive.cycle(&workspace).await;

        assert!(report.cancelled, "cancel must mark the report cancelled");
        assert!(!report.paused);
        assert!(
            !report.plan_executed,
            "a cancelled goal never executes a plan"
        );
        assert!(
            !report.phases_completed.contains(&ExecutivePhase::Execute),
            "cycle stops before execution: {:?}",
            report.phases_completed
        );
        assert!(!report.episode_stored);
        assert!(
            executive.episode_store().episodes().is_empty(),
            "a cancelled goal records no terminal episode"
        );
    }

    #[tokio::test]
    async fn paused_then_resumed_cycle_runs_to_completion() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("terminal", "Build complete")
                .with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(WorldState::new().with_tool(Capability::ExecuteCommand));

        executive.add_observation("run the build", 0.9);
        // Pause then resume before the cycle: pause must not stick.
        executive.pause();
        executive.resume();
        let report = executive.cycle(&workspace).await;

        assert!(!report.cancelled && !report.paused, "{report:?}");
        assert!(
            report.plan_executed,
            "a resumed goal runs to completion: {report:?}"
        );
    }

    /// An investigation that never answers: it says it began, then waits for nothing.
    struct HungInvestigation(Mutex<Option<oneshot::Sender<()>>>);

    #[async_trait]
    impl friday_investigation::InvestigationStrategy for HungInvestigation {
        async fn investigate(&self, _goal: &str) -> friday_investigation::InvestigationPlan {
            if let Some(tx) = self.0.lock().unwrap().take() {
                let _ = tx.send(());
            }
            std::future::pending().await
        }
    }

    /// K5: a cancel or pause that lands while the model's investigation is awaited ends
    /// the cycle at once. Before, nothing could stop that stage: the cycle waited for
    /// the model. The investigation never answers here, so only the stop can end it
    /// (the timeout is a guard, not the thing under test).
    async fn stopped_while_investigating(cancel: bool) -> ExecutiveReport {
        let workspace = CognitiveBlackboard::new();
        let (began_tx, began_rx) = oneshot::channel();
        let mut executive = Executive::new().with_investigation_engine(InvestigationEngine::new(
            Box::new(HungInvestigation(Mutex::new(Some(began_tx)))),
        ));
        executive.add_observation("run the build", 0.9);
        let flag = if cancel {
            executive.abort_token()
        } else {
            executive.pause_token()
        };
        let wake = executive.wake_token();
        let stopper = async move {
            began_rx.await.unwrap();
            // What the control lane does: set the flag, then ring the wake.
            flag.store(true, Ordering::SeqCst);
            wake.notify_waiters();
        };
        let (report, ()) = tokio::join!(
            async {
                tokio::time::timeout(
                    std::time::Duration::from_secs(30),
                    executive.cycle(&workspace),
                )
                .await
                .expect("the stop must end the investigation, not the timeout")
            },
            stopper
        );
        report
    }

    #[tokio::test]
    async fn a_cancel_ends_a_held_investigation() {
        let report = stopped_while_investigating(true).await;
        assert!(report.cancelled && !report.plan_executed, "{report:?}");
    }

    #[tokio::test]
    async fn a_pause_ends_a_held_investigation() {
        let report = stopped_while_investigating(false).await;
        assert!(report.paused && !report.plan_executed, "{report:?}");
    }

    #[tokio::test]
    async fn cancel_landing_mid_execution_skips_remaining_actions() {
        // A web evidence goal has several actions (web + docs + main). The
        // first action parks on a gate; the test cancels while it is still
        // "running", then releases it — the cooperative checkpoint must skip
        // every remaining action, so only the web evidence record exists.
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();

        let (gate_tx, gate_rx) = watch::channel(false);
        let (began_tx, mut began_rx) = oneshot::channel();
        executive.register_tool(Box::new(GatedTool {
            capabilities: vec![
                Capability::SearchWeb,
                Capability::Custom("web.search".into()),
            ],
            began: Mutex::new(Some(began_tx)),
            gate_rx,
        }));
        executive.register_tool(Box::new(
            MockTool::success("docs", "docs content").with_capabilities(vec![
                Capability::ReadFile,
                Capability::Custom("docs.search".into()),
            ]),
        ));
        executive.register_tool(Box::new(
            MockTool::success("terminal", "ok").with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(
            WorldState::new()
                .with_tool(Capability::SearchWeb)
                .with_tool(Capability::ReadFile)
                .with_tool(Capability::ExecuteCommand)
                .with_tool(Capability::Custom("web.search".into()))
                .with_tool(Capability::Custom("docs.search".into())),
        );

        executive.add_observation("Search the web for the latest Rust async docs", 0.9);

        let abort = executive.abort_token();
        let workspace_clone = workspace.clone();
        let handle = tokio::spawn(async move { executive.cycle(&workspace_clone).await });

        // Wait until the gated web action is actually executing…
        tokio::time::timeout(std::time::Duration::from_secs(5), &mut began_rx)
            .await
            .expect("the gated web action must start executing")
            .expect("began signal");
        // …land the cancel while it is parked, then release the gate.
        abort.store(true, Ordering::SeqCst);
        let _ = gate_tx.send(true);
        let report = handle.await.expect("cycle task");

        assert!(report.cancelled, "mid-execution cancel marks the report");
        assert!(
            !report.plan_executed,
            "the main (non-evidence) action was skipped: {report:?}"
        );
        assert_eq!(
            report.evidence_trail.records.len(),
            1,
            "only the web evidence action ran; docs + main were skipped: {:?}",
            report.evidence_trail.records
        );
        assert_eq!(report.evidence_trail.records[0].channel, "web");
        assert!(
            workspace
                .get_thoughts()
                .iter()
                .any(|t| t.contains("skipping remaining actions")),
            "{:?}",
            workspace.get_thoughts()
        );
    }

    #[tokio::test]
    async fn sensitive_goal_holds_episode_and_approve_pending_admits_it() {
        let workspace = CognitiveBlackboard::new();
        let mut executive = Executive::new();
        executive.register_tool(Box::new(
            MockTool::success("terminal", "rotated")
                .with_capabilities(vec![Capability::ExecuteCommand]),
        ));
        workspace.set_world_state(WorldState::new().with_tool(Capability::ExecuteCommand));

        // The sensitivity gate fires on "api_key"/"password" — the episode is
        // held for a human, never silently stored, and the report exposes the
        // held id as the approve handle.
        executive.add_goal("rotate my api_key and reset the password", 0.9);
        let report = executive.cycle(&workspace).await;

        assert_eq!(
            report.admission_verdict,
            Some(AdmissionVerdict::Pending(AdmissionReason::Sensitive)),
            "{:?}",
            report.admission_signal
        );
        let held_id = report
            .held_episode_id
            .clone()
            .expect("a held episode exposes its approve handle");
        assert_eq!(executive.admission().pending_count(), 1);
        assert!(
            executive.episode_store().episodes().is_empty(),
            "held, never silently stored"
        );

        // task.approve path: approve_pending moves the episode into memory.
        executive.approve_pending(&held_id).expect("approve");
        assert_eq!(executive.admission().pending_count(), 0);
        assert_eq!(executive.episode_store().episodes().len(), 1);
        // A second approve of the same id is a miss — no state change.
        assert!(
            executive.approve_pending(&held_id).is_err(),
            "approving an already-approved id is a miss"
        );
    }
}
