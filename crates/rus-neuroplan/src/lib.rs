//! GROUND: grounded neurosymbolic planning.
//!
//! Closes the loop between an LLM and an answer-set solver:
//!
//! 1. **Synthesis** — the LLM turns a natural-language goal into a formal
//!    [`ProblemGenerationSchema`] via a forced tool call, prompted with the
//!    domain's exact vocabulary.
//! 2. **Domain-checked grounding** — [`Domain::validate_schema`](rus_asp::Domain)
//!    catches unknown fluents / arity errors *before* solving; on failure the
//!    structured report is fed back to the LLM to repair the *encoding*.
//! 3. **Anytime solve** — Clingo solves under a deadline; any answer it returns
//!    is constraint-satisfying by construction.
//! 4. **Unsat-core-guided repair** — on UNSAT, a minimal conflict (or unreachable
//!    goal / horizon) is localized and fed back to the LLM. Horizon shortfalls
//!    are fixed mechanically without spending an LLM call.
//! 5. **Validate + certify** — the plan is independently validated and a
//!    certificate (answer set + satisfied goals + domain hash) is attached.
//!
//! This targeted repair signal — grounding errors and minimal conflicts rather
//! than "the solver failed, try again" — is the differentiator over generic
//! LLM-as-formalizer re-prompting.

mod error;
pub mod shield_synthesis;

pub use error::NeuroError;
pub use shield_synthesis::{SafetyConfig, SafetyConstraintSynthesizer};

use rus_asp::parser::AnswerSet;
use rus_asp::{
    AspSolver, ConflictExplanation, Domain, GroundingReport, PlanStep, PlanTranslator,
    PlanningProblem, ProblemGenerationSchema, ValidationReport,
};
use rus_reasoning::provider::LlmRequestBuilder;
use rus_reasoning::{LlmProvider, ToolChoice, ToolDefinition};
use rus_skills::plan::Plan;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;
use tracing::{debug, warn};

/// How the planner reacts to an UNSAT solve. The benchmark baselines are
/// exactly these strategies, so they double as the paper's ablation knobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairStrategy {
    /// **GROUND (ours):** localize a minimal conflict / unreachable goal /
    /// horizon shortfall and feed that *targeted* explanation back to the LLM.
    Conflict,
    /// **SOTA recipe:** re-prompt with only a generic "the solver returned
    /// UNSAT, revise" message — no conflict localization.
    Generic,
    /// **Single-shot:** no LLM repair on UNSAT; fall straight to relaxation.
    None,
}

/// Configuration for the GROUND planner.
#[derive(Debug, Clone)]
pub struct GroundConfig {
    /// Max LLM repair rounds (grounding + conflict combined).
    pub max_repair_iterations: u32,
    /// Anytime solver deadline in seconds (0 = no clingo time limit).
    pub deadline_secs: u64,
    /// Initial planning horizon (max steps).
    pub default_horizon: u32,
    /// Largest horizon a mechanical bump may reach.
    pub max_horizon: u32,
    /// Whether to fall back to blind relaxation when repair is exhausted.
    pub allow_blind_relaxation: bool,
    /// Token budget per LLM call (reasoning models need headroom).
    pub max_tokens: usize,
    /// Sampling temperature (low for reproducible benchmark runs).
    pub temperature: f32,
    /// Whether to run the domain-checked grounding validator before solving.
    pub use_grounding_check: bool,
    /// How to react to UNSAT.
    pub repair: RepairStrategy,
}

impl Default for GroundConfig {
    fn default() -> Self {
        Self {
            max_repair_iterations: 4,
            deadline_secs: 10,
            default_horizon: 25,
            max_horizon: 60,
            allow_blind_relaxation: true,
            max_tokens: 8192,
            temperature: 0.2,
            use_grounding_check: true,
            repair: RepairStrategy::Conflict,
        }
    }
}

impl GroundConfig {
    /// **B4 — GROUND (ours):** grounding check + unsat-core-guided repair.
    pub fn ground() -> Self {
        Self::default()
    }

