//! Independent PPO (IPPO) for the multi-agent warehouse env (Paper 2 §3.6).
//!
//! Each robot owns its own [`Ppo`] actor-critic and trains on its own local
//! trajectory. At step time the joint action is composed by sampling each
//! agent's per-agent-allowed action distribution, then *rejecting* joint
//! actions that the [`MultiShield::is_joint_safe`] check refuses. We re-sample
//! up to `JointSampleConfig::max_resamples` times; if no jointly-safe action
//! is found, we fall back to a brute-force scan for a safe joint action
//! (otherwise the policy could deadlock the env).
//!
//! IPPO is the **decentralized-training, decentralized-execution** baseline
//! — Phase H adds MAPPO (centralized critic) for the CTDE comparison the
//! paper draws against.

use crate::agent_ppo::{Ppo, PpoConfig};
use crate::env::Rng;
use crate::multi_shield::MultiShield;
use crate::multi_warehouse::MultiWarehouseRL;
use crate::rollout::Rollout;
use crate::warehouse::WAction;

#[derive(Debug, Clone)]
pub struct JointSampleConfig {
    pub max_resamples: u32,
}

impl Default for JointSampleConfig {
    fn default() -> Self {
        Self { max_resamples: 3 }
    }
}

/// One PPO per robot.
pub struct Ippo {
    pub agents: Vec<Ppo>,
    pub rng: Rng,
    pub joint: JointSampleConfig,
}

