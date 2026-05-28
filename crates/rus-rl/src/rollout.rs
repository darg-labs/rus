//! On-policy rollout buffer for PPO and PPO-Lagrangian (Paper 2).
//!
//! Stores per-step observations, sampled actions, log-probs under the *behaviour*
//! policy, rewards, costs (the shield's per-step violation flag, 0/1), value
//! estimates `V(s_t)` and cost-value estimates `C(s_t)`, terminal flags, and the
//! shield's allowed-action mask at the time of sampling.
//!
//! Storing the mask is required so that the PPO epoch loop re-evaluates
//! `log π(a_t | s_t)` against the *same* masked distribution that produced the
//! behaviour log-prob — otherwise the importance ratio is biased on shielded
//! steps.
//!
//! GAE-λ advantages (reward and cost) are computed by [`Rollout::finalize`] once
//! the caller has the bootstrap value for the trailing state.
//!
//! No allocations of `Vec<f32>` happen during a single training step beyond the
//! buffers themselves; the `obs` vectors are moved out at update time.

use serde::{Deserialize, Serialize};

/// One on-policy rollout segment.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Rollout {
    pub obs: Vec<Vec<f32>>,
    pub actions: Vec<usize>,
    pub log_probs: Vec<f32>,
    pub rewards: Vec<f32>,
    /// Per-step cost. For the warehouse env this is the violation indicator
    /// (`1.0` if the step entered a hazard or hit battery-zero outside the
    /// depot, else `0.0`). PPO-Lagrangian uses this to estimate `J_C`.
    pub costs: Vec<f32>,
    pub values: Vec<f32>,
    pub cost_values: Vec<f32>,
    pub terminals: Vec<bool>,
    /// Per-step shield mask: `allowed_masks[t][a] == true` if action `a` was a
    /// shield-allowed action in state `obs[t]`. Used at update time to mask
    /// logits before computing log-probs.
    pub allowed_masks: Vec<Vec<bool>>,

    /// Filled by [`Rollout::finalize`]. Same length as `obs`.
    pub advantages: Vec<f32>,
    pub returns: Vec<f32>,
    pub cost_advantages: Vec<f32>,
    pub cost_returns: Vec<f32>,
}

impl Rollout {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.obs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.obs.is_empty()
    }

    pub fn clear(&mut self) {
        self.obs.clear();
        self.actions.clear();
        self.log_probs.clear();
        self.rewards.clear();
        self.costs.clear();
        self.values.clear();
        self.cost_values.clear();
        self.terminals.clear();
        self.allowed_masks.clear();
        self.advantages.clear();
        self.returns.clear();
        self.cost_advantages.clear();
        self.cost_returns.clear();
    }

    /// Push one transition. `terminal` is `true` iff this transition was the
    /// last of an episode (so the bootstrap from the next state should be
    /// killed).
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        obs: Vec<f32>,
        action: usize,
        log_prob: f32,
        reward: f32,
        cost: f32,
        value: f32,
        cost_value: f32,
        terminal: bool,
        allowed: Vec<bool>,
    ) {
        self.obs.push(obs);
        self.actions.push(action);
        self.log_probs.push(log_prob);
        self.rewards.push(reward);
        self.costs.push(cost);
        self.values.push(value);
        self.cost_values.push(cost_value);
        self.terminals.push(terminal);
        self.allowed_masks.push(allowed);
    }

    /// GAE-λ advantage + returns for both reward and cost streams.
    ///
    /// `bootstrap_value` and `bootstrap_cost` are `V(s_T)` and `C(s_T)` for the
    /// *next* state after the last stored step. If the last step is a true
    /// terminal, pass `0.0` for both (the multiplication by `next_non_terminal`
    /// would zero them out anyway; this is just convention).
    pub fn finalize(
        &mut self,
        bootstrap_value: f32,
        bootstrap_cost: f32,
        gamma: f32,
        lam: f32,
    ) {
        let n = self.len();
        self.advantages = vec![0.0; n];
        self.returns = vec![0.0; n];
        self.cost_advantages = vec![0.0; n];
        self.cost_returns = vec![0.0; n];

        let mut gae_r: f32 = 0.0;
        let mut gae_c: f32 = 0.0;
        for t in (0..n).rev() {
            let nonterm = if self.terminals[t] { 0.0 } else { 1.0 };
            let next_v = if t + 1 < n {
                self.values[t + 1]
            } else {
                bootstrap_value
            };
            let next_c = if t + 1 < n {
                self.cost_values[t + 1]
            } else {
                bootstrap_cost
            };
            let delta_r = self.rewards[t] + gamma * next_v * nonterm - self.values[t];
            let delta_c = self.costs[t] + gamma * next_c * nonterm - self.cost_values[t];
            gae_r = delta_r + gamma * lam * nonterm * gae_r;
            gae_c = delta_c + gamma * lam * nonterm * gae_c;
            self.advantages[t] = gae_r;
            self.cost_advantages[t] = gae_c;
            self.returns[t] = gae_r + self.values[t];
            self.cost_returns[t] = gae_c + self.cost_values[t];
        }
    }

    /// Mean / std of the reward-advantage stream — used to normalize the
    /// surrogate objective. Returns `(mean, std)` with a small floor on std so
    /// division is safe when the segment is tiny or degenerate.
    pub fn advantage_stats(&self) -> (f32, f32) {
        stats(&self.advantages)
    }

    pub fn cost_advantage_stats(&self) -> (f32, f32) {
        stats(&self.cost_advantages)
    }
}