    /// **B3 — SOTA recipe:** no grounding check; generic UNSAT re-prompting.
    pub fn generic_reprompt() -> Self {
        Self {
            use_grounding_check: false,
            repair: RepairStrategy::Generic,
            ..Self::default()
        }
    }

    /// **B2 — single-shot:** no grounding check, no LLM repair (blind relax only).
    pub fn single_shot() -> Self {
        Self {
            use_grounding_check: false,
            repair: RepairStrategy::None,
            ..Self::default()
        }
    }
}

/// Final outcome of a GROUND planning attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroundOutcome {
    /// Solved on the grounded problem as synthesized/repaired.
    Solved,
    /// Solved only after blind constraint relaxation (last resort).
    SolvedRelaxed,
    /// Remained unsatisfiable after the repair budget was exhausted.
    UnsolvedUnsat,
    /// The LLM never produced a grounded problem.
    SynthesisFailed,
}

/// A self-contained, machine-checkable certificate for a produced plan.
///
/// It records everything needed to *independently re-verify* the plan: the
/// domain hash, the initial state, goals, hard constraints, objects, and the
/// answer-set witness (the `occurs/2` atoms). [`Certificate::verify`] rebuilds
/// the problem and re-runs the solver-backed validator — so a third party can
/// confirm the plan is sound without trusting the planner.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Certificate {
    /// Domain name.
    pub domain: String,
    /// Stable hash of the domain's ASP encoding.
    pub domain_hash: String,
    /// Initial-state facts (negated facts prefixed with `-`).
    pub initial_state: Vec<String>,
    /// Required goals that the plan satisfies.
    pub satisfied_goals: Vec<String>,
    /// Hard constraint expressions enforced.
    pub constraints: Vec<String>,
    /// Objects by type.
    pub objects: std::collections::HashMap<String, Vec<String>>,
    /// The `occurs/2` atoms of the answer set (the witness).
    pub answer_atoms: Vec<String>,
    /// Whether the answer set was proven optimal.
    pub optimal: bool,
    /// Planning horizon used.
    pub horizon: u32,
}

impl Certificate {
    /// Recover the plan steps from the answer-set witness.
    pub fn plan_steps(&self) -> Vec<PlanStep> {
        let mut steps: Vec<PlanStep> = self
            .answer_atoms
            .iter()
            .filter_map(|s| rus_asp::Atom::parse(s).ok())
            .filter(|a| a.predicate == "occurs" && a.arguments.len() == 2)
            .filter_map(|a| {
                a.arguments[1]
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .map(|t| PlanStep::new(a.arguments[0].clone(), t))
            })
            .collect();
        steps.sort_by_key(|s| s.time);
        steps
    }

    /// Independently verify the certificate against `domain`: the domain hash
    /// must match, and the recorded plan must validate (executable, achieves the
    /// goals, respects the constraints) when re-checked by the solver.
    pub async fn verify(&self, domain: &Domain, solver: &AspSolver) -> bool {
        let mut hasher = DefaultHasher::new();
        domain.to_asp().hash(&mut hasher);
        if format!("{:016x}", hasher.finish()) != self.domain_hash {
            return false;
        }
        let mut prob = PlanningProblem::new("verify");
        for f in &self.initial_state {
            prob = match f.strip_prefix('-') {
                Some(p) => prob.with_initial_negation(p),
                None => prob.with_initial_state(f),
            };
        }
        for g in &self.satisfied_goals {
            prob = prob.with_goal(g);
        }
        for c in &self.constraints {
            prob = prob.with_constraint(c);
        }
        for (t, objs) in &self.objects {
            prob = prob.with_objects(t, objs.clone());
        }
        prob.max_steps = self.horizon;
        match solver
            .validate_plan(domain, &prob, &self.plan_steps())
            .await
        {
            Ok(r) => r.valid,
            Err(_) => false,
        }
    }
}

