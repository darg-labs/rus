# Reasoning Router and ASP Integration

> **Implementation Status**: ✅ Complete - See `rus-reasoning` and `rus-asp` crates

The cognitive layer can call multiple reasoning backends: large language models, small local models, and Answer Set Programming (ASP) solvers. This document explains how the router decides between them and how symbolic domain models are governed.

## Router responsibilities

- Inspect each `ReasoningRequest` (goal, context, mode, hints) and select the best backend or pipeline.
- Enforce policy constraints (e.g., certain requests may be restricted to on-prem models for privacy).
- Collect telemetry (latency, success rate, operator overrides) to continuously refine routing decisions.

### Initial routing rules

1. `mode == Chat` → try SLM, fall back to LLM if confidence < threshold.
2. `mode == Plan` and domain metadata available → Hybrid (LLM for problem synthesis, ASP for solving).
3. Requests with explicit hints (`ReasonerKind::Asp`, etc.) bypass automatic selection.
4. If a backend fails or times out, the router escalates to the next candidate while tagging the episode for analysis.

### Learned policy

- Logged outcomes feed a lightweight classifier that predicts which backend yields the best success/latency trade-off for a given context.
- The learned policy runs in advisory mode first; once validated, it becomes the primary router while the rule-based policy remains as a fallback.

## ASP backend flow

1. **Problem synthesis**: The LLM/SLM converts natural-language goals plus context snapshots into a `PlanningProblem` struct (tasks, resources, constraints, world state references).
2. **Encoding**: The ASP backend composes a program consisting of:
   - Versioned domain rules (actions, preconditions, resources).
   - Facts generated from the current `PlanningProblem`.
3. **Solving**: `clingo` (or equivalent) computes answer sets subject to deadlines; partial results are rejected if constraints are violated.
4. **Plan translation**: Answer sets are transformed into canonical plan documents (see `docs/skills-and-plans.md`).

## Domain model governance

- Domain files live under source control with semantic versioning. Each version includes unit tests (static problems + expected plans) and is validated in CI before deployment.
- Robots declare which domain versions they support; the router checks compatibility before selecting Hybrid/ASP modes.
- Hot reloads are staged: new domain packages are loaded into a sandboxed solver, validated on canary problems, then atomically promoted.
- Metadata embedded in each plan records domain version, solver build, and encoding hash for auditability.

## Failure handling

- If ASP returns UNSAT or times out, the router can:
  1. Retry with relaxed constraints (if policy allows).
  2. Fall back to heuristic/LLM planning while flagging the episode for review.
  3. Escalate to an operator for manual intervention.
- Every failure includes diagnostic artifacts (problem dump, solver logs) to aid debugging.

In this framework ASP checks what the LLM proposes: a plan is accepted only if the solver validates it against the encoded domain rules. That check is only as good as the encoding, and it has been evaluated on symbolic benchmark tasks, not on robots.

## Implementation Details

### rus-reasoning Crate

| Type | Description |
|------|-------------|
| `ReasoningRequest` | Request with goal, context, mode, and hints |
| `ReasoningResponse` | Response with content, metrics, and backend info |
| `ReasoningRouter` | Backend selection and request routing |
| `ReasoningBackend` | Trait for LLM/SLM backends |
| `AnthropicBackend` | Claude API integration |
| `OpenAIBackend` | OpenAI API integration |

**Features:**
- Automatic backend failover with timeout handling
- Token usage tracking and latency metrics
- Conversation history management
- Tool/function calling support

### rus-asp Crate

| Type | Description |
|------|-------------|
| `PlanningProblem` | Structured problem representation |
| `Domain` | Fluents, actions, constraints, types |
| `AspEncoder` | Generates Clingo programs from problems |
| `AspSolver` | Clingo integration with timeout |
| `AnswerSetParser` | Parses solver output to atoms |
| `PlanTranslator` | Converts answer sets to executable plans |
| `HybridPlanner` | Combined LLM + ASP pipeline |

**Features:**
- Versioned domain model loading
- Constraint relaxation for UNSAT handling
- Incremental solving support
- Hot reload with staged validation
- Full plan translation to `rus-skills::Plan`
