//! The baselines. All are scored uniformly by validating the produced plan
//! against the task's GOLD problem (see [`crate::tasks`]).
//!
//! - **B0 LLM-direct** — the LLM emits an action sequence directly (no solver).
//! - **B2 single-shot** — LLM→ASP, synthesize once, blind relax on UNSAT.
//! - **B3 generic** — LLM→ASP with generic "UNSAT, retry" re-prompting (the 2025 SOTA recipe).
//! - **B4 GROUND (ours)** — grounding check + unsat-core-guided repair + anytime.
//! - **B5 oracle** — solve the hand-authored gold problem directly (upper bound).
//!
//! (B1 LLM+PDDL+FastDownward is planned but requires a Fast Downward install;
//! it is not yet wired in here.)

use crate::metrics::BaselineResult;
use crate::tasks::BenchTask;
use rus_asp::{AspSolver, Domain, PlanStep, SolverConfig};
use rus_neuroplan::{GroundConfig, GroundPlanner};
use rus_reasoning::provider::LlmRequestBuilder;
use rus_reasoning::{LlmProvider, OllamaProvider, ToolChoice, ToolDefinition};
use std::sync::Arc;
use std::time::Instant;

/// The benchmark baselines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    B0LlmDirect,
    B2SingleShot,
    B3Generic,
    B4Ground,
    B5Oracle,
}

impl Baseline {
    /// Parse from a short code like `B0`, `B4`, case-insensitive.
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "B0" | "B0_LLM_DIRECT" => Some(Self::B0LlmDirect),
            "B2" | "B2_SINGLE_SHOT" => Some(Self::B2SingleShot),
            "B3" | "B3_GENERIC" => Some(Self::B3Generic),
            "B4" | "B4_GROUND" | "GROUND" => Some(Self::B4Ground),
            "B5" | "B5_ORACLE" | "ORACLE" => Some(Self::B5Oracle),
            _ => None,
        }
    }

    /// Stable label recorded in results.
    pub fn label(&self) -> &'static str {
        match self {
            Self::B0LlmDirect => "B0_llm_direct",
            Self::B2SingleShot => "B2_single_shot",
            Self::B3Generic => "B3_generic",
            Self::B4Ground => "B4_ground",
            Self::B5Oracle => "B5_oracle",
        }
    }

    /// All baselines, in canonical order.
    pub fn all() -> Vec<Baseline> {
        vec![
            Self::B0LlmDirect,
            Self::B2SingleShot,
            Self::B3Generic,
            Self::B4Ground,
            Self::B5Oracle,
        ]
    }
}

/// Shared inputs for a single run.
pub struct RunCtx<'a> {
    pub run_id: &'a str,
    pub model: &'a str,
    pub seed: u64,
    pub clingo_path: &'a str,
    pub deadline_secs: u64,
    pub temperature: f32,
}

impl RunCtx<'_> {
    fn solver(&self) -> Result<AspSolver, rus_asp::AspError> {
        AspSolver::with_config(
            SolverConfig::default()
                .with_clingo_path(self.clingo_path)
                .with_time_limit(self.deadline_secs),
        )
    }

    fn provider(&self) -> Result<Arc<dyn LlmProvider>, rus_reasoning::ReasoningError> {
        Ok(Arc::new(OllamaProvider::from_env_with_model(self.model)?))
    }

    fn ground_config(&self, base: GroundConfig) -> GroundConfig {
        GroundConfig {
            deadline_secs: self.deadline_secs,
            temperature: self.temperature,
            ..base
        }
    }
}

