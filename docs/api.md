# API Reference

This document defines the core traits and types that make up the runtime's public API.

## Component API

### `Component` trait

The fundamental building block. All functional units implement this trait.

```rust
use rus_runtime::prelude::*;

#[async_trait]
pub trait Component: Send + Sync + 'static {
    /// Unique identifier for this component type
    const NAME: &'static str;

    /// Returns the executor this component should run on
    fn executor(&self) -> ExecutorAffinity {
        ExecutorAffinity::Cognitive
    }

    /// Optional deadline for callback execution
    fn deadline(&self) -> Option<Duration> {
        None
    }

    /// Called once during runtime initialization
    async fn init(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Called when transitioning to active state
    async fn activate(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Main execution callback, invoked by the executor
    async fn execute(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Called when transitioning to inactive state
    async fn deactivate(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Called during shutdown for cleanup
    async fn cleanup(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;
}
```

### `ExecutorAffinity`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutorAffinity {
    /// Real-time control loops
    Control,
    /// Sensor processing
    Perception,
    /// Planning and reasoning
    Cognitive,
    /// Background learning tasks
    Learning,
    /// Reserved for ROS bridge (internal use)
    RosBridge,
}
```

### `ComponentContext`

Provides access to runtime services within a component.

```rust
pub struct ComponentContext {
    // Private fields
}

impl ComponentContext {
    /// Get a typed topic publisher
    pub fn publisher<T: Message>(&self, topic: &str) -> Result<Publisher<T>, TopicError>;

    /// Get a typed topic subscriber
    pub fn subscriber<T: Message>(&self, topic: &str) -> Result<Subscriber<T>, TopicError>;

    /// Access the parameter store
    pub fn params(&self) -> &ParameterStore;

    /// Access the skill manager
    pub fn skills(&self) -> &SkillManager;

    /// Get the cancellation token for this component
    pub fn cancel_token(&self) -> &CancelToken;

    /// Log a structured event
    pub fn log_event(&self, event: impl Into<Event>);

    /// Get current component health status
    pub fn health(&self) -> &HealthStatus;
}
```

---

## Skill API

### `Skill` trait

Defines a reusable task unit that can be invoked by the cognitive layer.

```rust
#[async_trait]
pub trait Skill: Send + Sync + 'static {
    /// Unique skill identifier
    const NAME: &'static str;

    /// JSON Schema describing input and output
    fn schema() -> SkillSchema;

    /// Safety classification for this skill
    fn safety_level() -> SafetyLevel;

    /// Begin skill execution
    async fn start(
        &mut self,
        ctx: SkillContext,
        input: serde_json::Value,
    ) -> Result<SkillHandle, SkillError>;
}
```

### `SafetyLevel`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SafetyLevel {
    /// Read-only operations, no side effects
    ReadOnly,
    /// Low-risk operations, easily reversible
    LowRisk,
    /// High-risk operations, may require confirmation
    HighRisk,
    /// Critical operations, require dual authorization
    Critical,
}
```

### `SkillSchema`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSchema {
    /// JSON Schema for input parameters
    pub input_schema: serde_json::Value,

    /// JSON Schema for output value
    pub output_schema: serde_json::Value,

    /// Human-readable description
    pub description: String,

    /// Example input/output pairs for LLM context
    pub examples: Vec<SkillExample>,

    /// Physical units for numeric parameters (e.g., "meters", "radians")
    pub units: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillExample {
    pub input: serde_json::Value,
    pub output: serde_json::Value,
    pub description: String,
}
```

### `SkillContext`

```rust
pub struct SkillContext {
    // Private fields
}

impl SkillContext {
    /// Access runtime parameters
    pub fn params(&self) -> &ParameterStore;

    /// Structured logging
    pub fn logger(&self) -> &Logger;

    /// Check if cancellation has been requested
    pub fn is_cancelled(&self) -> bool;

    /// Get the cancellation token
    pub fn cancel_token(&self) -> &CancelToken;

    /// Access other skills (for composition)
    pub fn skills(&self) -> &SkillManager;

    /// Get the request ID for tracing
    pub fn request_id(&self) -> &str;
}
```

### `SkillHandle`

Handle returned by `Skill::start()` for monitoring and control.

```rust
pub struct SkillHandle {
    // Private fields
}

