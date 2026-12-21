//! Strict CTDE MAPPO (Paper 2 §3.6, faithful version).
//!
//! Improves on the parameter-sharing variant in [`crate::agent_mappo`] by
//! splitting policy and value estimation across two distinct networks:
//!
//!   * **Per-agent actors** — one [`Ppo`] instance per robot, each consuming
//!     **only its local observation**. Decentralized execution comes from
//!     the actor's local-obs input, exactly as in the standard CTDE
//!     definition.
//!   * **Shared central critic** — a separate MLP that consumes the **joint
//!     observation** (concatenation of all robots' local observations) and
//!     emits per-agent value and cost-value estimates. The central critic is
//!     trained on the joint-obs / returns pairs; per-agent advantages used
//!     in the PPO update come from this critic's values rather than the
//!     per-agent actor's own (now-stale) value head.
//!
//! ## Design notes
//!
//! The actors are reused intact from [`crate::agent_ppo::Ppo`] — they retain
//! their own internal value head, which still receives gradient signal from
//! the PPO surrogate's value loss. We do not zero out that local head; doing
//! so would require a custom subclass and the cost is only a small amount of
//! redundant compute. What matters for the *policy* is the advantage signal,
//! and that signal is computed centrally.
//!
//! The cost-critic head on the central critic supports the Lagrangian /
//! cost-constrained MAPPO line that some Safety-Gymnasium benchmarks use;
//! for the basic CTDE-MAPPO baseline reported in §4.5 the cost-critic loss
//! is computed but the multiplier stays at zero (the warehouse env's cost
//! signal is the per-agent violation flag, retained for analysis).

use crate::agent_ppo::{Ppo, PpoConfig};
use crate::env::Rng;
use crate::multi_shield::MultiShield;
use crate::multi_warehouse::MultiWarehouseRL;
use crate::rollout::Rollout;
use crate::warehouse::WAction;
use candle_core::{DType, Device, Tensor};
use candle_nn::{linear, AdamW, Linear, Module, Optimizer, ParamsAdamW, VarBuilder, VarMap};

/// Two-headed central critic: scalar value + scalar cost-value, both from a
/// joint observation. Shared across robots.
struct CentralCritic {
    l1: Linear,
    l2: Linear,
    value_head: Linear,
    cost_head: Linear,
    #[allow(dead_code)]
    vmap: VarMap,
    optimizer: AdamW,
    joint_obs_dim: usize,
    device: Device,
}

impl CentralCritic {
    fn new(joint_obs_dim: usize, hidden: usize, lr: f64, seed: u64) -> candle_core::Result<Self> {
        let device = Device::Cpu;
        let vmap = VarMap::new();
        let vb = VarBuilder::from_varmap(&vmap, DType::F32, &device);
        let l1 = linear(joint_obs_dim, hidden, vb.pp("l1"))?;
        let l2 = linear(hidden, hidden, vb.pp("l2"))?;
        let value_head = linear(hidden, 1, vb.pp("value_head"))?;
        let cost_head = linear(hidden, 1, vb.pp("cost_head"))?;
        // candle's CPU init RNG cannot be seeded: re-draw the weights from `seed`.
        crate::seeded_init::seed_varmap(&vmap, seed ^ 0x5EED_0A11_C0DE_0003)?;
        let optimizer = AdamW::new(
            vmap.all_vars(),
            ParamsAdamW {
                lr,
                ..Default::default()
            },
        )?;
        Ok(Self {
            l1,
            l2,
            value_head,
            cost_head,
            vmap,
            optimizer,
            joint_obs_dim,
            device,
        })
    }

    /// Returns `(value, cost_value)` per row of the joint-obs batch.
    fn forward(&self, joint_obs: &Tensor) -> candle_core::Result<(Tensor, Tensor)> {
        let h = self.l1.forward(joint_obs)?.relu()?;
        let h = self.l2.forward(&h)?.relu()?;
        let v = self.value_head.forward(&h)?.squeeze(1)?;
        let c = self.cost_head.forward(&h)?.squeeze(1)?;
        Ok((v, c))
    }

    /// Evaluate one joint observation; returns `(value, cost_value)` as
    /// scalars.
    fn value(&self, joint_obs: &[f32]) -> candle_core::Result<(f32, f32)> {
        let x = Tensor::from_vec(joint_obs.to_vec(), (1, self.joint_obs_dim), &self.device)?;
        let (v, c) = self.forward(&x)?;
        Ok((v.get(0)?.to_scalar::<f32>()?, c.get(0)?.to_scalar::<f32>()?))
    }