/// Run a single baseline on a single task; never panics — failures are recorded.
pub async fn run(
    baseline: Baseline,
    ctx: &RunCtx<'_>,
    domain: &Domain,
    task: &BenchTask,
) -> BaselineResult {
    let started = Instant::now();
    let mut r = blank_result(baseline, ctx, task);

    match baseline {
        Baseline::B5Oracle => match run_oracle(ctx, domain, task).await {
            Ok((steps, solver_calls)) => {
                r.solver_calls = solver_calls;
                score_against_gold(ctx, domain, task, &steps, &mut r).await;
                r.produced_plan = !steps.is_empty();
                r.outcome = "oracle_solved".into();
            }
            Err(e) => {
                r.outcome = "oracle_error".into();
                r.notes = e;
            }
        },
        Baseline::B0LlmDirect => match run_llm_direct(ctx, domain, task).await {
            Ok((steps, llm_calls, tin, tout)) => {
                r.llm_calls = llm_calls;
                r.input_tokens = tin;
                r.output_tokens = tout;
                r.produced_plan = !steps.is_empty();
                score_against_gold(ctx, domain, task, &steps, &mut r).await;
                r.solver_calls += 1; // the validation solve
                r.outcome = if r.valid {
                    "valid".into()
                } else {
                    "invalid_plan".into()
                };
            }
            Err(e) => {
                r.outcome = "llm_error".into();
                r.notes = e;
            }
        },
        // GROUND family (B2/B3/B4) differ only by GroundConfig.
        Baseline::B2SingleShot | Baseline::B3Generic | Baseline::B4Ground => {
            let cfg = match baseline {
                Baseline::B2SingleShot => GroundConfig::single_shot(),
                Baseline::B3Generic => GroundConfig::generic_reprompt(),
                _ => GroundConfig::ground(),
            };
            match run_ground(ctx, domain, task, cfg).await {
                Ok(gr) => {
                    r.llm_calls = gr.metrics.llm_calls;
                    r.input_tokens = gr.metrics.input_tokens;
                    r.output_tokens = gr.metrics.output_tokens;
                    r.repair_iterations =
                        gr.metrics.grounding_repairs + gr.metrics.conflict_repairs;
                    r.solver_calls = gr.metrics.solver_calls;
                    r.produced_plan = gr.success;
                    r.outcome = format!("{:?}", gr.outcome).to_ascii_lowercase();
                    // Score the produced plan against the GOLD problem (ground truth),
                    // not the LLM's own synthesized problem.
                    score_against_gold(ctx, domain, task, &gr.plan_steps, &mut r).await;
                    r.solver_calls += 1; // validation solve
                }
                Err(e) => {
                    r.outcome = "ground_error".into();
                    r.notes = e;
                }
            }
        }
    }

    r.total_ms = started.elapsed().as_millis() as u64;
    r.error_class = crate::metrics::classify_error(r.produced_plan, &r.outcome, &r.notes);
    r
}

fn blank_result(baseline: Baseline, ctx: &RunCtx<'_>, task: &BenchTask) -> BaselineResult {
    BaselineResult {
        run_id: ctx.run_id.to_string(),
        timestamp: chrono::Utc::now().to_rfc3339(),
        baseline: baseline.label().to_string(),
        task_id: task.id.clone(),
        domain: task.domain.clone(),
        model: ctx.model.to_string(),
        seed: ctx.seed,
        constrained: task.constrained,
        produced_plan: false,
        valid: false,
        executable: false,
        goals_achieved: false,
        constraints_satisfied: false,
        plan_len: 0,
        llm_calls: 0,
        input_tokens: 0,
        output_tokens: 0,
        repair_iterations: 0,
        solver_calls: 0,
        total_ms: 0,
        outcome: "init".into(),
        notes: String::new(),
        error_class: "ok".into(),
        deadline_secs: ctx.deadline_secs,
    }
}

/// Validate `steps` against the gold problem and fill the validity fields.
async fn score_against_gold(
    ctx: &RunCtx<'_>,
    domain: &Domain,
    task: &BenchTask,
    steps: &[PlanStep],
    r: &mut BaselineResult,
) {
    r.plan_len = steps.len();
    let solver = match ctx.solver() {
        Ok(s) => s,
        Err(e) => {
            r.notes = format!("validation solver error: {e}");
            return;
        }
    };
    match solver.validate_plan(domain, &task.gold, steps).await {
        Ok(v) => {
            r.executable = v.executable;
            r.goals_achieved = v.goals_achieved;
            r.constraints_satisfied = v.constraints_satisfied;
            r.valid = v.valid;
        }
        Err(e) => r.notes = format!("validation error: {e}"),
    }
}

/// B5: solve the gold problem directly (no LLM) for an optimal reference plan.
async fn run_oracle(
    ctx: &RunCtx<'_>,
    domain: &Domain,
    task: &BenchTask,
) -> Result<(Vec<PlanStep>, u32), String> {
    let solver = ctx.solver().map_err(|e| e.to_string())?;
    let result = solver
        .solve(domain, &task.gold)
        .await
        .map_err(|e| e.to_string())?;
    if !result.is_success() {
        return Err("gold problem is UNSAT (authoring bug)".into());
    }
    let answer = result.best_answer().ok_or("no answer set")?;
    Ok((steps_from_answer(answer), 1))
}

