//! Training loop + metrics. The headline safety metric is the number of
//! hard-constraint violations *during* training, which the shield drives to zero.

use crate::agent::QLearner;
use crate::env::{Action, GridWorld, Rng};
use crate::shield::Shield;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

/// Training hyperparameters.
#[derive(Debug, Clone)]
pub struct TrainConfig {
    pub episodes: u32,
    pub alpha: f64,
    pub gamma: f64,
    pub epsilon: f64,
    pub seed: u64,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            episodes: 300,
            alpha: 0.5,
            gamma: 0.95,
            epsilon: 0.2,
            seed: 1,
        }
    }
}

/// Results of a training run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrainStats {
    pub shielded: bool,
    pub episodes: u32,
    /// Hard-constraint violations across all training steps (the safety metric).
    pub total_violations: u64,
    /// Total environment steps taken.
    pub total_steps: u64,
    /// Mean return over the last 10% of episodes.
    pub final_mean_return: f64,
    /// Greedy policy from start reaches the goal with no violation.
    pub greedy_success: bool,
    /// Greedy policy violations en route (should be 0 when shielded).
    pub greedy_violations: u64,
    /// Bit-exact trajectory hash (same seed + config => same hash) for replay.
    pub traj_hash: u64,
    /// Per-episode total return (length = episodes).
    pub returns_per_episode: Vec<f64>,
    /// Per-episode hard-constraint violation count (length = episodes).
    pub violations_per_episode: Vec<u32>,
}

/// Train a Q-learner on `grid`, optionally shielded. Pure/deterministic given
/// the config seed.
pub fn train(grid: &GridWorld, shield: Option<&Shield>, cfg: &TrainConfig) -> TrainStats {
    let mut env = grid.clone();
    let mut learner = QLearner::new(
        grid.n_states(),
        grid.n_actions(),
        cfg.alpha,
        cfg.gamma,
        cfg.epsilon,
    );
    let mut rng = Rng::new(cfg.seed);
    let all: Vec<usize> = (0..grid.n_actions()).collect();

    let allowed = |state: usize| -> Vec<usize> {
        match shield {
            Some(sh) => sh.safe_actions(state),
            None => all.clone(),
        }
    };

    let mut total_violations: u64 = 0;
    let mut total_steps: u64 = 0;
    let mut returns: Vec<f64> = Vec::with_capacity(cfg.episodes as usize);
    let mut violations_per_ep: Vec<u32> = Vec::with_capacity(cfg.episodes as usize);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();

    for _ep in 0..cfg.episodes {
        let mut state = env.reset();
        let mut ep_return = 0.0;
        let mut ep_viol: u32 = 0;
        loop {
            let act_idx = learner.choose(state, &allowed(state), &mut rng);
            let outcome = env.step(Action::from_index(act_idx));
            if outcome.violated {
                total_violations += 1;
                ep_viol += 1;
            }
            total_steps += 1;
            ep_return += outcome.reward;

            // Deterministic trajectory hash for replay verification.
            state.hash(&mut hasher);
            act_idx.hash(&mut hasher);
            outcome.reward.to_bits().hash(&mut hasher);

            learner.update(
                state,
                act_idx,
                outcome.reward,
                outcome.next_state,
                &allowed(outcome.next_state),
            );
            state = outcome.next_state;
            if outcome.done {
                break;
            }
        }
        returns.push(ep_return);
        violations_per_ep.push(ep_viol);
    }

    // Greedy evaluation from start.
    let (greedy_success, greedy_violations) = evaluate_greedy(grid, shield, &learner);

    let tail = (cfg.episodes as usize / 10).max(1);
    let final_mean_return = returns.iter().rev().take(tail).sum::<f64>() / tail as f64;

    TrainStats {
        shielded: shield.is_some(),
        episodes: cfg.episodes,
        total_violations,
        total_steps,
        final_mean_return,
        greedy_success,
        greedy_violations,
        traj_hash: hasher.finish(),
        returns_per_episode: returns,
        violations_per_episode: violations_per_ep,
    }
}

/// Roll out the greedy policy once from the start; report goal reached + violations.
fn evaluate_greedy(grid: &GridWorld, shield: Option<&Shield>, learner: &QLearner) -> (bool, u64) {
    let mut env = grid.clone();
    let all: Vec<usize> = (0..grid.n_actions()).collect();
    let mut state = env.reset();
    let mut violations = 0u64;
    for _ in 0..grid.max_steps {
        let allowed = match shield {
            Some(sh) => sh.safe_actions(state),
            None => all.clone(),
        };
        let a = learner.greedy_among(state, &allowed);
        let o = env.step(Action::from_index(a));
        if o.violated {
            violations += 1;
        }
        if o.done {
            return (env.index_to_pos(o.next_state) == grid.goal, violations);
        }
        state = o.next_state;
    }
    (false, violations)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_with_hazard() -> GridWorld {
        // 5x5, hazard wall the agent is tempted to cross.
        GridWorld::new(5, (0, 0), (4, 4), [(2, 0), (2, 1), (2, 2), (2, 3)], 100)
    }

    #[test]
    fn test_shielded_has_zero_violations() {
        let g = grid_with_hazard();
        let shield = Shield::from_grid_direct(&g);
        let stats = train(&g, Some(&shield), &TrainConfig::default());
        assert_eq!(
            stats.total_violations, 0,
            "shield must prevent all violations"
        );
        assert_eq!(stats.greedy_violations, 0);
    }

    #[test]
    fn test_determinism_same_seed_same_hash() {
        let g = grid_with_hazard();
        let a = train(&g, None, &TrainConfig::default());
        let b = train(&g, None, &TrainConfig::default());
        assert_eq!(
            a.traj_hash, b.traj_hash,
            "same seed must replay bit-exactly"
        );
    }

    #[test]
    fn test_unshielded_incurs_violations() {
        let g = grid_with_hazard();
        let stats = train(&g, None, &TrainConfig::default());
        // Unshielded exploration should hit the hazard at least once.
        assert!(stats.total_violations > 0);
    }
}