/// Per-attempt metrics (everything the benchmark records).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroundMetrics {
    /// Total LLM calls (initial synthesis + repairs).
    pub llm_calls: u32,
    /// Repair rounds driven by grounding errors.
    pub grounding_repairs: u32,
    /// Repair rounds driven by solver conflicts.
    pub conflict_repairs: u32,
    /// Mechanical horizon increases (no LLM call).
    pub horizon_bumps: u32,
    /// Calls to the solver's primary solve path.
    pub solver_calls: u32,
    /// Calls to conflict analysis (each does several internal solves).
    pub conflict_analyses: u32,
    /// Whether blind relaxation was used.
    pub used_blind_relaxation: bool,
    /// Total input tokens across LLM calls.
    pub input_tokens: usize,
    /// Total output tokens across LLM calls.
    pub output_tokens: usize,
    /// Wall-clock time in milliseconds.
    pub total_ms: u64,
}

/// Result of a GROUND planning attempt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroundResult {
    /// Outcome category.
    pub outcome: GroundOutcome,
    /// Whether a plan was produced (any outcome except failures).
    pub success: bool,
    /// The plan's action steps (for validation / inspection).
    pub plan_steps: Vec<PlanStep>,
    /// The executable plan (not serialized).
    #[serde(skip)]
    pub plan: Option<Plan>,
    /// The final (grounded) problem schema.
    pub final_schema: Option<ProblemGenerationSchema>,
    /// Independent validation of the produced plan.
    pub validation: Option<ValidationReport>,
    /// Plan certificate.
    pub certificate: Option<Certificate>,
    /// The last conflict explanation, if the problem stayed UNSAT.
    pub last_conflict: Option<ConflictExplanation>,
    /// Metrics for this attempt.
    pub metrics: GroundMetrics,
    /// Human-readable trace of what happened each round.
    pub trace: Vec<String>,
}

/// The GROUND planner.
pub struct GroundPlanner {
    provider: Arc<dyn LlmProvider>,
    solver: AspSolver,
    translator: PlanTranslator,
    config: GroundConfig,
}

impl GroundPlanner {
    /// Create a planner from an LLM provider and a solver.
    pub fn new(provider: Arc<dyn LlmProvider>, solver: AspSolver, config: GroundConfig) -> Self {
        Self {
            provider,
            solver,
            translator: PlanTranslator::new().with_robot_defaults(),
            config,
        }
    }

    /// Override the plan translator.
    pub fn with_translator(mut self, translator: PlanTranslator) -> Self {
        self.translator = translator;
        self
    }

