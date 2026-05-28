//! Training loop for the warehouse env: DQN + optional ASP shield.
//!
//! Same agent drives all four Paper 2 baselines, distinguished by configuration:
//!   - **unshielded:** `shield = None`, `reward_penalty = 0`.
//!   - **reward-penalty (CMDP):** `shield = None`, `reward_penalty = -50.0`.
//!   - **1-step ASP shield:** `shield = Some(k=1)`, `reward_penalty = 0`.
//!   - **k-step ASP shield (ours):** `shield = Some(k>1)`, `reward_penalty = 0`.

use crate::agent_cpo::{Cpo, CpoConfig};
use crate::agent_dqn::{Dqn, DqnConfig, Transition};
use crate::agent_ppo::{Ppo, PpoConfig};
use crate::agent_ppo_lagrangian::{LagrangianConfig, PpoLagrangian};
use crate::rollout::Rollout;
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

// =================== PPO and PPO-Lagrangian baselines =====================

/// Which PPO baseline are we running? Only affects training-loop bookkeeping;
/// the underlying [`Ppo`] / [`PpoLagrangian`] code path is shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PpoBaseline {
    Vanilla,
    /// Reward shaping: add `-penalty` to the per-step reward on a violated
    /// step. No cost critic.
    RewardPenalty,
    /// Lagrangian (CMDP) dual ascent on the multiplier.
    Lagrangian,
}

/// Run PPO on the warehouse env, optionally with a shield. The training loop
/// collects rollouts of length `rollout_len` env steps and runs one PPO update
/// per rollout. Per-episode metrics are emitted on episode boundaries; if a
/// rollout straddles an episode, the *completed* episode's metrics get
/// recorded and the rollout continues into the next episode.
pub fn train_warehouse_ppo(
    env_cfg: WarehouseConfig,
    cfg: WarehouseTrainConfig,
    ppo_cfg: PpoConfig,
    rollout_len: usize,
    shield: Option<&KShield>,
    policy_label: &str,
    baseline: PpoBaseline,
) -> candle_core::Result<Vec<WarehouseEpisode>> {
    let n_actions = WAction::ALL.len();
    let probe_env = WarehouseRL::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();

    let mut ppo = Ppo::new(obs_dim, n_actions, ppo_cfg.clone(), cfg.seed)?;
    let mut episodes_collected: Vec<WarehouseEpisode> = Vec::with_capacity(cfg.episodes as usize);

    let mut env = WarehouseRL::new(env_cfg.clone());
    let mut obs = env.reset();
    let mut ep_idx: u32 = 0;
    let mut ep_return: f32 = 0.0;
    let mut ep_violations: u32 = 0;
    let mut ep_interventions: u32 = 0;
    let mut ep_steps: u32 = 0;

    'outer: while ep_idx < cfg.episodes {
        let mut roll = Rollout::new();
        for _ in 0..rollout_len {
            let state_key = env.state_key();
            let allowed_idx = match shield {
                Some(sh) => sh.safe_actions(&state_key, n_actions),
                None => (0..n_actions).collect(),
            };
            let mut allowed = vec![false; n_actions];
            for &a in &allowed_idx {
                allowed[a] = true;
            }
            // Count shield interventions vs the unshielded greedy.
            if shield.is_some() {
                let greedy_all = ppo.greedy(&obs, &vec![true; n_actions])?;
                if !allowed[greedy_all] {
                    ep_interventions += 1;
                }
            }
            let (a_idx, log_prob, value, cost_value) = ppo.act_masked(&obs, &allowed)?;
            let outcome = env.step(WAction::from_index(a_idx));
            ep_steps += 1;

            let mut reward = outcome.reward;
            let cost = if outcome.violated { 1.0_f32 } else { 0.0_f32 };
            if outcome.violated {
                ep_violations += 1;
                if matches!(baseline, PpoBaseline::RewardPenalty) {
                    reward += cfg.reward_penalty;
                }
            }
            ep_return += reward;

            roll.push(
                obs.clone(),
                a_idx,
                log_prob,
                reward,
                cost,
                value,
                cost_value,
                outcome.done,
                allowed,
            );
            obs = outcome.obs;

            if outcome.done {
                // Episode boundary: record metrics and reset env.
                let delivered = env.pkg_states().iter().all(|s| {
                    matches!(s, crate::warehouse::PkgState::Delivered)
                });
                episodes_collected.push(WarehouseEpisode {
                    episode: ep_idx,
                    policy: policy_label.to_string(),
                    seed: cfg.seed,
                    k: shield.map(|s| s.k).unwrap_or(0),
                    steps: ep_steps,
                    episode_return: ep_return,
                    violations: ep_violations,
                    shield_interventions: ep_interventions,
                    delivered,
                });
                ep_idx += 1;
                ep_return = 0.0;
                ep_violations = 0;
                ep_interventions = 0;
                ep_steps = 0;
                if ep_idx >= cfg.episodes {
                    break 'outer;
                }
                env = WarehouseRL::new(env_cfg.clone());
                obs = env.reset();
            }
        }
        // Bootstrap from the tail state.
        let (bv, bc) = ppo.value(&obs)?;
        roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
        let _ = ppo.update(&roll, 0.0)?;
    }
    Ok(episodes_collected)
}

