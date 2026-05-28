//! PPO-Lagrangian — the standard CMDP baseline in modern safe-RL literature
//! (Achiam et al. 2017 on the trust-region side, Safety-Gymnasium PPO-Lag on the
//! clipped-surrogate side).
//!
//! Reduces the cost-constrained problem
//!
//!   maximize J_R(π)  s.t.  J_C(π) ≤ d
//!
//! to a sequence of unconstrained surrogates
//!
//!   maximize J_R(π) − λ_C · J_C(π)
//!
//! by dual ascent on the multiplier
//!
//!   λ_C ← max(0, λ_C + η_λ · (J_C − d)).
//!
//! Concretely, after each rollout we (a) update PPO with the combined advantage
//! `A_R − λ_C A_C`, then (b) move `λ_C` based on the *measured* mean episodic
//! cost. Both steps reuse the same shielded action-sampling discipline as the
//! base [`Ppo`].

use crate::agent_ppo::{Ppo, PpoConfig};
use crate::rollout::Rollout;

#[derive(Debug, Clone)]
pub struct LagrangianConfig {
    /// Cost budget `d` per episode. The dual step pushes λ up when the
    /// realised cost exceeds this and down when it stays below.
    pub cost_budget: f32,
    /// Dual ascent step size `η_λ`.
    pub lambda_lr: f32,
    /// Initial multiplier.
    pub lambda_init: f32,
}

impl Default for LagrangianConfig {
    fn default() -> Self {
        Self {
            cost_budget: 0.0,
            lambda_lr: 0.05,
            lambda_init: 0.0,
        }
    }
}

/// PPO + Lagrangian dual ascent.
pub struct PpoLagrangian {
    pub ppo: Ppo,
    pub lambda: f32,
    pub cfg: LagrangianConfig,
}

impl PpoLagrangian {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        mut ppo_cfg: PpoConfig,
        lag_cfg: LagrangianConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        // The cost critic head is required for the cost-advantage estimate.
        ppo_cfg.use_cost_critic = true;
        let ppo = Ppo::new(obs_dim, n_actions, ppo_cfg, seed)?;
        Ok(Self {
            ppo,
            lambda: lag_cfg.lambda_init,
            cfg: lag_cfg,
        })
    }

    /// PPO update with the current multiplier, then dual step on the
    /// measured `mean_episodic_cost` (the empirical `J_C` for the rollout's
    /// last completed episode(s)).
    pub fn update(
        &mut self,
        rollout: &Rollout,
        mean_episodic_cost: f32,
    ) -> candle_core::Result<f32> {
        let loss = self.ppo.update(rollout, self.lambda)?;
        // Dual ascent. Project onto λ ≥ 0.
        self.lambda =
            (self.lambda + self.cfg.lambda_lr * (mean_episodic_cost - self.cfg.cost_budget))
                .max(0.0);
        Ok(loss)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rollout::Rollout;

    /// On a synthetic rollout where the *only* signal is that cost > budget,
    /// the multiplier should strictly increase after one dual step.
    #[test]
    fn test_lambda_dual_ascent_increases_when_over_budget() {
        let ppo_cfg = PpoConfig {
            hidden: 8,
            epochs: 1,
            minibatch: 4,
            ..Default::default()
        };
        let lag_cfg = LagrangianConfig {
            cost_budget: 0.0,
            lambda_lr: 0.5,
            lambda_init: 0.0,
        };
        let mut ppo_lag = PpoLagrangian::new(4, 6, ppo_cfg, lag_cfg, 7).unwrap();

        let mut roll = Rollout::new();
        for _ in 0..8 {
            let (a, lp, v, cv) = ppo_lag
                .ppo
                .act_masked(&[0.1, 0.1, 0.1, 0.1], &[true; 6])
                .unwrap();
            roll.push(
                vec![0.1, 0.1, 0.1, 0.1],
                a,
                lp,
                0.0,
                1.0,
                v,
                cv,
                false,
                vec![true; 6],
            );
        }
        roll.finalize(0.0, 0.0, 0.99, 0.95);
        let lam_before = ppo_lag.lambda;
        let _ = ppo_lag.update(&roll, 2.0).unwrap();
        assert!(
            ppo_lag.lambda > lam_before,
            "λ should grow when cost > budget (was {lam_before}, now {})",
            ppo_lag.lambda
        );
    }

    /// Below budget, λ should decrease (until floored at 0).
    #[test]
    fn test_lambda_dual_ascent_floors_at_zero() {
        let ppo_cfg = PpoConfig {
            hidden: 8,
            epochs: 1,
            minibatch: 4,
            ..Default::default()
        };
        let lag_cfg = LagrangianConfig {
            cost_budget: 10.0,
            lambda_lr: 0.5,
            lambda_init: 0.2,
        };
        let mut ppo_lag = PpoLagrangian::new(4, 6, ppo_cfg, lag_cfg, 9).unwrap();
        let mut roll = Rollout::new();
        for _ in 0..4 {
            let (a, lp, v, cv) = ppo_lag
                .ppo
                .act_masked(&[0.0, 0.0, 0.0, 0.0], &[true; 6])
                .unwrap();
            roll.push(
                vec![0.0, 0.0, 0.0, 0.0],
                a,
                lp,
                0.0,
                0.0,
                v,
                cv,
                false,
                vec![true; 6],
            );
        }
        roll.finalize(0.0, 0.0, 0.99, 0.95);
        ppo_lag.update(&roll, 0.0).unwrap();
        assert!(ppo_lag.lambda >= 0.0);
    }
}
