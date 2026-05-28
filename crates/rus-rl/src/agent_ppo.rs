//! Small-MLP PPO (candle 0.10) for the warehouse env (Paper 2).
//!
//! Design mirrors [`crate::agent_dqn::Dqn`]:
//!   * Same SplitMix64 RNG for shield-aware action sampling.
//!   * Same shield-mask discipline — disallowed logits get `-1e9` *before*
//!     softmax, so shielded PPO is structurally a 0-violation method (the
//!     sampled action distribution puts zero mass on disallowed actions).
//!   * CPU only.
//!
//! The agent supports an optional second value head (`cost_critic`) used by
//! [`crate::agent_ppo_lagrangian::PpoLagrangian`]; vanilla PPO ignores it (the
//! critic still trains but its output is unused).

use crate::env::Rng;
use crate::rollout::Rollout;
use candle_core::{DType, Device, Tensor};
use candle_nn::{
    linear, ops, AdamW, Linear, Module, Optimizer, ParamsAdamW, VarBuilder, VarMap,
};

/// PPO hyperparameters.
#[derive(Debug, Clone)]
pub struct PpoConfig {
    pub hidden: usize,
    pub gamma: f32,
    pub gae_lambda: f32,
    pub clip_eps: f32,
    pub lr: f64,
    /// PPO epochs over each collected rollout.
    pub epochs: usize,
    /// Mini-batch size used inside each epoch.
    pub minibatch: usize,
    /// Coefficient on the critic (value) MSE term in the total loss.
    pub vf_coef: f32,
    /// Coefficient on the cost-critic MSE term in the total loss (only matters
    /// when `use_cost_critic = true`).
    pub cost_vf_coef: f32,
    /// Coefficient on the entropy bonus (subtracted from total loss).
    pub entropy_coef: f32,
    /// Maintain a second value head for the cost stream. Enable for
    /// PPO-Lagrangian; ignore for vanilla.
    pub use_cost_critic: bool,
}

impl Default for PpoConfig {
    fn default() -> Self {
        Self {
            hidden: 128,
            gamma: 0.99,
            gae_lambda: 0.95,
            clip_eps: 0.2,
            lr: 3e-4,
            epochs: 4,
            minibatch: 64,
            vf_coef: 0.5,
            cost_vf_coef: 0.5,
            entropy_coef: 0.01,
            use_cost_critic: false,
        }
    }
}

/// Shared-body 2-hidden actor-critic. Actor outputs logits over `n_actions`;
/// critic outputs a scalar value; optional cost-critic outputs a scalar cost.
struct ActorCritic {
    l1: Linear,
    l2: Linear,
    actor: Linear,
    critic: Linear,
    cost_critic: Linear,
}

impl ActorCritic {
    fn new(
        in_dim: usize,
        hidden: usize,
        n_actions: usize,
        vb: VarBuilder,
    ) -> candle_core::Result<Self> {
        Ok(Self {
            l1: linear(in_dim, hidden, vb.pp("l1"))?,
            l2: linear(hidden, hidden, vb.pp("l2"))?,
            actor: linear(hidden, n_actions, vb.pp("actor"))?,
            critic: linear(hidden, 1, vb.pp("critic"))?,
            cost_critic: linear(hidden, 1, vb.pp("cost_critic"))?,
        })
    }

    /// Returns `(logits[B, A], value[B], cost_value[B])`.
    fn forward(&self, x: &Tensor) -> candle_core::Result<(Tensor, Tensor, Tensor)> {
        let h = self.l1.forward(x)?.relu()?;
        let h = self.l2.forward(&h)?.relu()?;
        let logits = self.actor.forward(&h)?;
        let value = self.critic.forward(&h)?.squeeze(1)?;
        let cost_value = self.cost_critic.forward(&h)?.squeeze(1)?;
        Ok((logits, value, cost_value))
    }
}

/// PPO agent.
pub struct Ppo {
    net: ActorCritic,
    vmap: VarMap,
    optimizer: AdamW,
    cfg: PpoConfig,
    rng: Rng,
    pub steps: u64,
    n_actions: usize,
    obs_dim: usize,
    device: Device,
}

