//! Live smoke test for the Ollama Cloud provider.
//!
//! Reads OLLAMA_BASE_URL / OLLAMA_API_KEY / OLLAMA_MODEL from the environment
//! (source `.env` first), sends a plain chat and a tool-calling request, and
//! prints the results. Run with:
//!
//! ```bash
//! set -a; . ./.env; set +a
//! cargo run -p rus-reasoning --example ollama_smoke
//! ```

use rus_reasoning::provider::LlmRequestBuilder;
use rus_reasoning::{LlmProvider, OllamaProvider, ToolChoice};
use rus_reasoning::{ToolDefinition};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let provider = OllamaProvider::from_env()?;
    println!("provider={} model={}", provider.name(), provider.model());

    // 1) Plain chat.
    let req = LlmRequestBuilder::new()
        .system("You are a terse robot planner.")
        .user("Reply with exactly one word: ready")
        .max_tokens(2048)
        .build();
    let resp = provider.chat(req).await?;
    println!(
        "[chat] text={:?} finish={:?} usage in={} out={}",
        resp.text(),
        resp.finish_reason,
        resp.usage.input_tokens,
        resp.usage.output_tokens
    );

    // 2) Tool calling (structured output path used by the GROUND pipeline).
    let tool = ToolDefinition {
        name: "set_goal".to_string(),
        description: "Record the robot's navigation goal location.".to_string(),
        parameters: serde_json::json!({
            "type": "object",
            "properties": { "location": {"type": "string"} },
            "required": ["location"]
        }),
    };
    let req = LlmRequestBuilder::new()
        .system("Call the set_goal tool with the destination from the user's request.")
        .user("Take the robot to the loading dock.")
        .tool(tool)
        .tool_choice(ToolChoice::Auto)
        .max_tokens(2048)
        .build();
    let resp = provider.chat(req).await?;
    println!(
        "[tools] has_tool_calls={} calls={:?}",
        resp.has_tool_calls(),
        resp.tool_calls()
    );

    Ok(())
}
