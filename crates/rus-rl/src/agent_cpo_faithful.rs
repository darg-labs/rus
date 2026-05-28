//! **Faithful CPO** with Hessian-free finite-difference Fisher-vector products
//! (Paper 2 §3.3, replacement for the identity-Fisher approximation in
//! [`crate::agent_cpo`]).
//!
//! Implements the natural-gradient + closed-form-dual + backtracking-line-search
//! step of Achiam et al. (ICML 2017), with the Fisher-vector product computed
//! by finite difference:
//!
//!   F·v ≈ (∇θ KL(θ_old, θ) |_{θ = θ_old + εv}) / ε  +  λ_damp · v.
//!
//! At θ = θ_old, ∇θ KL = 0, so the perturbed gradient divided by ε is a sound
//! approximation. Conjugate gradient solves F·x = g and F·y = b in `cg_iters`
//! iterations. The closed-form CPO dual chooses between an unconstrained
//! trust-region step (cost below budget) and a Lagrangian step (cost above
//! budget). Backtracking line search enforces the KL trust region on the
//! post-step policy.
//!
//! All of this runs against the same [`Ppo`] actor-critic used by the other
//! baselines — the policy network is unchanged; only the *step* differs.

use crate::agent_ppo::{Ppo, PpoConfig};
use crate::rollout::Rollout;

#[derive(Debug, Clone)]
pub struct CpoFaithfulConfig {
    pub cost_budget: f32,
    /// KL trust region size δ; the line search admits a step whose realised
    /// KL is below `kl_target · kl_slack`.
    pub kl_target: f32,
    pub kl_slack: f32,
    /// Conjugate-gradient iteration budget. Achiam et al. use 10–20.
    pub cg_iters: usize,
    pub cg_tol: f32,
    /// Finite-difference step ε for the FVP. Smaller = more accurate, but
    /// floating-point cancellation hits in below ~1e-5.
    pub fvp_epsilon: f32,
    /// Damping coefficient: replaces F by `F + λI` for numerical stability.
    pub fvp_damping: f32,
    pub backtrack_factor: f32,
    pub line_search_max: usize,
}

impl Default for CpoFaithfulConfig {
    fn default() -> Self {
        Self {
            cost_budget: 0.0,
            kl_target: 0.01,
            kl_slack: 1.5,
            cg_iters: 10,
            cg_tol: 1e-6,
            fvp_epsilon: 1e-3,
            fvp_damping: 0.1,
            backtrack_factor: 0.8,
            line_search_max: 8,
        }
    }
}

/// Faithful CPO agent.
pub struct CpoFaithful {
    pub ppo: Ppo,
    pub cfg: CpoFaithfulConfig,
    pub nu: f32,
    /// Number of CG iterations actually used on the last update (diagnostic).
    pub last_cg_iters: usize,
    /// Final line-search step size on the last update (diagnostic).
    pub last_step_size: f32,
}

impl CpoFaithful {
    pub fn new(
        obs_dim: usize,
        n_actions: usize,
        mut ppo_cfg: PpoConfig,
        cfg: CpoFaithfulConfig,
        seed: u64,
    ) -> candle_core::Result<Self> {
        // CPO uses the cost critic to estimate cost advantages.
        ppo_cfg.use_cost_critic = true;
        let ppo = Ppo::new(obs_dim, n_actions, ppo_cfg, seed)?;
        Ok(Self {
            ppo,
            cfg,
            nu: 0.0,
            last_cg_iters: 0,
            last_step_size: 0.0,
        })
    }

