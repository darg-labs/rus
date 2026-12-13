//! Parameter-sharing MAPPO baseline for Paper 2 §3.6 / §4.5.
//!
//! ## Scope and honest approximation
//!
//! "Faithful" MAPPO (Yu et al., NeurIPS 2022) trains per-agent actors with
//! local observations and a *centralized critic* that conditions on the joint
//! observation — a CTDE design with decentralized execution and centralized
//! training. Implementing strict CTDE here would require splitting the
//! shared-body actor-critic network into separate actor (local) and critic
//! (joint) heads.
//!
//! For paper-baseline purposes we use the **parameter-sharing MAPPO** variant
//! — a single shared [`Ppo`] policy trained on transitions from *both*
//! robots. This is the simplification used in many MAPPO benchmarks for
//! homogeneous agents (the robots have identical action sets and reward
//! structures) and gives the policy a wider effective batch per update.
//! Compared to IPPO it shares gradient signal across agents; compared to
//! strict CTDE it foregoes the centralized critic. The paper text in §3.6
//! flags both honestly.
//!
//! Joint-shield integration and joint-action sampling mirror IPPO
//! ([`crate::agent_ippo`]) — both robots query the same shared network for
//! actions and log-probs.

use crate::agent_ppo::{Ppo, PpoConfig};
use crate::env::Rng;
use crate::multi_shield::MultiShield;
use crate::multi_warehouse::MultiWarehouseRL;
use crate::rollout::Rollout;
use crate::warehouse::WAction;

#[derive(Debug, Clone)]
pub struct MappoSampleConfig {
    pub max_resamples: u32,
}

impl Default for MappoSampleConfig {
    fn default() -> Self {
        Self { max_resamples: 3 }
    }
}

/// Shared-parameter MAPPO: one `Ppo` across all robots.
pub struct MaPpo {
    pub shared: Ppo,
    pub rng: Rng,
    pub joint: MappoSampleConfig,
    pub n_robots: usize,
}