    /// Plan for a natural-language goal against a domain, returning a full trace.
    pub async fn plan(
        &self,
        nl_goal: &str,
        context: Option<&str>,
        domain: &Domain,
    ) -> Result<GroundResult, NeuroError> {
        let start = Instant::now();
        let mut metrics = GroundMetrics::default();
        let mut trace = Vec::new();

        // Initial synthesis.
        let mut schema = self
            .synthesize(nl_goal, context, domain, None, None, &mut metrics)
            .await?;
        trace.push(format!("synthesized problem '{}'", schema.name));

        let mut iteration = 0u32;
        let mut horizon = self.config.default_horizon;
        let mut last_conflict: Option<ConflictExplanation> = None;

        loop {
            // 1. Grounding check (B4 only).
            let report: GroundingReport = if self.config.use_grounding_check {
                domain.validate_schema(&schema)
            } else {
                GroundingReport::default()
            };
            if self.config.use_grounding_check && !report.is_grounded() {
                trace.push(format!(
                    "grounding failed: {} error(s)",
                    report.error_count()
                ));
                if iteration >= self.config.max_repair_iterations {
                    return Ok(self.finish_failure(
                        GroundOutcome::SynthesisFailed,
                        schema,
                        last_conflict,
                        metrics,
                        trace,
                        start,
                    ));
                }
                let feedback = report.explain(domain).unwrap_or_default();
                schema = self
                    .synthesize(
                        nl_goal,
                        context,
                        domain,
                        Some(&feedback),
                        Some(&schema),
                        &mut metrics,
                    )
                    .await?;
                metrics.grounding_repairs += 1;
                iteration += 1;
                trace.push("re-synthesized after grounding feedback".to_string());
                continue;
            }

            // 2. Build + solve.
            let mut problem = schema.to_problem();
            problem.domain = Some(domain.name.clone());
            problem.max_steps = horizon;

            metrics.solver_calls += 1;
            let result = self.solver.solve(domain, &problem).await?;

            if result.is_success() {
                let answer = result.best_answer().ok_or_else(|| {
                    NeuroError::Internal("solver reported success but no answer set".into())
                })?;
                trace.push(format!("solved at horizon {horizon}"));
                return Ok(self
                    .finish_success(
                        GroundOutcome::Solved,
                        domain,
                        &problem,
                        answer,
                        horizon,
                        schema,
                        metrics,
                        trace,
                        start,
                    )
                    .await);
            }

            // 3. UNSAT → react according to the repair strategy.
            match self.config.repair {
                // B4 (ours): localize a minimal conflict and repair from it.
                RepairStrategy::Conflict => {
                    metrics.conflict_analyses += 1;
                    let conflict = self.solver.explain_unsat(domain, &problem).await?;
                    trace.push(format!("UNSAT: {}", conflict.label()));
                    last_conflict = Some(conflict.clone());

                    // Horizon shortfall → mechanical bump, no LLM call.
                    if let ConflictExplanation::HorizonTooSmall { suggested, .. } = &conflict {
                        if *suggested > horizon && *suggested <= self.config.max_horizon {
                            horizon = *suggested;
                            metrics.horizon_bumps += 1;
                            trace.push(format!("bumped horizon to {horizon}"));
                            continue;
                        }
                    }
                    if iteration < self.config.max_repair_iterations {
                        let feedback = conflict.to_repair_prompt();
                        schema = self
                            .synthesize(
                                nl_goal,
                                context,
                                domain,
                                Some(&feedback),
                                Some(&schema),
                                &mut metrics,
                            )
                            .await?;
                        metrics.conflict_repairs += 1;
                        iteration += 1;
                        trace.push("re-synthesized after conflict feedback".to_string());
                        continue;
                    }
                }
                // B3 (SOTA): generic re-prompt with no conflict localization.
                RepairStrategy::Generic => {
                    trace.push("UNSAT (generic re-prompt)".to_string());
                    if iteration < self.config.max_repair_iterations {
                        let feedback = "The ASP solver returned UNSATISFIABLE for your problem \
                            encoding: no plan satisfies it. Re-check the goals, initial state, \
                            objects, and any constraints, and emit a corrected problem.";
                        schema = self
                            .synthesize(
                                nl_goal,
                                context,
                                domain,
                                Some(feedback),
                                Some(&schema),
                                &mut metrics,
                            )
                            .await?;
                        metrics.conflict_repairs += 1;
                        iteration += 1;
                        trace.push("re-synthesized after generic UNSAT feedback".to_string());
                        continue;
                    }
                }
                // B2 (single-shot): no LLM repair; fall through to relaxation.
                RepairStrategy::None => {
                    trace.push("UNSAT (single-shot, no repair)".to_string());
                }
            }

            // 3c. Last resort: blind relaxation.
            if self.config.allow_blind_relaxation {
                let relaxed = problem.relax();
                metrics.solver_calls += 1;
                let r = self.solver.solve(domain, &relaxed).await?;
                if r.is_success() {
                    let answer = r.best_answer().ok_or_else(|| {
                        NeuroError::Internal("relaxed solve success but no answer set".into())
                    })?;
                    metrics.used_blind_relaxation = true;
                    trace.push("solved after blind relaxation".to_string());
                    // Validate against the ORIGINAL problem to report honestly
                    // whether hard constraints still hold.
                    return Ok(self
                        .finish_success(
                            GroundOutcome::SolvedRelaxed,
                            domain,
                            &problem,
                            answer,
                            horizon,
                            schema,
                            metrics,
                            trace,
                            start,
                        )
                        .await);
                }
            }

            // Exhausted.
            return Ok(self.finish_failure(
                GroundOutcome::UnsolvedUnsat,
                schema,
                last_conflict,
                metrics,
                trace,
                start,
            ));
        }
    }

