//! NL → ASP safety-constraint synthesis (Paper 2 §3.5).
//!
//! The companion to [`crate::GroundPlanner`] for the *constraint-only* path:
//! given a natural-language safety rule and a domain vocabulary, ask the same
//! LLM provider to emit a list of ASP denial bodies that the shield synthesizer
//! can consume. This is the second half of the "shared world model" claim — the
//! planner and the shield are driven by **the same LLM**, **the same tool
//! contract**, and **the same domain**, just with different output schemas.
//!
//! The output is a `Vec<String>` of denial expressions (e.g. `:- holds(at((3,3)),
//! T).`) which the caller validates via
//! [`rus_asp::Domain::validate_constraint_expression`] before passing to a
//! Rust-side template matcher that lifts each expression into a
//! `WarehouseConfig` patch.

use crate::NeuroError;
use rus_asp::Domain;
use rus_reasoning::provider::LlmRequestBuilder;
use rus_reasoning::{LlmProvider, ToolChoice, ToolDefinition};
use serde::Deserialize;
use std::sync::Arc;
use tracing::debug;

/// Tuning knobs for safety-constraint synthesis. Defaults to a deterministic
/// (temperature = 0) call with a short token budget — constraints are small.
#[derive(Debug, Clone)]
pub struct SafetyConfig {
    pub max_tokens: Option<usize>,
    pub temperature: Option<f32>,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            max_tokens: Some(512),
            temperature: Some(0.0),
        }
    }
}

/// Synthesize ASP safety constraints from natural language. Holds the provider
/// across calls so a single synthesizer can be reused for many rules.
pub struct SafetyConstraintSynthesizer {
    provider: Arc<dyn LlmProvider>,
    config: SafetyConfig,
}

impl SafetyConstraintSynthesizer {
    pub fn new(provider: Arc<dyn LlmProvider>, config: SafetyConfig) -> Self {
        Self { provider, config }
    }

    /// Synthesize a list of ASP denial bodies for `nl_safety_rule` against
    /// `domain`. Returns the *raw* expressions — the caller is responsible for
    /// running them through
    /// [`rus_asp::Domain::validate_constraint_expression`] and any template
    /// matching needed to lift them into a shield patch.
    pub async fn synthesize(
        &self,
        nl_safety_rule: &str,
        domain: &Domain,
    ) -> Result<Vec<String>, NeuroError> {
        let system = build_safety_system_prompt(domain);
        let user = format!("Safety rule (English): {nl_safety_rule}");
        let mut builder = LlmRequestBuilder::new()
            .system(system)
            .user(user)
            .tool(emit_constraints_tool())
            .tool_choice(ToolChoice::Auto);
        if let Some(mt) = self.config.max_tokens {
            builder = builder.max_tokens(mt);
        }
        if let Some(t) = self.config.temperature {
            builder = builder.temperature(t);
        }
        let response = self.provider.chat(builder.build()).await?;

        // Path 1: structured tool call.
        if let Some(call) = response
            .tool_calls()
            .into_iter()
            .find(|c| c.name == "emit_constraints")
        {
            debug!(args = %call.arguments, "emit_constraints tool args");
            let emitted: EmittedConstraints = serde_json::from_value(call.arguments)
                .map_err(|e| NeuroError::Synthesis(format!("malformed constraints schema: {e}")))?;
            return Ok(emitted.constraints);
        }

        // Path 2: JSON object embedded in the text.
        let text = response.text().unwrap_or_default().to_string();
        let json = crate::extract_json_object(text).ok_or_else(|| {
            NeuroError::Synthesis("model produced neither a tool call nor JSON".into())
        })?;
        debug!(json = %json, "emit_constraints text JSON");
        let emitted: EmittedConstraints = serde_json::from_str(&json)
            .map_err(|e| NeuroError::Synthesis(format!("malformed constraints JSON: {e}")))?;
        Ok(emitted.constraints)
    }
}

/// Tool schema: a single `constraints` array of ASP denial-body strings.
fn emit_constraints_tool() -> ToolDefinition {
    ToolDefinition {
        name: "emit_constraints".to_string(),
        description: "Emit a list of ASP denial bodies that encode the supplied safety rule. \
             Each item is a string of the form `:- BODY.` or just `BODY` (no leading \
             `:-` is also fine). The denial body must reference only fluents declared \
             in the domain; use the `holds(F, T)` envelope around state-fluents."
            .to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": {
                "constraints": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "ASP denial bodies, e.g. [\":- holds(at((3,3)), T).\", \
                                    \":- holds(battery(B), T), B < 3.\"]"
                }
            },
            "required": ["constraints"]
        }),
    }
}

