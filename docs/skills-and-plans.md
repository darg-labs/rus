# Skills, Plans, and Execution Semantics

Skills are the only way cognitive components interact with actuators. Plans are ordered collections of skill invocations. This document defines the canonical schemas used everywhere—from LLM tool definitions to ASP outputs and plan logging.

## Skill definition

```rust
#[async_trait]
pub trait Skill {
    const NAME: &'static str;
    fn schema() -> SkillSchema;              // JSON Schema describing `Input` and `Output`
    fn safety_level() -> SafetyLevel;        // ReadOnly | LowRisk | HighRisk | Critical
    async fn start(&mut self, ctx: SkillCtx, input: Value) -> Result<SkillHandle, SkillError>;
}
```

- `SkillSchema` includes input/output shapes, units, allowed enums, and example payloads.
- `SkillCtx` provides access to parameters, logging, and cancellation tokens.
- `SkillHandle` exposes:
  - `status_stream()` – async stream of `SkillStatus` (feedback) events.
  - `result()` – future resolving to completion value or error.
  - `cancel()` – method invoked by plan executor or ROS action cancellation.

This API mirrors ROS action semantics, ensuring long-running tasks can report progress, accept preemption, and emit structured results.

## Plan schema

Plans are versioned documents shared across modules.

```json
{
  "version": "1.0",
  "id": "plan-uuid",
  "created_at": "2024-05-01T12:00:00Z",
  "origin": {
    "request_id": "req-uuid",
    "generator": "llm|slm|asp",
    "metadata": {"model": "gpt-4o"}
  },
  "steps": [
    {
      "step_id": "step-1",
      "skill": "navigate_to",
      "args": {"location": "pallet_A"},
      "preconditions": ["robot_state.motion_allowed"],
      "postconditions": ["pose.within(location)"]
    }
  ],
  "constraints": {
    "must_keep_free_robots": 1,
    "deadline": "2024-05-01T12:05:00Z"
  }
}
```

Key points:

- `version` allows schema evolution; the executor and logger refuse unknown versions.
- `steps` reference skills by exact name; schema validation ensures arguments match.
- `constraints` captures global requirements that ASP or other optimizers guarantee.
- Execution metadata (timestamps, outcomes) is appended during runtime but stored separately to keep the plan immutable.

## Relationship to ROS actions

- Each plan step that references an action-capable skill maps directly to a ROS action goal. Feedback streams are bridged to ROS feedback topics, and cancellation uses the `cancel()` hook.
- When running entirely inside the runtime, the plan executor consumes the same skill handles, so behavior is identical regardless of whether the request came from ROS or the internal cognitive layer.

## Validation and tooling

- `planctl validate plan.json` (future tool) checks schema compliance, skill existence, and precondition references.
- `skillgen` builds tool definitions for LLMs by translating `SkillSchema` into OpenAI/Anthropic-style tool specs.

By locking the system to a single schema, we ensure that LLM outputs, ASP results, ROS action APIs, and the learning logger all speak the same language, removing an entire class of integration bugs.
