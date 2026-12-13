//! Paper 2 multi-agent demo: 4 IPPO baselines × N seeds × M episodes.
//!
//! ```bash
//! cargo run -q --release -p rus-rl --example multi_warehouse_demo
//! ```
//!
//! Writes `benchmarks/results/multi_warehouse.csv` for
//! `benchmarks/analysis/multi_warehouse_curves.py`.

use rus_rl::agent_ppo::PpoConfig;
use rus_rl::multi_warehouse::MultiWarehouseConfig;
use rus_rl::train_multi_warehouse::{train_multi, MultiBaseline, MultiTrainConfig};
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let n_seeds: u64 = std::env::var("RUS_RL_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let n_episodes: u32 = std::env::var("RUS_RL_EPISODES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(80);
    let rollout_len: usize = std::env::var("RUS_RL_ROLLOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(128);

    let env_cfg = MultiWarehouseConfig::small_demo();
    let seeds: Vec<u64> = (1..=n_seeds).collect();
    eprintln!(
        "[multi-demo] seeds={} episodes={} rollout={} robots={}",
        n_seeds,
        n_episodes,
        rollout_len,
        env_cfg.n_robots()
    );

    let out = std::path::PathBuf::from("benchmarks/results/multi_warehouse.csv");
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::File::create(&out)?;
    writeln!(
        f,
        "episode,policy,seed,steps,joint_return,agent_violations,collisions,delivered_count"
    )?;

    let ppo_cfg = PpoConfig {
        hidden: 64,
        epochs: 4,
        minibatch: 64,
        gamma: 0.99,
        gae_lambda: 0.95,
        clip_eps: 0.2,
        lr: 3e-4,
        vf_coef: 0.5,
        cost_vf_coef: 0.5,
        entropy_coef: 0.01,
        use_cost_critic: false,
    };

    for &seed in &seeds {
        let train_cfg = MultiTrainConfig {
            episodes: n_episodes,
            seed,
            reward_penalty: -50.0,
            rollout_len,
        };
        for (baseline, label) in [
            (MultiBaseline::Unshielded, "unshielded_ippo"),
            (MultiBaseline::RewardPenalty, "reward_penalty_ippo"),
            (MultiBaseline::PerAgentShieldOnly, "per_agent_shield_ippo"),
            (MultiBaseline::JointShield, "joint_shield_ippo"),
        ] {
            eprintln!("[multi-demo] seed={seed} {label} ...");
            let r = train_multi(
                env_cfg.clone(),
                train_cfg.clone(),
                ppo_cfg.clone(),
                baseline,
                label,
            )?;
            for ep in &r {
                writeln!(
                    f,
                    "{},{},{},{},{:.3},{},{},{}",
                    ep.episode,
                    ep.policy,
                    ep.seed,
                    ep.steps,
                    ep.joint_return,
                    ep.agent_violations,
                    ep.collisions,
                    ep.delivered_count
                )?;
            }
        }
    }
    eprintln!("[multi-demo] wrote {}", out.display());
    Ok(())
}
