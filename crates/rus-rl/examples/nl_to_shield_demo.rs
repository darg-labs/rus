//! End-to-end NL → Shield demo for Paper 2 §3.5.
//!
//! Walks the unified pipeline:
//!   1. Build a `rus_asp::Domain` describing the warehouse vocabulary.
//!   2. Send an English safety rule to `rus_neuroplan::SafetyConstraintSynthesizer`
//!      which calls the same Ollama Cloud LLM as `rus-neuroplan::GroundPlanner`.
//!   3. Validate each emitted ASP denial against the domain vocabulary via
//!      `rus_asp::Domain::validate_constraint_expression`.
//!   4. Lift each validated denial into a `WarehouseConfigPatch` via the
//!      `rus_rl::nl_shield` template matcher.
//!   5. Apply the patches to a base config, re-synthesize the shield, and
//!      print the *diff* in unsafe-pair counts.
//!
//! When the `OLLAMA_API_KEY` env var is unset, the demo uses an
//! [`MockProvider`] preloaded with the example response — the same artefact
//! lands either way so the demo is runnable in CI.
//!
//! ```bash
//! set -a; . ./.env; set +a   # optional: real LLM
//! cargo run --release -p rus-rl --example nl_to_shield_demo
//! ```

use rus_asp::domain::{Action, Fluent};
use rus_asp::Domain;
use rus_neuroplan::{SafetyConfig, SafetyConstraintSynthesizer};
use rus_reasoning::{LlmProvider, MockProvider, OllamaProvider, ToolCall};
use rus_rl::nl_shield::{apply_patches, compile_many};
use rus_rl::{KShield, WAction, WarehouseConfig};
use std::sync::Arc;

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

fn make_provider() -> Arc<dyn LlmProvider> {
    if std::env::var("OLLAMA_API_KEY").is_ok() {
        eprintln!("[nl_to_shield] using Ollama Cloud (OLLAMA_API_KEY set)");
        Arc::new(OllamaProvider::from_env().expect("OllamaProvider::from_env"))
    } else {
        eprintln!("[nl_to_shield] using MockProvider (set OLLAMA_API_KEY for real LLM)");
        let mock = MockProvider::new();
        mock.queue_tool_call(ToolCall::new(
            "demo-1",
            "emit_constraints",
            serde_json::json!({
                "constraints": [
                    ":- holds(at((3,3)), T).",
                    ":- holds(battery(B), T), B < 2."
                ]
            }),
        ));
        Arc::new(mock)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let domain = warehouse_domain();
    let provider = make_provider();
    let synth = SafetyConstraintSynthesizer::new(provider, SafetyConfig::default());

    let nl_rule = "The robot must never enter cell (3, 3), and the battery must stay at least 2.";
    println!("===== NL → ASP safety constraints =====");
    println!("English: {nl_rule}\n");

    let asps = synth.synthesize(nl_rule, &domain).await?;
    println!("Synthesized ASP constraints ({} of them):", asps.len());
    for (i, c) in asps.iter().enumerate() {
        println!("  {}. {c}", i + 1);
    }

    // -------- Validation pass --------
    println!("\n===== Domain-validated grounding =====");
    let mut validated: Vec<String> = Vec::new();
    for c in &asps {
        let r = domain.validate_constraint_expression(c);
        if r.is_grounded() {
            println!("  OK    {c}");
            validated.push(c.clone());
        } else {
            println!(
                "  REJECT {c}\n         {}",
                r.explain(&domain)
                    .unwrap_or_default()
                    .lines()
                    .next()
                    .unwrap_or("")
            );
        }
    }

    // -------- Template matching --------
    println!("\n===== Template matching =====");
    let (patches, errs) = compile_many(&validated);
    for p in &patches {
        for e in &p.matched_expressions {
            println!("  matched: {e}");
            if !p.extra_hazards.is_empty() {
                println!("    -> extra_hazards = {:?}", p.extra_hazards);
            }
            if let Some(m) = p.min_battery {
                println!("    -> min_battery = {m}");
            }
            if !p.forbidden_carry_pairs.is_empty() {
                println!(
                    "    -> forbidden_carry_pairs = {:?}",
                    p.forbidden_carry_pairs
                );
            }
        }
    }
    for e in &errs {
        println!("  UNSUPPORTED: {e}");
    }

    // -------- Shield-synthesis diff --------
    let base = WarehouseConfig::small_demo();
    let patched = apply_patches(&base, &patches);
    let base_shield = KShield::synthesize(&base, 3);
    let patched_shield = KShield::synthesize(&patched, 3);
    let n_a = WAction::ALL.len();
    println!("\n===== Shield synthesis (k=3) diff =====");
    println!("base   : {}", base_shield.diagnostics(n_a));
    println!("patched: {}", patched_shield.diagnostics(n_a));
    println!(
        "delta unsafe pairs: {}",
        patched_shield.num_unsafe() as i64 - base_shield.num_unsafe() as i64
    );
    println!(
        "delta reachable  : {}",
        patched_shield.reachable_states as i64 - base_shield.reachable_states as i64
    );

    Ok(())
}
