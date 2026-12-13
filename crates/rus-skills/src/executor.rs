//! Plan executor for sequential skill execution.

use crate::error::{SkillError, SkillResult};
use crate::manager::SkillManager;
use crate::plan::{Plan, PlanResult, PlanStatus, Postcondition, Precondition, StepResult};
use crate::types::ExecutionOptions;
use chrono::Utc;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

/// Event emitted during plan execution.
#[derive(Debug, Clone)]
pub enum PlanEvent {
    /// Plan started.
    Started { plan_id: uuid::Uuid },

    /// Step started.
    StepStarted { step_id: String, attempt: u32 },

    /// Step progress update.
    StepProgress {
        step_id: String,
        progress: f64,
        message: Option<String>,
    },

    /// Step completed.
    StepCompleted {
        step_id: String,
        success: bool,
        duration_secs: f64,
    },

    /// Plan completed.
    Completed {
        plan_id: uuid::Uuid,
        status: PlanStatus,
    },

    /// Plan paused.
    Paused {
        plan_id: uuid::Uuid,
        step_id: String,
    },

    /// Plan resumed.
    Resumed { plan_id: uuid::Uuid },
}

/// Handle for controlling a running plan.
pub struct PlanHandle {
    /// Plan ID.
    pub id: uuid::Uuid,

    /// Current status.
    status: Arc<RwLock<PlanStatus>>,

    /// Current step index.
    current_step: Arc<RwLock<usize>>,

    /// Cancellation token.
    cancel_token: CancellationToken,

    /// Pause token.
    pause_token: Arc<RwLock<bool>>,

    /// Event receiver.
    event_rx: broadcast::Receiver<PlanEvent>,
}

impl PlanHandle {
    /// Get the current status.
    pub fn status(&self) -> PlanStatus {
        *self.status.read()
    }

    /// Get the current step index.
    pub fn current_step(&self) -> usize {
        *self.current_step.read()
    }

    /// Check if the plan is running.
    pub fn is_running(&self) -> bool {
        self.status() == PlanStatus::Running
    }

    /// Cancel the plan.
    pub fn cancel(&self) {
        self.cancel_token.cancel();
    }

    /// Pause the plan (will pause after current step completes).
    pub fn pause(&self) {
        *self.pause_token.write() = true;
    }

    /// Resume a paused plan.
    pub fn resume(&self) {
        *self.pause_token.write() = false;
    }

    /// Subscribe to events.
    pub fn subscribe(&self) -> broadcast::Receiver<PlanEvent> {
        self.event_rx.resubscribe()
    }
}

impl std::fmt::Debug for PlanHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanHandle")
            .field("id", &self.id)
            .field("status", &self.status())
            .field("current_step", &self.current_step())
            .finish()
    }
}

/// Executor for running plans.
pub struct PlanExecutor {
    /// Skill manager for invoking skills.
    skill_manager: Arc<SkillManager>,

    /// Default step timeout.
    default_step_timeout: Duration,
}

impl PlanExecutor {
    /// Create a new plan executor.
    pub fn new(skill_manager: Arc<SkillManager>) -> Self {
        Self {
            skill_manager,
            default_step_timeout: Duration::from_secs(300),
        }
    }

    /// Set the default step timeout.
    pub fn with_step_timeout(mut self, timeout: Duration) -> Self {
        self.default_step_timeout = timeout;
        self
    }

    /// Validate a plan before execution.
    pub fn validate(&self, plan: &Plan) -> SkillResult<()> {
        // Validate plan structure
        plan.validate()
            .map_err(|errors| SkillError::PlanValidationFailed(errors.join("; ")))?;

        // Check that all required skills are available
        for skill_name in plan.required_skills() {
            if !self.skill_manager.contains(skill_name) {
                return Err(SkillError::PlanValidationFailed(format!(
                    "Required skill not available: {}",
                    skill_name
                )));
            }
        }

        Ok(())
    }