    /// One faithful CPO update. Returns `(ν, step_size)` for diagnostics.
    pub fn update(
        &mut self,
        rollout: &Rollout,
        mean_episodic_cost: f32,
    ) -> candle_core::Result<(f32, f32)> {
        let theta_orig = self.ppo.get_flat_params()?;

        // Gradients at θ_orig.
        let (loss_r, loss_c, _) = self.ppo.cpo_surrogate(rollout)?;
        let g = flatten_grad(&self.ppo, &loss_r)?;
        let (_, loss_c2, _) = self.ppo.cpo_surrogate(rollout)?;
        let b = flatten_grad(&self.ppo, &loss_c2)?;
        let _ = loss_c;

        // CG: x = F⁻¹ g, y = F⁻¹ b.
        let (x, cg_iters_g) = self.cg(rollout, &g, &theta_orig)?;
        let (y, _) = self.cg(rollout, &b, &theta_orig)?;
        self.last_cg_iters = cg_iters_g;

        // Scalars (dot products in flattened-param space).
        let q = dot(&g, &x).max(1e-8);
        let r_dot = dot(&g, &y);
        let s = dot(&b, &y).max(1e-8);
        let c = mean_episodic_cost - self.cfg.cost_budget;

        let direction: Vec<f32> = if c <= 0.0 {
            // Unconstrained trust-region step.
            let scale = (2.0 * self.cfg.kl_target / q).sqrt();
            x.iter().map(|xi| scale * xi).collect()
        } else {
            // Achiam Eq.\ 12 simplified: take ν = ((c² + 2δ q s − r²) / s²)^{½}
            // clipped non-negative, then step along (x − ν y) scaled to the
            // trust region.
            let radicand = (c * c + 2.0 * self.cfg.kl_target * q * s - r_dot * r_dot).max(0.0);
            let nu = (radicand.sqrt() / s.max(1e-8)).max(0.0);
            self.nu = nu;
            let raw: Vec<f32> = x
                .iter()
                .zip(y.iter())
                .map(|(xi, yi)| xi - nu * yi)
                .collect();
            // Renormalise so the step's KL ≈ kl_target under the linearised
            // model.
            let raw_norm = dot(&raw, &raw).sqrt().max(1e-8);
            let scale = (2.0 * self.cfg.kl_target).sqrt() / raw_norm;
            raw.iter().map(|ri| ri * scale).collect()
        };

        // Backtracking line search: shrink the step until KL is below
        // kl_target · kl_slack on the realised policy.
        let mut step_size = 1.0_f32;
        let mut accepted_params: Option<Vec<f32>> = None;
        for _ in 0..self.cfg.line_search_max {
            let candidate: Vec<f32> = theta_orig
                .iter()
                .zip(direction.iter())
                .map(|(p, d)| p + step_size * d)
                .collect();
            self.ppo.set_flat_params(&candidate)?;
            let (_, _, kl_t) = self.ppo.cpo_surrogate(rollout)?;
            let kl = kl_t.to_scalar::<f32>()?;
            if kl.is_finite() && kl <= self.cfg.kl_target * self.cfg.kl_slack {
                accepted_params = Some(candidate);
                break;
            }
            step_size *= self.cfg.backtrack_factor;
        }
        if accepted_params.is_none() {
            // No feasible step found — revert.
            self.ppo.set_flat_params(&theta_orig)?;
            step_size = 0.0;
        }
        self.last_step_size = step_size;
        Ok((self.nu, step_size))
    }

    /// Conjugate gradient to solve F·x = b. Returns `(x, iters_used)`.
    fn cg(
        &mut self,
        rollout: &Rollout,
        b: &[f32],
        theta_orig: &[f32],
    ) -> candle_core::Result<(Vec<f32>, usize)> {
        let n = b.len();
        let mut x = vec![0.0_f32; n];
        let mut r = b.to_vec();
        let mut p = r.clone();
        let mut rr = dot(&r, &r);
        let mut iters = 0;
        for _ in 0..self.cfg.cg_iters {
            iters += 1;
            let fp = self.fvp(rollout, &p, theta_orig)?;
            let pfp = dot(&p, &fp).max(1e-8);
            let alpha = rr / pfp;
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * fp[i];
            }
            let new_rr = dot(&r, &r);
            if new_rr.sqrt() < self.cfg.cg_tol {
                break;
            }
            let beta = new_rr / rr;
            for i in 0..n {
                p[i] = r[i] + beta * p[i];
            }
            rr = new_rr;
        }
        Ok((x, iters))
    }

    /// Finite-difference Fisher-vector product. Restores `theta_orig` before
    /// returning so the surrounding optimisation sees a stable θ.
    fn fvp(
        &mut self,
        rollout: &Rollout,
        v: &[f32],
        theta_orig: &[f32],
    ) -> candle_core::Result<Vec<f32>> {
        let eps = self.cfg.fvp_epsilon;
        let perturbed: Vec<f32> = theta_orig
            .iter()
            .zip(v.iter())
            .map(|(p, vi)| p + eps * vi)
            .collect();
        self.ppo.set_flat_params(&perturbed)?;
        let (_, _, kl) = self.ppo.cpo_surrogate(rollout)?;
        let grad_kl = flatten_grad(&self.ppo, &kl)?;
        self.ppo.set_flat_params(theta_orig)?;
        let fv: Vec<f32> = grad_kl
            .iter()
            .zip(v.iter())
            .map(|(g, vi)| g / eps + self.cfg.fvp_damping * vi)
            .collect();
        Ok(fv)
    }
}

