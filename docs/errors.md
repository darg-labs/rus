# Error Handling

This document describes how errors propagate through the runtime, error categories, recovery strategies, and debugging techniques.

## Error philosophy

The runtime follows these principles:

1. **Fail fast, recover gracefully**: Detect errors early but provide recovery paths
2. **Errors are values**: Use `Result<T, E>` throughout; panics are reserved for unrecoverable bugs
3. **Context preservation**: Errors carry enough context for debugging without exposing secrets
4. **Typed errors**: Each layer has specific error types rather than string messages

## Error categories

### Recoverable errors

| Category | Examples | Recovery |
|----------|----------|----------|
| **Transient** | Network timeout, backend busy | Automatic retry with backoff |
| **User input** | Invalid skill arguments, malformed plan | Return error to caller |
| **Resource** | Disk full, memory limit | Degrade gracefully, alert operator |
| **Precondition** | Skill precondition not met | Report to planner for replanning |

### Non-recoverable errors

| Category | Examples | Response |
|----------|----------|----------|
| **Configuration** | Invalid `robot.toml`, missing required component | Fail startup with clear message |
| **Internal bug** | Invariant violation, impossible state | Panic with backtrace, restart component |
| **Security** | Invalid certificate, tampered audit log | Shutdown affected subsystem |

## Error propagation

### Component layer

```
Component callback error
    ↓
Health monitor receives error
    ↓
Check error type and count
    ↓
┌─────────────────┬─────────────────┬─────────────────┐
│ Recoverable     │ Deadline miss   │ Fatal           │
│ (retry)         │ (count toward   │ (trigger        │
│                 │  threshold)     │  failure_action)│
└─────────────────┴─────────────────┴─────────────────┘
```

### Skill layer

```
Skill execution error
    ↓
SkillHandle resolves to Err(SkillError)
    ↓
Plan executor receives error
    ↓
Check skill's error_policy
    ↓
┌─────────────────┬─────────────────┬─────────────────┐
│ retry_on_error  │ continue_on_    │ abort_on_error  │
│ = true          │ error = true    │ (default)       │
│ (retry skill)   │ (skip step)     │ (fail plan)     │
└─────────────────┴─────────────────┴─────────────────┘
```

### Reasoning layer

```
Backend error (timeout, invalid response, UNSAT)
    ↓
Router receives error
    ↓
Check escalation policy
    ↓
┌─────────────────┬─────────────────┬─────────────────┐
│ Try next        │ Relax           │ Escalate to     │
│ backend         │ constraints     │ operator        │
│                 │ (if allowed)    │                 │
└─────────────────┴─────────────────┴─────────────────┘
```

## Error codes

All errors include a machine-readable code for programmatic handling.

### Component errors (1xxx)

| Code | Name | Description |
|------|------|-------------|
| 1001 | `COMPONENT_INIT_FAILED` | Component initialization failed |
| 1002 | `COMPONENT_ACTIVATION_FAILED` | Activation lifecycle hook failed |
| 1003 | `COMPONENT_EXECUTION_ERROR` | Error during callback execution |
| 1004 | `COMPONENT_DEADLINE_EXCEEDED` | Callback exceeded deadline |
| 1005 | `COMPONENT_CANCELLED` | Component was cancelled |
| 1006 | `COMPONENT_NOT_FOUND` | Referenced component does not exist |

### Skill errors (2xxx)

| Code | Name | Description |
|------|------|-------------|
| 2001 | `SKILL_INVALID_INPUT` | Input failed schema validation |
| 2002 | `SKILL_PRECONDITION_FAILED` | Precondition not satisfied |
| 2003 | `SKILL_EXECUTION_FAILED` | Error during skill execution |
| 2004 | `SKILL_TIMEOUT` | Skill exceeded timeout |
| 2005 | `SKILL_CANCELLED` | Skill was cancelled |
| 2006 | `SKILL_AUTH_REQUIRED` | Dual authorization required |
| 2007 | `SKILL_AUTH_DENIED` | Authorization was denied |
| 2008 | `SKILL_NOT_FOUND` | Skill name not registered |

### Plan errors (3xxx)

| Code | Name | Description |
|------|------|-------------|
| 3001 | `PLAN_INVALID_SCHEMA` | Plan JSON failed validation |
| 3002 | `PLAN_UNKNOWN_VERSION` | Plan schema version not supported |
| 3003 | `PLAN_SKILL_NOT_FOUND` | Step references unknown skill |
| 3004 | `PLAN_PRECONDITION_FAILED` | Step precondition not met |
| 3005 | `PLAN_STEP_FAILED` | Step execution failed |
| 3006 | `PLAN_DEADLINE_EXCEEDED` | Plan deadline was exceeded |
| 3007 | `PLAN_CANCELLED` | Plan was cancelled |

### Reasoning errors (4xxx)

