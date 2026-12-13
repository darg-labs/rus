//! A deterministic tabular Q-learner. Action selection and the bootstrap target
//! are both restricted to a set of allowed actions, so the same learner runs
//! shielded (allowed = shield-safe actions) or unshielded (allowed = all).

use crate::env::Rng;

/// Tabular Q-learning with epsilon-greedy exploration.
#[derive(Debug, Clone)]
pub struct QLearner {
    q: Vec<Vec<f64>>,
    n_actions: usize,
    pub alpha: f64,
    pub gamma: f64,
    pub epsilon: f64,
}

impl QLearner {
    pub fn new(n_states: usize, n_actions: usize, alpha: f64, gamma: f64, epsilon: f64) -> Self {
        Self {
            q: vec![vec![0.0; n_actions]; n_states],
            n_actions,
            alpha,
            gamma,
            epsilon,
        }
    }

    /// Epsilon-greedy choice among `allowed` actions (deterministic given `rng`).
    pub fn choose(&self, state: usize, allowed: &[usize], rng: &mut Rng) -> usize {
        if allowed.is_empty() {
            return rng.below(self.n_actions);
        }
        if rng.next_f64() < self.epsilon {
            allowed[rng.below(allowed.len())]
        } else {
            self.greedy_among(state, allowed)
        }
    }

    /// Best action among `allowed` (stable tie-break by allowed order).
    pub fn greedy_among(&self, state: usize, allowed: &[usize]) -> usize {
        let mut best = allowed[0];
        let mut best_q = self.q[state][best];
        for &a in &allowed[1..] {
            if self.q[state][a] > best_q {
                best_q = self.q[state][a];
                best = a;
            }
        }
        best
    }

    /// Q-learning update bootstrapping over the allowed next actions.
    pub fn update(&mut self, s: usize, a: usize, r: f64, s_next: usize, allowed_next: &[usize]) {
        let max_next = allowed_next
            .iter()
            .map(|&a2| self.q[s_next][a2])
            .fold(f64::NEG_INFINITY, f64::max);
        let max_next = if max_next.is_finite() { max_next } else { 0.0 };
        let target = r + self.gamma * max_next;
        self.q[s][a] += self.alpha * (target - self.q[s][a]);
    }

    pub fn q_value(&self, state: usize, action: usize) -> f64 {
        self.q[state][action]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_greedy_among_respects_allowed() {
        let mut l = QLearner::new(1, 4, 0.5, 0.9, 0.0);
        l.q[0] = vec![1.0, 5.0, 2.0, 3.0]; // action 1 best overall
                                           // but if only {0,2,3} allowed, pick 3
        assert_eq!(l.greedy_among(0, &[0, 2, 3]), 3);
        assert_eq!(l.greedy_among(0, &[0, 1, 2, 3]), 1);
    }

    #[test]
    fn test_update_moves_toward_target() {
        let mut l = QLearner::new(2, 2, 0.5, 0.0, 0.0);
        l.update(0, 0, 10.0, 1, &[0, 1]); // gamma 0 -> target = reward
        assert!((l.q_value(0, 0) - 5.0).abs() < 1e-9); // 0 + 0.5*(10-0)
    }
}
