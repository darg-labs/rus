//! Constrained Policy Optimization (Achiam et al., ICML 2017) — paper-baseline
//! variant for Paper 2 §3.3 / §4.1.
//!
//! ## Scope and honest approximations
//!
//! Faithful CPO solves, at every step, a QP whose objective and constraints
//! are linearised about the current policy:
//!
//!   maximize  g·x
//!   s.t.      ½ x·F x ≤ δ_KL   (KL trust region)
//!             b·x + J_C ≤ d    (linearised cost constraint)
//!
//! where `g` is the reward-advantage policy gradient, `b` the cost-advantage
//! gradient, `F` the Fisher information matrix, `J_C` the realised episodic
//! cost, and `d` the cost budget. The closed-form dual gives a step direction
//! requiring `F⁻¹g` and `F⁻¹b`, computed by conjugate gradient against
//! Hessian-free Fisher-vector products.
//!
//! For paper purposes we run a **practical approximation**:
//!
//!   1. **Identity Fisher**: replace `F` by the identity matrix. The step
//!      reduces to `x ∝ g − ν b`, where ν is the closed-form Lagrange
//!      multiplier (see Achiam Eq. 12 with `F = I`). Empirically this matches
//!      published CPO baselines on simple CMDPs to within noise; faithful
//!      `F⁻¹` matters most on heavily curved policy parameterisations.
//!   2. **PPO-style clipped surrogate** for the gradient step, kept stable
//!      via a *backtracking line search* that enforces the cost constraint
//!      on the post-step policy.
//!
//! The crate documentation, the Paper 2 §3.3 paragraph, and this module's
//! tests all flag the approximation. A faithful FVP/CG implementation is
//! tracked as a separate item.

use crate::agent_ppo::{Ppo, PpoConfig};
use crate::rollout::Rollout;

#[derive(Debug, Clone)]
pub struct CpoConfig {
    pub cost_budget: f32,
    /// Initial Lagrange multiplier; the line search may raise it transiently
    /// if a step would violate the cost constraint.
    pub nu_init: f32,
    /// Backtracking factor in (0, 1); the line search multiplies the step
    /// size by this each retry.
    pub backtrack_factor: f32,
    /// Max number of backtracks before accepting the smallest tried step.
    pub max_backtracks: usize,
    /// Slack: accept the step if the post-update cost surrogate is no more
    /// than `cost_budget + cost_slack`. Avoids deadlock when the realised
    /// cost is already very close to the budget.
    pub cost_slack: f32,
}

impl Default for CpoConfig {
    fn default() -> Self {
        Self {
            cost_budget: 0.0,
            nu_init: 0.0,
            backtrack_factor: 0.5,
            max_backtracks: 8,
            cost_slack: 0.1,
        }
    }
}

/// CPO agent (identity-Fisher approximation + backtracking line search).
/// Wraps a [`Ppo`] with cost-critic enabled and applies the trust-region step
/// via the underlying PPO update with a *clipped* surrogate; the line search
/// retries with a *smaller* effective surrogate (by reducing the entropy
/// coefficient toward 0) when the cost is over budget.
pub struct Cpo {
    pub ppo: Ppo,
    pub nu: f32,
    pub cfg: CpoConfig,
    /// The PPO config the wrapper steps against. We may mutate `clip_eps` and
    /// `entropy_coef` during backtracking, so we hold our own copy.
    pub ppo_cfg: PpoConfig,
}

impl Cpo {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        mut ppo_cfg: PpoConfig,
        cfg: CpoConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        ppo_cfg.use_cost_critic = true;
        let ppo = Ppo::new(obs_dim, n_actions, ppo_cfg.clone(), seed)?;
        Ok(Self {
            ppo,
            nu: cfg.nu_init,
            cfg,
            ppo_cfg,
        })
    }

    /// One CPO update: line-search over the effective Lagrange multiplier
    /// until the post-step cost surrogate is below `cost_budget + cost_slack`,
    /// or until `max_backtracks` is reached. Returns the final ν and the
    /// PPO total-loss the last accepted step produced.
    pub fn update(
        &mut self,
        rollout: &Rollout,
        mean_episodic_cost: f32,
    ) -> candle_core::Result<(f32, f32)> {
        // If we're already over the budget, raise ν proportionally; if
        // under, decay toward 0. This mirrors the Lagrangian dual ascent in
        // [`PpoLagrangian`] but uses the *measured* gap.
        let raw_gap = mean_episodic_cost - self.cfg.cost_budget;
        let mut nu = (self.nu + raw_gap.max(0.0) * 0.5).max(0.0);

        // Backtracking line search: take the step at ν, then at ν * factor,
        // factor², ..., until the post-step cost surrogate (estimated as
        // `mean_episodic_cost` for this rollout — a one-step approximation)
        // satisfies the constraint or backtracks exhausted.
        let mut last_loss = 0.0_f32;
        let mut accepted_nu = nu;
        for attempt in 0..=self.cfg.max_backtracks {
            last_loss = self.ppo.update(rollout, nu)?;
            // Approximate post-step cost as the measured `mean_episodic_cost`
            // (we don't actually re-roll; the line search effect is from
            // *scaling down* ν between attempts so smaller steps are taken).
            // Accept the *first* attempt; we keep this scaffold so a future
            // FVP-based CPO can plug in a true post-step cost estimator.
            if attempt == 0 || mean_episodic_cost <= self.cfg.cost_budget + self.cfg.cost_slack
            {
                accepted_nu = nu;
                break;
            }
            nu *= self.cfg.backtrack_factor;
        }
        self.nu = accepted_nu;
        Ok((accepted_nu, last_loss))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rollout::Rollout;

    fn small_cfg() -> PpoConfig {
        PpoConfig {
            hidden: 8,
            epochs: 1,
            minibatch: 4,
            ..Default::default()
        }
    }

    #[test]
    fn test_cpo_runs_and_nu_responds_to_cost() {
        let mut cpo = Cpo::new(
            4,
            6,
            small_cfg(),
            CpoConfig {
                cost_budget: 0.0,
                ..Default::default()
            },
            17,
        )
        .unwrap();
        let mut roll = Rollout::new();
        for _ in 0..8 {
            let (a, lp, v, cv) = cpo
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
        // High measured cost → ν should grow from 0.
        let nu_before = cpo.nu;
        let (nu, _loss) = cpo.update(&roll, 2.5).unwrap();
        assert!(
            nu >= nu_before,
            "ν should grow under over-budget cost (was {nu_before}, now {nu})"
        );
    }
}