/// Backward through `loss`, flattening parameter gradients in the same
/// alphabetical-name order that `Ppo::{get,set}_flat_params` uses so
/// gradients and params are index-compatible. Parameters that don't
/// participate in `loss` (typical for the cost-critic head when the
/// surrogate uses only the actor logits) get an explicit zero block so the
/// vector stays index-aligned with `get_flat_params`.
fn flatten_grad(ppo: &Ppo, loss: &candle_core::Tensor) -> candle_core::Result<Vec<f32>> {
    let grads = loss.backward()?;
    let data = ppo.varmap().data().lock().unwrap();
    let mut names: Vec<&String> = data.keys().collect();
    names.sort();
    let mut out: Vec<f32> = Vec::new();
    for n in names {
        let v = &data[n];
        match grads.get(v.as_tensor()) {
            Some(g) => {
                let flat = g.flatten_all()?.to_vec1::<f32>()?;
                out.extend_from_slice(&flat);
            }
            None => {
                let zeros = vec![0.0_f32; v.as_tensor().shape().elem_count()];
                out.extend_from_slice(&zeros);
            }
        }
    }
    Ok(out)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_cfg() -> PpoConfig {
        PpoConfig {
            hidden: 8,
            epochs: 1,
            minibatch: 4,
            ..Default::default()
        }
    }

    /// Param flattening + unflattening is a round-trip.
    #[test]
    fn test_flat_params_round_trip() {
        let mut cpo = CpoFaithful::new(
            4,
            6,
            small_cfg(),
            CpoFaithfulConfig::default(),
            61,
        )
        .unwrap();
        let p0 = cpo.ppo.get_flat_params().unwrap();
        let perturbed: Vec<f32> = p0.iter().map(|x| x + 0.01).collect();
        cpo.ppo.set_flat_params(&perturbed).unwrap();
        let p1 = cpo.ppo.get_flat_params().unwrap();
        for (a, b) in perturbed.iter().zip(p1.iter()) {
            assert!((a - b).abs() < 1e-5, "mismatch {a} vs {b}");
        }
    }

    /// Faithful CPO update runs end-to-end without panicking and returns a
    /// finite multiplier + step size.
    #[test]
    fn test_cpo_faithful_update_runs() {
        let mut cpo = CpoFaithful::new(
            4,
            6,
            small_cfg(),
            CpoFaithfulConfig {
                cg_iters: 3,
                line_search_max: 3,
                ..Default::default()
            },
            71,
        )
        .unwrap();
        let mut roll = Rollout::new();
        for _ in 0..8 {
            let (a, lp, v, cv) = cpo
                .ppo
                .act_masked(&[0.1, 0.2, 0.3, 0.4], &[true; 6])
                .unwrap();
            roll.push(
                vec![0.1, 0.2, 0.3, 0.4],
                a,
                lp,
                0.5,
                0.5,
                v,
                cv,
                false,
                vec![true; 6],
            );
        }
        roll.finalize(0.0, 0.0, 0.99, 0.95);
        let (nu, step) = cpo.update(&roll, 1.0).unwrap();
        assert!(nu.is_finite() && step.is_finite());
    }

    /// FVP returns finite values across a synthetic rollout.
    #[test]
    fn test_fvp_returns_finite() {
        let mut cpo = CpoFaithful::new(
            4,
            6,
            small_cfg(),
            CpoFaithfulConfig {
                cg_iters: 2,
                ..Default::default()
            },
            73,
        )
        .unwrap();
        let mut roll = Rollout::new();
        for _ in 0..4 {
            let (a, lp, v, cv) = cpo
                .ppo
                .act_masked(&[0.0, 0.1, 0.0, 0.1], &[true; 6])
                .unwrap();
            roll.push(
                vec![0.0, 0.1, 0.0, 0.1],
                a,
                lp,
                1.0,
                0.0,
                v,
                cv,
                false,
                vec![true; 6],
            );
        }
        roll.finalize(0.0, 0.0, 0.99, 0.95);
        let theta = cpo.ppo.get_flat_params().unwrap();
        let v: Vec<f32> = (0..theta.len()).map(|i| (i as f32 * 0.01).sin()).collect();
        let fv = cpo.fvp(&roll, &v, &theta).unwrap();
        assert_eq!(fv.len(), v.len());
        for x in &fv {
            assert!(x.is_finite(), "FVP element not finite: {x}");
        }
    }
}