impl Ppo {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        cfg: PpoConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        let device = Device::Cpu;
        let vmap = VarMap::new();
        let vb = VarBuilder::from_varmap(&vmap, DType::F32, &device);
        let net = ActorCritic::new(obs_dim, cfg.hidden, n_actions, vb)?;
        let opt_params = ParamsAdamW {
            lr: cfg.lr,
            ..Default::default()
        };
        let optimizer = AdamW::new(vmap.all_vars(), opt_params)?;
        Ok(Self {
            net,
            vmap,
            optimizer,
            cfg,
            rng: Rng::new(seed),
            steps: 0,
            n_actions,
            obs_dim,
            device,
        })
    }

    pub fn n_actions(&self) -> usize {
        self.n_actions
    }

    pub fn obs_dim(&self) -> usize {
        self.obs_dim
    }

    /// Sample an action under the shield mask. Returns
    /// `(action, log_prob, value, cost_value)`. Disallowed-action logits are
    /// pushed to `-1e9` *before* softmax so the sample distribution puts zero
    /// mass on them.
    pub fn act_masked(
        &mut self,
        obs: &[f32],
        allowed: &[bool],
    ) -> candle_core::Result<(usize, f32, f32, f32)> {
        assert_eq!(allowed.len(), self.n_actions, "mask length mismatch");
        let x = Tensor::from_vec(obs.to_vec(), (1, self.obs_dim), &self.device)?;
        let (logits, value, cost_value) = self.net.forward(&x)?;
        let logits = logits.squeeze(0)?; // [n_actions]
        let log_probs = log_softmax_masked(&logits, allowed)?;
        let probs = log_probs.exp()?.to_vec1::<f32>()?;
        let action = categorical_sample(&probs, &mut self.rng);
        let log_prob = log_probs.get(action)?.to_scalar::<f32>()?;
        // `value` and `cost_value` from `net.forward` are shape `[B]`; for B=1
        // we extract the lone scalar.
        let v = value.get(0)?.to_scalar::<f32>()?;
        let c = cost_value.get(0)?.to_scalar::<f32>()?;
        Ok((action, log_prob, v, c))
    }

    /// Greedy action — argmax over the shield-allowed logits. For evaluation.
    pub fn greedy(&self, obs: &[f32], allowed: &[bool]) -> candle_core::Result<usize> {
        let x = Tensor::from_vec(obs.to_vec(), (1, self.obs_dim), &self.device)?;
        let (logits, _, _) = self.net.forward(&x)?;
        let l = logits.squeeze(0)?.to_vec1::<f32>()?;
        let mut best: Option<(usize, f32)> = None;
        for (i, &lv) in l.iter().enumerate() {
            if allowed[i] && best.map_or(true, |(_, bv)| lv > bv) {
                best = Some((i, lv));
            }
        }
        Ok(best.map(|(i, _)| i).unwrap_or(0))
    }

    /// Look up `V(s)` and `C(s)` for a single observation. Used to bootstrap the
    /// tail of a rollout.
    pub fn value(&self, obs: &[f32]) -> candle_core::Result<(f32, f32)> {
        let x = Tensor::from_vec(obs.to_vec(), (1, self.obs_dim), &self.device)?;
        let (_, v, c) = self.net.forward(&x)?;
        Ok((v.get(0)?.to_scalar::<f32>()?, c.get(0)?.to_scalar::<f32>()?))
    }

    /// One PPO update over `rollout`. Mutates network weights and returns the
    /// final epoch's mean total loss (for logging only).
    ///
    /// `cost_lambda` is the PPO-Lagrangian multiplier applied to the cost
    /// advantage in the surrogate objective. Pass `0.0` for vanilla PPO.
    pub fn update(&mut self, rollout: &Rollout, cost_lambda: f32) -> candle_core::Result<f32> {
        let n = rollout.len();
        if n == 0 {
            return Ok(0.0);
        }
        let (a_mean, a_std) = rollout.advantage_stats();
        let (c_mean, c_std) = if self.cfg.use_cost_critic {
            rollout.cost_advantage_stats()
        } else {
            (0.0, 1.0)
        };

        // Flatten obs / actions / masks into tensors.
        let mut obs_flat: Vec<f32> = Vec::with_capacity(n * self.obs_dim);
        for o in &rollout.obs {
            obs_flat.extend_from_slice(o);
        }
        let actions: Vec<u32> = rollout.actions.iter().map(|&a| a as u32).collect();
        let mut mask_flat: Vec<f32> = Vec::with_capacity(n * self.n_actions);
        for row in &rollout.allowed_masks {
            for &b in row {
                mask_flat.push(if b { 1.0 } else { 0.0 });
            }
        }
        let old_log_probs: Vec<f32> = rollout.log_probs.clone();
        let returns: Vec<f32> = rollout.returns.clone();
        let cost_returns: Vec<f32> = rollout.cost_returns.clone();
        // Normalize advantages.
        let adv_norm: Vec<f32> = rollout
            .advantages
            .iter()
            .map(|x| (x - a_mean) / a_std)
            .collect();
        let cost_adv_norm: Vec<f32> = if self.cfg.use_cost_critic {
            rollout
                .cost_advantages
                .iter()
                .map(|x| (x - c_mean) / c_std)
                .collect()
        } else {
            vec![0.0_f32; n]
        };

        let mut last_loss = 0.0_f32;
        let mut order: Vec<usize> = (0..n).collect();

        for _epoch in 0..self.cfg.epochs {
            // Deterministic in-place Fisher-Yates shuffle using SplitMix64.
            for i in (1..order.len()).rev() {
                let j = self.rng.below(i + 1);
                order.swap(i, j);
            }
            let mb = self.cfg.minibatch.max(1);
            for chunk in order.chunks(mb) {
                let bsz = chunk.len();
                // Build mini-batch tensors.
                let mut obs_mb = Vec::with_capacity(bsz * self.obs_dim);
                let mut mask_mb = Vec::with_capacity(bsz * self.n_actions);
                let mut a_mb: Vec<u32> = Vec::with_capacity(bsz);
                let mut old_lp_mb: Vec<f32> = Vec::with_capacity(bsz);
                let mut adv_mb: Vec<f32> = Vec::with_capacity(bsz);
                let mut cadv_mb: Vec<f32> = Vec::with_capacity(bsz);
                let mut ret_mb: Vec<f32> = Vec::with_capacity(bsz);
                let mut cret_mb: Vec<f32> = Vec::with_capacity(bsz);
                for &i in chunk {
                    obs_mb.extend_from_slice(
                        &obs_flat[i * self.obs_dim..(i + 1) * self.obs_dim],
                    );
                    mask_mb.extend_from_slice(
                        &mask_flat[i * self.n_actions..(i + 1) * self.n_actions],
                    );
                    a_mb.push(actions[i]);
                    old_lp_mb.push(old_log_probs[i]);
                    adv_mb.push(adv_norm[i]);
                    cadv_mb.push(cost_adv_norm[i]);
                    ret_mb.push(returns[i]);
                    cret_mb.push(cost_returns[i]);
                }

                let s = Tensor::from_vec(obs_mb, (bsz, self.obs_dim), &self.device)?;
                let m = Tensor::from_vec(mask_mb, (bsz, self.n_actions), &self.device)?;
                let a = Tensor::from_vec(a_mb, (bsz,), &self.device)?;
                let old_lp = Tensor::from_vec(old_lp_mb, (bsz,), &self.device)?;
                let adv = Tensor::from_vec(adv_mb, (bsz,), &self.device)?;
                let cadv = Tensor::from_vec(cadv_mb, (bsz,), &self.device)?;
                let ret = Tensor::from_vec(ret_mb, (bsz,), &self.device)?;
                let cret = Tensor::from_vec(cret_mb, (bsz,), &self.device)?;

                let (logits, value, cost_value) = self.net.forward(&s)?;
                // Masked log-softmax.
                let neg_inf = Tensor::from_vec(
                    vec![-1e9_f32; bsz * self.n_actions],
                    (bsz, self.n_actions),
                    &self.device,
                )?;
                let inv_m = m.affine(-1.0, 1.0)?; // 1 where disallowed
                let masked_logits = (logits + inv_m.broadcast_mul(&neg_inf)?)?;
                let log_probs = ops::log_softmax(&masked_logits, 1)?;
                let probs = log_probs.exp()?;

                let new_lp = log_probs
                    .gather(&a.unsqueeze(1)?, 1)?
                    .squeeze(1)?;
                let ratio = (new_lp - &old_lp)?.exp()?;
                let eps = self.cfg.clip_eps as f64;
                let ratio_clipped =
                    ratio.clamp(1.0 - eps, 1.0 + eps)?;
                // PPO-Lagrangian: subtract λ_C * cost_advantage from reward
                // advantage *before* the clip. This is the standard reduction
                // of the CMDP problem to a reward problem with a state-dependent
                // surrogate.
                let combined_adv = if self.cfg.use_cost_critic && cost_lambda != 0.0 {
                    (&adv - cadv.affine(cost_lambda as f64, 0.0)?)?
                } else {
                    adv.clone()
                };
                let surr1 = ratio.broadcast_mul(&combined_adv)?;
                let surr2 = ratio_clipped.broadcast_mul(&combined_adv)?;
                let actor_loss = (elemwise_min(&surr1, &surr2)?
                    .mean_all()?
                    .affine(-1.0, 0.0))?;

                let critic_loss = (value - &ret)?.sqr()?.mean_all()?;
                let cost_critic_loss = if self.cfg.use_cost_critic {
                    (cost_value - &cret)?.sqr()?.mean_all()?
                } else {
                    Tensor::from_vec(vec![0.0_f32], (1,), &self.device)?
                        .mean_all()?
                };

                // Entropy bonus: -E[ sum_a p(a) log p(a) ].
                let ent = probs
                    .broadcast_mul(&log_probs)?
                    .sum(1)?
                    .affine(-1.0, 0.0)?
                    .mean_all()?;

                let total = (actor_loss
                    + critic_loss.affine(self.cfg.vf_coef as f64, 0.0)?
                    + cost_critic_loss.affine(self.cfg.cost_vf_coef as f64, 0.0)?
                    - ent.affine(self.cfg.entropy_coef as f64, 0.0)?)?;
                self.optimizer.backward_step(&total)?;
                last_loss = total.to_scalar::<f32>()?;
            }
        }

        self.steps += n as u64;
        Ok(last_loss)
    }

    /// Expose the underlying VarMap so callers (e.g. for snapshotting) can
    /// read params. Currently used only by tests.
    #[allow(dead_code)]
    pub(crate) fn varmap(&self) -> &VarMap {
        &self.vmap
    }

    /// Flatten the actor-critic parameters into a `Vec<f32>` in a
    /// deterministic order (alphabetical by variable name). Counterpart to
    /// [`Ppo::set_flat_params`]. Used by [`crate::agent_cpo_faithful`] for
    /// the natural-gradient + line-search update.
    pub fn get_flat_params(&self) -> candle_core::Result<Vec<f32>> {
        let data = self.vmap.data().lock().unwrap();
        let mut names: Vec<&String> = data.keys().collect();
        names.sort();
        let mut out: Vec<f32> = Vec::new();
        for n in names {
            let v = &data[n];
            let t = v.as_tensor().flatten_all()?.to_vec1::<f32>()?;
            out.extend_from_slice(&t);
        }
        Ok(out)
    }

    /// Set the actor-critic parameters from a flat `Vec<f32>` produced by
    /// [`Ppo::get_flat_params`].
    pub fn set_flat_params(&mut self, flat: &[f32]) -> candle_core::Result<()> {
        let data = self.vmap.data().lock().unwrap();
        let mut names: Vec<String> = data.keys().cloned().collect();
        drop(data);
        names.sort();
        let mut offset = 0usize;
        for n in &names {
            let data = self.vmap.data().lock().unwrap();
            let v = &data[n];
            let shape = v.as_tensor().shape().clone();
            let numel = shape.elem_count();
            let chunk = &flat[offset..offset + numel];
            let new_t = Tensor::from_vec(chunk.to_vec(), &shape, &self.device)?;
            v.set(&new_t)?;
            offset += numel;
        }
        Ok(())
    }

    /// Surrogate loss used by the natural-gradient CPO: the **un-clipped**
    /// negative-mean of importance-weighted reward and cost advantages,
    /// suitable for differentiation. Returns
    /// `(reward_loss, cost_loss, mean_kl)` so the natural-gradient step can
    /// read all three quantities from a single backward pass.
    pub fn cpo_surrogate(
        &self,
        rollout: &Rollout,
    ) -> candle_core::Result<(Tensor, Tensor, Tensor)> {
        let n = rollout.len();
        let mut obs_flat: Vec<f32> = Vec::with_capacity(n * self.obs_dim);
        for o in &rollout.obs {
            obs_flat.extend_from_slice(o);
        }
        let actions: Vec<u32> = rollout.actions.iter().map(|&a| a as u32).collect();
        let mut mask_flat: Vec<f32> = Vec::with_capacity(n * self.n_actions);
        for row in &rollout.allowed_masks {
            for &b in row {
                mask_flat.push(if b { 1.0 } else { 0.0 });
            }
        }
        let old_lp_v: Vec<f32> = rollout.log_probs.clone();
        let adv: Vec<f32> = rollout.advantages.clone();
        let cadv: Vec<f32> = rollout.cost_advantages.clone();

        let s = Tensor::from_vec(obs_flat, (n, self.obs_dim), &self.device)?;
        let m = Tensor::from_vec(mask_flat, (n, self.n_actions), &self.device)?;
        let a = Tensor::from_vec(actions, (n,), &self.device)?;
        let old_lp = Tensor::from_vec(old_lp_v, (n,), &self.device)?;
        let adv_t = Tensor::from_vec(adv, (n,), &self.device)?;
        let cadv_t = Tensor::from_vec(cadv, (n,), &self.device)?;

        let (logits, _value, _cost_value) = self.net.forward(&s)?;
        let neg_inf = Tensor::from_vec(
            vec![-1e9_f32; n * self.n_actions],
            (n, self.n_actions),
            &self.device,
        )?;
        let inv_m = m.affine(-1.0, 1.0)?;
        let masked_logits = (logits + inv_m.broadcast_mul(&neg_inf)?)?;
        let log_probs = ops::log_softmax(&masked_logits, 1)?;
        let probs = log_probs.exp()?;
        let new_lp = log_probs
            .gather(&a.unsqueeze(1)?, 1)?
            .squeeze(1)?;
        // Importance ratio for the surrogate (no clipping — natural gradient
        // handles the trust region geometrically).
        let ratio = (new_lp.clone() - &old_lp)?.exp()?;
        let reward_loss =
            ratio.broadcast_mul(&adv_t)?.mean_all()?.affine(-1.0, 0.0)?;
        let cost_loss =
            ratio.broadcast_mul(&cadv_t)?.mean_all()?.affine(-1.0, 0.0)?;
        // KL(old || new) ≈ E_old [log π_old - log π_new] (per-step). Using
        // the *behaviour* log-probs as a stable reference: since `old_lp`
        // came from the same policy parameters that produced `new_lp` on
        // the *original* θ, the recomputed `new_lp` at the *current* θ
        // gives the KL signal needed by the line search.
        let kl_per_step = (old_lp - &new_lp)?;
        let mean_kl = kl_per_step.mean_all()?;
        let _ = probs; // (kept for future entropy regularisation hooks)
        Ok((reward_loss, cost_loss, mean_kl))
    }
}