| Code | Name | Description |
|------|------|-------------|
| 4001 | `REASONING_BACKEND_UNAVAILABLE` | Backend not reachable |
| 4002 | `REASONING_BACKEND_TIMEOUT` | Backend request timed out |
| 4003 | `REASONING_INVALID_RESPONSE` | Backend returned invalid data |
| 4004 | `REASONING_UNSATISFIABLE` | ASP found no valid solution |
| 4005 | `REASONING_POLICY_VIOLATION` | Request violates policy |
| 4006 | `REASONING_ALL_FAILED` | All backends failed |

### Topic/Channel errors (5xxx)

| Code | Name | Description |
|------|------|-------------|
| 5001 | `TOPIC_NOT_FOUND` | Topic does not exist |
| 5002 | `TOPIC_TYPE_MISMATCH` | Type doesn't match topic schema |
| 5003 | `TOPIC_SEND_FAILED` | Failed to send message |
| 5004 | `TOPIC_CHANNEL_CLOSED` | Channel was closed |
| 5005 | `TOPIC_BACKPRESSURE` | Channel full, backpressure applied |

### Security errors (6xxx)

| Code | Name | Description |
|------|------|-------------|
| 6001 | `SECURITY_CERT_INVALID` | Certificate validation failed |
| 6002 | `SECURITY_CERT_EXPIRED` | Certificate has expired |
| 6003 | `SECURITY_KEY_LOAD_FAILED` | Failed to load private key |
| 6004 | `SECURITY_PERMISSION_DENIED` | DDS permission check failed |
| 6005 | `SECURITY_AUDIT_TAMPERED` | Audit log signature invalid |

## Error responses

### ROS service/action errors

Errors are mapped to ROS conventions:

```rust
// Service response
pub struct SkillExecutionResponse {
    pub success: bool,
    pub error_code: i32,      // 0 on success, error code on failure
    pub error_message: String,
    pub result_json: String,
}
```

### Structured logging

Errors are logged with full context:

```json
{
  "timestamp": "2025-01-15T10:30:00Z",
  "level": "ERROR",
  "target": "rus_runtime::skills::executor",
  "message": "Skill execution failed",
  "error_code": 2003,
  "error_name": "SKILL_EXECUTION_FAILED",
  "skill": "navigate_to",
  "request_id": "req-abc123",
  "context": {
    "input": {"location": "pallet_A"},
    "duration_ms": 1523
  },
  "cause": "Motion controller reported obstacle"
}
```

## Recovery strategies

### Automatic retry

Configure retry behavior per skill:

```toml
[skills.navigate_to]
retry_on_error = true
max_retries = 3
retry_backoff_ms = [100, 500, 2000]  # Exponential backoff
retry_on_codes = [2003, 5003]        # Only retry specific errors
```

### Circuit breaker

Backends use circuit breakers to prevent cascade failures:

```toml
[reasoning.llm]
circuit_breaker_threshold = 5    # Failures before opening
circuit_breaker_timeout_s = 30   # Time before half-open
```

States:
- **Closed**: Normal operation
- **Open**: All requests fail immediately
- **Half-open**: Allow one test request

### Graceful degradation

When resources are constrained:

```rust
// Learning logger drops oldest data rather than blocking
[learning]
on_storage_full = "drop_oldest"  # drop_oldest | pause | error

// Reasoning falls back to simpler backends
[reasoning]
degradation_order = ["llm", "slm", "rules"]
```

## Debugging errors

### Enable debug logging

```bash
rus-runtime --config robot.toml --log-level debug
```

### Request tracing

Every request gets a unique ID that propagates through all layers:

```bash
# Filter logs by request ID
grep "req-abc123" /var/log/rus/runtime.log
```

### Diagnostics topic

```bash
ros2 topic echo /my_robot/diagnostics
```

Output includes:
- Component health states
- Recent errors with codes
- Error counts per category
- Circuit breaker states

### Debug endpoints

```bash
# Get detailed error history
ros2 service call /my_robot/get_error_history rus_srvs/srv/GetErrorHistory

# Get component state
ros2 service call /my_robot/get_component_state rus_srvs/srv/GetComponentState \
  "{component_name: 'motion_controller'}"
```

### Core dumps

For fatal errors, the runtime generates structured crash reports:

```
/var/log/rus/crash/
├── crash_2025-01-15T10-30-00.json   # Structured metadata
└── crash_2025-01-15T10-30-00.core   # Core dump (if enabled)
```

## Best practices

1. **Always check `Result`**: Don't use `.unwrap()` in production code
2. **Add context to errors**: Use `.context()` or `.with_context()` from `anyhow`
3. **Log at appropriate levels**: ERROR for failures, WARN for recoverable issues
4. **Include request IDs**: Always propagate request IDs for tracing
5. **Test error paths**: Unit test error conditions, not just happy paths
6. **Monitor error rates**: Set up alerts on error code frequencies