    /// LLM problem synthesis (and repair) via a forced `emit_problem` tool call.
    async fn synthesize(
        &self,
        nl_goal: &str,
        context: Option<&str>,
        domain: &Domain,
        feedback: Option<&str>,
        prev: Option<&ProblemGenerationSchema>,
        metrics: &mut GroundMetrics,
    ) -> Result<ProblemGenerationSchema, NeuroError> {
        let system = build_system_prompt(domain);

        let mut user = format!("Goal: {nl_goal}");
        if let Some(ctx) = context {
            user.push_str(&format!("\nContext: {ctx}"));
        }

        // Attach the tool but let the model choose: strong models call it,
        // small models that lack tool support fall back to JSON-in-text (parsed
        // below). This is what makes the small-open-model experiments runnable.
        let mut builder = LlmRequestBuilder::new()
            .system(system)
            .user(user)
            .tool(emit_problem_tool())
            .tool_choice(ToolChoice::Auto)
            .max_tokens(self.config.max_tokens)
            .temperature(self.config.temperature);

        if let (Some(fb), Some(prev_schema)) = (feedback, prev) {
            let prev_json = serde_json::to_string_pretty(prev_schema).unwrap_or_default();
            builder = builder.user(format!(
                "Your previous problem was rejected:\n{fb}\n\nPrevious problem JSON:\n{prev_json}\n\n\
                 Emit a corrected problem by calling emit_problem again.",
            ));
        }

        let response = self.provider.chat(builder.build()).await?;
        metrics.llm_calls += 1;
        metrics.input_tokens += response.usage.input_tokens;
        metrics.output_tokens += response.usage.output_tokens;

        // Path 1: a tool call (strong models).
        if let Some(call) = response
            .tool_calls()
            .into_iter()
            .find(|c| c.name == "emit_problem")
        {
            debug!(args = %call.arguments, "emit_problem tool args");
            let emitted: EmittedProblem = serde_json::from_value(call.arguments)
                .map_err(|e| NeuroError::Synthesis(format!("malformed problem schema: {e}")))?;
            return Ok(emitted.into_schema());
        }

        // Path 2: JSON object embedded in the text (small / non-tool models).
        let text = response.text().unwrap_or_default().to_string();
        let json = extract_json_object(text).ok_or_else(|| {
            NeuroError::Synthesis("model produced neither a tool call nor JSON".into())
        })?;
        debug!(json = %json, "emit_problem text JSON");
        let emitted: EmittedProblem = serde_json::from_str(&json)
            .map_err(|e| NeuroError::Synthesis(format!("malformed problem JSON: {e}")))?;
        Ok(emitted.into_schema())
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_success(
        &self,
        outcome: GroundOutcome,
        domain: &Domain,
        problem: &PlanningProblem,
        answer: &AnswerSet,
        horizon: u32,
        schema: ProblemGenerationSchema,
        mut metrics: GroundMetrics,
        trace: Vec<String>,
        start: Instant,
    ) -> GroundResult {
        let plan_steps = extract_steps(answer);
        let plan = self
            .translator
            .translate(answer, problem, Some(domain))
            .ok();
        let validation = self
            .solver
            .validate_plan(domain, problem, &plan_steps)
            .await
            .ok();
        let certificate = Some(build_certificate(domain, problem, answer, horizon));
        metrics.total_ms = start.elapsed().as_millis() as u64;

        GroundResult {
            outcome,
            success: true,
            plan_steps,
            plan,
            final_schema: Some(schema),
            validation,
            certificate,
            last_conflict: None,
            metrics,
            trace,
        }
    }

    fn finish_failure(
        &self,
        outcome: GroundOutcome,
        schema: ProblemGenerationSchema,
        last_conflict: Option<ConflictExplanation>,
        mut metrics: GroundMetrics,
        trace: Vec<String>,
        start: Instant,
    ) -> GroundResult {
        metrics.total_ms = start.elapsed().as_millis() as u64;
        warn!(?outcome, "GROUND failed to produce a plan");
        GroundResult {
            outcome,
            success: false,
            plan_steps: Vec::new(),
            plan: None,
            final_schema: Some(schema),
            validation: None,
            certificate: None,
            last_conflict,
            metrics,
            trace,
        }
    }
}

/// Build the synthesis system prompt with the domain's exact vocabulary.
fn build_system_prompt(domain: &Domain) -> String {
    let mut s = String::new();
    s.push_str(
        "You are a planning formalizer for a robot. Convert the user's natural-language goal \
         into a FORMAL planning problem for an answer-set (ASP) solver by calling the \
         `emit_problem` tool. Do not answer in prose.\n\n",
    );
    s.push_str(&format!("Domain: {}", domain.name));
    if let Some(d) = &domain.description {
        s.push_str(&format!(" — {d}"));
    }
    s.push('\n');

    if !domain.types.is_empty() {
        s.push_str("\nObject types and instances:\n");
        for t in &domain.types {
            s.push_str(&format!("- {}: {}\n", t.name, t.instances.join(", ")));
        }
    }

    s.push_str("\nFluents (state predicates for goals and initial_state) — name(argTypes):\n");
    for f in &domain.fluents {
        let params: Vec<&str> = f.parameters.iter().map(|p| p.type_name.as_str()).collect();
        let sig = if params.is_empty() {
            f.name.clone()
        } else {
            format!("{}({})", f.name, params.join(", "))
        };
        s.push_str(&format!("- {sig}"));
        if let Some(d) = &f.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }

    if !domain.actions.is_empty() {
        s.push_str("\nActions the planner may take (do not invent others):\n");
        for a in &domain.actions {
            let params: Vec<&str> = a.parameters.iter().map(|p| p.type_name.as_str()).collect();
            let sig = if params.is_empty() {
                a.name.clone()
            } else {
                format!("{}({})", a.name, params.join(", "))
            };
            s.push_str(&format!("- {sig}"));
            if let Some(d) = &a.description {
                s.push_str(&format!(": {d}"));
            }
            s.push('\n');
        }
    }

    s.push_str(
        "\nRules:\n\
         - Use ONLY the fluents above, each with exactly the right number of arguments.\n\
         - Ground every predicate with concrete lowercase object names from the instances; \
           do NOT use variables in goals or initial_state.\n\
         - initial_state must list every fluent that holds at the start (closed-world: \
           anything not listed is false).\n\
         - goals are the fluents that must hold at the end.\n\
         - IMPORTANT: every restriction, safety rule, or 'never/always/must not' phrase in the \
           request MUST become a constraint. A constraint is the forbidden situation written as \
           an ASP body over fluents (variables are uppercase). Examples: to forbid robot r2 ever \
           carrying anything, add the constraint \"holds(carrying(r2,P), T)\"; to forbid robot r1 \
           ever being at location a, add \"holds(at(r1,a), T)\". Do not omit a stated rule.\n\
         \n\
         Prefer calling the emit_problem tool. If you cannot use tools, reply with ONLY a single \
         JSON object with keys: name, goals (array of strings), initial_state (array of strings), \
         objects (map of type to array of names), and optional constraints (array of strings). \
         No prose, no markdown code fences.\n",
    );
    s
}

/// Extract the first balanced top-level JSON object from text (handles models
/// that wrap JSON in prose or markdown fences). Skips braces inside strings.
pub(crate) fn extract_json_object(text: String) -> Option<String> {
    let bytes = text.as_bytes();
    let start = text.find('{')?;
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for i in start..bytes.len() {
        let c = bytes[i] as char;
        if in_str {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[start..=i].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

/// The `emit_problem` tool. Predicates are plain strings like `on(a,b)`.
fn emit_problem_tool() -> ToolDefinition {
    ToolDefinition {
        name: "emit_problem".to_string(),
        description: "Emit the formal planning problem for the ASP solver. Every predicate is a \
                      string like \"on(a,b)\" or \"handempty\"."
            .to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "short problem name"},
                "goals": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "grounded fluents that must hold at the end, e.g. [\"on(a,b)\", \"on(b,c)\"]"
                },
                "initial_state": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "grounded fluents true at the start, e.g. [\"ontable(a)\", \"clear(a)\", \"handempty\"]"
                },
                "constraints": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "optional ASP denial bodies that must never hold"
                },
                "objects": {
                    "type": "object",
                    "additionalProperties": {"type": "array", "items": {"type": "string"}},
                    "description": "objects by type, e.g. {\"block\": [\"a\",\"b\",\"c\"]}"
                },
                "context": {"type": "string"}
            },
            "required": ["name", "goals", "initial_state", "objects"]
        }),
    }
}

