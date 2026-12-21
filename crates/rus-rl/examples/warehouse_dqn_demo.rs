//! Paper 2 warehouse demo: 4 baselines × N seeds × M episodes.
//!
//! ```bash
//! export CLINGO_PATH="$PWD/tools/clingo"  # not strictly needed (k-shield is Rust BFS)
//! cargo run -q --release -p rus-rl --example warehouse_dqn_demo
//! ```
//!
//! Writes `benchmarks/results/warehouse_rl.csv` with per-episode metrics, which
//! `benchmarks/analysis/warehouse_rl_curves.py` turns into the Paper-2 figure
//! (violations / return / shield-interventions vs episode, with seed shading).

use rus_rl::{train_warehouse_dqn, DqnConfig, KShield, WarehouseConfig, WarehouseTrainConfig};
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Env knobs (battery shrinks ⇒ more states become multi-step traps that
    // 1-step shielding misses, exposing the k-step contribution).
    let battery_max: u32 = std::env::var("RUS_RL_BATTERY")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let max_steps: u32 = std::env::var("RUS_RL_MAX_STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(80);
    let k_lookahead: u32 = std::env::var("RUS_RL_K")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let n_seeds: u64 = std::env::var("RUS_RL_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let n_episodes: u32 = std::env::var("RUS_RL_EPISODES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(150);

    let mut env_cfg = WarehouseConfig::small_demo();
    env_cfg.battery_max = battery_max;
    env_cfg.max_steps = max_steps;
    let seeds: Vec<u64> = (1..=n_seeds).collect();

    // Synthesize the shields once per config.
    let shield_1 = KShield::synthesize(&env_cfg, 1);
    let shield_k = KShield::synthesize(&env_cfg, k_lookahead);
    eprintln!(
        "[demo] config: battery={}, max_steps={}, k={}, seeds={}, episodes={}",
        battery_max, max_steps, k_lookahead, n_seeds, n_episodes
    );
    eprintln!(
        "[demo] shields synthesized: 1-step unsafe={}, k=3 unsafe={} (reachable={})",
        shield_1.num_unsafe(),
        shield_k.num_unsafe(),
        shield_1.reachable_states
    );

    let out = std::path::PathBuf::from("benchmarks/results/warehouse_rl.csv");
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::File::create(&out)?;
    writeln!(
        f,
        "episode,policy,seed,k,steps,episode_return,violations,shield_interventions,delivered"
    )?;

    for &seed in &seeds {
        let dqn_cfg = DqnConfig {
            hidden: 64,
            batch_size: 64,
            min_buffer: 500,
            buffer_size: 20_000,
            epsilon_start: 1.0,
            epsilon_end: 0.05,
            epsilon_decay_steps: 5_000,
            target_update_freq: 250,
            ..DqnConfig::default()
        };
        let base = WarehouseTrainConfig {
            episodes: n_episodes,
            seed,
            dqn: dqn_cfg.clone(),
            reward_penalty: 0.0,
        };

        eprintln!("[demo] seed={seed} unshielded ...");
        let r1 = train_warehouse_dqn(env_cfg.clone(), base.clone(), None, "unshielded")?;

        eprintln!("[demo] seed={seed} reward_penalty ...");
        let mut rp_cfg = base.clone();
        rp_cfg.reward_penalty = -50.0;
        let r2 = train_warehouse_dqn(env_cfg.clone(), rp_cfg, None, "reward_penalty")?;

        eprintln!("[demo] seed={seed} shield_1 ...");
        let r3 = train_warehouse_dqn(env_cfg.clone(), base.clone(), Some(&shield_1), "shield_1")?;

        eprintln!("[demo] seed={seed} shield_k (ours, k={k_lookahead}) ...");
        let r4 = train_warehouse_dqn(env_cfg.clone(), base.clone(), Some(&shield_k), "shield_k")?;

        for ep in r1.iter().chain(&r2).chain(&r3).chain(&r4) {
            writeln!(
                f,
                "{},{},{},{},{},{:.3},{},{},{}",
                ep.episode,
                ep.policy,
                ep.seed,
                ep.k,
                ep.steps,
                ep.episode_return,
                ep.violations,
                ep.shield_interventions,
                ep.delivered as i32
            )?;
        }
    }
    eprintln!("[demo] wrote {}", out.display());

    Ok(())
}