    /// MSE update over a batch of joint observations + returns + cost returns.
    fn update_step(
        &mut self,
        joint_obs_batch: &[Vec<f32>],
        returns: &[f32],
        cost_returns: &[f32],
    ) -> candle_core::Result<f32> {
        let bsz = joint_obs_batch.len();
        if bsz == 0 {
            return Ok(0.0);
        }
        let mut obs_flat: Vec<f32> = Vec::with_capacity(bsz * self.joint_obs_dim);
        for o in joint_obs_batch {
            obs_flat.extend_from_slice(o);
        }
        let x = Tensor::from_vec(obs_flat, (bsz, self.joint_obs_dim), &self.device)?;
        let ret = Tensor::from_vec(returns.to_vec(), (bsz,), &self.device)?;
        let cret = Tensor::from_vec(cost_returns.to_vec(), (bsz,), &self.device)?;
        let (v, c) = self.forward(&x)?;
        let value_loss = (v - &ret)?.sqr()?.mean_all()?;
        let cost_loss = (c - &cret)?.sqr()?.mean_all()?;
        let total = (value_loss + cost_loss)?;
        self.optimizer.backward_step(&total)?;
        total.to_scalar::<f32>()
    }
}

/// CTDE-MAPPO with decentralized actors + shared central critic.
pub struct CtdeMaPpo {
    pub actors: Vec<Ppo>,
    central: CentralCritic,
    pub n_robots: usize,
    pub local_obs_dim: usize,
    pub joint_obs_dim: usize,
    pub rng: Rng,
    pub joint_resamples: u32,
}

impl CtdeMaPpo {
    pub fn new(
        local_obs_dim: usize,
        n_actions: usize,
        n_robots: usize,
        ppo_cfg: PpoConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        let mut actors = Vec::with_capacity(n_robots);
        for i in 0..n_robots {
            let s = seed.wrapping_mul(0x9E37_79B1).wrapping_add(i as u64 * 7);
            actors.push(Ppo::new(local_obs_dim, n_actions, ppo_cfg.clone(), s)?);
        }
        let joint_obs_dim = local_obs_dim * n_robots;
        let central = CentralCritic::new(joint_obs_dim, ppo_cfg.hidden, ppo_cfg.lr, seed)?;
        Ok(Self {
            actors,
            central,
            n_robots,
            local_obs_dim,
            joint_obs_dim,
            rng: Rng::new(seed.wrapping_add(0xC0FE_C0FE)),
            joint_resamples: 3,
        })
    }

    fn joint_obs(&self, obs: &[Vec<f32>]) -> Vec<f32> {
        let mut joint = Vec::with_capacity(self.joint_obs_dim);
        for o in obs {
            joint.extend_from_slice(o);
        }
        joint
    }

