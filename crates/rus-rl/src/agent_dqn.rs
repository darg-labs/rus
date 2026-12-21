//! Small-MLP DQN (CPU, candle 0.11) for the warehouse env (Paper 2).
//!
//! The agent is shield-aware in the same sense as the tabular learner: both
//! action selection (epsilon-greedy) and the bootstrap target are restricted to
//! allowed actions. The same `Dqn` runs unshielded (allowed = all actions),
//! reward-penalty-only (allowed = all; the environment hands a large negative
//! reward to the agent for the violated step), or shielded (allowed = the
//! shield's safe-actions set).
//!
//! Determinism: replay sampling and exploration use our SplitMix64 RNG, and
//! the initial weights are drawn from the same seed by
//! [`crate::seeded_init::seed_varmap`] (candle's own CPU init RNG cannot be
//! seeded), so a run is bit-reproducible for a fixed seed
//! (`tests/determinism.rs`).

use crate::env::Rng;
use candle_core::{DType, Device, Tensor};
use candle_nn::{linear, AdamW, Linear, Module, Optimizer, ParamsAdamW, VarBuilder, VarMap};
use std::collections::VecDeque;

/// DQN hyperparameters.
#[derive(Debug, Clone)]
pub struct DqnConfig {
    pub hidden: usize,
    pub gamma: f32,
    pub lr: f64,
    pub epsilon_start: f32,
    pub epsilon_end: f32,
    pub epsilon_decay_steps: u64,
    pub buffer_size: usize,
    pub batch_size: usize,
    /// How often (in env steps) to hard-sync the target network.
    pub target_update_freq: u64,
    /// Start learning only when the buffer has at least this many transitions.
    pub min_buffer: usize,
}

impl Default for DqnConfig {
    fn default() -> Self {
        Self {
            hidden: 128,
            gamma: 0.99,
            lr: 5e-4,
            epsilon_start: 1.0,
            epsilon_end: 0.05,
            epsilon_decay_steps: 5_000,
            buffer_size: 20_000,
            batch_size: 64,
            target_update_freq: 250,
            min_buffer: 500,
        }
    }
}

/// One transition stored in the replay buffer.
#[derive(Debug, Clone)]
pub struct Transition {
    pub s: Vec<f32>,
    pub a: usize,
    pub r: f32,
    pub s_next: Vec<f32>,
    pub done: bool,
    /// Shield-allowed actions from `s_next` (used by the bootstrap max).
    pub allowed_next: Vec<usize>,
}

/// Deterministic ring-buffer replay; sampling uses the provided `Rng`.
struct ReplayBuffer {
    buf: VecDeque<Transition>,
    cap: usize,
}

impl ReplayBuffer {
    fn new(cap: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(cap),
            cap,
        }
    }
    fn push(&mut self, t: Transition) {
        if self.buf.len() == self.cap {
            self.buf.pop_front();
        }
        self.buf.push_back(t);
    }
    fn len(&self) -> usize {
        self.buf.len()
    }
    fn sample(&self, n: usize, rng: &mut Rng) -> Vec<Transition> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let i = rng.below(self.buf.len());
            out.push(self.buf[i].clone());
        }
        out
    }
}

/// 2-hidden-layer Q-network.
struct QNet {
    l1: Linear,
    l2: Linear,
    l3: Linear,
}

impl QNet {
    fn new(
        in_dim: usize,
        hidden: usize,
        out_dim: usize,
        vb: VarBuilder,
    ) -> candle_core::Result<Self> {
        Ok(Self {
            l1: linear(in_dim, hidden, vb.pp("l1"))?,
            l2: linear(hidden, hidden, vb.pp("l2"))?,
            l3: linear(hidden, out_dim, vb.pp("l3"))?,
        })
    }

    fn forward(&self, x: &Tensor) -> candle_core::Result<Tensor> {
        let h = self.l1.forward(x)?.relu()?;
        let h = self.l2.forward(&h)?.relu()?;
        self.l3.forward(&h)
    }
}

/// A small-MLP DQN agent with shield-aware action selection and bootstrap.
pub struct Dqn {
    qnet: QNet,
    target: QNet,
    qmap: VarMap,
    tmap: VarMap,
    optimizer: AdamW,
    replay: ReplayBuffer,
    cfg: DqnConfig,
    rng: Rng,
    pub steps: u64,
    n_actions: usize,
    obs_dim: usize,
    device: Device,
}

impl Dqn {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        cfg: DqnConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        let device = Device::Cpu;
        let qmap = VarMap::new();
        let qvb = VarBuilder::from_varmap(&qmap, DType::F32, &device);
        let qnet = QNet::new(obs_dim, cfg.hidden, n_actions, qvb)?;