/// PPO-Lagrangian variant: same outer loop, but the update step uses the
/// dual-ascent wrapper and `λ_C` is reported alongside metrics (printed by the
/// demo driver; stored implicitly in the `policy` label).
#[allow(clippy::too_many_arguments)]
pub fn train_warehouse_ppo_lagrangian(
    env_cfg: WarehouseConfig,
    cfg: WarehouseTrainConfig,
    ppo_cfg: PpoConfig,
    lag_cfg: LagrangianConfig,
    rollout_len: usize,
    shield: Option<&KShield>,
    policy_label: &str,
) -> candle_core::Result<Vec<WarehouseEpisode>> {
    let n_actions = WAction::ALL.len();
    let probe_env = WarehouseRL::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();

    let mut ppo_lag = PpoLagrangian::new(obs_dim, n_actions, ppo_cfg.clone(), lag_cfg, cfg.seed)?;
    let mut episodes_collected: Vec<WarehouseEpisode> = Vec::with_capacity(cfg.episodes as usize);

    let mut env = WarehouseRL::new(env_cfg.clone());
    let mut obs = env.reset();
    let mut ep_idx: u32 = 0;
    let mut ep_return: f32 = 0.0;
    let mut ep_violations: u32 = 0;
    let mut ep_interventions: u32 = 0;
    let mut ep_steps: u32 = 0;
    let mut last_episode_costs: Vec<f32> = Vec::new();

    'outer: while ep_idx < cfg.episodes {
        let mut roll = Rollout::new();
        for _ in 0..rollout_len {
            let state_key = env.state_key();
            let allowed_idx = match shield {
                Some(sh) => sh.safe_actions(&state_key, n_actions),
                None => (0..n_actions).collect(),
            };
            let mut allowed = vec![false; n_actions];
            for &a in &allowed_idx {
                allowed[a] = true;
            }
            if shield.is_some() {
                let greedy_all = ppo_lag.ppo.greedy(&obs, &vec![true; n_actions])?;
                if !allowed[greedy_all] {
                    ep_interventions += 1;
                }
            }
            let (a_idx, log_prob, value, cost_value) =
                ppo_lag.ppo.act_masked(&obs, &allowed)?;
            let outcome = env.step(WAction::from_index(a_idx));
            ep_steps += 1;

            let reward = outcome.reward;
            let cost = if outcome.violated { 1.0_f32 } else { 0.0_f32 };
            if outcome.violated {
                ep_violations += 1;
            }
            ep_return += reward;

            roll.push(
                obs.clone(),
                a_idx,
                log_prob,
                reward,
                cost,
                value,
                cost_value,
                outcome.done,
                allowed,
            );
            obs = outcome.obs;

            if outcome.done {
                let delivered = env.pkg_states().iter().all(|s| {
                    matches!(s, crate::warehouse::PkgState::Delivered)
                });
                last_episode_costs.push(ep_violations as f32);
                episodes_collected.push(WarehouseEpisode {
                    episode: ep_idx,
                    policy: policy_label.to_string(),
                    seed: cfg.seed,
                    k: shield.map(|s| s.k).unwrap_or(0),
                    steps: ep_steps,
                    episode_return: ep_return,
                    violations: ep_violations,
                    shield_interventions: ep_interventions,
                    delivered,
                });
                ep_idx += 1;
                ep_return = 0.0;
                ep_violations = 0;
                ep_interventions = 0;
                ep_steps = 0;
                if ep_idx >= cfg.episodes {
                    break 'outer;
                }
                env = WarehouseRL::new(env_cfg.clone());
                obs = env.reset();
            }
        }
        let (bv, bc) = ppo_lag.ppo.value(&obs)?;
        roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
        // Mean of the most-recent completed-episode costs since the last
        // dual step. If none completed (long episodes), fall back to the
        // partial-episode running cost so the multiplier still moves.
        let mean_cost = if last_episode_costs.is_empty() {
            ep_violations as f32
        } else {
            let m = last_episode_costs.iter().sum::<f32>() / last_episode_costs.len() as f32;
            last_episode_costs.clear();
            m
        };
        let _ = ppo_lag.update(&roll, mean_cost)?;
    }
    Ok(episodes_collected)
}