impl SkillHandle {
    /// Stream of status updates during execution
    pub fn status_stream(&self) -> impl Stream<Item = SkillStatus>;

    /// Await final result
    pub async fn result(self) -> Result<serde_json::Value, SkillError>;

    /// Request cancellation
    pub fn cancel(&self);

    /// Check if skill is still running
    pub fn is_running(&self) -> bool;
}
```

### `SkillStatus`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillStatus {
    /// Progress percentage (0.0 - 1.0)
    pub progress: f64,

    /// Current phase description
    pub phase: String,

    /// Structured feedback data
    pub feedback: serde_json::Value,

    /// Timestamp
    pub timestamp: DateTime<Utc>,
}
```

---

## Reasoning API

### `ReasoningRequest`

Request sent to the reasoning router.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningRequest {
    /// Unique request identifier
    pub request_id: String,

    /// Natural language goal or query
    pub goal: String,

    /// Current world state context
    pub context: ReasoningContext,

    /// Requested reasoning mode
    pub mode: ReasoningMode,

    /// Optional hints for router
    pub hints: Vec<ReasonerHint>,

    /// Timeout for this request
    pub timeout: Duration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningContext {
    /// Current timestamp
    pub timestamp: DateTime<Utc>,

    /// Robot state snapshot
    pub robot_state: serde_json::Value,

    /// Environment state
    pub environment: serde_json::Value,

    /// Active constraints
    pub constraints: Vec<String>,

    /// Available skills for planning
    pub available_skills: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum ReasoningMode {
    /// Conversational response
    Chat,
    /// Generate executable plan
    Plan,
    /// Hybrid: use LLM + ASP
    Hybrid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ReasonerHint {
    /// Force specific backend
    UseBackend(ReasonerKind),
    /// Prefer speed over quality
    PreferSpeed,
    /// Prefer quality over speed
    PreferQuality,
    /// Use specific domain model
    Domain(String),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum ReasonerKind {
    Slm,
    Llm,
    Asp,
    Hybrid,
}
```

### `ReasoningResponse`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningResponse {
    /// Original request ID
    pub request_id: String,

    /// Which backend(s) were used
    pub backend_used: Vec<ReasonerKind>,

    /// Response type
    pub result: ReasoningResult,

    /// Execution metrics
    pub metrics: ReasoningMetrics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ReasoningResult {
    /// Chat response
    Chat { message: String },

    /// Generated plan
    Plan { plan: Plan },

    /// Error during reasoning
    Error { error: ReasoningError },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningMetrics {
    pub total_latency_ms: u64,
    pub backend_latencies: HashMap<ReasonerKind, u64>,
    pub tokens_used: Option<u64>,
    pub confidence: Option<f64>,
}
```

---

## Planning API

### `PlanningProblem`

Structured problem representation for ASP solving.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanningProblem {
    /// Problem identifier
    pub problem_id: String,

    /// High-level goal description
    pub goal: String,

    /// Tasks to accomplish
    pub tasks: Vec<PlanningTask>,

    /// Available resources
    pub resources: Vec<Resource>,

    /// Constraints that must be satisfied
    pub constraints: Vec<Constraint>,

    /// Current world state
    pub world_state: WorldState,

    /// Domain model version to use
    pub domain_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanningTask {
    pub task_id: String,
    pub skill: String,
    pub args: serde_json::Value,
    pub priority: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resource {
    pub resource_id: String,
    pub resource_type: String,
    pub capacity: i32,
    pub available: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Constraint {
    pub constraint_id: String,
    pub expression: String,
    pub hard: bool,  // Hard constraints must be satisfied; soft can be relaxed
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldState {
    pub entities: HashMap<String, serde_json::Value>,
    pub relations: Vec<Relation>,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    pub predicate: String,
    pub arguments: Vec<String>,
}
```

### `Plan`

Canonical plan document (see `skills-and-plans.md` for full schema).

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    /// Schema version
    pub version: String,

    /// Unique plan identifier
    pub id: String,

    /// Creation timestamp
    pub created_at: DateTime<Utc>,

    /// Origin metadata
    pub origin: PlanOrigin,

    /// Ordered steps
    pub steps: Vec<PlanStep>,

    /// Global constraints
    pub constraints: PlanConstraints,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanOrigin {
    pub request_id: String,
    pub generator: ReasonerKind,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    pub step_id: String,
    pub skill: String,
    pub args: serde_json::Value,
    pub preconditions: Vec<String>,
    pub postconditions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanConstraints {
    pub deadline: Option<DateTime<Utc>>,
    pub extra: serde_json::Value,
}
```

---

## Learning API

### `Episode`

Recorded learning episode.

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    /// Unique episode identifier
    pub episode_id: String,

    /// Associated request
    pub request_id: String,

    /// Goal that was attempted
    pub goal: String,

    /// Context at decision time
    pub context: EpisodeContext,

    /// Plans that were considered
    pub candidate_plans: Vec<String>,

    /// Plan that was chosen
    pub chosen_plan: String,

    /// Final outcome
    pub outcome: EpisodeOutcome,

    /// Operator feedback if any
    pub operator_feedback: Option<OperatorFeedback>,

    /// Performance metrics
    pub metrics: EpisodeMetrics,

    /// Timestamp
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum EpisodeOutcome {
    Success,
    Failure,
    Escalated,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum OperatorFeedback {
    Approved,
    Rejected,
    Edited,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeMetrics {
    pub duration_s: f64,
    pub energy_kwh: Option<f64>,
    pub distance_m: Option<f64>,
    pub skill_invocations: u32,
    pub retries: u32,
}
```

### `ExperienceLogger`

Component that captures learning events.

```rust
pub struct ExperienceLogger {
    // Private fields
}

impl ExperienceLogger {
    /// Record a plan execution episode
    pub fn record_episode(&self, episode: Episode);

    /// Record a skill invocation
    pub fn record_skill_invocation(&self, invocation: SkillInvocation);

    /// Record operator interaction
    pub fn record_operator_action(&self, action: OperatorAction);

    /// Flush pending records to storage
    pub async fn flush(&self) -> Result<(), LogError>;

    /// Get storage statistics
    pub fn stats(&self) -> StorageStats;
}
```

---

## Error Types

### `ComponentError`

```rust
#[derive(Debug, thiserror::Error)]
pub enum ComponentError {
    #[error("initialization failed: {0}")]
    InitFailed(String),

    #[error("activation failed: {0}")]
    ActivationFailed(String),

    #[error("execution error: {0}")]
    ExecutionError(String),

    #[error("topic error: {0}")]
    TopicError(#[from] TopicError),

    #[error("cancelled")]
    Cancelled,

    #[error("deadline exceeded")]
    DeadlineExceeded,
}
```

### `SkillError`

```rust
#[derive(Debug, thiserror::Error)]
pub enum SkillError {
    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("precondition not met: {0}")]
    PreconditionFailed(String),

    #[error("execution failed: {0}")]
    ExecutionFailed(String),

    #[error("cancelled by request")]
    Cancelled,

    #[error("timeout after {0:?}")]
    Timeout(Duration),

    #[error("authorization required")]
    AuthorizationRequired,

    #[error("authorization denied")]
    AuthorizationDenied,
}
```

### `ReasoningError`

```rust
#[derive(Debug, thiserror::Error)]
pub enum ReasoningError {
    #[error("backend unavailable: {0}")]
    BackendUnavailable(ReasonerKind),

    #[error("backend timeout: {0}")]
    BackendTimeout(ReasonerKind),

    #[error("invalid response: {0}")]
    InvalidResponse(String),

    #[error("unsatisfiable constraints")]
    Unsatisfiable,

    #[error("policy violation: {0}")]
    PolicyViolation(String),

    #[error("all backends failed")]
    AllBackendsFailed,
}
```

---

## Message Types

### `Message` trait

All types that can be sent over topics must implement this trait.

```rust
pub trait Message: Send + Sync + Clone + Serialize + DeserializeOwned + 'static {
    /// Message type identifier for schema validation
    const TYPE_ID: &'static str;

    /// Optional ROS message type mapping
    const ROS_TYPE: Option<&'static str> = None;
}
```

### Derive macro

```rust
use rus_runtime::derive::Message;

#[derive(Clone, Serialize, Deserialize, Message)]
#[message(type_id = "my_robot/Twist", ros_type = "geometry_msgs/msg/Twist")]
pub struct Twist {
    pub linear: Vector3,
    pub angular: Vector3,
}
```
