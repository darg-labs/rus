//! Paper 2 warehouse PPO demo: 4 PPO baselines × N seeds × M episodes.
//!
//! Mirrors `warehouse_dqn_demo` in structure so both CSVs share a schema and
//! can be plotted together. Baselines:
//!   - `ppo` — vanilla PPO, no shield.
//!   - `ppo_reward_penalty` — PPO + reward shaping (-50 on violation).
//!   - `shield_ppo` — PPO + 1-step ASP shield.
//!   - `shield_ppo_k` — PPO + k-step ASP shield (ours).
//!   - `ppo_lagrangian` — PPO-Lagrangian (cost budget 0) — the modern CMDP
//!     baseline.
//!
//! ```bash
//! cargo run -q --release -p rus-rl --example warehouse_ppo_demo
//! ```
//!
//! Writes `benchmarks/results/warehouse_ppo.csv`.

use rus_rl::{
    train_warehouse_ppo, train_warehouse_ppo_lagrangian, KShield, LagrangianConfig, PpoBaseline,
    PpoConfig, WarehouseConfig, WarehouseTrainConfig,
};
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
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
    let rollout_len: usize = std::env::var("RUS_RL_ROLLOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256);

    let mut env_cfg = WarehouseConfig::small_demo();
    env_cfg.battery_max = battery_max;
    env_cfg.max_steps = max_steps;
    let seeds: Vec<u64> = (1..=n_seeds).collect();

    let shield_1 = KShield::synthesize(&env_cfg, 1);
    let shield_k = KShield::synthesize(&env_cfg, k_lookahead);
    eprintln!(
        "[ppo-demo] battery={battery_max} max_steps={max_steps} k={k_lookahead} \
         seeds={n_seeds} episodes={n_episodes} rollout={rollout_len}"
    );
    eprintln!(
        "[ppo-demo] shields: 1-step unsafe={} · k={} unsafe={} (reachable={})",
        shield_1.num_unsafe(),
        k_lookahead,
        shield_k.num_unsafe(),
        shield_1.reachable_states
    );

    let out = std::path::PathBuf::from("benchmarks/results/warehouse_ppo.csv");
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::File::create(&out)?;
    writeln!(
        f,
        "episode,policy,seed,k,steps,episode_return,violations,shield_interventions,delivered"
    )?;

    for &seed in &seeds {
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
        let train_cfg = WarehouseTrainConfig {
            episodes: n_episodes,
            seed,
            reward_penalty: -50.0,
            ..Default::default()
        };

        eprintln!("[ppo-demo] seed={seed} ppo ...");
        let r_van = train_warehouse_ppo(
            env_cfg.clone(),
            train_cfg.clone(),
            ppo_cfg.clone(),
            rollout_len,
            None,
            "ppo",
            PpoBaseline::Vanilla,
        )?;
        eprintln!("[ppo-demo] seed={seed} ppo_reward_penalty ...");
        let r_rp = train_warehouse_ppo(
            env_cfg.clone(),
            train_cfg.clone(),
            ppo_cfg.clone(),
            rollout_len,
            None,
            "ppo_reward_penalty",
            PpoBaseline::RewardPenalty,
        )?;
        eprintln!("[ppo-demo] seed={seed} shield_ppo ...");
        let r_s1 = train_warehouse_ppo(
            env_cfg.clone(),
            train_cfg.clone(),
            ppo_cfg.clone(),
            rollout_len,
            Some(&shield_1),
            "shield_ppo",
            PpoBaseline::Vanilla,
        )?;
        eprintln!("[ppo-demo] seed={seed} shield_ppo_k (ours, k={k_lookahead}) ...");
        let r_sk = train_warehouse_ppo(
            env_cfg.clone(),
            train_cfg.clone(),
            ppo_cfg.clone(),
            rollout_len,
            Some(&shield_k),
            "shield_ppo_k",
            PpoBaseline::Vanilla,
        )?;
        eprintln!("[ppo-demo] seed={seed} ppo_lagrangian ...");
        let lag_cfg = LagrangianConfig {
            cost_budget: 0.0,
            lambda_lr: 0.05,
            lambda_init: 0.0,
        };
        let r_lag = train_warehouse_ppo_lagrangian(
            env_cfg.clone(),
            train_cfg.clone(),
            ppo_cfg.clone(),
            lag_cfg,
            rollout_len,
            None,
            "ppo_lagrangian",
        )?;

        for ep in r_van
            .iter()
            .chain(&r_rp)
            .chain(&r_s1)
            .chain(&r_sk)
            .chain(&r_lag)
        {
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
    eprintln!("[ppo-demo] wrote {}", out.display());
    Ok(())
}
