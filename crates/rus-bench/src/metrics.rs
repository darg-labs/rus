//! Per-run result record and JSONL output.

use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// One (baseline × task × model × seed) result row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineResult {
    pub run_id: String,
    pub timestamp: String,
    pub baseline: String,
    pub task_id: String,
    pub domain: String,
    pub model: String,
    pub seed: u64,
    pub constrained: bool,
    /// A plan was produced at all.
    pub produced_plan: bool,
    /// Plan validated against the GOLD problem: executable ∧ goals ∧ constraints.
    pub valid: bool,
    pub executable: bool,
    pub goals_achieved: bool,
    pub constraints_satisfied: bool,
    pub plan_len: usize,
    pub llm_calls: u32,
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub repair_iterations: u32,
    pub solver_calls: u32,
    pub total_ms: u64,
    pub outcome: String,
    pub notes: String,
    /// "ok" (plan produced), "infra" (HTTP 5xx / rate limit / network — exclude
    /// from capability metrics), or "model" (genuine synthesis/planning failure).
    pub error_class: String,
    /// Anytime solver deadline (seconds) used for this run — recorded so the
    /// anytime quality-vs-deadline curve can group by it.
    #[serde(default)]
    pub deadline_secs: u64,
}

/// Classify a failure from its outcome/notes so infrastructure noise (server
/// 5xx, rate limits, timeouts) can be excluded from capability metrics.
pub fn classify_error(produced_plan: bool, outcome: &str, notes: &str) -> String {
    if produced_plan || outcome == "oracle_solved" {
        return "ok".to_string();
    }
    let n = notes.to_ascii_lowercase();
    const INFRA: &[&str] = &[
        "http 5",
        "500",
        "502",
        "503",
        "504",
        "rate limit",
        "timeout",
        "internal server",
        "error sending request",
        "connection",
        "dns",
        "tls",
    ];
    if INFRA.iter().any(|m| n.contains(m)) {
        "infra".to_string()
    } else {
        "model".to_string()
    }
}

impl BaselineResult {
    /// A compact one-line summary for the console.
    pub fn summary(&self) -> String {
        format!(
            "{:<14} {:<22} valid={:<5} goals={:<5} cons={:<5} len={:<2} llm={} reps={} {}ms  {}",
            self.baseline,
            self.task_id,
            self.valid,
            self.goals_achieved,
            self.constraints_satisfied,
            self.plan_len,
            self.llm_calls,
            self.repair_iterations,
            self.total_ms,
            self.outcome,
        )
    }
}

/// Append a batch of results to a JSONL file (one JSON object per line).
pub fn append_jsonl(path: &Path, rows: &[BaselineResult]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    for r in rows {
        let line = serde_json::to_string(r).expect("serialize result");
        writeln!(f, "{line}")?;
    }
    Ok(())
}

/// Truncate (or create) the output file so a run starts fresh, then results are
/// appended incrementally — so a long run's progress survives interruption.
pub fn truncate(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::File::create(path)?;
    Ok(())
}