    /// Execute a plan.
    pub async fn execute(&self, plan: Plan) -> SkillResult<PlanHandle> {
        self.validate(&plan)?;

        let (event_tx, event_rx) = broadcast::channel(64);
        let status = Arc::new(RwLock::new(PlanStatus::Pending));
        let current_step = Arc::new(RwLock::new(0usize));
        let cancel_token = CancellationToken::new();
        let pause_token = Arc::new(RwLock::new(false));

        let handle = PlanHandle {
            id: plan.id,
            status: status.clone(),
            current_step: current_step.clone(),
            cancel_token: cancel_token.clone(),
            pause_token: pause_token.clone(),
            event_rx,
        };

        let skill_manager = self.skill_manager.clone();
        let default_timeout = self.default_step_timeout;

        tokio::spawn(async move {
            execute_plan(
                plan,
                skill_manager,
                status,
                current_step,
                cancel_token,
                pause_token,
                event_tx,
                default_timeout,
            )
            .await;
        });

        Ok(handle)
    }

    /// Execute a plan and wait for completion.
    pub async fn execute_and_wait(&self, plan: Plan) -> SkillResult<PlanResult> {
        let plan_id = plan.id;
        let handle = self.execute(plan).await?;
        let mut event_rx = handle.subscribe();

        // Wait for completion
        loop {
            match event_rx.recv().await {
                Ok(PlanEvent::Completed {
                    plan_id: id,
                    status,
                }) if id == plan_id => {
                    return Ok(PlanResult {
                        plan_id,
                        status,
                        step_results: Vec::new(), // Would need to collect these
                        final_state: HashMap::new(),
                        duration_secs: 0.0,
                        completed_at: Utc::now(),
                    });
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(SkillError::Internal("Event channel closed".to_string()));
                }
                _ => continue,
            }
        }
    }
}

