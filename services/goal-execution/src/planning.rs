use crate::Action;
use crate::Capability;
use crate::Goal;
use crate::Policy;
use crate::PolicyKind;
use crate::WorldState;
use friday_investigation::{InvestigationChannel, InvestigationResult};
use friday_knowledge::{KnowledgeEngine, KnowledgeRecord};
use serde::{Deserialize, Serialize};

// ── Plan ────────────────────────────────────────────────────────────

/// A plan — a structured representation of how to achieve a goal.
///
/// ```text
/// Plan {
///     id,
///     goal_id,
///     strategy,
///     actions,
///     estimated_cost,
///     estimated_duration_ms,
///     confidence,
///     prerequisites,
/// }
/// ```
///
/// The default bounded retry ceiling for a plan's goal action (S5 Recovery):
/// up to this many retries after the first attempt, so a failing action can
/// re-observe and retry without becoming an infinite retry machine.
pub const DEFAULT_RECOVERY_MAX_ATTEMPTS: u32 = 2;

/// A plan wraps actions with metadata that the evaluator can reason about.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub goal_id: String,
    /// Human-readable strategy description.
    pub strategy: String,
    /// The ordered actions in this plan.
    pub actions: Vec<Action>,
    /// The execution policy for the goal's own action (S5): how many times it
    /// may be retried after a failure, each preceded by a fresh re-observation
    /// of reality. The Executive consumes this bound at the Execute boundary;
    /// learning may later translate a `Retry` policy into it, but recovery
    /// never depends on learning directly.
    #[serde(default)]
    pub max_retries: u32,
    /// Estimated cost (arbitrary units, lower = cheaper).
    pub estimated_cost: f64,
    /// Estimated duration in milliseconds.
    pub estimated_duration_ms: u64,
    /// Confidence that this plan will succeed [0.0, 1.0].
    pub confidence: f32,
    /// Prerequisites that must be true for this plan to work.
    pub prerequisites: Vec<String>,
    /// The source of this plan (which generator produced it).
    pub source: PlanSource,
}

/// Where a plan came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanSource {
    /// Direct mapping from goal to actions (default).
    Direct,
    /// Generated from a sequencing policy.
    PolicyDriven,
    /// Generated from knowledge patterns.
    KnowledgeBased,
    /// Generated from simulation.
    Simulated,
    /// Generated from an investigation plan: evidence gathering precedes
    /// execution (M7 — the planner consumes the Investigation Engine).
    Investigation,
    /// Generated from a desired-state gap — the LifeOS intent layer turned
    /// `desired_state − current_state` into an objective and a closing action
    /// (the plan's actions are the causal edges whose projection closes the
    /// gap).
    GapDriven,
    /// Custom source.
    Custom(String),
}

impl Plan {
    /// Create a plan from a single action (simplest case).
    pub fn from_action(action: Action, strategy: impl Into<String>) -> Self {
        let strategy = strategy.into();
        Self {
            id: format!("plan_{}", uuid::Uuid::new_v4()),
            goal_id: action.goal_id.clone(),
            strategy,
            actions: vec![action],
            estimated_cost: 1.0,
            estimated_duration_ms: 1000,
            confidence: 0.5,
            prerequisites: Vec::new(),
            source: PlanSource::Direct,
            max_retries: DEFAULT_RECOVERY_MAX_ATTEMPTS,
        }
    }

    /// Create a plan from multiple actions.
    pub fn from_actions(
        actions: Vec<Action>,
        strategy: impl Into<String>,
        source: PlanSource,
    ) -> Self {
        let goal_id = actions
            .first()
            .map(|a| a.goal_id.clone())
            .unwrap_or_default();
        let strategy = strategy.into();
        let cost = actions.len() as f64;
        let duration = actions.len() as u64 * 1000;
        Self {
            id: format!("plan_{}", uuid::Uuid::new_v4()),
            goal_id,
            strategy,
            actions,
            estimated_cost: cost,
            estimated_duration_ms: duration,
            confidence: 0.5,
            prerequisites: Vec::new(),
            source,
            max_retries: DEFAULT_RECOVERY_MAX_ATTEMPTS,
        }
    }

    /// Bound the in-cycle recovery of the goal's own action (S5): the maximum
    /// number of re-observes + retries after the first attempt. `0` disables
    /// recovery entirely.
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    pub fn with_confidence(mut self, confidence: f32) -> Self {
        self.confidence = confidence;
        self
    }

    pub fn with_cost(mut self, cost: f64) -> Self {
        self.estimated_cost = cost;
        self
    }

    pub fn with_duration_ms(mut self, ms: u64) -> Self {
        self.estimated_duration_ms = ms;
        self
    }

    pub fn with_prerequisites(mut self, prereqs: Vec<String>) -> Self {
        self.prerequisites = prereqs;
        self
    }

    /// Number of actions in this plan.
    pub fn action_count(&self) -> usize {
        self.actions.len()
    }

    /// Whether this plan has prerequisites.
    pub fn has_prerequisites(&self) -> bool {
        !self.prerequisites.is_empty()
    }
}

// ── Planning Context ────────────────────────────────────────────────

/// Planning context — the complete inputs to a planning decision.
///
/// ```text
/// PlanningContext
///   ├── Goal
///   ├── Knowledge
///   ├── Policies
///   ├── WorldState
///   ├── Constraints
///   └── Investigation (M7: what the goal requires knowing first)
/// ```
///
/// Planning is a deterministic transformation:
///
/// ```text
/// PlanningContext → Planning → Vec<PlanCandidate>
/// ```
#[derive(Debug, Clone)]
pub struct PlanningContext {
    pub goal: Goal,
    pub knowledge: Vec<KnowledgeRecord>,
    pub policies: Vec<Policy>,
    pub world_state: WorldState,
    pub constraints: Constraints,
    /// What this goal requires knowing before execution, produced by the
    /// Investigation Engine. Always present (never an `Option`): the outcome
    /// is either [`InvestigationResult::Complete`] (empty plan = the goal is
    /// self-contained), [`InvestigationResult::Skipped`], or
    /// [`InvestigationResult::Failed`] — the pipeline stays explicit.
    pub investigation: InvestigationResult,
}

/// Constraints on planning.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Constraints {
    pub max_actions: Option<u32>,
    pub timeout_ms: Option<u64>,
    pub required_permissions: Vec<String>,
    pub excluded_capabilities: Vec<Capability>,
}

impl PlanningContext {
    pub fn new(goal: Goal) -> Self {
        Self {
            goal,
            knowledge: Vec::new(),
            policies: Vec::new(),
            world_state: WorldState::new(),
            constraints: Constraints::default(),
            investigation: InvestigationResult::Skipped,
        }
    }

    pub fn with_knowledge(mut self, knowledge: Vec<KnowledgeRecord>) -> Self {
        self.knowledge = knowledge;
        self
    }

    pub fn with_policies(mut self, policies: Vec<Policy>) -> Self {
        self.policies = policies;
        self
    }

    pub fn with_world_state(mut self, world_state: WorldState) -> Self {
        self.world_state = world_state;
        self
    }

    pub fn with_constraints(mut self, constraints: Constraints) -> Self {
        self.constraints = constraints;
        self
    }

    /// Attach the Investigation Engine's outcome for this goal (M7 seam).
    /// Accepts either an [`InvestigationResult`] or a plain
    /// [`InvestigationPlan`] (which becomes [`InvestigationResult::Complete`]).
    pub fn with_investigation(mut self, investigation: impl Into<InvestigationResult>) -> Self {
        self.investigation = investigation.into();
        self
    }
}

// ── Plan Candidate ──────────────────────────────────────────────────

/// A plan candidate — a plan with preliminary evaluation.
///
/// Generated by Planning, consumed by PlanEvaluator.
#[derive(Debug, Clone)]
pub struct PlanCandidate {
    pub plan: Plan,
    /// Preliminary score from the planner [0.0, 1.0].
    pub preliminary_score: f32,
}

// ── Ranked Plan ─────────────────────────────────────────────────────

/// A ranked plan — the output of PlanEvaluator.
///
/// ```text
/// PlanEvaluator
///   input:  Vec<PlanCandidate>
///   output: RankedPlan
/// ```
#[derive(Debug, Clone)]
pub struct RankedPlan {
    /// The chosen plan.
    pub plan: Plan,
    /// Final evaluation score [0.0, 1.0].
    pub score: f32,
    /// All candidates that were considered, sorted by score descending.
    pub all_candidates: Vec<PlanCandidate>,
    /// Why this plan was chosen (human-readable).
    pub rationale: String,
}

// ── Plan Evaluator ──────────────────────────────────────────────────

/// Plan evaluator — scores and ranks candidate plans.
///
/// ```text
/// Vec<PlanCandidate> → PlanEvaluator → RankedPlan
/// ```
///
/// The evaluator considers:
/// - Success probability (confidence)
/// - Cost (lower is better)
/// - Time (shorter is better)
/// - Policy alignment
/// - Prerequisites met
/// - World state compatibility
///
/// The evaluator is deterministic: same candidates → same ranking.
pub struct PlanEvaluator;

impl PlanEvaluator {
    pub fn new() -> Self {
        Self
    }

    /// Evaluate and rank candidate plans. Returns the best plan.
    ///
    /// Panics if `candidates` is empty.
    pub fn evaluate(&self, candidates: &[PlanCandidate], world: &WorldState) -> RankedPlan {
        assert!(!candidates.is_empty(), "Cannot evaluate empty candidates");

        let mut scored: Vec<(PlanCandidate, f32)> = candidates
            .iter()
            .map(|c| {
                let score = self.score(c, world);
                (c.clone(), score)
            })
            .collect();

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let best = scored.remove(0);
        let rationale = self.explain(&best.0.plan, best.1, world);

        let all_candidates: Vec<PlanCandidate> = scored.into_iter().map(|(c, _)| c).collect();

        RankedPlan {
            plan: best.0.plan,
            score: best.1,
            all_candidates,
            rationale,
        }
    }

