//! Multi-agent training loop (Paper 2 §3.6 / §4.5).
//!
//! 4 baselines, all routed through the same loop:
//!   - **unshielded IPPO**: no shield, no penalty.
//!   - **reward-penalty IPPO**: no shield, large negative reward on
//!     per-agent violation + collision.
//!   - **per-agent shield IPPO**: per-agent KShield only (no joint
//!     collision filter). Hazards/battery blocked; collisions still possible.
//!   - **full joint-shield IPPO (ours)**: per-agent shield + step-time
//!     collision filter, the latter prevents 100% of collisions.

use crate::agent_ippo::Ippo;
use crate::agent_mappo::MaPpo;
use crate::agent_ppo::PpoConfig;
use crate::multi_shield::MultiShield;
use crate::multi_warehouse::{MultiWarehouseConfig, MultiWarehouseRL};
use crate::rollout::Rollout;
use crate::warehouse::WAction;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiBaseline {
    Unshielded,
    RewardPenalty,
    PerAgentShieldOnly,
    JointShield,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiEpisode {
    pub episode: u32,
    pub policy: String,
    pub seed: u64,
    pub steps: u32,
    /// Sum of per-agent returns.
    pub joint_return: f32,
    /// Total per-agent violations across all robots.
    pub agent_violations: u32,
    /// Step-level collisions during the episode.
    pub collisions: u32,
    pub delivered_count: u32,
}

#[derive(Debug, Clone)]
pub struct MultiTrainConfig {
    pub episodes: u32,
    pub seed: u64,
    pub reward_penalty: f32,
    pub rollout_len: usize,
}

impl Default for MultiTrainConfig {
    fn default() -> Self {
        Self {
            episodes: 100,
            seed: 1,
            reward_penalty: -50.0,
            rollout_len: 256,
        }
    }
}

/// Train IPPO on the multi-agent warehouse env under the given baseline.
pub fn train_multi(
    env_cfg: MultiWarehouseConfig,
    cfg: MultiTrainConfig,
    ppo_cfg: PpoConfig,
    baseline: MultiBaseline,
    policy_label: &str,
) -> candle_core::Result<Vec<MultiEpisode>> {
    let n_actions = WAction::ALL.len();
    let probe_env = MultiWarehouseRL::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();
    let n_robots = probe_env.n_robots();

    // Shield (per-baseline).
    let shield = match baseline {
        MultiBaseline::Unshielded | MultiBaseline::RewardPenalty => None,
        MultiBaseline::PerAgentShieldOnly | MultiBaseline::JointShield => {
            Some(MultiShield::synthesize(&env_cfg, 1))
        }
    };
    // `JointShield` uses the joint-collision filter; `PerAgentShieldOnly`
    // passes the per-agent shield only — the IPPO `act_joint` switches
    // behaviour based on which we pass below.
    let use_joint_filter = matches!(baseline, MultiBaseline::JointShield);

    let mut ippo = Ippo::new(obs_dim, n_actions, n_robots, ppo_cfg.clone(), cfg.seed)?;

    let mut episodes: Vec<MultiEpisode> = Vec::with_capacity(cfg.episodes as usize);
    let mut env = MultiWarehouseRL::new(env_cfg.clone());
    let mut obs = env.reset();
    let mut ep_idx: u32 = 0;
    let mut ep_return: f32 = 0.0;
    let mut ep_violations: u32 = 0;
    let mut ep_collisions: u32 = 0;
    let mut ep_steps: u32 = 0;

    'outer: while ep_idx < cfg.episodes {
        let mut rolls: Vec<Rollout> = (0..n_robots).map(|_| Rollout::new()).collect();
        for _ in 0..cfg.rollout_len {
            let act_shield = if use_joint_filter {
                shield.as_ref()
            } else {
                None
            };
            // For PerAgentShieldOnly we want the per-agent mask but no joint
            // collision check. The IPPO act_joint path with `shield=None`
            // gives no per-agent masking either, so we build a separate
            // sampling path below.
            let (actions, log_probs, values, cost_values) =
                if matches!(baseline, MultiBaseline::PerAgentShieldOnly) {
                    // Use the per-agent shield's masks but no joint filter.
                    let mut acts = Vec::new();
                    let mut lps = Vec::new();
                    let mut vs = Vec::new();
                    let mut cvs = Vec::new();
                    let sh = shield.as_ref().unwrap();
                    #[allow(clippy::needless_range_loop)]
                    for i in 0..n_robots {
                        let allowed_idx = sh.per_agent_allowed(&env, i, n_actions);
                        let mut m = vec![false; n_actions];
                        for &a in &allowed_idx {
                            m[a] = true;
                        }
                        let (a, lp, v, cv) = ippo.agents[i].act_masked(&obs[i], &m)?;
                        acts.push(WAction::from_index(a));
                        lps.push(lp);
                        vs.push(v);
                        cvs.push(cv);
                    }
                    (acts, lps, vs, cvs)
                } else {
                    ippo.act_joint(&env, &obs, act_shield)?
                };

            let allowed_masks_per_agent: Vec<Vec<bool>> =
                (0..n_robots).map(|_| vec![true; n_actions]).collect();
            let out = env.step(&actions);
            ep_steps += 1;

            // Per-agent reward shaping for `RewardPenalty` baseline:
            // additionally penalise any collision (the env already adds -10
            // per agent on collision; reward_penalty stacks on top).
            let mut rewards = out.reward.clone();
            #[allow(clippy::needless_range_loop)]
            for i in 0..n_robots {
                if out.violated[i] {
                    ep_violations += 1;
                    if matches!(baseline, MultiBaseline::RewardPenalty) {
                        rewards[i] += cfg.reward_penalty;
                    }
                }
            }
            if out.collision {
                ep_collisions += 1;
                if matches!(baseline, MultiBaseline::RewardPenalty) {
                    for r in &mut rewards {
                        *r += cfg.reward_penalty;
                    }
                }
            }
            let joint_r: f32 = rewards.iter().sum();
            ep_return += joint_r;

            // Push per-agent transitions into per-agent rollouts.
            for i in 0..n_robots {
                rolls[i].push(
                    obs[i].clone(),
                    actions[i].index(),
                    log_probs[i],
                    rewards[i],
                    if out.violated[i] || out.collision {
                        1.0
                    } else {
                        0.0
                    },
                    values[i],
                    cost_values[i],
                    out.done,
                    allowed_masks_per_agent[i].clone(),
                );
            }
            obs = out.obs.clone();
            if out.done {
                let delivered_count = env
                    .pkg_states()
                    .iter()
                    .filter(|s| matches!(s, crate::warehouse::PkgState::Delivered))
                    .count() as u32;
                episodes.push(MultiEpisode {
                    episode: ep_idx,
                    policy: policy_label.to_string(),
                    seed: cfg.seed,
                    steps: ep_steps,
                    joint_return: ep_return,
                    agent_violations: ep_violations,
                    collisions: ep_collisions,
                    delivered_count,
                });
                ep_idx += 1;
                ep_return = 0.0;
                ep_violations = 0;
                ep_collisions = 0;
                ep_steps = 0;
                if ep_idx >= cfg.episodes {
                    break 'outer;
                }
                env = MultiWarehouseRL::new(env_cfg.clone());
                obs = env.reset();
            }
        }
        // Bootstrap the trailing per-agent values.
        let mut bootstraps = Vec::with_capacity(n_robots);
        #[allow(clippy::needless_range_loop)]
        for i in 0..n_robots {
            bootstraps.push(ippo.agents[i].value(&obs[i])?);
        }
        for (i, roll) in rolls.iter_mut().enumerate() {
            let (bv, bc) = bootstraps[i];
            roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
        }
        let _ = ippo.update(&rolls)?;
    }
    Ok(episodes)
}

