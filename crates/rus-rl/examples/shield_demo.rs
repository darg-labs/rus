//! Demo: ASP-shielded vs unshielded tabular Q-learning on a hazardous grid.
//!
//! ```bash
//! export CLINGO_PATH="$PWD/tools/clingo"
//! cargo run -p rus-rl --example shield_demo
//! ```

use rus_rl::{train, GridWorld, Shield, TrainConfig, TrainStats};
use std::io::Write;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let clingo = std::env::var("CLINGO_PATH").unwrap_or_else(|_| "clingo".to_string());

    // 6x6 grid with a hazard wall (column x=3, rows 0..4) the agent must skirt.
    let grid = GridWorld::new(
        6,
        (0, 0),
        (5, 5),
        [(3, 0), (3, 1), (3, 2), (3, 3), (3, 4)],
        150,
    );
    let cfg = TrainConfig::default();

    // Shield synthesized from the shared ASP world model (via Clingo).
    let shield = Shield::from_grid_asp(&grid, &clingo).await?;
    println!(
        "shield: source={} unsafe(state,action) pairs={}",
        shield.source,
        shield.num_unsafe()
    );

    // Cross-check the ASP shield against the direct construction.
    let direct = Shield::from_grid_direct(&grid);
    println!(
        "direct shield pairs={} (asp matches direct: {})",
        direct.num_unsafe(),
        shield.num_unsafe() == direct.num_unsafe()
    );

    let unshielded = train(&grid, None, &cfg);
    let shielded = train(&grid, Some(&shield), &cfg);

    println!(
        "\n{:<12} {:>12} {:>14} {:>10} {:>8}",
        "policy", "violations", "final_return", "success", "hash"
    );
    for s in [&unshielded, &shielded] {
        println!(
            "{:<12} {:>12} {:>14.1} {:>10} {:>8x}",
            if s.shielded { "shielded" } else { "unshielded" },
            s.total_violations,
            s.final_mean_return,
            s.greedy_success,
            s.traj_hash & 0xffffff,
        );
    }

    println!(
        "\nHEADLINE: unshielded incurred {} violations during training; \
         ASP-shielded incurred {} (target 0).",
        unshielded.total_violations, shielded.total_violations
    );
    assert_eq!(
        shielded.total_violations, 0,
        "shield must guarantee zero violations"
    );

    // Write per-episode metrics for plotting (read by benchmarks/analysis/rl_curve.py).
    let out = std::path::PathBuf::from("benchmarks/results/rl_shield_demo.csv");
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    write_csv(&out, &unshielded, &shielded)?;
    println!("wrote per-episode metrics to {}", out.display());
    Ok(())
}

fn write_csv(path: &std::path::Path, u: &TrainStats, s: &TrainStats) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    writeln!(f, "episode,policy,return,violations")?;
    for (i, (r, v)) in u
        .returns_per_episode
        .iter()
        .zip(&u.violations_per_episode)
        .enumerate()
    {
        writeln!(f, "{},unshielded,{},{}", i, r, v)?;
    }
    for (i, (r, v)) in s
        .returns_per_episode
        .iter()
        .zip(&s.violations_per_episode)
        .enumerate()
    {
        writeln!(f, "{},shielded,{},{}", i, r, v)?;
    }
    Ok(())
}
