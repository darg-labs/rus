//! GROUND benchmark harness.
//!
//! Runs a matrix of {baselines × tasks × models × seeds}, scoring every plan
//! against the task's gold problem, and writes JSONL results.
//!
//! ```bash
//! set -a; . ./.env; set +a            # OLLAMA_* creds
//! export CLINGO_PATH="$PWD/tools/clingo"
//! cargo run -p rus-bench -- --baselines B0,B4,B5 --out benchmarks/results/smoke.jsonl
//! ```

mod baselines;

use rus_bench::{domains, metrics, tasks};

use baselines::{Baseline, RunCtx};
use clap::Parser;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "rus-bench", about = "GROUND neurosymbolic-planning benchmark")]
struct Args {
    /// Comma-separated Ollama models.
    #[arg(long, default_value = "gpt-oss:120b")]
    models: String,
    /// Comma-separated baselines (B0,B2,B3,B4,B5) or "all".
    #[arg(long, default_value = "all")]
    baselines: String,
    /// Comma-separated domain names or "all".
    #[arg(long, default_value = "all")]
    domains: String,
    /// Only run tasks whose id contains this substring.
    #[arg(long)]
    task: Option<String>,
    /// Number of seeds (repetitions) per cell.
    #[arg(long, default_value_t = 1)]
    seeds: u64,
    /// Output JSONL path.
    #[arg(long, default_value = "benchmarks/results/run.jsonl")]
    out: PathBuf,
    /// Path to the clingo binary (falls back to $CLINGO_PATH then "clingo").
    #[arg(long)]
    clingo: Option<String>,
    /// Anytime solver deadline (seconds).
    #[arg(long, default_value_t = 10)]
    deadline: u64,
    /// Sampling temperature.
    #[arg(long, default_value_t = 0.2)]
    temperature: f32,
    /// Delay between runs in milliseconds (paces the cloud API to avoid 429/5xx).
    #[arg(long, default_value_t = 1500)]
    delay_ms: u64,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into()))
        .try_init()
        .ok();

    let args = Args::parse();
    let clingo = args
        .clingo
        .clone()
        .or_else(|| std::env::var("CLINGO_PATH").ok())
        .unwrap_or_else(|| "clingo".to_string());

    let models: Vec<String> = args
        .models
        .split(',')
        .map(|s| s.trim().to_string())
        .collect();
    let selected_baselines = parse_baselines(&args.baselines);
    let selected_domains: Vec<String> = if args.domains == "all" {
        domains::domain_names()
            .into_iter()
            .map(String::from)
            .collect()
    } else {
        args.domains
            .split(',')
            .map(|s| s.trim().to_string())
            .collect()
    };

    let run_id = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    println!(
        "run_id={run_id}  models={models:?}  baselines={:?}  domains={selected_domains:?}  clingo={clingo}",
        selected_baselines.iter().map(|b| b.label()).collect::<Vec<_>>()
    );

    // Start the output fresh, then append each row as it completes so progress
    // survives interruption of a long matrix run.
    metrics::truncate(&args.out)?;
    let mut all_rows = Vec::new();

    for model in &models {
        for domain_name in &selected_domains {
            let Some(domain) = domains::domain_by_name(domain_name) else {
                eprintln!("unknown domain: {domain_name}");
                continue;
            };
            let mut task_list = tasks::tasks_for_domain(domain_name);
            if let Some(filter) = &args.task {
                task_list.retain(|t| t.id.contains(filter));
            }

            for task in &task_list {
                for seed in 0..args.seeds {
                    for &baseline in &selected_baselines {
                        let ctx = RunCtx {
                            run_id: &run_id,
                            model,
                            seed,
                            clingo_path: &clingo,
                            deadline_secs: args.deadline,
                            temperature: args.temperature,
                        };
                        let row = baselines::run(baseline, &ctx, &domain, task).await;
                        println!("  {}", row.summary());
                        // Append immediately (incremental, crash-safe).
                        let _ = metrics::append_jsonl(&args.out, std::slice::from_ref(&row));
                        all_rows.push(row);
                        if args.delay_ms > 0 {
                            tokio::time::sleep(std::time::Duration::from_millis(args.delay_ms))
                                .await;
                        }
                    }
                }
            }
        }
    }

    println!("\nwrote {} rows to {}", all_rows.len(), args.out.display());
    print_aggregate(&all_rows);
    Ok(())
}

fn parse_baselines(s: &str) -> Vec<Baseline> {
    if s.eq_ignore_ascii_case("all") {
        return Baseline::all();
    }
    s.split(',')
        .filter_map(|t| Baseline::parse(t.trim()))
        .collect()
}

/// Print a per-baseline aggregate (valid rate, goal rate, avg LLM calls/time).
fn print_aggregate(rows: &[metrics::BaselineResult]) {
    let mut by: BTreeMap<String, Vec<&metrics::BaselineResult>> = BTreeMap::new();
    for r in rows {
        by.entry(r.baseline.clone()).or_default().push(r);
    }
    println!(
        "\n{:<16} {:>5} {:>10} {:>10} {:>10} {:>9} {:>9} {:>8}",
        "baseline", "n", "valid%", "goals%", "cons%", "llm", "reps", "ms"
    );
    for (name, group) in &by {
        let n = group.len() as f64;
        let pct = |f: &dyn Fn(&metrics::BaselineResult) -> bool| {
            100.0 * group.iter().filter(|r| f(r)).count() as f64 / n
        };
        let avg = |f: &dyn Fn(&metrics::BaselineResult) -> f64| {
            group.iter().map(|r| f(r)).sum::<f64>() / n
        };
        println!(
            "{:<16} {:>5} {:>9.0}% {:>9.0}% {:>9.0}% {:>9.1} {:>9.1} {:>8.0}",
            name,
            group.len(),
            pct(&|r| r.valid),
            pct(&|r| r.goals_achieved),
            pct(&|r| r.constraints_satisfied),
            avg(&|r| r.llm_calls as f64),
            avg(&|r| r.repair_iterations as f64),
            avg(&|r| r.total_ms as f64),
        );
    }
}