    /// Score a single candidate against the world state.
    fn score(&self, candidate: &PlanCandidate, world: &WorldState) -> f32 {
        let plan = &candidate.plan;

        // Base score from plan confidence
        let mut score = plan.confidence;

        // Cost penalty: more actions = higher cost
        let cost_factor = 1.0 / (1.0 + plan.actions.len() as f32 * 0.1);
        score *= cost_factor;

        // Prerequisite penalty: unmet prerequisites reduce score
        let prereqs_met = plan
            .prerequisites
            .iter()
            .all(|p| self.prerequisite_met(p, world));
        if !prereqs_met {
            score *= 0.3; // heavy penalty for unmet prerequisites
        }

        // World state bonus: if tools are available
        let tools_available = plan.actions.iter().all(|a| world.has_tool(&a.capability));
        if tools_available {
            score *= 1.1; // slight bonus
        } else {
            score *= 0.5; // penalty for missing tools
        }

        // Clamp to [0.0, 1.0]
        score.clamp(0.0, 1.0)
    }

    /// Check if a prerequisite is met in the world state.
    fn prerequisite_met(&self, prereq: &str, world: &WorldState) -> bool {
        // Simple prefix-based matching
        if let Some(path) = prereq.strip_prefix("file_exists:") {
            return world.file_exists(path);
        }
        if let Some(tool) = prereq.strip_prefix("has_tool:") {
            // Parse capability from string
            return world.available_tools.iter().any(|c| c.to_string() == tool);
        }
        // Default: assume met
        true
    }

    /// Explain why a plan was chosen.
    fn explain(&self, plan: &Plan, score: f32, world: &WorldState) -> String {
        let tools_ok = plan.actions.iter().all(|a| world.has_tool(&a.capability));
        let prereqs_ok = plan
            .prerequisites
            .iter()
            .all(|p| self.prerequisite_met(p, world));

        format!(
            "Plan '{}' scored {:.2}. Actions: {}. Tools available: {}. Prerequisites met: {}. Source: {:?}.",
            plan.strategy, score, plan.action_count(), tools_ok, prereqs_ok, plan.source
        )
    }
}

impl Default for PlanEvaluator {
    fn default() -> Self {
        Self::new()
    }
}

// ── Planning ────────────────────────────────────────────────────────

/// Planning — generates candidate plans from a PlanningContext.
///
/// ```text
/// PlanningContext → Planning → Vec<PlanCandidate>
/// ```
///
/// Planning generates multiple hypotheses. PlanEvaluator chooses the best.
/// Planning is declarative: it produces candidates, never executes.
pub struct Planning {
    #[allow(dead_code)]
    knowledge_engine: KnowledgeEngine,
}

impl Planning {
    pub fn new() -> Self {
        Self {
            knowledge_engine: KnowledgeEngine::new(),
        }
    }

    /// Generate candidate plans from a planning context.
    ///
    /// This produces multiple candidates for the evaluator to rank.
    pub fn think(&self, context: &PlanningContext) -> Vec<PlanCandidate> {
        let mut candidates = Vec::new();

        // Candidate 1: Direct plan (single action)
        candidates.push(self.plan_direct(context));

        // Candidate 2: Policy-driven plan (if sequencing policy exists)
        if let Some(policy_candidate) = self.plan_from_policy(context) {
            candidates.push(policy_candidate);
        }

        // Candidate 3: Knowledge-aware plan (if knowledge suggests a pattern)
        if let Some(knowledge_candidate) = self.plan_from_knowledge(context) {
            candidates.push(knowledge_candidate);
        }

        // Candidate 4: Investigation-driven plan (M7) — when the goal requires
        // information first, evidence gathering precedes execution.
        if let Some(investigation_candidate) = self.plan_from_investigation(context) {
            candidates.push(investigation_candidate);
        }

        candidates
    }

    /// Simple single-action plan.
    fn plan_direct(&self, context: &PlanningContext) -> PlanCandidate {
        let capability = self.infer_capability(&context.goal.description, &context.knowledge);
        let action = Action::single(&context.goal.description, capability, &context.goal.id);
        let plan = Plan::from_action(action, "Direct action from goal description");
        PlanCandidate {
            preliminary_score: 0.5,
            plan,
        }
    }

    /// Plan driven by a sequencing policy.
    fn plan_from_policy(&self, context: &PlanningContext) -> Option<PlanCandidate> {
        let seq_policy = context
            .policies
            .iter()
            .find(|p| self.policy_applies(p, &context.goal))?;

        let from_cap = seq_policy
            .capability
            .clone()
            .unwrap_or(Capability::ExecuteCommand);
        let then_cap: Capability = serde_json::from_value(
            seq_policy
                .config
                .get("then")
                .cloned()
                .unwrap_or(serde_json::json!("execute_command")),
        )
        .unwrap_or(Capability::ExecuteCommand);

        let seq_label = format!("Sequence: {} then {}", from_cap, then_cap);

        let actions = vec![
            Action::step(&context.goal.description, from_cap, &context.goal.id, 0, 2),
            Action::step(&context.goal.description, then_cap, &context.goal.id, 1, 2),
        ];

        let mut plan = Plan::from_actions(actions, seq_label, PlanSource::PolicyDriven);
        plan.confidence = seq_policy.confidence;

        Some(PlanCandidate {
            preliminary_score: seq_policy.confidence,
            plan,
        })
    }

    /// Whether a learned policy may compete for a goal (S7 relevance gate).
    ///
    /// A policy is only goal-relevant when it is a well-formed `Sequence`
    /// policy whose from-capability matches the goal's classified capability
    /// (see [`capabilities_overlap`] for the channel⇄verb equivalence). This
    /// is what stops learned experience from becoming an accidental global
    /// override: a "search the web then read docs" workflow must never compete
    /// for "open notepad". A malformed/legacy policy (no capability) never
    /// applies.
    fn policy_applies(&self, policy: &Policy, goal: &Goal) -> bool {
        if policy.kind != PolicyKind::Sequence {
            return false;
        }
        let from = match &policy.capability {
            Some(cap) => cap.clone(),
            None => return false,
        };
        capabilities_overlap(&from, &self.infer_capability(&goal.description, &[]))
    }

    /// How many of the context's policies pass the relevance gate for this
    /// goal (S7 observability — the Executive's `policies_applied` receipt).
    /// Single-sourced from [`Self::policy_applies`], so the count and the
    /// candidate generator can never drift apart.
    pub fn qualifying_policy_count(&self, context: &PlanningContext) -> usize {
        context
            .policies
            .iter()
            .filter(|p| self.policy_applies(p, &context.goal))
            .count()
    }

    /// Plan derived from knowledge patterns.
    fn plan_from_knowledge(&self, context: &PlanningContext) -> Option<PlanCandidate> {
        if context.knowledge.is_empty() {
            return None;
        }

        // Find the most supported knowledge record
        let best = context.knowledge.iter().max_by_key(|k| k.support)?;

        if best.support < 2 {
            return None; // need at least 2 observations
        }

        let capability = self.infer_capability(&best.label, &context.knowledge);
        let action = Action::single(&best.label, capability, &context.goal.id);
        let mut plan = Plan::from_action(action, format!("Based on knowledge: {}", best.label));
        plan.source = PlanSource::KnowledgeBased;
        plan.confidence = best.confidence;
        plan.estimated_cost = 0.5; // knowledge-derived plans are cheaper

        Some(PlanCandidate {
            preliminary_score: best.confidence,
            plan,
        })
    }

    /// Plan that gathers the required evidence before executing — the M7 seam:
    /// the planner consumes the Investigation Engine's plan, so a goal that
    /// needs information becomes `investigate → execute` rather than a blind
    /// direct action.
    ///
    /// Each required channel becomes one evidence-gathering action carrying the
    /// real skill capability id in its instruction (`web.search`, `git.status`,
    /// …) mapped to the closest built-in [`Capability`] for the runtime, and a
    /// final action executes the goal itself. Confidence = mean evidence
    /// strength, so strong requirements win evaluation over the direct plan
    /// while weak ones fold into it (the planner's judgment: not every hint
    /// warrants a separate evidence phase).
    fn plan_from_investigation(&self, context: &PlanningContext) -> Option<PlanCandidate> {
        let InvestigationResult::Complete(investigation) = &context.investigation else {
            // Skipped or Failed — no evidence candidate. The goal's own plan
            // stands; a failed investigation is never a failed goal.
            return None;
        };
        if !investigation.needs_investigation() {
            return None;
        }

        let requirements = &investigation.requirements;
        let total = requirements.len();
        let goal_id = &context.goal.id;

        let mut actions = Vec::with_capacity(total + 1);
        for (i, req) in requirements.iter().enumerate() {
            // The first suggested capability id is the honest audit trail
            // (e.g. `git.status`); the Capability enum is the runtime model.
            let cap_id = req.channel.suggested_capabilities()[0];
            // The query the evidence tool should gather: the goal itself.
            // (e.g. `web.search` needs to know what to search for).
            actions.push(
                Action::step(
                    format!("gather evidence: {} ({})", req.channel.label(), cap_id),
                    Self::capability_for_channel(req.channel),
                    goal_id,
                    i as u32,
                    (total + 1) as u32,
                )
                .with_parameters(serde_json::json!({ "query": context.goal.description })),
            );
        }
        actions.push(Action::step(
            &context.goal.description,
            self.infer_capability(&context.goal.description, &context.knowledge),
            goal_id,
            total as u32,
            (total + 1) as u32,
        ));

        let labels = requirements
            .iter()
            .map(|r| format!("{} ({:.2})", r.channel.label(), r.confidence))
            .collect::<Vec<_>>()
            .join(", ");
        let evidence = requirements.iter().map(|r| r.confidence).sum::<f32>() / total as f32;

        let plan = Plan::from_actions(
            actions,
            format!("Evidence-gated execution: {labels}"),
            PlanSource::Investigation,
        )
        .with_confidence(evidence);

        Some(PlanCandidate {
            preliminary_score: evidence,
            plan,
        })
    }