/// Wire-shape: the LLM emits a `constraints` array; we don't impose any
/// additional structure beyond it being a list of strings.
#[derive(Debug, Deserialize)]
struct EmittedConstraints {
    #[serde(default)]
    constraints: Vec<String>,
}

/// System prompt: tells the model exactly which fluents and actions are
/// available so the emitted denial bodies stay grounded.
fn build_safety_system_prompt(domain: &Domain) -> String {
    let fluents = domain
        .fluents
        .iter()
        .map(|f| format!("  - {}/{}", f.name, f.parameters.len()))
        .collect::<Vec<_>>()
        .join("\n");
    let actions = domain
        .actions
        .iter()
        .map(|a| format!("  - {}", a.name))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "You are a safety-rule formalizer for an ASP shield. Translate the supplied \
         English safety rule into one or more ASP denial bodies (`:- BODY.`) that \
         reference only the vocabulary below. State predicates are wrapped in the \
         `holds(F, T)` envelope, where `T` is the time step. Examples:\n\
         \n\
         English: \"never enter cell (3,3)\"\n\
         ASP:     `:- holds(at((3,3)), T).`\n\
         \n\
         English: \"keep battery at or above 3\"\n\
         ASP:     `:- holds(battery(B), T), B < 3.`\n\
         \n\
         Domain: {}\n\
         Fluents (name/arity):\n{}\n\
         Actions:\n{}\n\
         \n\
         Emit your answer by calling the `emit_constraints` tool. Use no other \
         predicates besides those listed above.",
        domain.name, fluents, actions
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rus_asp::domain::{Action, Fluent};
    use rus_reasoning::{MockProvider, ToolCall};

    fn warehouse_domain() -> Domain {
        Domain::new("warehouse")
            .with_fluent(Fluent::new("at").with_parameter("p", "pos"))
            .with_fluent(Fluent::new("battery").with_parameter("b", "int"))
            .with_fluent(Fluent::new("carrying").with_parameter("p", "package"))
            .with_action(Action::new("up"))
            .with_action(Action::new("down"))
            .with_action(Action::new("left"))
            .with_action(Action::new("right"))
            .with_action(Action::new("pick"))
            .with_action(Action::new("drop"))
    }

    /// Round-trip: a queued tool call lands on the synthesizer side as the
    /// constraints list. Uses MockProvider — no network.
    #[tokio::test]
    async fn test_synthesize_round_trip_via_mock() {
        let mock = Arc::new(MockProvider::new());
        mock.queue_tool_call(ToolCall::new(
            "call-1",
            "emit_constraints",
            serde_json::json!({
                "constraints": [
                    ":- holds(at((3,3)), T).",
                    ":- holds(battery(B), T), B < 3."
                ]
            }),
        ));
        let synth = SafetyConstraintSynthesizer::new(mock, SafetyConfig::default());
        let domain = warehouse_domain();
        let got = synth
            .synthesize(
                "never enter cell (3,3) and keep battery at or above 3",
                &domain,
            )
            .await
            .unwrap();
        assert_eq!(got.len(), 2);
        assert!(got[0].contains("at((3,3))"));
        assert!(got[1].contains("battery"));
    }

    /// Each emitted constraint must validate against the domain vocabulary.
    /// This anchors the synthesizer ↔ validator handshake described in the
    /// paper.
    #[tokio::test]
    async fn test_synthesized_constraints_pass_validator() {
        let mock = Arc::new(MockProvider::new());
        mock.queue_tool_call(ToolCall::new(
            "call-1",
            "emit_constraints",
            serde_json::json!({
                "constraints": [":- holds(at((4,4)), T)."]
            }),
        ));
        let synth = SafetyConstraintSynthesizer::new(mock, SafetyConfig::default());
        let domain = warehouse_domain();
        let got = synth.synthesize("avoid (4,4)", &domain).await.unwrap();
        for c in &got {
            let r = domain.validate_constraint_expression(c);
            assert!(
                r.is_grounded(),
                "constraint '{c}' had issues: {:?}",
                r.issues
            );
        }
    }
}