        let tmap = VarMap::new();
        let tvb = VarBuilder::from_varmap(&tmap, DType::F32, &device);
        let target = QNet::new(obs_dim, cfg.hidden, n_actions, tvb)?;
        // candle's CPU init RNG cannot be seeded: re-draw the weights from
        // `seed` (the target is then synced from the online net below).
        crate::seeded_init::seed_varmap(&qmap, seed ^ 0x5EED_0A11_C0DE_0002)?;

        let opt_params = ParamsAdamW {
            lr: cfg.lr,
            ..Default::default()
        };
        let optimizer = AdamW::new(qmap.all_vars(), opt_params)?;

        let mut agent = Self {
            qnet,
            target,
            qmap,
            tmap,
            optimizer,
            replay: ReplayBuffer::new(cfg.buffer_size),
            cfg,
            rng: Rng::new(seed),
            steps: 0,
            n_actions,
            obs_dim,
            device,
        };
        agent.sync_target()?;
        Ok(agent)
    }

    /// Linear epsilon schedule from `epsilon_start` to `epsilon_end` over
    /// `epsilon_decay_steps` env steps.
    pub fn epsilon(&self) -> f32 {
        let s = self.cfg.epsilon_start;
        let e = self.cfg.epsilon_end;
        let n = self.cfg.epsilon_decay_steps.max(1) as f32;
        let t = (self.steps as f32 / n).min(1.0);
        s + (e - s) * t
    }

    /// Epsilon-greedy action selection restricted to `allowed`.
    pub fn act(&mut self, state: &[f32], allowed: &[usize]) -> candle_core::Result<usize> {
        let eps = self.epsilon();
        if !allowed.is_empty() && self.rng.next_f64() < eps as f64 {
            return Ok(allowed[self.rng.below(allowed.len())]);
        }
        let qs = self.q_values_single(state)?;
        if allowed.is_empty() {
            return Ok(argmax(&qs));
        }
        Ok(*allowed
            .iter()
            .max_by(|&&a, &&b| qs[a].partial_cmp(&qs[b]).unwrap())
            .unwrap())
    }

    /// Greedy (no exploration) action — for evaluation.
    pub fn greedy(&self, state: &[f32], allowed: &[usize]) -> candle_core::Result<usize> {
        let qs = self.q_values_single(state)?;
        if allowed.is_empty() {
            return Ok(argmax(&qs));
        }
        Ok(*allowed
            .iter()
            .max_by(|&&a, &&b| qs[a].partial_cmp(&qs[b]).unwrap())
            .unwrap())
    }

    fn q_values_single(&self, state: &[f32]) -> candle_core::Result<Vec<f32>> {
        let x = Tensor::from_vec(state.to_vec(), (1, self.obs_dim), &self.device)?;
        let q = self.qnet.forward(&x)?.squeeze(0)?;
        q.to_vec1::<f32>()
    }

    /// Store a transition and increment the step counter; learning + target
    /// sync are driven from [`Dqn::learn_step`].
    pub fn observe(&mut self, t: Transition) {
        self.replay.push(t);
        self.steps += 1;
    }

    /// One gradient step on a sampled batch (no-op if the buffer is too small).
    /// Returns the MSE loss for logging (or 0 if no step taken).
    pub fn learn_step(&mut self) -> candle_core::Result<f32> {
        if self.replay.len() < self.cfg.min_buffer {
            return Ok(0.0);
        }
        let batch = self.replay.sample(self.cfg.batch_size, &mut self.rng);

        // Build batch tensors.
        let bsz = batch.len();
        let mut s_data = Vec::with_capacity(bsz * self.obs_dim);
        let mut s_next_data = Vec::with_capacity(bsz * self.obs_dim);
        let mut a_data: Vec<u32> = Vec::with_capacity(bsz);
        let mut r_data: Vec<f32> = Vec::with_capacity(bsz);
        let mut not_done: Vec<f32> = Vec::with_capacity(bsz);
        let mut allowed_masks: Vec<f32> = Vec::with_capacity(bsz * self.n_actions);
        for t in &batch {
            s_data.extend_from_slice(&t.s);
            s_next_data.extend_from_slice(&t.s_next);
            a_data.push(t.a as u32);
            r_data.push(t.r);
            not_done.push(if t.done { 0.0 } else { 1.0 });
            // Build a {0, 1} mask for allowed next actions (1 = allowed).
            let mut row = vec![0.0_f32; self.n_actions];
            for &a in &t.allowed_next {
                if a < self.n_actions {
                    row[a] = 1.0;
                }
            }
            allowed_masks.extend_from_slice(&row);
        }
        let s = Tensor::from_vec(s_data, (bsz, self.obs_dim), &self.device)?;
        let s_next = Tensor::from_vec(s_next_data, (bsz, self.obs_dim), &self.device)?;
        let a = Tensor::from_vec(a_data, (bsz,), &self.device)?;
        let r = Tensor::from_vec(r_data, (bsz,), &self.device)?;
        let nd = Tensor::from_vec(not_done, (bsz,), &self.device)?;
        let mask = Tensor::from_vec(allowed_masks, (bsz, self.n_actions), &self.device)?;

        // Current Q(s, a)
        let q_all = self.qnet.forward(&s)?; // [bsz, n_actions]
        let q_taken = q_all.gather(&a.unsqueeze(1)?, 1)?.squeeze(1)?; // [bsz]

        // Target: r + γ * max_{a' ∈ allowed_next} Q_target(s_next, a').
        // For done states the bootstrap term is zero.
        let q_next_all = self.target.forward(&s_next)?.detach();
        // Mask disallowed actions with a very negative number so they never
        // win the max — preserves the shield-aware semantics in the target.
        let neg_inf = Tensor::from_vec(
            vec![-1e9_f32; bsz * self.n_actions],
            (bsz, self.n_actions),
            &self.device,
        )?;
        let inv_mask = (mask.affine(-1.0, 1.0))?; // 1 where mask==0, else 0
        let q_next_masked =
            ((mask.broadcast_mul(&q_next_all))? + inv_mask.broadcast_mul(&neg_inf)?)?;
        let q_next_max = q_next_masked.max(1)?; // [bsz]
        let bootstrap = (q_next_max * self.cfg.gamma as f64)?;
        let bootstrap = nd.broadcast_mul(&bootstrap)?;
        let target = (r + bootstrap)?; // [bsz]

        // MSE.
        let diff = (&q_taken - &target)?;
        let loss = diff.sqr()?.mean_all()?;
        self.optimizer.backward_step(&loss)?;
        let loss_val = loss.to_scalar::<f32>()?;
        // Periodic hard target sync.
        if self.steps.is_multiple_of(self.cfg.target_update_freq) {
            self.sync_target()?;
        }
        Ok(loss_val)
    }

    /// Hard-sync the target network from the online net.
    pub fn sync_target(&mut self) -> candle_core::Result<()> {
        let q_vars = self.qmap.data().lock().unwrap();
        let t_vars = self.tmap.data().lock().unwrap();
        for (name, qv) in q_vars.iter() {
            if let Some(tv) = t_vars.get(name) {
                tv.set(&qv.as_tensor().clone())?;
            }
        }
        Ok(())
    }
}