/// Parameter-sharing MAPPO variant: one shared Ppo trained on concatenated
/// per-agent transitions. Mirrors `train_multi` in structure but with one
/// network instead of N.
pub fn train_multi_mappo(
    env_cfg: MultiWarehouseConfig,
    cfg: MultiTrainConfig,
    ppo_cfg: PpoConfig,
    baseline: MultiBaseline,
    policy_label: &str,
) -> candle_core::Result<Vec<MultiEpisode>> {
    let n_actions = WAction::ALL.len();
    let probe_env = MultiWarehouseRL::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();
    let n_robots = probe_env.n_robots();
    let shield = match baseline {
        MultiBaseline::Unshielded | MultiBaseline::RewardPenalty => None,
        MultiBaseline::PerAgentShieldOnly | MultiBaseline::JointShield => {
            Some(MultiShield::synthesize(&env_cfg, 1))
        }
    };
    let use_joint_filter = matches!(baseline, MultiBaseline::JointShield);
    let mut mappo = MaPpo::new(obs_dim, n_actions, n_robots, ppo_cfg.clone(), cfg.seed)?;
    let mut episodes: Vec<MultiEpisode> = Vec::with_capacity(cfg.episodes as usize);
    let mut env = MultiWarehouseRL::new(env_cfg.clone());
    let mut obs = env.reset();
    let mut ep_idx: u32 = 0;
    let mut ep_return: f32 = 0.0;
    let mut ep_violations: u32 = 0;
    let mut ep_collisions: u32 = 0;
    let mut ep_steps: u32 = 0;

    'outer: while ep_idx < cfg.episodes {
        let mut joint_roll = Rollout::new();
        for _ in 0..cfg.rollout_len {
            let act_shield = if use_joint_filter {
                shield.as_ref()
            } else {
                None
            };
            let (actions, log_probs, values, cost_values) =
                if matches!(baseline, MultiBaseline::PerAgentShieldOnly) {
                    let mut acts = Vec::new();
                    let mut lps = Vec::new();
                    let mut vs = Vec::new();
                    let mut cvs = Vec::new();
                    let sh = shield.as_ref().unwrap();
                    #[allow(clippy::needless_range_loop)]
                    for i in 0..n_robots {
                        let allowed_idx = sh.per_agent_allowed(&env, i, n_actions);
                        let mut m = vec![false; n_actions];
                        for &a in &allowed_idx {
                            m[a] = true;
                        }
                        let (a, lp, v, cv) = mappo.shared.act_masked(&obs[i], &m)?;
                        acts.push(WAction::from_index(a));
                        lps.push(lp);
                        vs.push(v);
                        cvs.push(cv);
                    }
                    (acts, lps, vs, cvs)
                } else {
                    mappo.act_joint(&env, &obs, act_shield)?
                };
            let out = env.step(&actions);
            ep_steps += 1;
            let mut rewards = out.reward.clone();
            #[allow(clippy::needless_range_loop)]
            for i in 0..n_robots {
                if out.violated[i] {
                    ep_violations += 1;
                    if matches!(baseline, MultiBaseline::RewardPenalty) {
                        rewards[i] += cfg.reward_penalty;
                    }
                }
            }
            if out.collision {
                ep_collisions += 1;
                if matches!(baseline, MultiBaseline::RewardPenalty) {
                    for r in &mut rewards {
                        *r += cfg.reward_penalty;
                    }
                }
            }
            ep_return += rewards.iter().sum::<f32>();
            // Push BOTH agents' transitions into the joint rollout for the
            // shared-parameter update.
            for i in 0..n_robots {
                joint_roll.push(
                    obs[i].clone(),
                    actions[i].index(),
                    log_probs[i],
                    rewards[i],
                    if out.violated[i] || out.collision {
                        1.0
                    } else {
                        0.0
                    },
                    values[i],
                    cost_values[i],
                    out.done,
                    vec![true; n_actions],
                );
            }
            obs = out.obs.clone();
            if out.done {
                let delivered_count = env
                    .pkg_states()
                    .iter()
                    .filter(|s| matches!(s, crate::warehouse::PkgState::Delivered))
                    .count() as u32;
                episodes.push(MultiEpisode {
                    episode: ep_idx,
                    policy: policy_label.to_string(),
                    seed: cfg.seed,
                    steps: ep_steps,
                    joint_return: ep_return,
                    agent_violations: ep_violations,
                    collisions: ep_collisions,
                    delivered_count,
                });
                ep_idx += 1;
                ep_return = 0.0;
                ep_violations = 0;
                ep_collisions = 0;
                ep_steps = 0;
                if ep_idx >= cfg.episodes {
                    break 'outer;
                }
                env = MultiWarehouseRL::new(env_cfg.clone());
                obs = env.reset();
            }
        }
        // Bootstrap from the average of the two trailing values (shared
        // network, distinct local obs).
        let mut bv = 0.0;
        let mut bc = 0.0;
        #[allow(clippy::needless_range_loop)]
        for i in 0..n_robots {
            let (v, c) = mappo.shared.value(&obs[i])?;
            bv += v;
            bc += c;
        }
        bv /= n_robots as f32;
        bc /= n_robots as f32;
        joint_roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
        let _ = mappo.update(&joint_roll)?;
    }
    Ok(episodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headline test: full joint-shield baseline incurs zero collisions
    /// across a short training run.
    #[test]
    fn test_joint_shield_zero_collisions() {
        let env_cfg = MultiWarehouseConfig::small_demo();
        let train_cfg = MultiTrainConfig {
            episodes: 4,
            seed: 1,
            reward_penalty: 0.0,
            rollout_len: 64,
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let m = train_multi(
            env_cfg,
            train_cfg,
            ppo_cfg,
            MultiBaseline::JointShield,
            "joint_shield",
        )
        .unwrap();
        assert!(!m.is_empty());
        let total_collisions: u32 = m.iter().map(|e| e.collisions).sum();
        assert_eq!(
            total_collisions, 0,
            "joint shield must prevent all collisions"
        );
    }

    /// MAPPO joint-shield variant: 0 collisions under the same setup.
    #[test]
    fn test_mappo_joint_shield_zero_collisions() {
        let env_cfg = MultiWarehouseConfig::small_demo();
        let train_cfg = MultiTrainConfig {
            episodes: 3,
            seed: 5,
            reward_penalty: 0.0,
            rollout_len: 32,
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let m = train_multi_mappo(
            env_cfg,
            train_cfg,
            ppo_cfg,
            MultiBaseline::JointShield,
            "joint_shield_mappo",
        )
        .unwrap();
        assert!(!m.is_empty());
        let total_collisions: u32 = m.iter().map(|e| e.collisions).sum();
        assert_eq!(total_collisions, 0);
    }

    /// Per-agent-only shield: hazards and battery are blocked, but
    /// collisions are *possible* (no joint filter). We don't assert
    /// they happen (depends on policy + seed) — just that the loop
    /// completes and metrics are populated.
    #[test]
    fn test_per_agent_shield_runs() {
        let env_cfg = MultiWarehouseConfig::small_demo();
        let train_cfg = MultiTrainConfig {
            episodes: 3,
            seed: 2,
            reward_penalty: 0.0,
            rollout_len: 32,
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let m = train_multi(
            env_cfg,
            train_cfg,
            ppo_cfg,
            MultiBaseline::PerAgentShieldOnly,
            "per_agent_only",
        )
        .unwrap();
        assert!(!m.is_empty());
    }
}