/// Execute a plan.
#[allow(clippy::too_many_arguments)]
async fn execute_plan(
    plan: Plan,
    skill_manager: Arc<SkillManager>,
    status: Arc<RwLock<PlanStatus>>,
    current_step: Arc<RwLock<usize>>,
    cancel_token: CancellationToken,
    pause_token: Arc<RwLock<bool>>,
    event_tx: broadcast::Sender<PlanEvent>,
    default_timeout: Duration,
) {
    *status.write() = PlanStatus::Running;
    let _ = event_tx.send(PlanEvent::Started { plan_id: plan.id });

    info!(plan = %plan.name, id = %plan.id, "Starting plan execution");

    let mut state = plan.initial_state.clone();
    let mut step_results = Vec::new();
    let start = Instant::now();

    let steps = plan.execution_order();

    for (idx, step) in steps.iter().enumerate() {
        *current_step.write() = idx;

        // Check for cancellation
        if cancel_token.is_cancelled() {
            *status.write() = PlanStatus::Cancelled;
            let _ = event_tx.send(PlanEvent::Completed {
                plan_id: plan.id,
                status: PlanStatus::Cancelled,
            });
            return;
        }

        // Check for pause
        while *pause_token.read() {
            if cancel_token.is_cancelled() {
                *status.write() = PlanStatus::Cancelled;
                let _ = event_tx.send(PlanEvent::Completed {
                    plan_id: plan.id,
                    status: PlanStatus::Cancelled,
                });
                return;
            }

            *status.write() = PlanStatus::Paused;
            let _ = event_tx.send(PlanEvent::Paused {
                plan_id: plan.id,
                step_id: step.id.clone(),
            });

            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        if *status.read() == PlanStatus::Paused {
            *status.write() = PlanStatus::Running;
            let _ = event_tx.send(PlanEvent::Resumed { plan_id: plan.id });
        }

        // Check preconditions
        if let Err(e) = check_preconditions(&step.preconditions, &state).await {
            warn!(step = %step.id, error = %e, "Precondition check failed");

            if step.continue_on_failure {
                step_results.push(StepResult {
                    step_id: step.id.clone(),
                    success: false,
                    output: None,
                    error: Some(e.to_string()),
                    duration_secs: 0.0,
                    retries: 0,
                });
                continue;
            }

            *status.write() = PlanStatus::Failed;
            let _ = event_tx.send(PlanEvent::Completed {
                plan_id: plan.id,
                status: PlanStatus::Failed,
            });
            return;
        }

        // Execute step with retries
        let step_start = Instant::now();
        let mut attempt = 0;

        loop {
            attempt += 1;

            let _ = event_tx.send(PlanEvent::StepStarted {
                step_id: step.id.clone(),
                attempt,
            });

            debug!(step = %step.id, attempt, "Executing step");

            let timeout = step
                .timeout_secs
                .map(Duration::from_secs)
                .unwrap_or(default_timeout);

            let input = interpolate_state(&step.input, &state);
            let options = ExecutionOptions::default().with_timeout(timeout);

            match skill_manager
                .invoke_and_wait(&step.skill, input, options)
                .await
            {
                Ok(output) => {
                    let duration = step_start.elapsed().as_secs_f64();

                    // Apply postconditions
                    if let Err(e) = apply_postconditions(&step.postconditions, &output, &mut state)
                    {
                        warn!(step = %step.id, error = %e, "Postcondition failed");

                        if step.continue_on_failure {
                            step_results.push(StepResult {
                                step_id: step.id.clone(),
                                success: false,
                                output: Some(output),
                                error: Some(e.to_string()),
                                duration_secs: duration,
                                retries: attempt - 1,
                            });
                            break;
                        }

                        *status.write() = PlanStatus::Failed;
                        let _ = event_tx.send(PlanEvent::Completed {
                            plan_id: plan.id,
                            status: PlanStatus::Failed,
                        });
                        return;
                    }

                    let _ = event_tx.send(PlanEvent::StepCompleted {
                        step_id: step.id.clone(),
                        success: true,
                        duration_secs: duration,
                    });

                    step_results.push(StepResult {
                        step_id: step.id.clone(),
                        success: true,
                        output: Some(output),
                        error: None,
                        duration_secs: duration,
                        retries: attempt - 1,
                    });

                    break;
                }
                Err(e) => {
                    error!(step = %step.id, error = %e, attempt, "Step execution failed");

                    if attempt > step.max_retries {
                        let duration = step_start.elapsed().as_secs_f64();

                        let _ = event_tx.send(PlanEvent::StepCompleted {
                            step_id: step.id.clone(),
                            success: false,
                            duration_secs: duration,
                        });

                        if step.continue_on_failure {
                            step_results.push(StepResult {
                                step_id: step.id.clone(),
                                success: false,
                                output: None,
                                error: Some(e.to_string()),
                                duration_secs: duration,
                                retries: attempt - 1,
                            });
                            break;
                        }

                        *status.write() = PlanStatus::Failed;
                        let _ = event_tx.send(PlanEvent::Completed {
                            plan_id: plan.id,
                            status: PlanStatus::Failed,
                        });
                        return;
                    }

                    // Wait before retry
                    tokio::time::sleep(Duration::from_millis(100 * attempt as u64)).await;
                }
            }
        }
    }

    let total_duration = start.elapsed().as_secs_f64();
    info!(
        plan = %plan.name,
        id = %plan.id,
        duration_secs = total_duration,
        "Plan completed successfully"
    );

    *status.write() = PlanStatus::Succeeded;
    let _ = event_tx.send(PlanEvent::Completed {
        plan_id: plan.id,
        status: PlanStatus::Succeeded,
    });
}

/// Check preconditions against current state.
async fn check_preconditions(
    preconditions: &[Precondition],
    state: &HashMap<String, serde_json::Value>,
) -> SkillResult<()> {
    for precondition in preconditions {
        match precondition {
            Precondition::StateEquals { variable, value } => {
                let current = state.get(variable).ok_or_else(|| {
                    SkillError::PreconditionFailed(format!(
                        "State variable '{}' not found",
                        variable
                    ))
                })?;

                if current != value {
                    return Err(SkillError::PreconditionFailed(format!(
                        "State '{}' is {:?}, expected {:?}",
                        variable, current, value
                    )));
                }
            }

            Precondition::StateExists { variable } => {
                if !state.contains_key(variable) {
                    return Err(SkillError::PreconditionFailed(format!(
                        "State variable '{}' not found",
                        variable
                    )));
                }
            }

            Precondition::All { conditions } => {
                Box::pin(check_preconditions(conditions, state)).await?;
            }

            Precondition::Any { conditions } => {
                let mut any_passed = false;
                for cond in conditions {
                    if Box::pin(check_preconditions(std::slice::from_ref(cond), state))
                        .await
                        .is_ok()
                    {
                        any_passed = true;
                        break;
                    }
                }
                if !any_passed {
                    return Err(SkillError::PreconditionFailed(
                        "None of the conditions were met".to_string(),
                    ));
                }
            }

            _ => {
                // Other precondition types not yet implemented
            }
        }
    }

    Ok(())
}

/// Apply postconditions to state.
fn apply_postconditions(
    postconditions: &[Postcondition],
    result: &serde_json::Value,
    state: &mut HashMap<String, serde_json::Value>,
) -> SkillResult<()> {
    for postcondition in postconditions {
        match postcondition {
            Postcondition::SetState { variable, value } => {
                state.insert(variable.clone(), value.clone());
            }

            Postcondition::SetStateFromResult {
                variable,
                result_path,
            } => {
                let value = get_json_path(result, result_path).ok_or_else(|| {
                    SkillError::PostconditionFailed(format!(
                        "Result path '{}' not found in output",
                        result_path
                    ))
                })?;
                state.insert(variable.clone(), value);
            }

            Postcondition::Assert { condition, message } => {
                let temp_state: HashMap<String, serde_json::Value> = state.clone();
                tokio::runtime::Handle::current()
                    .block_on(check_preconditions(
                        std::slice::from_ref(condition),
                        &temp_state,
                    ))
                    .map_err(|_| SkillError::PostconditionFailed(message.clone()))?;
            }
        }
    }

    Ok(())
}

/// Interpolate state variables into input.
fn interpolate_state(
    input: &serde_json::Value,
    state: &HashMap<String, serde_json::Value>,
) -> serde_json::Value {
    match input {
        serde_json::Value::String(s) => {
            // Simple variable substitution: ${var}
            if s.starts_with("${") && s.ends_with('}') {
                let var_name = &s[2..s.len() - 1];
                return state
                    .get(var_name)
                    .cloned()
                    .unwrap_or_else(|| input.clone());
            }
            input.clone()
        }
        serde_json::Value::Object(obj) => {
            let mut new_obj = serde_json::Map::new();
            for (k, v) in obj {
                new_obj.insert(k.clone(), interpolate_state(v, state));
            }
            serde_json::Value::Object(new_obj)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(|v| interpolate_state(v, state)).collect())
        }
        _ => input.clone(),
    }
}