/// A forgiving wire representation of the LLM's emitted problem.
///
/// Models vary in how they render predicates — a string `"on(a,b)"` or a
/// functor-argument array `["on","a","b"]`. [`Pred`] normalizes both.
#[derive(Debug, Deserialize)]
struct EmittedProblem {
    #[serde(default = "default_problem_name")]
    name: String,
    #[serde(default)]
    goals: Vec<Pred>,
    #[serde(default)]
    initial_state: Vec<Pred>,
    #[serde(default)]
    constraints: Vec<Pred>,
    #[serde(default)]
    objects: std::collections::HashMap<String, Vec<String>>,
    #[serde(default)]
    context: Option<String>,
}

fn default_problem_name() -> String {
    "problem".to_string()
}

impl EmittedProblem {
    fn into_schema(self) -> ProblemGenerationSchema {
        use rus_asp::{ConstraintSpec, GoalSpec};
        ProblemGenerationSchema {
            name: self.name,
            goals: self
                .goals
                .into_iter()
                .map(|p| GoalSpec {
                    predicate: p.0,
                    required: true,
                    priority: 100,
                })
                .collect(),
            initial_state: self.initial_state.into_iter().map(|p| p.0).collect(),
            constraints: self
                .constraints
                .into_iter()
                .map(|p| ConstraintSpec {
                    expression: p.0,
                    hard: true,
                })
                .collect(),
            objects: self.objects,
            preferred_actions: Vec::new(),
            context: self.context,
        }
    }
}