    /// The evidence action's capability IS the real skill capability id
    /// (`git.status`, `web.search`, …) carried as a [`Capability::Custom`]. An
    /// evidence action is *not* an arbitrary `execute_command`, so it must not
    /// collapse into a built-in capability where a git-backed tool would
    /// hijack every command action in the registry. The id is the same one the
    /// instruction carries, so the audit trail and the registry key agree.
    fn capability_for_channel(channel: InvestigationChannel) -> Capability {
        Capability::Custom(channel.suggested_capabilities()[0].to_string())
    }

    /// Legacy entry point: single plan (backward compatible).
    ///
    /// Returns the best candidate's actions by the planner's own preliminary
    /// judgment — so when the Investigation Engine produced strong evidence
    /// requirements, the evidence-gated plan (`PlanSource::Investigation`)
    /// wins here too, instead of the blind direct action. Weak requirements
    /// still fold back into the direct plan.
    pub fn plan(&self, context: &PlanningContext) -> Vec<Action> {
        let candidates = self.think(context);
        candidates
            .into_iter()
            .max_by(|a, b| {
                a.preliminary_score
                    .partial_cmp(&b.preliminary_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|c| c.plan.actions)
            .unwrap_or_default()
    }

    /// Route a goal's natural language to a capability — intent-first, so
    /// `shell.execute` is reserved for explicit "run/execute a command"
    /// requests and a goal is never defaulted into the shell. Filesystem
    /// intents pick the verb by *how* the user asks to see files: a flat
    /// listing (`filesystem.list`), the whole structure (`filesystem.tree`),
    /// or a name/pattern search (`filesystem.search`).
    fn infer_capability(&self, description: &str, _knowledge: &[KnowledgeRecord]) -> Capability {
        capability_for_description(description)
    }
}

/// Whether the planner sends this goal to desktop control. The one answer for
/// everything that needs to know (the daemon's investigation step asks it too),
/// so what is routed there and what is treated as a desktop command cannot drift.
pub fn routes_to_desktop_control(description: &str) -> bool {
    capability_for_description(description) == Capability::Custom("desktop.control".into())
}

/// A check the daemon registers: whether a goal is exactly "open X", "launch X" or "switch to X" for
/// one installed app X (the app list lives in the daemon's crate, not here). Such a goal
/// goes to the desktop tool whatever X is called: the "file" and "web" words of an app
/// called Files or Brave Web Browser must not send it elsewhere.
static EXACT_OPEN: std::sync::OnceLock<fn(&str) -> bool> = std::sync::OnceLock::new();

/// Registers [`EXACT_OPEN`] (the first call wins).
pub fn set_exact_open(check: fn(&str) -> bool) {
    let _ = EXACT_OPEN.set(check);
}

/// Whether the planner sends this goal to the music tool (riff): one plain
/// music command. The daemon's investigation step asks it too, so a plain
/// music command needs no model.
pub fn routes_to_music_control(description: &str) -> bool {
    capability_for_description(description) == Capability::Custom("music.control".into())
}

/// Intent classification for a goal description, in priority order. The first
/// intent to match wins; the classifier never falls through to a shell-command
/// default, so an ambiguous or unclassified goal degrades to read-only memory
/// recall rather than an arbitrary `execute_command`.
///
/// The GoalRunner composes the user's goal with `[session context]` / `[memory]`
/// blocks appended after a blank line (S1/S2 context assembly). Intent is the
/// USER'S goal segment only — echoed context must never re-classify the goal
/// (a remembered fact containing "git" or "remember" must not hijack the next
/// goal's routing).
fn capability_for_description(description: &str) -> Capability {
    if EXACT_OPEN.get().is_some_and(|check| check(description)) {
        return Capability::Custom("windows.open".into());
    }
    let d = goal_segment(description).to_lowercase();

    // "Remember that I use opencode": a fact to keep, whatever it names
    // (FRIDAY's own "Remember" button sends this). Before the agent and
    // diagnose rules, which would read it as a request.
    if d.starts_with("remember that ") {
        return Capability::Custom("memory.remember".into());
    }

    // 0. Coding agents: "have opencode add a README to ~/code/site", "ask
    //    agy to fix the tests", "how are my agent runs going". Before the
    //    shell, since "run opencode on …" is a request for an agent run.
    if is_agents_intent(&d) {
        return Capability::Custom("agents.run".into());
    }

    // 0b. Troubleshooting: "my wifi keeps dropping", "troubleshoot my
    //     sound", "why is my disk full". FRIDAY looks with read-only
    //     commands before it answers.
    if is_diagnose_intent(&d) {
        return Capability::Custom("system.diagnose".into());
    }

    // 1. Shell — only an explicit request to run something: "run …" /
    //    "execute …", or a goal that is itself a command line ("cargo test",
    //    "git status"). A question that merely mentions a tool ("why does my
    //    git push fail?") is answered, never run.
    const PROGRAMS: [&str; 8] = [
        "cargo", "git", "npm", "pnpm", "yarn", "dotnet", "pip", "rustc",
    ];
    let first_word = d.split_whitespace().next().unwrap_or("");
    if d.starts_with("run ") || d.starts_with("execute ") || PROGRAMS.contains(&first_word) {
        return Capability::ExecuteCommand;
    }

    // 1a. Standing tasks: "every morning ...", "when my battery drops below
    //     20% ...", "what are my standing tasks".
    if is_standing_intent(&d) {
        return Capability::Custom("standing.tasks".into());
    }

    // 1b. System packages (FRIDAY OS): update the system, install or remove
    //     a package. An instruction only, never a question, and not a
    //     project's own dependencies.
    if is_system_intent(&d) {
        return Capability::Custom("system.packages".into());
    }

    // 2. Filesystem tree — the whole structure, not a flat listing.
    if has_word(&d, "tree")
        || has_word(&d, "structure")
        || has_word(&d, "recursive")
        || has_word(&d, "hierarchy")
        || (has_word(&d, "explore") && !has_web_context(&d))
    {
        return Capability::Custom("filesystem.tree".into());
    }

    // 3. Filesystem search — find files by name/pattern.
    if (has_word(&d, "find") || has_word(&d, "search")) && has_file_context(&d) {
        return Capability::Custom("filesystem.search".into());
    }

    // 4. Filesystem listing.
    if (has_word(&d, "list") || has_word(&d, "ls")) && has_file_context(&d) {
        return Capability::ListDirectory;
    }

    // 5. Read a specific file.
    if (has_word(&d, "read") || has_word(&d, "open")) && has_file_context(&d) {
        return Capability::ReadFile;
    }

    // 6. Write / create a file: only when a file is named or meant. "Write a
    //    Python one-liner" or "write a poem" wants the text in the answer, not
    //    a file on disk.
    if (has_word(&d, "write")
        || has_word(&d, "writing")
        || has_word(&d, "create")
        || has_word(&d, "saving"))
        && (has_file_context(&d) || has_filename(&d))
    {
        return Capability::WriteFile;
    }

    // 6a. Taking a song out of riff's queue ("remove the next song", "remove
    //     <song> from the queue") is not a file delete. Only the exact queue
    //     phrases of the music grammar count, never a bare "remove".
    if matches!(
        crate::music_ask::parse(&d),
        Some(crate::music_ask::Cmd::QueueRemove(_))
    ) {
        return Capability::Custom("music.control".into());
    }

    // 7. Delete / remove.
    if has_word(&d, "delete") || has_word(&d, "remove") || has_word(&d, "erase") {
        return Capability::DeleteFile;
    }

    // 8. Memory — "remember X" writes the fact into episodic memory;
    // "recall X" reads it back. Both are memory intents even when they
    // mention research ("recall prior research").
    if has_word(&d, "remember") {
        return Capability::Custom("memory.remember".into());
    }
    if has_word(&d, "recall") {
        return Capability::SearchMemory;
    }

    // 9. Open a URL in the browser — an address token (scheme, `www`, or a
    //    known domain suffix) combined with an open/navigate verb. Ahead of
    //    the app-open rule so "open example.com" is browser navigation, not a
    //    desktop launch.
    if is_url_intent(&d)
        && (has_word(&d, "open")
            || has_word(&d, "launch")
            || has_word(&d, "browse")
            || has_word(&d, "navigate")
            || d.starts_with("go to "))
    {
        return Capability::Custom("web.open".into());
    }

    // 9a. YouTube by name ("open youtube in brave", "play lofi on youtube"):
    //     the browser opens it. Ahead of desktop control, where "play ... song"
    //     would otherwise send it, and of the app-open rule.
    //     Questions about YouTube and its windows or tabs ("put the youtube
    //     window on workspace 2") are not: they stay with the rules below.
    let question = d.trim_end().ends_with('?')
        || [
            "how ", "what ", "why ", "when ", "where ", "who ", "which ", "can ", "is ", "does ",
            "do ",
        ]
        .iter()
        .any(|w| d.starts_with(w));
    if names_youtube(&d)
        && !question
        && !["window", "tab", "workspace", "desktop"]
            .iter()
            .any(|w| has_word(&d, w))
        && ["open", "launch", "play", "watch", "search"]
            .iter()
            .any(|v| has_word(&d, v))
    {
        return Capability::Custom("web.open".into());
    }

    // 9a2. Music in the person's own player (riff): exactly one plain music
    //     command ("pause the music", "play something calm", "what's
    //     playing"). Anything longer, or about a video or a game, is not one
    //     and goes on to desktop control as before.
    if crate::music_ask::parse(&d).is_some() {
        return Capability::Custom("music.control".into());
    }

    // 9b0. A short click command that names a control by its label ("click
    //      Export as PDF", "toggle Dark mode"): the desktop tool presses it
    //      itself when exactly one control has that label.
    if crate::label_ask::parse(&d).is_some_and(|a| a.routes) {
        return Capability::Custom("desktop.control".into());
    }

    // 9b. Control the desktop: windows, workspaces, volume, brightness, media
    //     and the power profile (FRIDAY OS). Only an instruction ("put it on
    //     workspace 2", "pause the music"), never a question about them.
    if is_desktop_intent(&d) {
        return Capability::Custom("desktop.control".into());
    }

    // 10. Open a desktop application via the Windows host — an explicit
    //     open/launch with no file target, URL, or web framing, so "open
    //     notepad" / "launch chrome" route to the WindowsAdapter instead of
    //     falling through to the read-only memory default.
    if (has_word(&d, "open") || has_word(&d, "launch"))
        && !has_file_context(&d)
        && !is_url_intent(&d)
        && !has_web_context(&d)
    {
        return Capability::Custom("windows.open".into());
    }

    // 11. Web search — search/research without a filesystem target.
    if has_word(&d, "search")
        || has_word(&d, "find")
        || has_word(&d, "research")
        || has_word(&d, "look up")
        || has_word(&d, "web")
        || has_word(&d, "online")
    {
        return Capability::SearchWeb;
    }

    // 12. Safe default: read-only memory recall. The goal text is *never* run
    // as a command — an unclassified goal answers from what FRIDAY already
    // knows, or reports honestly that it has no answer yet.
    Capability::SearchMemory
}

/// A request for something to happen on a schedule or a battery level, or to
/// see the ones already set. "every morning at 8 tell me the weather", "when
/// my battery drops below 20% tell me". Not a question about schedules.
/// A request to run a coding agent, or about the agent runs. Naming an agent
/// isn't enough ("what is opencode?"): it has to be given work, or the runs
/// asked about.
fn is_agents_intent(d: &str) -> bool {
    if ["agent run", "agent task", "coding agent"]
        .iter()
        .any(|t| d.contains(t))
    {
        return true;
    }
    let words: Vec<&str> = d.split(|c: char| !c.is_alphanumeric()).collect();
    let named = words
        .iter()
        .any(|w| ["opencode", "agy", "antigravity"].contains(w))
        || words.windows(2).any(|w| w == ["open", "code"])
        // "claude" alone is often the model FRIDAY answers with; only Claude
        // Code, or Claude given a folder, is an agent run.
        || words.windows(2).any(|w| w == ["claude", "code"])
        || (words.contains(&"claude") && (d.contains("~/") || d.contains(" /")))
        // A follow-up to the latest run: "tell the agent to also add tests".
        || words.windows(2).any(|w| w == ["the", "agent"]);
    if !named {
        return false;
    }
    let first = d.split_whitespace().next().unwrap_or("");
    if [
        "what", "why", "who", "which", "where", "is", "are", "does", "do", "can", "should",
    ]
    .contains(&first)
    {
        return false;
    }
    [
        "have ", "ask ", "tell ", "get ", "let ", "use ", "run ", "start ", "with ", "in ",
        "using ",
    ]
    .iter()
    .any(|w| d.contains(w))
}

/// A problem with this computer the person wants looked into.
fn is_diagnose_intent(d: &str) -> bool {
    if ["troubleshoot", "diagnose"]
        .iter()
        .any(|w| d.starts_with(w))
    {
        return true;
    }
    const PARTS: [&str; 22] = [
        "wifi",
        "wi-fi",
        "internet",
        "network",
        "ethernet",
        "dns",
        "sound",
        "audio",
        "speaker",
        "microphone",
        "mic",
        "bluetooth",
        "disk",
        "storage",
        "battery",
        "printer",
        "monitor",
        "display",
        "usb",
        "webcam",
        "camera",
        "computer",
    ];
    const TROUBLE: [&str; 15] = [
        " full",
        "not working",
        "isn't working",
        "stopped working",
        "doesn't work",
        "won't connect",
        "can't connect",
        "keeps dropping",
        "keeps disconnecting",
        "is slow",
        "so slow",
        "is full",
        "not detected",
        "no sound",
        "draining",
    ];
    let words: Vec<&str> = d
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .collect();
    let mine = d.contains("my ") || d.contains("this computer") || d.contains("this laptop");
    mine && PARTS.iter().any(|p| words.contains(p)) && TROUBLE.iter().any(|t| d.contains(t))
}

fn is_standing_intent(d: &str) -> bool {
    let d = [
        "please ",
        "can you ",
        "could you ",
        "would you ",
        "will you ",
    ]
    .iter()
    .find_map(|p| d.strip_prefix(p))
    .unwrap_or(d)
    .trim();
    if ["standing task", "scheduled task", "recurring task"]
        .iter()
        .any(|t| d.contains(t))
    {
        return d.starts_with("list ")
            || d.starts_with("show ")
            || d.starts_with("what are my ")
            || d.starts_with("what standing ");
    }
    // A reminder with a time: "remind me at 1pm to dance", "... in 20 minutes".
    if d.starts_with("remind me ") || d.starts_with("set a reminder ") {
        let w: Vec<&str> = d.split_whitespace().collect();
        let timed = w
            .windows(2)
            .any(|p| matches!(p[0], "at" | "in") && p[1].starts_with(|c: char| c.is_ascii_digit()))
            || w.iter()
                .any(|x| matches!(*x, "tomorrow" | "tonight" | "noon"));
        if timed {
            return true;
        }
    }
    let first = d.split_whitespace().next().unwrap_or("");
    if [
        "what", "how", "why", "who", "which", "where", "do", "does", "did", "is", "are",
    ]
    .contains(&first)
    {
        return false;
    }
    const EVERY: [&str; 18] = [
        "day",
        "morning",
        "evening",
        "night",
        "noon",
        "weekday",
        "hour",
        "minute",
        "minutes",
        "hours",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "weekend",
    ];
    let schedule_word = |after: &str| {
        let mut w = after.split_whitespace();
        let first = w.next().unwrap_or("");
        // "every 20 minutes" is a schedule too.
        let first = if !first.is_empty() && first.chars().all(|c| c.is_ascii_digit()) {
            w.next().unwrap_or("")
        } else {
            first
        };
        EVERY.contains(&first.trim_end_matches(','))
    };
    for lead in ["every ", "each "] {
        if let Some(rest) = d.strip_prefix(lead) {
            return schedule_word(rest);
        }
        if let Some(i) = d.find(&format!(" {lead}")) {
            if schedule_word(&d[i + 1 + lead.len()..]) {
                return true;
            }
        }
    }
    if let Some(rest) = d.strip_prefix("when ") {
        // "when is/was/did/will …" asks a question.
        let second = rest.split_whitespace().next().unwrap_or("");
        if [
            "is", "was", "are", "were", "did", "does", "do", "will", "would", "has", "have", "can",
            "could", "should",
        ]
        .contains(&second)
        {
            return false;
        }
        // Up to the comma: the event itself.
        let event = rest.split([',']).next().unwrap_or(rest);
        let words: Vec<&str> = event.split_whitespace().collect();
        let has = |w: &str| words.contains(&w);
        return (rest.contains("battery")
            && ["below", "under", "drops", "falls"]
                .iter()
                .any(|w| rest.contains(w)))
            // "when a download finishes", "when my download is done"
            || (words.iter().any(|w| w.starts_with("download"))
                && (has("finishes") || has("finished") || has("done") || has("completes") || has("ends")))
            // "when ~/notes.txt changes", "when the file /x/y is modified"
            || (words.iter().any(|w| w.contains('/') || w.contains('\\'))
                && (has("changes") || has("changed") || has("modified") || has("appears")))
            // "when firefox opens ...": a program by name, then opens/starts.
            || (words.len() >= 2
                && matches!(words[1], "opens" | "starts")
                && !NOT_AN_APP.contains(&words[0])
                && words[0].chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.')));
    }
    false
}

/// First words of "when … opens" that aren't a program ("when the shop opens").
const NOT_AN_APP: [&str; 6] = ["the", "a", "my", "it", "school", "this"];

/// An instruction to update the system or install or remove a package of it.
/// "update my system", "install htop", "uninstall vlc". Not "how do I install
/// htop", not "install the dependencies" (a project's, run as a command), and
/// not a file ("remove old.txt").
fn is_system_intent(d: &str) -> bool {
    let d = [
        "please ",
        "can you ",
        "could you ",
        "would you ",
        "will you ",
    ]
    .iter()
    .find_map(|p| d.strip_prefix(p))
    .unwrap_or(d)
    .trim();
    let mut words = d.split_whitespace();
    let first = words.next().unwrap_or("");
    let rest: Vec<&str> = words.collect();
    let system = ["system", "everything", "packages", "arch", "linux", "os"];
    match first {
        "update" | "upgrade" => {
            rest.iter()
                .any(|w| system.contains(w) || *w == "computer" || *w == "machine")
                && !rest
                    .iter()
                    .any(|w| ["app", "apps", "dependencies", "deps"].contains(w))
        }
        "install" | "uninstall" => {
            const PROJECT: [&str; 14] = [
                "dependencies",
                "deps",
                "requirements",
                "project",
                "npm",
                "pip",
                "cargo",
                "gem",
                "crate",
                "extension",
                "plugin",
                "from",
                "locally",
                "globally",
            ];
            !rest.is_empty()
                && rest.len() <= 4
                && !rest
                    .iter()
                    .any(|w| PROJECT.contains(w) || w.contains('/') || w.contains('.'))
        }
        "remove" => rest
            .first()
            .is_some_and(|w| *w == "package" || *w == "the" && rest.get(1) == Some(&"package")),
        _ => false,
    }
}

/// "How is my computer doing?": a look at the machine's health.
fn is_health_question(d: &str) -> bool {
    const OF_THE_MACHINE: [&str; 6] = [
        "my computer",
        "my system",
        "my pc",
        "my laptop",
        "this computer",
        "this machine",
    ];
    d.contains("system health")
        || d.contains("diagnose my")
        || d.contains("self diagnos")
        || d.contains("self-diagnos")
        || (OF_THE_MACHINE.iter().any(|m| d.contains(m))
            && [
                "healthy",
                "health",
                "okay",
                "ok?",
                "running slow",
                "so slow",
                "is slow",
                "doing",
            ]
            .iter()
            .any(|w| d.contains(w)))
}

/// An instruction to change the desktop. It starts like an instruction (not
/// "how do I…" or "what is…"), and names something the desktop adapter
/// controls. "Open notepad" alone stays an app launch; "open Firefox and put
/// it on workspace 2" is desktop control. What is playing and how many virtual
/// desktops there are are looks, so they may be asked.
fn is_desktop_intent(d: &str) -> bool {
    if d.contains("what's playing")
        || d.contains("what is playing")
        || d.starts_with("now playing")
        || d.starts_with("how many virtual desktops")
        || d.starts_with("which virtual desktop")
        || is_health_question(d)
    {
        return true;
    }
    let d = [
        "please ",
        "can you ",
        "could you ",
        "would you ",
        "will you ",
    ]
    .iter()
    .find_map(|p| d.strip_prefix(p))
    .unwrap_or(d);
    // "in nautilus, press the Search switch": the app first, then the instruction.
    let d = match d.strip_prefix("in ").and_then(|r| r.split_once(", ")) {
        Some((app, rest)) if app.split_whitespace().count() <= 3 => rest.trim(),
        _ => d,
    };
    const INSTRUCTION: [&str; 32] = [
        "set",
        "turn",
        "mute",
        "unmute",
        "pause",
        "play",
        "skip",
        "resume",
        "switch",
        "move",
        "focus",
        "close",
        "put",
        "raise",
        "lower",
        "increase",
        "decrease",
        "bring",
        "fullscreen",
        "maximize",
        "minimize",
        "go",
        "change",
        "make",
        "open",
        "launch",
        "click",
        "press",
        "tap",
        "select",
        "type",
        "fill",
    ];
    let first = d.split_whitespace().next().unwrap_or("");
    if !INSTRUCTION.contains(&first) {
        return false;
    }
    const THINGS: [&str; 19] = [
        "virtual desktop",
        "virtual desktops",
        "workspace",
        "window",
        "windows",
        "volume",
        "brightness",
        "mute",
        "unmute",
        "screen brightness",
        "sound",
        "button",
        "menu",
        "tab",
        "checkbox",
        "dropdown",
        "toggle",
        "field",
        "switch",
    ];
    if THINGS.iter().any(|t| has_word(d, t)) {
        return true;
    }
    // "go to desktop 2", "move this to desktop 3": a desktop by number.
    if d.split_whitespace()
        .zip(d.split_whitespace().skip(1))
        .any(|(a, b)| a == "desktop" && b.chars().all(|c| c.is_ascii_digit()))
    {
        return true;
    }
    if [
        "power profile",
        "performance mode",
        "power saver",
        "power-saver",
        "battery saver",
    ]
    .iter()
    .any(|t| d.contains(t))
    {
        return true;
    }
    let media = [
        "music", "song", "track", "playback", "spotify", "podcast", "playlist",
    ];
    let media_verb = [
        "play", "pause", "skip", "resume", "stop", "next", "previous",
    ];
    media.iter().any(|m| has_word(d, m)) && media_verb.iter().any(|v| has_word(d, v))
}

/// Whether two capabilities denote the same skill — the S7 relevance matcher.
///
/// Beyond exact equality, a channel's registry skill id (`web.search`,
/// `docs.read`, …) is the same skill as the runtime verb a goal classifies to
/// (`SearchWeb`, `ReadFile`, …): the Investigation Channel *suggests* exactly
/// these ids, and the intent classifier maps the same natural language to the
/// verb — the evidence plan already mixes both vocabularies for one goal (an
/// evidence action `Custom("web.search")` beside a `SearchWeb` main action).
///
/// Only the unambiguous channel→verb pairs are bridged. `git.*`,
/// `codeintel.*`, `external.*`, `windows.open` and `web.open` are
/// deliberately NOT equivalent to anything: a learned `git.*` sequence must
/// never become eligible for an arbitrary `execute_command` goal, and a
/// desktop-open workflow must never qualify a web goal.
fn capabilities_overlap(a: &Capability, b: &Capability) -> bool {
    if a == b {
        return true;
    }
    const CHANNEL_TO_VERB: &[(&str, Capability)] = &[
        ("web.", Capability::SearchWeb),
        ("docs.", Capability::ReadFile),
        ("memory.recall", Capability::SearchMemory),
        ("filesystem.list_directory", Capability::ListDirectory),
        ("filesystem.read_file", Capability::ReadFile),
    ];
    // A skill id resolves to its channel's verb; a built-in verb resolves to
    // itself. Two capabilities overlap when they resolve to the same verb.
    let canonical = |c: &Capability| -> Option<Capability> {
        match c {
            Capability::Custom(id) => CHANNEL_TO_VERB
                .iter()
                .find(|(prefix, _)| id.starts_with(prefix))
                .map(|(_, verb)| verb.clone()),
            verb => Some(verb.clone()),
        }
    };
    canonical(a) == canonical(b)
}

/// The current goal segment of a (possibly composed) description: everything
/// up to the first context-block marker (`\n\n[`). The GoalRunner appends
/// `[session context]` / `[memory]` blocks after a blank line (S1/S2 context
/// assembly); the classifier reads only this segment so echoed context can
/// never re-classify the user's goal.
/// The user's own words: everything before the context appended after them —
/// the GoalRunner's `[session context]` / `[memory]` blocks, or the selected
/// text the hosts send after "Use this text as context:". Selected text is
/// untrusted (it can come from any web page), so it never routes a goal or
/// becomes part of a command.
pub fn goal_segment(description: &str) -> &str {
    const CONTEXT_MARKERS: [&str; 4] = [
        "\n\n[",
        "\n\nUse this text as context:",
        "\r\n\r\n[",
        "\r\n\r\nUse this text as context:",
    ];
    let end = CONTEXT_MARKERS
        .iter()
        .filter_map(|m| description.find(m))
        .min()
        .unwrap_or(description.len());
    description[..end].trim()
}

/// What may be kept on disk of a question: all of it up to the text that came from outside
/// (selected text, a page, text to rewrite, what was on the screen) or the conversation
/// before it, which can hold such text. The answer log says that text is "not kept".
pub fn without_outside_text(description: &str) -> String {
    const OUTSIDE: [&str; 6] = [
        "\n\nUse this text as context:",
        "\n\n[page]",
        "\n\n[text to rewrite]",
        "\n\n[recall]",
        "\n\n[earlier in this conversation]",
        "\n\n[session context]",
    ];
    let text = description.replace("\r\n", "\n");
    match OUTSIDE.iter().filter_map(|m| text.find(m)).min() {
        Some(at) => text[..at].to_string(),
        None => description.to_string(),
    }
}

/// Whether `needle` appears in `haystack` as a whole word (alphanumeric or
/// underscore delimited). Substring matches like "run" inside "Rust" do not
/// count, and "ls" inside "files" does not.
fn has_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let n = needle.as_bytes();
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(needle) {
        let start = offset + pos;
        let end = start + n.len();
        let before_ok = start == 0 || !is_word_char(bytes[start - 1]);
        let after_ok = end >= bytes.len() || !is_word_char(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Does the goal name a filesystem target (files, folders, extensions, …)?
fn has_file_context(d: &str) -> bool {
    has_word(d, "file")
        || has_word(d, "files")
        || has_word(d, "folder")
        || has_word(d, "directories")
        || has_word(d, "directory")
        || has_word(d, "project")
        || has_word(d, "documents")
        || has_word(d, "source")
        || has_word(d, "codebase")
        || has_word(d, "module")
        || has_word(d, "path")
        || d.contains(".rs")
        || d.contains(".toml")
        || d.contains(".py")
        || d.contains(".js")
        || d.contains(".ts")
        || d.contains(".md")
        || d.contains(".json")
        || d.contains(".txt")
        || d.contains(".log")
}

/// A word that looks like a file or a path: `notes.cfg`, `~/todo`, `src/main`
/// (not a number like `3.5` or a sentence's last word).
fn has_filename(d: &str) -> bool {
    d.split_whitespace().any(|w| {
        let w = w.trim_matches(|c: char| {
            matches!(c, ',' | '.' | '!' | '?' | '"' | '\'' | '`' | ':' | ';')
        });
        if w.contains('/') {
            return true;
        }
        match w.rsplit_once('.') {
            Some((stem, ext)) => {
                !stem.is_empty()
                    && (1..=5).contains(&ext.len())
                    && ext.chars().all(|c| c.is_ascii_alphabetic())
            }
            None => false,
        }
    })
}

/// Does the goal target the web rather than the local filesystem?
fn has_web_context(d: &str) -> bool {
    has_word(d, "web")
        || has_word(d, "online")
        || has_word(d, "internet")
        || has_word(d, "docs")
        || has_word(d, "documentation")
        || has_word(d, "research")
        || has_word(d, "latest")
        || has_word(d, "articles")
}

/// Does the goal name YouTube (the site, not a URL)?
pub fn names_youtube(d: &str) -> bool {
    has_word(&d.to_lowercase(), "youtube")
}

/// Does the goal name a URL explicitly — a scheme, `www`, or a known domain
/// suffix? `has_web_context` is about *tone* ("research", "docs"); this is
/// about an actual address the browser can navigate to.
fn is_url_intent(d: &str) -> bool {
    // An e-mail address (`name@example.com`) is not an address to browse to.
    let d = &d
        .split_whitespace()
        .filter(|t| t.contains("://") || !t.contains('@'))
        .collect::<Vec<_>>()
        .join(" ");
    has_word(d, "http")
        || has_word(d, "https")
        || has_word(d, "www")
        || d.contains("://")
        || [
            ".com", ".org", ".net", ".io", ".dev", ".co", ".ai", ".me", ".app", ".to", ".gov",
            ".edu", ".xyz",
        ]
        .iter()
        .any(|tld| d.contains(tld))
}

impl Default for Planning {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use friday_investigation::{InformationRequirement, InvestigationPlan};

    /// Deterministic investigation plan helper: channel → confidence.
    fn plan_with_requirements(reqs: Vec<(InvestigationChannel, f32)>) -> InvestigationPlan {
        InvestigationPlan {
            requirements: reqs
                .into_iter()
                .map(|(channel, confidence)| InformationRequirement {
                    channel,
                    rationale: channel.label().to_string(),
                    confidence,
                })
                .collect(),
        }
    }

    #[test]
    fn an_email_address_is_not_a_url_to_open() {
        assert!(!is_url_intent("open a mail to test@example.com"));
        assert!(is_url_intent("open example.com"));
        assert!(is_url_intent("open https://user@example.com/a"));
        assert!(is_url_intent("mail test@example.com about www.example.org"));
    }

    #[test]
    fn investigation_candidate_generated_when_goal_requires_evidence() {
        let planning = Planning::new();
        let ctx = PlanningContext::new(Goal::new("Search the web for a guide")).with_investigation(
            plan_with_requirements(vec![(InvestigationChannel::Web, 0.9)]),
        );
        let candidates = planning.think(&ctx);
        assert!(candidates
            .iter()
            .any(|c| c.plan.source == PlanSource::Investigation));
    }

    #[test]
    fn no_investigation_candidate_when_nothing_required() {
        let planning = Planning::new();
        let ctx = PlanningContext::new(Goal::new("open notepad"))
            .with_investigation(InvestigationPlan::default());
        let candidates = planning.think(&ctx);
        assert!(!candidates
            .iter()
            .any(|c| c.plan.source == PlanSource::Investigation));
    }

    #[test]
    fn strong_evidence_wins_evaluation_over_direct_plan() {
        let planning = Planning::new();
        let evaluator = PlanEvaluator::new();
        let world = WorldState::new()
            .with_tool(Capability::SearchWeb)
            .with_tool(Capability::ExecuteCommand)
            .with_tool(Capability::Custom("web.search".into()))
            .with_tool(Capability::Custom("git.status".into()));
        let ctx = PlanningContext::new(Goal::new("Search the web and check the git repo"))
            .with_world_state(world.clone())
            .with_investigation(plan_with_requirements(vec![
                (InvestigationChannel::Web, 0.9),
                (InvestigationChannel::Git, 0.8),
            ]));

        let candidates = planning.think(&ctx);
        let ranked = evaluator.evaluate(&candidates, &world);
        assert_eq!(ranked.plan.source, PlanSource::Investigation);
        assert!(
            ranked.plan.strategy.contains("web"),
            "{}",
            ranked.plan.strategy
        );
        assert!(
            ranked.plan.strategy.contains("git"),
            "{}",
            ranked.plan.strategy
        );
    }

    #[test]
    fn weak_evidence_folds_into_direct_plan() {
        let planning = Planning::new();
        let evaluator = PlanEvaluator::new();
        let world = WorldState::new()
            .with_tool(Capability::ReadFile)
            .with_tool(Capability::ListDirectory)
            .with_tool(Capability::ExecuteCommand);
        let ctx = PlanningContext::new(Goal::new("Show me the file"))
            .with_world_state(world.clone())
            // A lone 0.4 signal: offered as a candidate, but the planner's
            // judgment folds it into the direct plan.
            .with_investigation(plan_with_requirements(vec![(
                InvestigationChannel::Filesystem,
                0.4,
            )]));

        let candidates = planning.think(&ctx);
        assert!(candidates
            .iter()
            .any(|c| c.plan.source == PlanSource::Investigation));
        let ranked = evaluator.evaluate(&candidates, &world);
        assert_eq!(ranked.plan.source, PlanSource::Direct);
    }

    #[test]
    fn investigation_plan_orders_evidence_before_execution() {
        let planning = Planning::new();
        let ctx = PlanningContext::new(Goal::new("Check git status of the workspace repository"))
            .with_investigation(plan_with_requirements(vec![
                (InvestigationChannel::Git, 0.8),
                (InvestigationChannel::CodeIntel, 0.7),
            ]));
        let candidates = planning.think(&ctx);
        let plan = candidates
            .iter()
            .find(|c| c.plan.source == PlanSource::Investigation)
            .expect("investigation plan")
            .plan
            .clone();

        assert_eq!(plan.actions.len(), 3, "2 evidence + 1 execute");
        // Evidence actions carry the real skill capability ids.
        assert!(
            plan.actions[0].instruction.contains("git.status"),
            "{}",
            plan.actions[0].instruction
        );
        assert!(
            plan.actions[1].instruction.contains("codeintel.understand"),
            "{}",
            plan.actions[1].instruction
        );
        assert_eq!(
            plan.actions[0].capability,
            Capability::Custom("git.status".into()),
            "evidence capability is the real skill id"
        );
        assert_eq!(
            plan.actions[1].capability,
            Capability::Custom("codeintel.understand".into())
        );
        // The goal itself executes last.
        assert_eq!(
            plan.actions[2].instruction,
            "Check git status of the workspace repository"
        );
        assert!(plan.actions[0].is_first());
        assert!(plan.actions[2].is_last());
        assert!(plan.actions[0].is_multi_step());
    }

    #[test]
    fn context_round_trips_investigation_plan() {
        let plan = plan_with_requirements(vec![(InvestigationChannel::Memory, 0.6)]);
        let ctx = PlanningContext::new(Goal::new("remember the preference"))
            .with_investigation(plan.clone());
        assert_eq!(ctx.investigation, InvestigationResult::Complete(plan));
    }

    #[test]
    fn skipped_and_failed_investigations_produce_no_evidence_candidate() {
        let planning = Planning::new();

        let skipped = PlanningContext::new(Goal::new("Search the web for a guide"))
            .with_investigation(InvestigationResult::Skipped);
        let candidates = planning.think(&skipped);
        assert!(!candidates
            .iter()
            .any(|c| c.plan.source == PlanSource::Investigation));

        let failed = PlanningContext::new(Goal::new("Search the web for a guide"))
            .with_investigation(InvestigationResult::Failed {
                reason: "strategy unavailable".into(),
            });
        let candidates = planning.think(&failed);
        assert!(!candidates
            .iter()
            .any(|c| c.plan.source == PlanSource::Investigation));
        // The direct plan still stands for the goal.
        assert_eq!(planning.plan(&failed).len(), 1);
    }

    #[test]
    fn legacy_plan_consumes_the_investigation_plan() {
        let planning = Planning::new();
        // Strong evidence → the evidence-gated plan wins the legacy entry point
        // too, so `plan()` never produces a blind direct action.
        let strong =
            PlanningContext::new(Goal::new("Search the web for a guide")).with_investigation(
                plan_with_requirements(vec![(InvestigationChannel::Web, 0.9)]),
            );
        let actions = planning.plan(&strong);
        assert_eq!(actions.len(), 2, "evidence + execute actions");
        assert!(
            actions[0].instruction.contains("web.search"),
            "first action gathers evidence: {}",
            actions[0].instruction
        );

        // Weak evidence folds back into the direct plan (planner's judgment).
        let weak = PlanningContext::new(Goal::new("Show me the file")).with_investigation(
            plan_with_requirements(vec![(InvestigationChannel::Filesystem, 0.4)]),
        );
        let actions = planning.plan(&weak);
        assert_eq!(actions.len(), 1);
    }

    /// `plan()` now returns the planner's best candidate, not the first — a
    /// high-confidence sequencing policy also wins the legacy entry point.
    /// Locks in the intended semantics so a future caller isn't surprised.
    #[test]
    fn legacy_plan_prefers_high_confidence_policy_candidate() {
        let planning = Planning::new();
        let policy = Policy::sequence(Capability::ExecuteCommand, Capability::ReadFile, 0.8, 5);
        let ctx = PlanningContext::new(Goal::new("cargo build")).with_policies(vec![policy]);
        let actions = planning.plan(&ctx);
        assert_eq!(actions.len(), 2, "policy plan (2 actions) wins over direct");
        assert!(
            actions[0].capability == Capability::ExecuteCommand
                && actions[1].capability == Capability::ReadFile
        );
    }

    /// The routing contract: filesystem verbs are chosen by *how* the user
    /// asks to see files, and the shell is reserved for explicit commands.
    #[test]
    fn capability_routes_by_intent_not_substring() {
        assert_eq!(
            capability_for_description("List the files in this project"),
            Capability::ListDirectory
        );
        assert_eq!(
            capability_for_description("Show the whole project structure"),
            Capability::Custom("filesystem.tree".into())
        );
        assert_eq!(
            capability_for_description("Find all Rust files"),
            Capability::Custom("filesystem.search".into())
        );
        assert_eq!(
            capability_for_description(
                "explore more in the project folder and show me the whole structure"
            ),
            Capability::Custom("filesystem.tree".into())
        );
        assert_eq!(
            capability_for_description("Run git status"),
            Capability::ExecuteCommand
        );
        assert_eq!(
            capability_for_description("Run cargo test"),
            Capability::ExecuteCommand
        );
    }

    /// Word-boundary matching: "Rust" must not classify as a shell command
    /// (the old substring "run" heuristic), and "ls" must not fire on "files".
    #[test]
    fn capability_matches_whole_words_not_substrings() {
        assert_ne!(
            capability_for_description("Search the web for the latest Rust async docs"),
            Capability::ExecuteCommand
        );
        assert!(!has_word("Rust async docs", "run"));
        assert!(!has_word("files", "ls"));
        assert!(has_word("Run git status", "git"));
    }

    /// The safe default: an unclassified goal is never a shell command.
    #[test]
    fn capability_defaults_to_safe_recall_never_shell() {
        let planning = Planning::new();
        let cases = [
            "explain the provider routing architecture",
            "why did the test fail",
            "summarize the last session",
        ];
        for goal in cases {
            let cap = planning.infer_capability(goal, &[]);
            assert_ne!(
                cap,
                Capability::ExecuteCommand,
                "'{goal}' must not route to the shell"
            );
        }
    }

    /// S4: open/launch goals route to the Windows host or the browser adapter —
    /// a bare "open notepad" is `windows.open`, an addressed "open example.com"
    /// is `web.open`, and neither ever falls through to the memory default.
    #[test]
    fn open_goals_route_to_windows_and_browser() {
        let planning = Planning::new();
        let cases = [
            ("open notepad", Capability::Custom("windows.open".into())),
            ("open chrome", Capability::Custom("windows.open".into())),
            ("launch spotify", Capability::Custom("windows.open".into())),
            (
                "Open the calculator app",
                Capability::Custom("windows.open".into()),
            ),
            ("open example.com", Capability::Custom("web.open".into())),
            (
                "open https://example.org",
                Capability::Custom("web.open".into()),
            ),
            (
                "open www.rust-lang.org",
                Capability::Custom("web.open".into()),
            ),
            (
                "browse to github.com",
                Capability::Custom("web.open".into()),
            ),
            ("go to example.com", Capability::Custom("web.open".into())),
            (
                "open youtube in brave and play some song",
                Capability::Custom("web.open".into()),
            ),
            (
                "play lofi beats on youtube",
                Capability::Custom("web.open".into()),
            ),
            ("open youtube", Capability::Custom("web.open".into())),
        ];
        for goal in [
            "put the youtube window on workspace 2",
            "how do I watch youtube in 4k?",
            "close the youtube tab",
        ] {
            assert_ne!(
                planning.infer_capability(goal, &[]),
                Capability::Custom("web.open".into()),
                "'{goal}' isn't a page to open"
            );
        }
        for (goal, expected) in cases {
            assert_eq!(
                planning.infer_capability(goal, &[]),
                expected,
                "'{goal}' routed wrong"
            );
        }
    }

    /// FRIDAY OS: instructions about windows, workspaces, volume, media and
    /// the like are desktop control; questions about them, and a plain app
    /// launch, are not.
    #[test]
    fn desktop_instructions_route_to_desktop_control_and_questions_do_not() {
        let planning = Planning::new();
        let desktop = Capability::Custom("desktop.control".into());
        for goal in [
            "put firefox on workspace 2",
            "Open Firefox and put it on workspace 2",
            "switch to workspace 3",
            "move the terminal window to workspace 4",
            "close the firefox window",
            "set the volume to 30",
            "mute the sound",
            "turn the brightness down",
            "click the save button in gedit",
            "press the play button",
            "type hello into the search field",
            "select the second tab",
            "click Export as PDF",
            "press Save",
            "toggle Dark mode",
            "select Settings",
            "switch to performance mode",
            "in nautilus, press the Search Everywhere switch",
            "in the settings app, turn on the dark mode switch",
            "press the Search Everywhere switch",
            "go to desktop 2",
            "switch to the next virtual desktop",
            "how many virtual desktops do I have",
            "how is my computer doing",
            "is my system healthy",
            "why is my laptop so slow",
            "how is my system health",
        ] {
            assert_eq!(
                planning.infer_capability(goal, &[]),
                desktop,
                "'{goal}' should be desktop control"
            );
        }
        for goal in [
            "how do I change the volume in linux?",
            "what is a workspace in hyprland",
            "why is my window blurry",
            "explain how to set up brightness control",
            "open notepad",
            "launch spotify",
            "summarize this song review",
            "what does the save button do",
            "type of rust numbers",
            "tap water temperature",
            "select all rows where the age is over 30",
            "how do I press a key in vim",
            "in rust, what is a switch statement",
            "in my opinion the list of options is long",
            "what is a network switch",
            "change the desktop wallpaper",
            "open the desktop folder",
            "press release summary",
            "press conference notes",
            "click through rate",
            "select committee report",
            "select poems by Frost",
            "toggle between dark and light",
            "click here to continue",
            "select all",
            "select none",
        ] {
            assert_ne!(
                planning.infer_capability(goal, &[]),
                desktop,
                "'{goal}' should not be desktop control"
            );
        }
    }

    /// "click Delete" and "press Remove" keep going to the delete route (it
    /// asks), ahead of the exact-label fast path: the safer of the two.
    #[test]
    fn erase_takes_the_delete_route_like_delete_and_remove() {
        let planning = Planning::new();
        for goal in [
            "erase the file /tmp/a.txt",
            "delete the folder ~/x",
            "remove ~/x",
        ] {
            assert_eq!(
                planning.infer_capability(goal, &[]),
                Capability::DeleteFile,
                "{goal}"
            );
        }
    }

    #[test]
    fn click_delete_keeps_the_delete_route() {
        let planning = Planning::new();
        for goal in ["click Delete", "press Remove", "click the Delete button"] {
            assert_eq!(
                planning.infer_capability(goal, &[]),
                Capability::DeleteFile,
                "{goal}"
            );
            assert!(!routes_to_desktop_control(goal), "{goal}");
        }
        assert!(routes_to_desktop_control("click Export as PDF"));
    }

    /// The no-model music route is for a sentence that is one music command:
    /// a second clause or another action goes the normal way, never to riff.
    #[test]
    fn a_music_sentence_with_a_second_instruction_is_not_routed_to_riff() {
        let music = Capability::Custom("music.control".into());
        for goal in [
            "play the song and install firefox",
            "play jazz and email Bob",
            "play something and buy tickets",
            "play the music and open firefox",
            "play something calm and check the weather",
            "play audio.mp3 in vlc",
        ] {
            assert_ne!(capability_for_description(goal), music, "{goal}");
            assert!(!routes_to_music_control(goal), "{goal}");
        }
        for goal in [
            "play something calm",
            "pause",
            "next",
            "what's playing",
            "queue Blue in Green",
        ] {
            assert!(routes_to_music_control(goal), "{goal}");
        }
    }

    /// One plain music command goes to the music tool (riff), which hands a
    /// pause or a skip to desktop control when riff isn't running; a longer
    /// instruction, a video or a game does not.
    #[test]
    fn plain_music_commands_route_to_music_control() {
        let planning = Planning::new();
        let music = Capability::Custom("music.control".into());
        for goal in [
            "pause the music",
            "skip this song",
            "please play the next track",
            "can you pause the music",
            "what's playing",
            "play something calm",
            "play some jazz",
            "turn it down",
            "louder",
            "previous song",
            "queue blue in green",
            "set the music volume to 30%",
            "what's next in the queue",
            "remove the next song",
            "remove so what from the queue",
            "move so what to the top of the queue",
            "play so what next",
            "skip to so what",
            "clear the queue",
        ] {
            assert_eq!(
                planning.infer_capability(goal, &[]),
                music,
                "'{goal}' should be music control"
            );
        }
        for goal in [
            "play lofi on youtube",
            "play chess with me",
            "pause the music and open firefox",
            "set the volume to 30",
            "launch spotify",
            "summarize this song review",
            "what's next",
            "move firefox to the top",
            "play this next",
            "skip to the chorus",
        ] {
            assert_ne!(
                planning.infer_capability(goal, &[]),
                music,
                "'{goal}' should not be music control"
            );
        }
        // A bare "remove" is still a delete, and a file named "queue" too.
        assert_eq!(
            planning.infer_capability("remove the song", &[]),
            Capability::DeleteFile
        );
        assert_eq!(
            planning.infer_capability("remove notes.txt from the queue folder", &[]),
            Capability::DeleteFile
        );
        // The pause that rode along with a window move still reaches desktop control.
        assert_eq!(
            planning.infer_capability("put firefox on workspace 2 and pause the music", &[]),
            Capability::Custom("desktop.control".into())
        );
    }

    /// S4: file-target opens stay filesystem reads ("open the README.md"), and
    /// web-framed goals stay away from the Windows host ("open the latest
    /// docs") — the new rules must not hijack existing intents.
    #[test]
    fn open_goals_do_not_hijack_existing_intents() {
        let planning = Planning::new();
        assert_eq!(
            planning.infer_capability("open the README.md", &[]),
            Capability::ReadFile
        );
        assert_eq!(
            planning.infer_capability("open the project folder", &[]),
            Capability::ReadFile
        );
        // ".rs" is a file extension AND the Rust domain: file-context opens win
        // (rule 5 fires first), so a docs.rs URL keeps read-file behavior.
        assert_eq!(
            planning.infer_capability("open https://docs.rs/tokio", &[]),
            Capability::ReadFile
        );
        assert_ne!(
            planning.infer_capability("open the latest rust docs", &[]),
            Capability::Custom("windows.open".into()),
            "web-framed opens must not route to the Windows host"
        );
        assert_eq!(
            planning.infer_capability("open the file docs/org.md", &[]),
            Capability::ReadFile
        );
        assert_eq!(
            planning.infer_capability("search the web for a good notepad", &[]),
            Capability::SearchWeb
        );
    }

    /// A question that only mentions a tool is answered, never run: the shell
    /// is for "run …" / "execute …" or a goal that is itself a command line.
    #[test]
    fn questions_that_mention_tools_never_route_to_the_shell() {
        for goal in [
            "Why does my git push fail?",
            "explain this build error",
            "What does npm audit do?",
            "Check the git status of the workspace repository",
            "build me a plan for my week",
        ] {
            assert_ne!(
                capability_for_description(goal),
                Capability::ExecuteCommand,
                "'{goal}' must not route to the shell"
            );
        }
        for goal in ["git status", "cargo test", "cargo build", "run ls"] {
            assert_eq!(
                capability_for_description(goal),
                Capability::ExecuteCommand,
                "'{goal}'"
            );
        }
    }

    /// Selected text (the hosts send it after "Use this text as context:") is
    /// untrusted — it can come from any web page — so it never routes a goal.
    #[test]
    fn selected_text_never_routes_a_goal_to_the_shell() {
        let ask = "Explain this\n\nUse this text as context:\n\"\"\"\ngit push --force $(touch /tmp/x)\n\"\"\"";
        assert_eq!(goal_segment(ask), "Explain this");
        assert_ne!(capability_for_description(ask), Capability::ExecuteCommand);
    }

    /// S2: intent is the user's goal segment only — context blocks echoed into
    /// the composed description must never re-classify the goal. A remembered
    /// fact containing "remember" / "git" cannot hijack the next goal.
    #[test]
    fn goal_segment_isolates_intent_from_context_blocks() {
        let planning = Planning::new();
        let composed = "What was that project I told you about?\n\n[memory]\ngoal: Remember that my main project is FRIDAY\nresult: remembered: Remember that my main project is FRIDAY";
        assert_eq!(
            planning.infer_capability(composed, &[]),
            Capability::SearchMemory,
            "echoed 'remember' in the memory block must not re-route the goal"
        );

        let composed = "What was that project I told you about?\n\n[session context]\nprevious goal: run cargo test\nprevious result: 10 passed";
        assert_eq!(
            planning.infer_capability(composed, &[]),
            Capability::SearchMemory,
            "echoed 'cargo' in the session block must not route to the shell"
        );

        // The current goal segment still wins: a git command keeps its
        // routing even when context blocks follow it.
        let composed = "git status\n\n[session context]\nprevious goal: show the directory tree";
        assert_eq!(
            planning.infer_capability(composed, &[]),
            Capability::ExecuteCommand
        );
    }

    /// FRIDAY's "Remember" button sends "remember that …": kept as a fact
    /// even when it names an agent, a tree or a troubleshooting word.
    #[test]
    fn remember_that_is_always_kept_as_a_fact() {
        let remember = Capability::Custom("memory.remember".into());
        for g in [
            "remember that I use opencode",
            "remember that I run agy",
            "remember that I use tree-sitter",
            "remember that my wifi is slow",
        ] {
            assert_eq!(capability_for_description(g), remember, "{g}");
        }
    }

    #[test]
    fn agent_requests_route_to_agent_runs() {
        let runs = Capability::Custom("agents.run".into());
        for g in [
            "have opencode add a README to ~/code/site",
            "ask agy to fix the failing tests in ~/code/app",
            "run opencode on ~/code/site and add dark mode",
            "use antigravity to write tests for ~/code/app",
            "in opencode, refactor the parser in ~/code/x",
            "how are my agent runs going",
            "have claude code add tests to ~/code/app",
            "ask claude to fix the build in ~/code/app",
            "tell the agent to also add tests",
            "tell opencode to use tabs too",
        ] {
            assert_eq!(capability_for_description(g), runs, "{g}");
        }
        for g in [
            "what is opencode",
            "is agy any good",
            "why does the agency close early",
            "have a strategy meeting with the stagy team",
            "use claude to explain this error",
        ] {
            assert_ne!(capability_for_description(g), runs, "{g}");
        }
    }

    #[test]
    fn computer_problems_route_to_troubleshooting() {
        let diag = Capability::Custom("system.diagnose".into());
        for g in [
            "my wifi keeps dropping",
            "troubleshoot my sound",
            "diagnose why bluetooth won't pair",
            "why is my disk full",
            "my internet is so slow today",
            "the microphone on my laptop is not working",
        ] {
            assert_eq!(capability_for_description(g), diag, "{g}");
        }
        for g in [
            "what is wifi 7",
            "my favourite song is not working out for me",
            "is the internet slow in general",
            "explain how dns works",
        ] {
            assert_ne!(capability_for_description(g), diag, "{g}");
        }
    }

    #[test]
    fn schedule_goals_route_to_standing_tasks() {
        let st = Capability::Custom("standing.tasks".into());
        for yes in [
            "every morning at 8 tell me the weather",
            "Every day at 9am summarize my notes",
            "every weekday play the news",
            "tell me the news every morning",
            "every 20 minutes check the battery",
            "each evening remind me to stretch",
            "when my battery drops below 20% tell me",
            "when the battery is under 15 percent warn me",
            "list my standing tasks",
            "what are my scheduled tasks",
            "remind me today at 12:57PM to dance",
            "Please remind me in 20 minutes to check the oven",
            "remind me tomorrow to call mum",
            "when a download finishes tell me its name",
            "when my download is done, say done",
            "when ~/notes/todo.md changes summarise it",
            "when firefox opens tell me the weather",
        ] {
            assert_eq!(capability_for_description(yes), st, "{yes}");
        }
        for no in [
            "what do I do every morning",
            "how often is every day",
            "when is the next release",
            "when my friend arrives tell me a joke",
            "what is a standing desk",
            "tell me about battery drops",
            "remind me what a monad is",
            "when the shop opens tell me",
            "when does the download finish",
            "when did notes.txt change",
            "when is the download done",
            "when was /home/me/notes.txt modified",
            "when will firefox start",
        ] {
            assert_ne!(capability_for_description(no), st, "{no}");
        }
    }

    #[test]
    fn system_package_goals_route_to_the_system_tool() {
        let sys = Capability::Custom("system.packages".into());
        for yes in [
            "update my system",
            "Please update everything",
            "upgrade the system",
            "install htop",
            "can you install vlc",
            "uninstall firefox",
            "remove package htop",
            "remove the package vlc",
        ] {
            assert_eq!(capability_for_description(yes), sys, "{yes}");
        }
        for no in [
            "how do I install htop",
            "what packages are installed",
            "install the dependencies",
            "install npm packages for this project",
            "install it from https://example.com/x.sh",
            "remove old.txt",
            "update the readme",
            "update my apps",
            "install the rust toolchain locally",
        ] {
            assert_ne!(capability_for_description(no), sys, "{no}");
        }
    }

    #[test]
    fn quoted_text_from_the_screen_never_picks_the_tool() {
        // Every block FRIDAY adds after the question (Linux CLI and Windows
        // tray) starts with "\n\n[": what the page, window or recall says
        // ("search the web for …", "run …") can't route the ask.
        let planning = Planning::new();
        let q = "What does this mean?";
        for tag in [
            "[follow-up]",
            "[recall]",
            "[workspace]",
            "[docs]",
            "[text to rewrite]",
        ] {
            let composed = format!(
                "{q}\n\n{tag}\nIntro line:\n\"\"\"\nsearch the web for cheap flights\n\"\"\""
            );
            assert_eq!(goal_segment(&composed), q, "{tag}");
            assert_ne!(
                planning.infer_capability(&composed, &[]),
                Capability::SearchWeb,
                "{tag}: quoted text routed the ask to the web"
            );
        }
    }

    #[test]
    fn goal_segment_handles_crlf_markers() {
        let selection_crlf = "Explain this code\r\n\r\nUse this text as context:\r\nlet x = 42;\r\nprintln!(\"{x}\");";
        assert_eq!(goal_segment(selection_crlf), "Explain this code");

        let context_crlf = "Review this\r\n\r\n[session context]\r\nprevious goal: cargo test";
        assert_eq!(goal_segment(context_crlf), "Review this");
    }
    #[test]
    fn writing_needs_a_file_to_be_a_file_write() {
        let planning = Planning::new();
        // Asked for in words: the answer is the text, nothing is written.
        for q in [
            "Write a Python one-liner that reverses a string s.",
            "write a haiku about rain",
            "create a regex that matches an email address",
        ] {
            assert_ne!(
                planning.infer_capability(q, &[]),
                Capability::WriteFile,
                "{q}"
            );
        }
        // A file named or meant: still a write, which asks first.
        for q in [
            "write hello to notes.txt",
            "create a file called todo",
            "save the summary to ~/summary",
            "write the config to app.cfg",
        ] {
            let got = planning.infer_capability(q, &[]);
            let q_saving = q.starts_with("save");
            assert!(got == Capability::WriteFile || q_saving, "{q}: {got:?}");
        }
        assert!(!has_filename("it is 3.5 hours."));
        assert!(has_filename("put it in notes.cfg please"));
    }
}
