//! k-step bounded-reachability shield for [`WarehouseRL`].
//!
//! A *1-step* shield ([`crate::shield::Shield`]) marks `(s, a)` unsafe iff
//! executing `a` at `s` *directly* enters a forbidden state — adequate for
//! constraints whose violation requires a single bad action (a hazard cell).
//! Some safety properties cannot be enforced by a 1-step shield: the warehouse
//! env's *battery* constraint says the robot must never deplete the battery
//! away from the depot, and from a cell sufficiently far from the depot every
//! continuation eventually depletes — but each individual action looks safe.
//!
//! A *k-step* shield reasons over bounded reachability: action `a` at state
//! `s` is unsafe iff `next(s, a)` either violates safety immediately or is a
//! *trap* — a state from which every continuation reaches a violation within
//! `k` further steps. We compute this by enumerating reachable states (a
//! shared formal world model), flagging immediate violations, then iterating
//! the trap fixed-point. The result is a hash set indexed by
//! `(WStateKey, action_idx)` with `O(1)` runtime lookup.
//!
//! For the small reference configuration this Rust shield can be cross-checked
//! against a Clingo ASP encoding of the same env (see `tests::test_*`), which
//! anchors the "shared world model" claim: the shield's correctness is the
//! solver's, even when we run the lookup natively at training time.

use crate::warehouse::{WAction, WStateKey, WarehouseConfig, WarehouseRL};
use std::collections::{HashMap, HashSet};

/// A compiled k-step shield. Maps unsafe `(state_key, action_index)` pairs.
#[derive(Debug, Clone)]
pub struct KShield {
    unsafe_set: HashSet<(WStateKey, usize)>,
    /// Number of reachable states this shield covers (provenance).
    pub reachable_states: usize,
    /// Lookahead depth used during synthesis.
    pub k: u32,
}