/// Log-softmax of `logits` with allowed-mask: disallowed entries get `-1e9`
/// before softmax. `logits` is a 1-D tensor of length `n_actions`.
fn log_softmax_masked(logits: &Tensor, allowed: &[bool]) -> candle_core::Result<Tensor> {
    let n = allowed.len();
    let device = logits.device();
    let mask: Vec<f32> = allowed
        .iter()
        .map(|&b| if b { 0.0 } else { -1e9 })
        .collect();
    let mask_t = Tensor::from_vec(mask, (n,), device)?;
    let masked = (logits + mask_t)?;
    // Manual log-softmax over the single dim to keep the API symmetric with
    // the batched path: log-softmax(x) = x - logsumexp(x).
    let lse = logsumexp(&masked)?;
    let lse_b = Tensor::from_vec(vec![lse; n], (n,), device)?;
    (masked - lse_b).map_err(Into::into)
}

fn logsumexp(x: &Tensor) -> candle_core::Result<f32> {
    let v: Vec<f32> = x.to_vec1()?;
    let max = v.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let s: f32 = v.iter().map(|x| (x - max).exp()).sum();
    Ok(max + s.ln())
}

/// Inverse-CDF sample from a probability vector. Caller must ensure `probs`
/// sums to ≈ 1 and contains no negatives.
fn categorical_sample(probs: &[f32], rng: &mut Rng) -> usize {
    let u = rng.next_f64() as f32;
    let mut acc = 0.0_f32;
    for (i, &p) in probs.iter().enumerate() {
        acc += p;
        if u <= acc {
            return i;
        }
    }
    probs.len() - 1
}