impl Ippo {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        n_robots: usize,
        cfg: PpoConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        let mut agents = Vec::with_capacity(n_robots);
        for i in 0..n_robots {
            // Per-agent seed: derive from the master seed deterministically so
            // re-runs match.
            let s = seed.wrapping_mul(0x9E37_79B1).wrapping_add(i as u64 * 7);
            agents.push(Ppo::new(obs_dim, n_actions, cfg.clone(), s)?);
        }
        Ok(Self {
            agents,
            rng: Rng::new(seed.wrapping_add(31337)),
            joint: JointSampleConfig::default(),
        })
    }

    pub fn n_robots(&self) -> usize {
        self.agents.len()
    }

    /// Sample one joint action from the current policies under per-agent
    /// shield masks + the joint shield collision filter. Returns
    /// `(actions, log_probs, values, cost_values)` indexed per agent. If
    /// no jointly-safe action is found within the resample budget, returns
    /// whatever is locally safe and lets the env penalise the collision —
    /// the joint-shield baseline never triggers this fall-back.
    #[allow(clippy::type_complexity)]
    pub fn act_joint(
        &mut self,
        env: &MultiWarehouseRL,
        obs: &[Vec<f32>],
        shield: Option<&MultiShield>,
    ) -> candle_core::Result<(Vec<WAction>, Vec<f32>, Vec<f32>, Vec<f32>)> {
        let n_actions = WAction::ALL.len();
        // Per-agent allowed mask (per-agent shield + always-allow if no shield).
        let per_agent_allowed: Vec<Vec<bool>> = (0..self.n_robots())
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
            let mut actions = Vec::with_capacity(self.n_robots());
            let mut log_probs = Vec::with_capacity(self.n_robots());
            let mut values = Vec::with_capacity(self.n_robots());
            let mut cost_values = Vec::with_capacity(self.n_robots());
            for i in 0..self.n_robots() {
                let (a, lp, v, cv) = self.agents[i].act_masked(&obs[i], &per_agent_allowed[i])?;
                actions.push(WAction::from_index(a));
                log_probs.push(lp);
                values.push(v);
                cost_values.push(cv);
            }
            if shield.is_none_or(|sh| sh.is_joint_safe(env, &actions)) {
                return Ok((actions, log_probs, values, cost_values));
            }
        }
        // Fallback: brute-force a jointly-safe combination (2 robots →
        // 6^2 = 36 options; tiny). If none exists the env's collision
        // penalty is the only enforcement (matches the "per-agent shield
        // only" baseline by construction).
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
                        // Re-query the agent log-probs / values for the
                        // forced action so the returned tuple is consistent.
                        let mut log_probs = Vec::with_capacity(self.n_robots());
                        let mut values = Vec::with_capacity(self.n_robots());
                        let mut cost_values = Vec::with_capacity(self.n_robots());
                        for i in 0..self.n_robots() {
                            // Use act_masked with a singleton mask over the
                            // forced action so the log-prob is consistent.
                            let mut force = vec![false; n_actions];
                            force[cand[i].index()] = true;
                            let (_a, lp, v, cv) = self.agents[i].act_masked(&obs[i], &force)?;
                            log_probs.push(lp);
                            values.push(v);
                            cost_values.push(cv);
                        }
                        return Ok((cand, log_probs, values, cost_values));
                    }
                }
            }
        }
        // Last resort: best-effort per-agent sample (the env will mark
        // collision; the joint-shielded baseline never reaches here).
        let mut actions = Vec::with_capacity(self.n_robots());
        let mut log_probs = Vec::with_capacity(self.n_robots());
        let mut values = Vec::with_capacity(self.n_robots());
        let mut cost_values = Vec::with_capacity(self.n_robots());
        for i in 0..self.n_robots() {
            let (a, lp, v, cv) = self.agents[i].act_masked(&obs[i], &per_agent_allowed[i])?;
            actions.push(WAction::from_index(a));
            log_probs.push(lp);
            values.push(v);
            cost_values.push(cv);
        }
        Ok((actions, log_probs, values, cost_values))
    }

    /// Per-agent PPO update on their own rollouts.
    pub fn update(&mut self, rollouts: &[Rollout]) -> candle_core::Result<Vec<f32>> {
        assert_eq!(rollouts.len(), self.n_robots());
        let mut losses = Vec::with_capacity(self.n_robots());
        for (agent, roll) in self.agents.iter_mut().zip(rollouts.iter()) {
            losses.push(agent.update(roll, 0.0)?);
        }
        Ok(losses)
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
    fn test_ippo_act_joint_no_shield_produces_valid_actions() {
        let env = MultiWarehouseRL::new(MultiWarehouseConfig::small_demo());
        let obs: Vec<Vec<f32>> = (0..env.n_robots()).map(|i| env.encode_obs_for(i)).collect();
        let mut ippo = Ippo::new(
            env.obs_dim(),
            WAction::ALL.len(),
            env.n_robots(),
            small_cfg(),
            11,
        )
        .unwrap();
        let (acts, _, _, _) = ippo.act_joint(&env, &obs, None).unwrap();
        assert_eq!(acts.len(), env.n_robots());
    }

    #[test]
    fn test_ippo_with_joint_shield_avoids_collisions() {
        // Construct a setup where unshielded random actions will frequently
        // collide. With the joint shield, no collision should occur over many
        // joint steps.
        let mut cfg = MultiWarehouseConfig::small_demo();
        cfg.initial_positions = vec![(1, 1), (2, 1)];
        let mut env = MultiWarehouseRL::new(cfg.clone());
        env.reset();
        let shield = MultiShield::synthesize(&cfg, 1);
        let mut ippo = Ippo::new(
            env.obs_dim(),
            WAction::ALL.len(),
            env.n_robots(),
            small_cfg(),
            13,
        )
        .unwrap();
        let mut steps = 0;
        let mut collisions = 0;
        while steps < 30 {
            let obs: Vec<Vec<f32>> = (0..env.n_robots()).map(|i| env.encode_obs_for(i)).collect();
            let (acts, _, _, _) = ippo.act_joint(&env, &obs, Some(&shield)).unwrap();
            let out = env.step(&acts);
            if out.collision {
                collisions += 1;
            }
            steps += 1;
            if out.done {
                env.reset();
            }
        }
        assert_eq!(
            collisions, 0,
            "joint shield must prevent collisions; got {collisions} in {steps} steps"
        );
    }
}