fn stats(v: &[f32]) -> (f32, f32) {
    if v.is_empty() {
        return (0.0, 1.0);
    }
    let n = v.len() as f32;
    let mean = v.iter().sum::<f32>() / n;
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n;
    (mean, var.sqrt().max(1e-8))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a 3-step deterministic trajectory with known values, GAE-λ matches
    /// the recurrence by hand. Anchors the formula against regressions.
    #[test]
    fn test_gae_three_step() {
        let mut r = Rollout::new();
        // Three steps, no terminal in middle, terminal at end.
        // values     = [1.0, 2.0, 3.0]
        // rewards    = [0.5, 0.5, 0.5]
        // bootstrap  = 0.0
        // gamma=1, lam=1 → A_t = sum of (r_k - V(s_k) + V(s_{k+1})) for k>=t
        // δ_0 = 0.5 + 2.0 - 1.0 = 1.5
        // δ_1 = 0.5 + 3.0 - 2.0 = 1.5
        // δ_2 = 0.5 + 0.0 - 3.0 = -2.5 (terminal)
        // A_2 = δ_2 = -2.5
        // A_1 = δ_1 + (no nonterm extension because t=1 terminal=false → +A_2)
        //     ... terminal flag is on step 2 only, so A_1 = 1.5 + 1.0 * (-2.5) = -1.0
        // A_0 = 1.5 + (-1.0) = 0.5
        for (t, (v, r_val)) in [(1.0, 0.5), (2.0, 0.5), (3.0, 0.5)].iter().enumerate() {
            r.push(
                vec![0.0],
                0,
                0.0,
                *r_val,
                0.0,
                *v,
                0.0,
                t == 2, // terminal at the last
                vec![true; 1],
            );
        }
        r.finalize(0.0, 0.0, 1.0, 1.0);
        let a = &r.advantages;
        assert!((a[2] - (-2.5)).abs() < 1e-5, "A_2={}", a[2]);
        assert!((a[1] - (-1.0)).abs() < 1e-5, "A_1={}", a[1]);
        assert!((a[0] - 0.5).abs() < 1e-5, "A_0={}", a[0]);
        // returns[t] = advantages[t] + values[t]
        assert!((r.returns[0] - 1.5).abs() < 1e-5);
        assert!((r.returns[2] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn test_advantage_stats_safe_on_degenerate() {
        let r = Rollout::new();
        let (m, s) = r.advantage_stats();
        assert_eq!(m, 0.0);
        assert!(s >= 1e-8);
    }
}