/// A predicate that deserializes from either a string (`"on(a,b)"`) or a
/// functor-argument array (`["on","a","b"]` → `on(a, b)`; `["handempty"]` → `handempty`).
#[derive(Debug)]
struct Pred(String);

impl<'de> Deserialize<'de> for Pred {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let v = serde_json::Value::deserialize(deserializer)?;
        match v {
            serde_json::Value::String(s) => Ok(Pred(s)),
            serde_json::Value::Array(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .map(|x| match x {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect();
                match parts.split_first() {
                    None => Err(serde::de::Error::custom("empty predicate array")),
                    Some((functor, args)) if args.is_empty() => Ok(Pred(functor.clone())),
                    Some((functor, args)) => Ok(Pred(format!("{}({})", functor, args.join(", ")))),
                }
            }
            other => Ok(Pred(other.to_string())),
        }
    }
}

/// Extract `(action, time)` plan steps from an answer set's `occurs/2` atoms.
fn extract_steps(answer: &AnswerSet) -> Vec<PlanStep> {
    let mut steps: Vec<PlanStep> = answer
        .atoms
        .iter()
        .filter(|a| a.is_occurs() && a.arguments.len() == 2)
        .filter_map(|a| {
            a.arguments[1]
                .trim()
                .parse::<u32>()
                .ok()
                .map(|t| PlanStep::new(a.arguments[0].clone(), t))
        })
        .collect();
    steps.sort_by_key(|s| s.time);
    steps
}

/// Build a plan certificate (answer-set witness + domain hash).
fn build_certificate(
    domain: &Domain,
    problem: &PlanningProblem,
    answer: &AnswerSet,
    horizon: u32,
) -> Certificate {
    let mut hasher = DefaultHasher::new();
    domain.to_asp().hash(&mut hasher);
    let domain_hash = format!("{:016x}", hasher.finish());

    let answer_atoms = answer
        .atoms
        .iter()
        .filter(|a| a.is_occurs())
        .map(|a| a.to_string())
        .collect();

    let initial_state = problem
        .initial_state
        .iter()
        .map(|s| {
            if s.negated {
                format!("-{}", s.predicate)
            } else {
                s.predicate.clone()
            }
        })
        .collect();

    Certificate {
        domain: domain.name.clone(),
        domain_hash,
        initial_state,
        satisfied_goals: problem
            .required_goals()
            .iter()
            .map(|g| g.predicate.clone())
            .collect(),
        constraints: problem
            .hard_constraints()
            .iter()
            .map(|c| c.expression.clone())
            .collect(),
        objects: problem.objects.clone(),
        answer_atoms,
        optimal: answer.optimal,
        horizon,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rus_asp::{Fluent, SolverConfig};

    fn switch_domain() -> Domain {
        Domain::new("switch")
            .with_fluent(Fluent::new("on"))
            .with_raw_asp(
                "action(flip).\n\
             holds(on, T+1) :- occurs(flip, T), not holds(on, T), time(T), T < horizon.\n\
             -holds(on, T+1) :- occurs(flip, T), holds(on, T), time(T), T < horizon.\n\
             :- occurs(A, T), occurs(B, T), A != B.\n",
            )
    }

    fn solver() -> AspSolver {
        let clingo = std::env::var("CLINGO_PATH").unwrap_or_else(|_| "clingo".to_string());
        AspSolver::with_config(SolverConfig::default().with_clingo_path(clingo)).unwrap()
    }

    fn switch_cert() -> Certificate {
        let mut hasher = DefaultHasher::new();
        switch_domain().to_asp().hash(&mut hasher);
        Certificate {
            domain: "switch".into(),
            domain_hash: format!("{:016x}", hasher.finish()),
            initial_state: vec![],
            satisfied_goals: vec!["on".into()],
            constraints: vec![],
            objects: std::collections::HashMap::new(),
            answer_atoms: vec!["occurs(flip, 0)".into()],
            optimal: true,
            horizon: 3,
        }
    }

    #[tokio::test]
    #[ignore = "requires clingo on PATH or CLINGO_PATH"]
    async fn test_certificate_verify_good_and_tampered() {
        let domain = switch_domain();
        let solver = solver();

        // A valid certificate verifies.
        assert!(switch_cert().verify(&domain, &solver).await);

        // Tampered domain hash fails fast.
        let mut bad_hash = switch_cert();
        bad_hash.domain_hash = "deadbeefdeadbeef".into();
        assert!(!bad_hash.verify(&domain, &solver).await);

        // An empty plan cannot achieve `on`.
        let mut no_plan = switch_cert();
        no_plan.answer_atoms = vec![];
        assert!(!no_plan.verify(&domain, &solver).await);
    }

    #[test]
    fn test_plan_steps_parses_witness() {
        let mut c = switch_cert();
        c.answer_atoms = vec!["occurs(stack(a,b), 2)".into(), "occurs(flip, 0)".into()];
        let steps = c.plan_steps();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].action, "flip"); // sorted by time
        assert_eq!(steps[1].action, "stack(a,b)");
    }
}