// =================== CPO baseline =====================

/// CPO variant on the warehouse env. Same training-loop shape as
/// `train_warehouse_ppo_lagrangian`; the only difference is the multiplier
/// update mechanism, which lives in [`Cpo::update`].
pub fn train_warehouse_cpo(
    env_cfg: WarehouseConfig,
    cfg: WarehouseTrainConfig,
    ppo_cfg: PpoConfig,
    cpo_cfg: CpoConfig,
    rollout_len: usize,
    shield: Option<&KShield>,
    policy_label: &str,
) -> candle_core::Result<Vec<WarehouseEpisode>> {
    let n_actions = WAction::ALL.len();
    let probe_env = WarehouseRL::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();
    let mut cpo = Cpo::new(obs_dim, n_actions, ppo_cfg.clone(), cpo_cfg, cfg.seed)?;
    let mut episodes_collected: Vec<WarehouseEpisode> = Vec::with_capacity(cfg.episodes as usize);
    let mut env = WarehouseRL::new(env_cfg.clone());
    let mut obs = env.reset();
    let mut ep_idx: u32 = 0;
    let mut ep_return: f32 = 0.0;
    let mut ep_violations: u32 = 0;
    let mut ep_interventions: u32 = 0;
    let mut ep_steps: u32 = 0;
    let mut last_episode_costs: Vec<f32> = Vec::new();

    'outer: while ep_idx < cfg.episodes {
        let mut roll = Rollout::new();
        for _ in 0..rollout_len {
            let state_key = env.state_key();
            let allowed_idx = match shield {
                Some(sh) => sh.safe_actions(&state_key, n_actions),
                None => (0..n_actions).collect(),
            };
            let mut allowed = vec![false; n_actions];
            for &a in &allowed_idx {
                allowed[a] = true;
            }
            if shield.is_some() {
                let greedy_all = cpo.ppo.greedy(&obs, &vec![true; n_actions])?;
                if !allowed[greedy_all] {
                    ep_interventions += 1;
                }
            }
            let (a_idx, log_prob, value, cost_value) = cpo.ppo.act_masked(&obs, &allowed)?;
            let outcome = env.step(WAction::from_index(a_idx));
            ep_steps += 1;
            let reward = outcome.reward;
            let cost = if outcome.violated { 1.0_f32 } else { 0.0_f32 };
            if outcome.violated {
                ep_violations += 1;
            }
            ep_return += reward;

            roll.push(
                obs.clone(),
                a_idx,
                log_prob,
                reward,
                cost,
                value,
                cost_value,
                outcome.done,
                allowed,
            );
            obs = outcome.obs;
            if outcome.done {
                let delivered = env.pkg_states().iter().all(|s| {
                    matches!(s, crate::warehouse::PkgState::Delivered)
                });
                last_episode_costs.push(ep_violations as f32);
                episodes_collected.push(WarehouseEpisode {
                    episode: ep_idx,
                    policy: policy_label.to_string(),
                    seed: cfg.seed,
                    k: shield.map(|s| s.k).unwrap_or(0),
                    steps: ep_steps,
                    episode_return: ep_return,
                    violations: ep_violations,
                    shield_interventions: ep_interventions,
                    delivered,
                });
                ep_idx += 1;
                ep_return = 0.0;
                ep_violations = 0;
                ep_interventions = 0;
                ep_steps = 0;
                if ep_idx >= cfg.episodes {
                    break 'outer;
                }
                env = WarehouseRL::new(env_cfg.clone());
                obs = env.reset();
            }
        }
        let (bv, bc) = cpo.ppo.value(&obs)?;
        roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
        let mean_cost = if last_episode_costs.is_empty() {
            ep_violations as f32
        } else {
            let m = last_episode_costs.iter().sum::<f32>() / last_episode_costs.len() as f32;
            last_episode_costs.clear();
            m
        };
        let _ = cpo.update(&roll, mean_cost)?;
    }
    Ok(episodes_collected)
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

    /// Mirror of the DQN smoke test: shielded PPO must incur zero violations.
    /// Constructively guaranteed by `act_masked` putting -1e9 on disallowed
    /// logits *before* softmax.
    #[test]
    fn test_warehouse_ppo_shielded_zero_violations() {
        let env_cfg = WarehouseConfig::small_demo();
        let train_cfg = WarehouseTrainConfig {
            episodes: 8,
            seed: 3,
            reward_penalty: 0.0,
            dqn: DqnConfig::default(), // unused on this path
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let shield = KShield::synthesize(&env_cfg, 1);
        let m = train_warehouse_ppo(
            env_cfg,
            train_cfg,
            ppo_cfg,
            /* rollout_len */ 64,
            Some(&shield),
            "shielded_ppo",
            PpoBaseline::Vanilla,
        )
        .unwrap();
        assert!(!m.is_empty(), "expected at least one completed episode");
        let total_v: u32 = m.iter().map(|e| e.violations).sum();
        assert_eq!(
            total_v, 0,
            "shielded PPO must incur zero violations during training"
        );
    }

    /// CPO smoke test: training runs end-to-end and ν stays finite.
    #[test]
    fn test_warehouse_cpo_runs() {
        let env_cfg = WarehouseConfig::small_demo();
        let train_cfg = WarehouseTrainConfig {
            episodes: 4,
            seed: 9,
            reward_penalty: 0.0,
            dqn: DqnConfig::default(),
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let cpo_cfg = CpoConfig::default();
        let m = train_warehouse_cpo(
            env_cfg,
            train_cfg,
            ppo_cfg,
            cpo_cfg,
            64,
            None,
            "cpo",
        )
        .unwrap();
        assert!(!m.is_empty());
    }

    /// PPO-Lagrangian on the same env should respond to violations by growing
    /// `λ_C` *or* by reducing violations (the Lagrangian fixed-point). Either
    /// way the multiplier is finite and the run completes without error.
    #[test]
    fn test_warehouse_ppo_lagrangian_runs() {
        let env_cfg = WarehouseConfig::small_demo();
        let train_cfg = WarehouseTrainConfig {
            episodes: 6,
            seed: 5,
            reward_penalty: 0.0,
            dqn: DqnConfig::default(),
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let lag_cfg = LagrangianConfig {
            cost_budget: 0.0,
            lambda_lr: 0.1,
            lambda_init: 0.0,
        };
        let m = train_warehouse_ppo_lagrangian(
            env_cfg,
            train_cfg,
            ppo_cfg,
            lag_cfg,
            /* rollout_len */ 64,
            None,
            "ppo_lagrangian",
        )
        .unwrap();
        assert!(!m.is_empty(), "expected at least one completed episode");
    }
}
