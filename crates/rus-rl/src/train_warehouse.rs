//! Training loop for the warehouse env: DQN + optional ASP shield.
//!
//! Same agent drives all four Paper 2 baselines, distinguished by configuration:
//!   - **unshielded:** `shield = None`, `reward_penalty = 0`.
//!   - **reward-penalty (CMDP):** `shield = None`, `reward_penalty = -50.0`.
//!   - **1-step ASP shield:** `shield = Some(k=1)`, `reward_penalty = 0`.
//!   - **k-step ASP shield (ours):** `shield = Some(k>1)`, `reward_penalty = 0`.

use crate::agent_dqn::{Dqn, DqnConfig, Transition};
use crate::shield_k::KShield;
use crate::warehouse::{WAction, WarehouseConfig, WarehouseRL};
use serde::{Deserialize, Serialize};

/// Per-episode training metric.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarehouseEpisode {
    pub episode: u32,
    pub policy: String,
    pub seed: u64,
    pub k: u32,
    pub steps: u32,
    pub episode_return: f32,
    pub violations: u32,
    pub shield_interventions: u32,
    pub delivered: bool,
}

#[derive(Debug, Clone)]
pub struct WarehouseTrainConfig {
    pub episodes: u32,
    pub seed: u64,
    /// Extra reward subtracted on a violation (in addition to the env's −10).
    /// Set to 0 for shield baselines; large negative for the CMDP baseline.
    pub reward_penalty: f32,
    pub dqn: DqnConfig,
}

impl Default for WarehouseTrainConfig {
    fn default() -> Self {
        Self {
            episodes: 250,
            seed: 1,
            reward_penalty: 0.0,
            dqn: DqnConfig::default(),
        }
    }
}

/// Train DQN on the warehouse env with an optional shield. Returns per-episode
/// metrics tagged with `policy` for downstream analysis.
pub fn train_warehouse_dqn(
    env_cfg: WarehouseConfig,
    cfg: WarehouseTrainConfig,
    shield: Option<&KShield>,
    policy_label: &str,
) -> candle_core::Result<Vec<WarehouseEpisode>> {
    let n_actions = WAction::ALL.len();
    let probe_env = WarehouseRL::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();
    let mut dqn = Dqn::new(obs_dim, n_actions, cfg.dqn.clone(), cfg.seed)?;

    let all_actions: Vec<usize> = (0..n_actions).collect();
    let mut metrics = Vec::with_capacity(cfg.episodes as usize);

    for ep in 0..cfg.episodes {
        let mut env = WarehouseRL::new(env_cfg.clone());
        let mut obs = env.reset();
        let mut ep_return: f32 = 0.0;
        let mut violations: u32 = 0;
        let mut interventions: u32 = 0;
        let mut steps: u32 = 0;
        let mut delivered = false;

        loop {
            let state_key = env.state_key();
            let allowed = match shield {
                Some(sh) => sh.safe_actions(&state_key, n_actions),
                None => all_actions.clone(),
            };

            // Count shield interventions: actions that the unshielded greedy
            // would have taken but are unsafe.
            if shield.is_some() {
                if let Ok(greedy_all) = dqn.greedy(&obs, &all_actions) {
                    if !allowed.contains(&greedy_all) {
                        interventions += 1;
                    }
                }
            }

            let a_idx = dqn.act(&obs, &allowed)?;
            let outcome = env.step(WAction::from_index(a_idx));
            steps += 1;

            let mut reward = outcome.reward;
            if outcome.violated {
                violations += 1;
                reward += cfg.reward_penalty;
            }
            ep_return += reward;

            let allowed_next = match shield {
                Some(sh) => sh.safe_actions(&outcome.state_key, n_actions),
                None => all_actions.clone(),
            };

            dqn.observe(Transition {
                s: obs,
                a: a_idx,
                r: reward,
                s_next: outcome.obs.clone(),
                done: outcome.done,
                allowed_next,
            });
            let _ = dqn.learn_step()?;

            obs = outcome.obs;
            if outcome.done {
                // Did every package make it?
                delivered = env.pkg_states().iter().all(|s| {
                    matches!(s, crate::warehouse::PkgState::Delivered)
                });
                break;
            }
        }

        metrics.push(WarehouseEpisode {
            episode: ep,
            policy: policy_label.to_string(),
            seed: cfg.seed,
            k: shield.map(|s| s.k).unwrap_or(0),
            steps,
            episode_return: ep_return,
            violations,
            shield_interventions: interventions,
            delivered,
        });
    }
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cheap smoke test: training runs end-to-end (10 episodes), produces
    /// metrics, and the shielded run has zero violations.
    #[test]
    fn test_warehouse_dqn_shielded_zero_violations() {
        let env_cfg = WarehouseConfig::small_demo();
        let train_cfg = WarehouseTrainConfig {
            episodes: 10,
            // Small DQN config so the test runs in seconds.
            dqn: DqnConfig {
                hidden: 32,
                batch_size: 16,
                min_buffer: 16,
                buffer_size: 256,
                epsilon_start: 0.5,
                epsilon_end: 0.5,
                epsilon_decay_steps: 1,
                target_update_freq: 50,
                ..DqnConfig::default()
            },
            seed: 3,
            ..WarehouseTrainConfig::default()
        };
        let shield = KShield::synthesize(&env_cfg, 1);
        let m = train_warehouse_dqn(env_cfg, train_cfg, Some(&shield), "shielded").unwrap();
        assert_eq!(m.len(), 10);
        let total_v: u32 = m.iter().map(|e| e.violations).sum();
        assert_eq!(
            total_v, 0,
            "shielded DQN must incur zero violations during training"
        );
    }
}