impl MaPpo {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        n_robots: usize,
        cfg: PpoConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        let shared = Ppo::new(obs_dim, n_actions, cfg, seed)?;
        Ok(Self {
            shared,
            rng: Rng::new(seed.wrapping_add(0xC0FFEE)),
            joint: MappoSampleConfig::default(),
            n_robots,
        })
    }

    /// Sample one joint action by polling the shared policy with each
    /// robot's local observation; reject collisions per `MultiShield::is_joint_safe`.
    /// Mirrors `Ippo::act_joint` but with one network instead of N.
    #[allow(clippy::type_complexity)]
    pub fn act_joint(
        &mut self,
        env: &MultiWarehouseRL,
        obs: &[Vec<f32>],
        shield: Option<&MultiShield>,
    ) -> candle_core::Result<(Vec<WAction>, Vec<f32>, Vec<f32>, Vec<f32>)> {
        let n_actions = WAction::ALL.len();
        let per_agent_allowed: Vec<Vec<bool>> = (0..self.n_robots)
            .map(|i| match shield {
                Some(sh) => {
                    let allowed_idx = sh.per_agent_allowed(env, i, n_actions);
                    let mut m = vec![false; n_actions];
                    for &a in &allowed_idx {
                        m[a] = true;
                    }
                    m
                }
                None => vec![true; n_actions],
            })
            .collect();

        for _attempt in 0..=self.joint.max_resamples {
            let mut actions = Vec::with_capacity(self.n_robots);
            let mut log_probs = Vec::with_capacity(self.n_robots);
            let mut values = Vec::with_capacity(self.n_robots);
            let mut cost_values = Vec::with_capacity(self.n_robots);
            for i in 0..self.n_robots {
                let (a, lp, v, cv) = self.shared.act_masked(&obs[i], &per_agent_allowed[i])?;
                actions.push(WAction::from_index(a));
                log_probs.push(lp);
                values.push(v);
                cost_values.push(cv);
            }
            if shield.is_none_or(|sh| sh.is_joint_safe(env, &actions)) {
                return Ok((actions, log_probs, values, cost_values));
            }
        }
        // Fall through: brute-force a safe joint action if the shield has
        // one available.
        if let Some(sh) = shield {
            for a0 in 0..n_actions {
                if !per_agent_allowed[0][a0] {
                    continue;
                }
                #[allow(clippy::needless_range_loop)]
                for a1 in 0..n_actions {
                    if !per_agent_allowed[1][a1] {
                        continue;
                    }
                    let cand = vec![WAction::from_index(a0), WAction::from_index(a1)];
                    if sh.is_joint_safe(env, &cand) {
                        let mut log_probs = Vec::with_capacity(self.n_robots);
                        let mut values = Vec::with_capacity(self.n_robots);
                        let mut cost_values = Vec::with_capacity(self.n_robots);
                        for i in 0..self.n_robots {
                            let mut force = vec![false; n_actions];
                            force[cand[i].index()] = true;
                            let (_a, lp, v, cv) = self.shared.act_masked(&obs[i], &force)?;
                            log_probs.push(lp);
                            values.push(v);
                            cost_values.push(cv);
                        }
                        return Ok((cand, log_probs, values, cost_values));
                    }
                }
            }
        }
        // Last resort.
        let mut actions = Vec::with_capacity(self.n_robots);
        let mut log_probs = Vec::with_capacity(self.n_robots);
        let mut values = Vec::with_capacity(self.n_robots);
        let mut cost_values = Vec::with_capacity(self.n_robots);
        for i in 0..self.n_robots {
            let (a, lp, v, cv) = self.shared.act_masked(&obs[i], &per_agent_allowed[i])?;
            actions.push(WAction::from_index(a));
            log_probs.push(lp);
            values.push(v);
            cost_values.push(cv);
        }
        Ok((actions, log_probs, values, cost_values))
    }

    /// Update the shared policy on a *concatenated* rollout (each agent's
    /// transitions appended in order). PPO sees a wider effective batch
    /// than IPPO since both agents contribute.
    pub fn update(&mut self, joint_rollout: &Rollout) -> candle_core::Result<f32> {
        self.shared.update(joint_rollout, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multi_warehouse::MultiWarehouseConfig;

    fn small_cfg() -> PpoConfig {
        PpoConfig {
            hidden: 16,
            minibatch: 4,
            epochs: 1,
            ..Default::default()
        }
    }

    #[test]
    fn test_mappo_act_joint_no_shield() {
        let env = MultiWarehouseRL::new(MultiWarehouseConfig::small_demo());
        let obs: Vec<Vec<f32>> = (0..env.n_robots()).map(|i| env.encode_obs_for(i)).collect();
        let mut mappo = MaPpo::new(
            env.obs_dim(),
            WAction::ALL.len(),
            env.n_robots(),
            small_cfg(),
            23,
        )
        .unwrap();
        let (acts, _, _, _) = mappo.act_joint(&env, &obs, None).unwrap();
        assert_eq!(acts.len(), env.n_robots());
    }

    #[test]
    fn test_mappo_with_joint_shield_avoids_collisions() {
        let mut cfg = MultiWarehouseConfig::small_demo();
        cfg.initial_positions = vec![(1, 1), (2, 1)];
        let mut env = MultiWarehouseRL::new(cfg.clone());
        env.reset();
        let shield = MultiShield::synthesize(&cfg, 1);
        let mut mappo = MaPpo::new(
            env.obs_dim(),
            WAction::ALL.len(),
            env.n_robots(),
            small_cfg(),
            29,
        )
        .unwrap();
        let mut steps = 0;
        let mut collisions = 0;
        while steps < 30 {
            let obs: Vec<Vec<f32>> = (0..env.n_robots()).map(|i| env.encode_obs_for(i)).collect();
            let (acts, _, _, _) = mappo.act_joint(&env, &obs, Some(&shield)).unwrap();
            let out = env.step(&acts);
            if out.collision {
                collisions += 1;
            }
            steps += 1;
            if out.done {
                env.reset();
            }
        }
        assert_eq!(collisions, 0, "joint shield must prevent collisions");
    }
}