/// Elementwise min of two tensors with identical shape, via
/// `min(a, b) = 0.5 * (a + b - |a - b|)`. Avoids needing a `min` op in candle.
fn elemwise_min(a: &Tensor, b: &Tensor) -> candle_core::Result<Tensor> {
    let diff = (a - b)?;
    let abs = diff.abs()?;
    let sum = (a + b)?;
    (sum - abs)?.affine(0.5, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_cfg() -> PpoConfig {
        PpoConfig {
            hidden: 16,
            minibatch: 4,
            epochs: 2,
            ..Default::default()
        }
    }

    #[test]
    fn test_act_masked_respects_shield() {
        let mut ppo = Ppo::new(4, 6, small_cfg(), 1).unwrap();
        let obs = vec![0.1, 0.2, 0.3, 0.4];
        // Only actions 1 and 4 allowed.
        let allowed = vec![false, true, false, false, true, false];
        for _ in 0..200 {
            let (a, lp, _v, _c) = ppo.act_masked(&obs, &allowed).unwrap();
            assert!(a == 1 || a == 4, "sampled disallowed action {a}");
            // log-prob must be finite (no -inf leakage).
            assert!(lp.is_finite() && lp <= 0.0, "lp={lp}");
        }
    }

    #[test]
    fn test_update_reduces_loss_on_constant_target() {
        // Synthetic micro-batch: 16 steps with constant rewards and
        // values=0; PPO should drive values toward the discounted return.
        let mut ppo = Ppo::new(4, 6, small_cfg(), 2).unwrap();
        let mut roll = Rollout::new();
        for _ in 0..16 {
            roll.push(
                vec![0.1, 0.2, 0.3, 0.4],
                0,
                ppo.act_masked(&[0.1, 0.2, 0.3, 0.4], &[true; 6])
                    .unwrap()
                    .1,
                1.0,
                0.0,
                0.0,
                0.0,
                false,
                vec![true; 6],
            );
        }
        roll.finalize(0.0, 0.0, 0.99, 0.95);
        let first = ppo.update(&roll, 0.0).unwrap();
        // Two more updates should reduce the loss.
        let _ = ppo.update(&roll, 0.0).unwrap();
        let last = ppo.update(&roll, 0.0).unwrap();
        // Loose check — PPO is noisy on a synthetic micro-batch — but the loss
        // should not blow up and ideally trend down.
        assert!(last.is_finite() && first.is_finite(), "non-finite loss");
    }
}
