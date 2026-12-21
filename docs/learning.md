# Continuous Learning and Resource Isolation

> **Implementation Status**: ✅ Complete - See `rus-learning` crate

The runtime collects experience data and deploys updated models without jeopardizing safety-critical workloads. This document explains the pipeline, data formats, and safeguards.

## Event capture

- The `ExperienceLogger` subscribes to the plan executor, skill manager, operator UI, and ROS bridge.
- Events are published on a dedicated `learning.events` channel with bounded buffers and back-pressure so missed samples never block control loops.
- Each event references immutable IDs (plan, request, skill) and includes only summaries plus hashes of large payloads to keep traffic light.

### Episode record

```json
{
  "episode_id": "uuid",
  "request_id": "uuid",
  "goal": "Drop two empty pallets at staging B",
  "context": {"time": "2024-05-01T17:00:00Z", "blocked_aisles": [5]},
  "candidate_plans": ["plan-uuid-a", "plan-uuid-b"],
  "chosen_plan": "plan-uuid-b",
  "outcome": "Success|Failure|Escalated",
  "operator_feedback": "Approved|Rejected|Edited",
  "metrics": {
    "duration_s": 145,
    "energy_kwh": 0.4
  }
}
```

## Storage & privacy

- On-robot storage keeps a rolling window (configurable) with compression and optional encryption at rest.
- Older episodes are streamed to a fleet backend during idle bandwidth windows.
- Sensitive data (voice transcripts, operator IDs) is pseudonymized before leaving the robot.

## Dataset building

- Runs as an off-robot job (cloud or workstation) consuming exported episodes.
- Generates artifacts: updated intent adapters, plan rankers, retrieval indices, router policies.
- Training never occurs on the control computer, preventing CPU/GPU contention.

## Model update workflow

1. Artifact uploaded to a registry with metadata (`version`, `type`, `checksum`, `min-runtime-version`).
2. Runtime downloads to a staging directory, verifies signature, then loads in **shadow mode** where outputs are logged but not executed.
3. After shadow metrics pass, operators promote the version to active; rollback simply re-points to the previous artifact.

## Resource safeguards

- Learning components run in a lower-priority executor pool with strict CPU and memory quotas enforced by the runtime scheduler.
- Disk budgets are enforced; when storage exceeds thresholds, the logger starts dropping least-recent episodes while emitting warnings.
- All heavy analytics (dataset building, model training) happens offline; on-robot components only perform lightweight feature extraction.

This approach keeps the "continuous learning" promise while bounding the risk of missed deadlines and runaway storage use on the robot (the bounds are configuration limits; they have not been measured on hardware).

## Implementation Details

The `rus-learning` crate provides:

### Core Types

| Type | Description |
|------|-------------|
| `ExperienceLogger` | Event capture with bounded buffer and backpressure |
| `LearningEvent` | Union type for all event kinds |
| `Episode` | Structured episode record with metadata |
| `EpisodeStore` | Persistent storage with compression |
| `ModelRegistry` | Model artifact versioning and activation |
| `ShadowMode` | A/B testing for model deployment |

### Event Types

- `SkillEvent` - Skill start/complete/fail/cancel with timing
- `PlanEvent` - Plan execution lifecycle and step progress
- `ReasoningEvent` - LLM/SLM calls with token usage
- `ObservationEvent` - Sensor readings and state changes
- `InteractionEvent` - User input and system responses
- `SystemEvent` - Lifecycle transitions and errors

### Storage Features

- Gzip compression for episode files
- Rolling cleanup by count, age, and size
- Pseudonymization for sensitive data export
- JSON serialization with schema versioning

### Model Management

- Semantic versioning (`ModelVersion`)
- SHA-256 checksums for integrity
- Input/output schema compatibility tracking
- Shadow mode with comparison statistics