fn argmax(v: &[f32]) -> usize {
    let mut best = 0;
    let mut best_v = v[0];
    for (i, &x) in v.iter().enumerate().skip(1) {
        if x > best_v {
            best = i;
            best_v = x;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs_action_setup() -> (Dqn, Vec<f32>) {
        let cfg = DqnConfig {
            hidden: 32,
            batch_size: 16,
            min_buffer: 16,
            buffer_size: 256,
            epsilon_start: 0.0, // greedy for the test
            epsilon_end: 0.0,
            epsilon_decay_steps: 1,
            ..DqnConfig::default()
        };
        let dqn = Dqn::new(8, 4, cfg, 7).unwrap();
        let obs = vec![0.1, 0.2, -0.3, 0.0, 1.0, -1.0, 0.5, 0.5];
        (dqn, obs)
    }

    #[test]
    fn test_act_within_allowed_set() {
        let (mut dqn, obs) = obs_action_setup();
        let a = dqn.act(&obs, &[1, 3]).unwrap();
        assert!(a == 1 || a == 3, "action must come from allowed");
    }

    #[test]
    fn test_learn_reduces_loss_on_constant_target() {
        // Feed the same (s, a, r, s, done=true) transition repeatedly; the
        // target reduces to r, so the Q(s,a) should drift toward r and the
        // loss should decrease.
        let (mut dqn, obs) = obs_action_setup();
        let r: f32 = 1.0;
        for _ in 0..32 {
            dqn.observe(Transition {
                s: obs.clone(),
                a: 0,
                r,
                s_next: obs.clone(),
                done: true,
                allowed_next: vec![0, 1, 2, 3],
            });
        }
        let mut first_loss = None;
        let mut last_loss = 0.0_f32;
        for _ in 0..200 {
            let loss = dqn.learn_step().unwrap();
            if first_loss.is_none() && loss > 0.0 {
                first_loss = Some(loss);
            }
            last_loss = loss;
        }
        let f = first_loss.expect("expected at least one learning step");
        assert!(
            last_loss < f,
            "loss should decrease (first={f}, last={last_loss})"
        );
    }
}
