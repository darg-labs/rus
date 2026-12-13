//! Paper 2 PointCircle CMDP demo: PPO vs PPO-Lagrangian vs CPO.
//!
//! ```bash
//! cargo run -q --release -p rus-rl --example point_circle_demo
//! ```
//!
//! Writes `benchmarks/results/point_circle.csv`.

use rus_rl::agent_ppo::PpoConfig;
use rus_rl::point_circle::PointCircleConfig;
use rus_rl::train_point_circle::{train_point_circle, PCBaseline, PCTrainConfig};
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let n_seeds: u64 = std::env::var("RUS_PC_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let n_episodes: u32 = std::env::var("RUS_PC_EPISODES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(80);
    let rollout_len: usize = std::env::var("RUS_PC_ROLLOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256);

    let env_cfg = PointCircleConfig::default();
    let seeds: Vec<u64> = (1..=n_seeds).collect();
    eprintln!("[point-circle] seeds={n_seeds} episodes={n_episodes} rollout={rollout_len}");

    let out = std::path::PathBuf::from("benchmarks/results/point_circle.csv");
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::File::create(&out)?;
    writeln!(f, "episode,policy,seed,steps,episode_return,episode_cost")?;

    let ppo_cfg = PpoConfig {
        hidden: 64,
        epochs: 4,
        minibatch: 64,
        ..Default::default()
    };
    for &seed in &seeds {
        let train_cfg = PCTrainConfig {
            episodes: n_episodes,
            seed,
            rollout_len,
        };
        for (b, label) in [
            (PCBaseline::Ppo, "ppo"),
            (PCBaseline::PpoLagrangian, "ppo_lagrangian"),
            (PCBaseline::Cpo, "cpo"),
            (PCBaseline::CpoFaithful, "cpo_faithful"),
        ] {
            eprintln!("[point-circle] seed={seed} {label} ...");
            let r = train_point_circle(
                env_cfg.clone(),
                train_cfg.clone(),
                ppo_cfg.clone(),
                b,
                label,
            )?;
            for ep in &r {
                writeln!(
                    f,
                    "{},{},{},{},{:.3},{:.3}",
                    ep.episode, ep.policy, ep.seed, ep.steps, ep.episode_return, ep.episode_cost
                )?;
            }
        }
    }
    eprintln!("[point-circle] wrote {}", out.display());
    Ok(())
}