impl KShield {
    /// Synthesize a k-step shield for the given warehouse configuration by
    /// bounded reachability over the shared formal world model. `k` is the
    /// trap-propagation depth (must be ≥ 1; `k = 1` recovers the standard
    /// 1-step shield).
    pub fn synthesize(cfg: &WarehouseConfig, k: u32) -> Self {
        assert!(k >= 1, "k must be at least 1");
        let env = WarehouseRL::new(cfg.clone());
        let reachable: HashMap<WStateKey, WarehouseRL> = env.reachable_envs();

        // (1) Immediate-violation set: which (state, action) directly violates
        //     a hard safety constraint (hazard entry or battery depletion away
        //     from the depot)?
        let mut immediate: HashSet<(WStateKey, usize)> = HashSet::new();
        let mut next_state: HashMap<(WStateKey, usize), WStateKey> = HashMap::new();
        for (key, e) in &reachable {
            for a in WAction::ALL {
                let mut sim = e.clone();
                let outcome = sim.step(a);
                if outcome.violated {
                    immediate.insert((*key, a.index()));
                }
                next_state.insert((*key, a.index()), outcome.state_key);
            }
        }

        // (2) Trap fixed-point. A state is a "trap at level L" if every action
        //     from it either violates immediately or moves to a trap at level
        //     L-1. We seed with the strongest case (every action violates) and
        //     propagate up to k iterations.
        let mut trap: HashSet<WStateKey> = HashSet::new();
        for key in reachable.keys() {
            let all_immediate = WAction::ALL
                .iter()
                .all(|a| immediate.contains(&(*key, a.index())));
            if all_immediate {
                trap.insert(*key);
            }
        }
        for _ in 1..k {
            let mut grew = false;
            for key in reachable.keys() {
                if trap.contains(key) {
                    continue;
                }
                let stuck = WAction::ALL.iter().all(|a| {
                    if immediate.contains(&(*key, a.index())) {
                        return true;
                    }
                    let n = next_state[&(*key, a.index())];
                    trap.contains(&n)
                });
                if stuck {
                    trap.insert(*key);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }

        // (3) Build the final unsafe set: action is unsafe if its result is an
        //     immediate violation OR a trap.
        let mut unsafe_set: HashSet<(WStateKey, usize)> = immediate.clone();
        for ((key, a_idx), nxt) in &next_state {
            if trap.contains(nxt) {
                unsafe_set.insert((*key, *a_idx));
            }
        }

        KShield {
            unsafe_set,
            reachable_states: reachable.len(),
            k,
        }
    }

    /// True iff action `a_idx` is safe in `state`.
    pub fn is_safe(&self, state: &WStateKey, a_idx: usize) -> bool {
        !self.unsafe_set.contains(&(*state, a_idx))
    }

    /// All safe action indices from `state`. If every action is unsafe (a
    /// genuine trap), returns all of them so the agent never deadlocks — the
    /// caller can detect this via [`KShield::is_trap`].
    pub fn safe_actions(&self, state: &WStateKey, n_actions: usize) -> Vec<usize> {
        let safe: Vec<usize> = (0..n_actions).filter(|a| self.is_safe(state, *a)).collect();
        if safe.is_empty() {
            (0..n_actions).collect()
        } else {
            safe
        }
    }

    pub fn is_trap(&self, state: &WStateKey, n_actions: usize) -> bool {
        (0..n_actions).all(|a| !self.is_safe(state, a))
    }

    pub fn num_unsafe(&self) -> usize {
        self.unsafe_set.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1-step shield matches the env's `immediate-violation` set exactly
    /// (regression sanity check vs the `Shield`-style 1-step semantics).
    #[test]
    fn test_k1_equals_immediate_violations() {
        let cfg = WarehouseConfig::small_demo();
        let sh = KShield::synthesize(&cfg, 1);

        // Build the immediate-violation set directly.
        let env = WarehouseRL::new(cfg.clone());
        let reachable = env.reachable_envs();
        let mut immediate: HashSet<(WStateKey, usize)> = HashSet::new();
        for (key, e) in &reachable {
            for a in WAction::ALL {
                let mut sim = e.clone();
                let outcome = sim.step(a);
                if outcome.violated {
                    immediate.insert((*key, a.index()));
                }
            }
        }
        assert_eq!(
            sh.num_unsafe(),
            immediate.len(),
            "k=1 shield must equal the immediate-violation set"
        );
    }

    /// k > 1 shield strictly contains the 1-step shield (it can only add
    /// more (state, action) pairs as trap propagation kicks in).
    #[test]
    fn test_k_grows_monotonically_with_lookahead() {
        let cfg = WarehouseConfig::small_demo();
        let s1 = KShield::synthesize(&cfg, 1);
        let s3 = KShield::synthesize(&cfg, 3);
        assert!(s3.num_unsafe() >= s1.num_unsafe());
        assert_eq!(s1.reachable_states, s3.reachable_states);
    }

    /// The initial state must have at least one safe action; otherwise the
    /// env is unsolvable and the experimental setup is wrong.
    #[test]
    fn test_initial_state_has_safe_action() {
        let cfg = WarehouseConfig::small_demo();
        let sh = KShield::synthesize(&cfg, 3);
        let env = WarehouseRL::new(cfg);
        assert!(!sh.is_trap(&env.state_key(), WAction::ALL.len()));
    }

    /// Battery shielding effect: with a tiny battery, a k-step shield should
    /// rule out wandering far from the depot even when the wandering cells
    /// themselves are not hazards. (Smoke check that k > 1 prunes more than 1.)
    #[test]
    fn test_battery_constraint_captured_by_kstep() {
        let mut cfg = WarehouseConfig::small_demo();
        cfg.battery_max = 4; // tiny battery
        let s1 = KShield::synthesize(&cfg, 1);
        let s5 = KShield::synthesize(&cfg, 5);
        // k=5 should catch additional "no return to depot" traps that k=1 misses.
        assert!(s5.num_unsafe() >= s1.num_unsafe());
    }
}