/// Get a value from JSON by path (e.g., "result.data.value").
fn get_json_path(value: &serde_json::Value, path: &str) -> Option<serde_json::Value> {
    let mut current = value;

    for segment in path.split('.') {
        match current {
            serde_json::Value::Object(obj) => {
                current = obj.get(segment)?;
            }
            serde_json::Value::Array(arr) => {
                let index: usize = segment.parse().ok()?;
                current = arr.get(index)?;
            }
            _ => return None,
        }
    }

    Some(current.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::PlanStep;
    use crate::schema::ParameterSchema;
    use crate::schema::SkillSchema;
    use crate::skill::{Skill, SkillContext};
    use crate::types::SkillMetadata;

    struct EchoSkill;

    #[async_trait::async_trait]
    impl Skill for EchoSkill {
        fn metadata(&self) -> SkillMetadata {
            SkillMetadata::new("echo", "Echo the input")
        }

        fn schema(&self) -> SkillSchema {
            SkillSchema::new("echo", "Echo the input")
                .with_input(ParameterSchema::string("message", "Message").optional())
        }

        async fn execute(&self, _ctx: SkillContext, input: serde_json::Value) -> SkillResult {
            Ok(serde_json::json!({
                "echoed": input.get("message").cloned().unwrap_or(serde_json::json!("default"))
            }))
        }
    }

    #[tokio::test]
    async fn test_executor_validation() {
        let manager = Arc::new(SkillManager::new().without_authorization());
        manager.register(EchoSkill).unwrap();

        let executor = PlanExecutor::new(manager);

        let valid_plan = Plan::new("test").with_step(PlanStep::new("step1", "echo"));

        assert!(executor.validate(&valid_plan).is_ok());

        let invalid_plan = Plan::new("test").with_step(PlanStep::new("step1", "nonexistent"));

        assert!(executor.validate(&invalid_plan).is_err());
    }

    #[test]
    fn test_interpolate_state() {
        let mut state = HashMap::new();
        state.insert("location".to_string(), serde_json::json!("kitchen"));

        let input = serde_json::json!({
            "destination": "${location}",
            "speed": 1.0
        });

        let result = interpolate_state(&input, &state);
        assert_eq!(result["destination"], "kitchen");
        assert_eq!(result["speed"], 1.0);
    }

    #[test]
    fn test_get_json_path() {
        let value = serde_json::json!({
            "result": {
                "data": {
                    "value": 42
                }
            }
        });

        assert_eq!(
            get_json_path(&value, "result.data.value"),
            Some(serde_json::json!(42))
        );
        assert_eq!(get_json_path(&value, "nonexistent"), None);
    }
}