    /// Sample one joint action under per-agent + joint shields. Returns
    /// `(actions, log_probs_per_agent, central_value, central_cost_value)`.
    /// Note the value tuple is shared (one per joint step), in contrast to
    /// the per-agent values returned by [`crate::agent_ippo::Ippo::act_joint`].
    #[allow(clippy::type_complexity)]
    pub fn act_joint(
        &mut self,
        env: &MultiWarehouseRL,
        obs: &[Vec<f32>],
        shield: Option<&MultiShield>,
    ) -> candle_core::Result<(Vec<WAction>, Vec<f32>, f32, f32)> {
        let n_actions = WAction::ALL.len();
        let per_agent_allowed: Vec<Vec<bool>> = (0..self.n_robots)
            .map(|i| match shield {
                Some(sh) => {
                    let idx = sh.per_agent_allowed(env, i, n_actions);
                    let mut m = vec![false; n_actions];
                    for &a in &idx {
                        m[a] = true;
                    }
                    m
                }
                None => vec![true; n_actions],
            })
            .collect();

        for _ in 0..=self.joint_resamples {
            let mut actions = Vec::with_capacity(self.n_robots);
            let mut log_probs = Vec::with_capacity(self.n_robots);
            for i in 0..self.n_robots {
                let (a, lp, _v, _cv) = self.actors[i].act_masked(&obs[i], &per_agent_allowed[i])?;
                actions.push(WAction::from_index(a));
                log_probs.push(lp);
            }
            if shield.is_none_or(|sh| sh.is_joint_safe(env, &actions)) {
                let joint = self.joint_obs(obs);
                let (v, c) = self.central.value(&joint)?;
                return Ok((actions, log_probs, v, c));
            }
        }
        // Fall-back: brute-force scan (same approach as Ippo / MaPpo).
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
                        for i in 0..self.n_robots {
                            let mut force = vec![false; n_actions];
                            force[cand[i].index()] = true;
                            let (_a, lp, _v, _cv) = self.actors[i].act_masked(&obs[i], &force)?;
                            log_probs.push(lp);
                        }
                        let joint = self.joint_obs(obs);
                        let (v, c) = self.central.value(&joint)?;
                        return Ok((cand, log_probs, v, c));
                    }
                }
            }
        }
        let mut actions = Vec::with_capacity(self.n_robots);
        let mut log_probs = Vec::with_capacity(self.n_robots);
        for i in 0..self.n_robots {
            let (a, lp, _v, _cv) = self.actors[i].act_masked(&obs[i], &per_agent_allowed[i])?;
            actions.push(WAction::from_index(a));
            log_probs.push(lp);
        }
        let joint = self.joint_obs(obs);
        let (v, c) = self.central.value(&joint)?;
        Ok((actions, log_probs, v, c))
    }

    /// Update central critic on the supplied joint-obs batch + returns,
    /// then update each per-agent actor on its rollout. The per-agent
    /// `rollouts[i].values` should already be the central critic's values
    /// (callers fill these in when pushing transitions). `joint_obs_batch`
    /// holds the joint observation at each step, aligned with the per-agent
    /// rollouts; `bootstraps` are `(V, C)` for the trailing state.
    pub fn update(
        &mut self,
        rollouts: &mut [Rollout],
        joint_obs_batch: &[Vec<f32>],
        gamma: f32,
        lam: f32,
        bootstrap_value: f32,
        bootstrap_cost: f32,
    ) -> candle_core::Result<f32> {
        assert_eq!(rollouts.len(), self.n_robots, "rollout count != n_robots");
        // Finalize each per-agent rollout with the central bootstrap.
        for roll in rollouts.iter_mut() {
            roll.finalize(bootstrap_value, bootstrap_cost, gamma, lam);
        }
        // Update central critic on the agent-0 returns (since all agents
        // share the central value estimate, any agent's returns line up
        // with joint_obs_batch row-by-row).
        let returns = rollouts[0].returns.clone();
        let cost_returns = rollouts[0].cost_returns.clone();
        let central_loss = self
            .central
            .update_step(joint_obs_batch, &returns, &cost_returns)?;
        // Update each actor on its own rollout.
        let mut last_loss = central_loss;
        for (agent, roll) in self.actors.iter_mut().zip(rollouts.iter()) {
            last_loss = agent.update(roll, 0.0)?;
        }
        Ok(last_loss)
    }

    /// Central critic's value at one joint obs — handy for the trailing
    /// bootstrap.
    pub fn central_value(&self, joint_obs: &[f32]) -> candle_core::Result<(f32, f32)> {
        self.central.value(joint_obs)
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

    /// CTDE actors must look at local obs only — verify via input-shape check.
    #[test]
    fn test_actor_takes_local_obs_only() {
        let env = MultiWarehouseRL::new(MultiWarehouseConfig::small_demo());
        let local_obs_dim = env.obs_dim();
        let ctde = CtdeMaPpo::new(
            local_obs_dim,
            WAction::ALL.len(),
            env.n_robots(),
            small_cfg(),
            41,
        )
        .unwrap();
        assert_eq!(ctde.actors[0].obs_dim(), local_obs_dim);
        // Central critic expects joint obs.
        assert_eq!(ctde.joint_obs_dim, local_obs_dim * env.n_robots());
    }

    /// Joint shield prevents collisions for CTDE-MAPPO too.
    #[test]
    fn test_ctde_with_joint_shield_avoids_collisions() {
        let mut cfg = MultiWarehouseConfig::small_demo();
        cfg.initial_positions = vec![(1, 1), (2, 1)];
        let mut env = MultiWarehouseRL::new(cfg.clone());
        env.reset();
        let shield = MultiShield::synthesize(&cfg, 1);
        let mut ctde = CtdeMaPpo::new(
            env.obs_dim(),
            WAction::ALL.len(),
            env.n_robots(),
            small_cfg(),
            43,
        )
        .unwrap();
        let mut steps = 0;
        let mut collisions = 0;
        while steps < 30 {
            let obs: Vec<Vec<f32>> = (0..env.n_robots()).map(|i| env.encode_obs_for(i)).collect();
            let (acts, _, _, _) = ctde.act_joint(&env, &obs, Some(&shield)).unwrap();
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
            "joint shield must prevent collisions for CTDE"
        );
    }

    /// Central critic learns: training the central critic on a synthetic
    /// returns batch reduces its loss across calls.
    #[test]
    fn test_central_critic_learns_on_constant_target() {
        let mut central = CentralCritic::new(4, 16, 1e-3, 1).unwrap();
        let obs = vec![vec![0.1, 0.2, 0.3, 0.4]; 16];
        let returns = vec![1.0_f32; 16];
        let cost_returns = vec![0.0_f32; 16];
        let l0 = central.update_step(&obs, &returns, &cost_returns).unwrap();
        let mut l = l0;
        for _ in 0..200 {
            l = central.update_step(&obs, &returns, &cost_returns).unwrap();
        }
        assert!(
            l < l0,
            "central critic loss should decrease (l0={l0}, l={l})"
        );
    }
}