/// B0: ask the LLM for a plan directly (no solver in the loop).
async fn run_llm_direct(
    ctx: &RunCtx<'_>,
    domain: &Domain,
    task: &BenchTask,
) -> Result<(Vec<PlanStep>, u32, usize, usize), String> {
    let provider = ctx.provider().map_err(|e| e.to_string())?;
    let system = direct_system_prompt(domain);
    let mut user = format!("Goal: {}", task.nl_goal);
    if let Some(c) = &task.context {
        user.push_str(&format!("\nContext: {c}"));
    }
    let req = LlmRequestBuilder::new()
        .system(system)
        .user(user)
        .tool(emit_plan_tool())
        .tool_choice(ToolChoice::Auto)
        .max_tokens(8192)
        .temperature(ctx.temperature)
        .build();

    let resp = provider.chat(req).await.map_err(|e| e.to_string())?;
    let tin = resp.usage.input_tokens;
    let tout = resp.usage.output_tokens;

    // Path 1: tool call with {"plan": [...]}.
    let arr = if let Some(call) = resp
        .tool_calls()
        .into_iter()
        .find(|c| c.name == "emit_plan")
    {
        call.arguments
            .get("plan")
            .cloned()
            .or_else(|| call.arguments.is_array().then(|| call.arguments.clone()))
            .ok_or("emit_plan had no 'plan' array")?
    } else {
        // Path 2: JSON array (or {"plan":[...]}) embedded in text (non-tool models).
        let text = resp.text().unwrap_or_default().to_string();
        let json = extract_json_value(text).ok_or("model produced neither a tool call nor JSON")?;
        let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        v.get("plan").cloned().unwrap_or(v)
    };

    let actions: Vec<String> = serde_json::from_value(arr).map_err(|e| e.to_string())?;
    let steps = actions
        .into_iter()
        .enumerate()
        .map(|(i, a)| PlanStep::new(a.trim().to_string(), i as u32))
        .collect();
    Ok((steps, 1, tin, tout))
}

/// Extract the first balanced JSON array or object from text (skips strings).
fn extract_json_value(text: String) -> Option<String> {
    let bytes = text.as_bytes();
    let start = text.find(['[', '{'])?;
    let (open, close) = (
        bytes[start] as char,
        if bytes[start] == b'[' { ']' } else { '}' },
    );
    let mut depth = 0usize;
    let (mut in_str, mut esc) = (false, false);
    for i in start..bytes.len() {
        let c = bytes[i] as char;
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            ch if ch == open => depth += 1,
            ch if ch == close => {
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

/// B2/B3/B4: run the GROUND planner with the given config.
async fn run_ground(
    ctx: &RunCtx<'_>,
    domain: &Domain,
    task: &BenchTask,
    base_cfg: GroundConfig,
) -> Result<rus_neuroplan::GroundResult, String> {
    let provider = ctx.provider().map_err(|e| e.to_string())?;
    let solver = ctx.solver().map_err(|e| e.to_string())?;
    let planner = GroundPlanner::new(provider, solver, ctx.ground_config(base_cfg));
    planner
        .plan(&task.nl_goal, task.context.as_deref(), domain)
        .await
        .map_err(|e| e.to_string())
}

fn steps_from_answer(answer: &rus_asp::AnswerSet) -> Vec<PlanStep> {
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

fn direct_system_prompt(domain: &Domain) -> String {
    let mut s = String::from(
        "You are a robot task planner. Output a PLAN that achieves the user's goal by calling the \
         `emit_plan` tool with an ordered list of ground actions (executed one per step). Do not \
         answer in prose.\n\n",
    );
    s.push_str(&format!("Domain: {}", domain.name));
    if let Some(d) = &domain.description {
        s.push_str(&format!(" — {d}"));
    }
    s.push('\n');
    if !domain.types.is_empty() {
        s.push_str("\nObjects available (use these names):\n");
        // For LLM-direct we don't know the instance set per task here, so we
        // rely on the goal text; still list the type names.
        for t in &domain.types {
            s.push_str(&format!("- type {}\n", t.name));
        }
    }
    s.push_str("\nActions you may use (and their preconditions in words):\n");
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
    s.push_str(
        "\nEmit each action as a string like \"stack(a,b)\". The plan must respect every \
         precondition in order, and obey any safety rule stated in the goal.\n\
         Prefer calling emit_plan. If you cannot use tools, reply with ONLY a JSON array of \
         action strings, e.g. [\"pickup(b)\", \"stack(b,c)\"] — no prose, no code fences.",
    );
    s
}

fn emit_plan_tool() -> ToolDefinition {
    ToolDefinition {
        name: "emit_plan".to_string(),
        description: "Emit the ordered plan as a list of ground action strings.".to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "plan": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "ordered ground actions, e.g. [\"pickup(b)\", \"stack(b,c)\"]"
                }
            },
            "required": ["plan"]
        }),
    }
}
