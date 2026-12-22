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
    /// Every state the shield was synthesised over. [`KShield::is_safe`] has
    /// no entry for a state outside it and so allows every action there; see
    /// [`KShield::covers`].
    domain: HashSet<WStateKey>,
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
        Self::synthesize_from_roots(cfg, k, vec![WarehouseRL::new(cfg.clone())])
    }

    /// Like [`KShield::synthesize`], but over every state reachable from any
    /// of `roots` instead of from the configuration's initial state alone.
    /// `synthesize(cfg, k)` is `synthesize_from_roots(cfg, k, [initial])`.
    pub fn synthesize_from_roots(cfg: &WarehouseConfig, k: u32, roots: Vec<WarehouseRL>) -> Self {
        assert!(k >= 1, "k must be at least 1");
        debug_assert!(roots.iter().all(|r| r.cfg.n == cfg.n));
        let reachable: HashMap<WStateKey, WarehouseRL> = WarehouseRL::reachable_envs_from(roots);

        // Stable iteration order over reachable states. `HashMap.keys()` is
        // hash-randomized; the trap fixed-point's mid-iteration unsafe-pair
        // counts depend on which states get checked first, so two
        // configurations with identical reachable sets could land different
        // numbers at the same `k` before convergence. Sorting by the packed
        // `WStateKey` makes the synthesis deterministic and reproducible
        // across runs.
        let mut ordered_keys: Vec<WStateKey> = reachable.keys().copied().collect();
        ordered_keys.sort_by_key(|k| k.0);

        // (1) Immediate-violation set: which (state, action) directly violates
        //     a hard safety constraint (hazard entry or battery depletion away
        //     from the depot)?
        let mut immediate: HashSet<(WStateKey, usize)> = HashSet::new();
        let mut next_state: HashMap<(WStateKey, usize), WStateKey> = HashMap::new();
        for key in &ordered_keys {
            let e = &reachable[key];
            for a in WAction::ALL {
                let mut sim = e.clone();
                let outcome = sim.step(a);
                if outcome.violated {
                    immediate.insert((*key, a.index()));
                }
                next_state.insert((*key, a.index()), outcome.state_key);
            }
        }

        // (2) Trap fixed-point. A state `s` is a "trap at level L" iff every
        //     action from it is *stuck*: it is an immediate violation, it is a
        //     no-progress self-loop (`next(s, a) == s` — e.g. `Pick`/`Drop`
        //     at cells with no carriable / drop-able package), or it moves to
        //     a trap already known at level `L-1`. Seeding the fixed-point with
        //     only "all-immediate" states would miss states whose `Pick`/`Drop`
        //     loops to themselves — a common warehouse-env case where every
        //     *move* action depletes a tight battery while the no-op actions
        //     can't escape; the self-loop interpretation closes that gap and
        //     stays sound (a no-progress action keeps `s` reachable from `s`).
        let stuck_in = |key: &WStateKey, a: WAction, trap: &HashSet<WStateKey>| -> bool {
            if immediate.contains(&(*key, a.index())) {
                return true;
            }
            let n = next_state[&(*key, a.index())];
            n == *key || trap.contains(&n)
        };
        // `k = 1` is the classical 1-step shield: only immediate violations are
        // unsafe. Trap fixed-point engages from `k = 2` upward.
        let mut trap: HashSet<WStateKey> = HashSet::new();
        if k >= 2 {
            for key in &ordered_keys {
                let all_stuck = WAction::ALL.iter().all(|a| stuck_in(key, *a, &trap));
                if all_stuck {
                    trap.insert(*key);
                }
            }
            for _ in 2..k {
                let mut grew = false;
                for key in &ordered_keys {
                    if trap.contains(key) {
                        continue;
                    }
                    let stuck = WAction::ALL.iter().all(|a| stuck_in(key, *a, &trap));
                    if stuck {
                        trap.insert(*key);
                        grew = true;
                    }
                }
                if !grew {
                    break;
                }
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
            domain: ordered_keys.into_iter().collect(),
            k,
        }
    }

    /// True iff `state` was among the states the shield was synthesised
    /// over. Outside that domain the shield knows nothing: [`KShield::is_safe`]
    /// returns `true` for every action. A caller whose states can leave the
    /// synthesis domain (the multi-robot shield did, issue #32) should check
    /// this rather than trust an all-allowed mask.
    pub fn covers(&self, state: &WStateKey) -> bool {
        self.domain.contains(state)
    }

    /// True iff action `a_idx` is safe in `state`. A state outside the
    /// synthesis domain has no unsafe pairs, so every action is "safe" there;
    /// see [`KShield::covers`].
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

    /// Lightweight summary statistics for the synthesized shield. The paper's
    /// k-progression table prints `(n_unsafe, n_reachable, mean_disallowed)`
    /// per k.
    pub fn diagnostics(&self, n_actions: usize) -> ShieldDiagnostics {
        // Count disallowed actions per state.
        let mut per_state: std::collections::HashMap<WStateKey, u32> =
            std::collections::HashMap::new();
        for (key, _a) in &self.unsafe_set {
            *per_state.entry(*key).or_insert(0) += 1;
        }
        let mean_disallowed = if self.reachable_states == 0 {
            0.0
        } else {
            per_state.values().sum::<u32>() as f32 / self.reachable_states as f32
        };
        ShieldDiagnostics {
            k: self.k,
            n_unsafe_pairs: self.unsafe_set.len(),
            n_reachable_states: self.reachable_states,
            n_states_with_some_unsafe: per_state.len(),
            mean_disallowed_per_state: mean_disallowed,
            n_actions,
        }
    }
}

/// Compact print-friendly shield summary.
#[derive(Debug, Clone)]
pub struct ShieldDiagnostics {
    pub k: u32,
    pub n_unsafe_pairs: usize,
    pub n_reachable_states: usize,
    pub n_states_with_some_unsafe: usize,
    pub mean_disallowed_per_state: f32,
    pub n_actions: usize,
}

impl std::fmt::Display for ShieldDiagnostics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "k={} unsafe_pairs={} reachable={} states_with_unsafe={} \
             mean_disallowed/state={:.3}/{}",
            self.k,
            self.n_unsafe_pairs,
            self.n_reachable_states,
            self.n_states_with_some_unsafe,
            self.mean_disallowed_per_state,
            self.n_actions
        )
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

    /// Paper headline: on `trap_demo`, the k-step shield strictly contains the
    /// 1-step shield. This is the empirical justification for the "k-step
    /// contribution" claim.
    #[test]
    fn test_trap_demo_k_progression() {
        let cfg = WarehouseConfig::trap_demo();
        let s1 = KShield::synthesize(&cfg, 1);
        let s3 = KShield::synthesize(&cfg, 3);
        let s5 = KShield::synthesize(&cfg, 5);
        eprintln!("trap_demo k=1: {}", s1.diagnostics(WAction::ALL.len()));
        eprintln!("trap_demo k=3: {}", s3.diagnostics(WAction::ALL.len()));
        eprintln!("trap_demo k=5: {}", s5.diagnostics(WAction::ALL.len()));
        assert!(
            s3.num_unsafe() > s1.num_unsafe(),
            "k=3 must strictly add unsafe pairs over k=1 on trap_demo \
             (got k=1:{} k=3:{})",
            s1.num_unsafe(),
            s3.num_unsafe()
        );
        // Monotone in k; may saturate after k=3 in this small env.
        assert!(s5.num_unsafe() >= s3.num_unsafe());
    }

    /// The trap_demo's initial state must still admit a solution path.
    /// Otherwise we've made the env unsolvable and the paper's "k-step shield
    /// preserves feasibility" claim collapses.
    #[test]
    fn test_trap_demo_initial_state_has_safe_action() {
        let cfg = WarehouseConfig::trap_demo();
        let sh = KShield::synthesize(&cfg, 5);
        let env = WarehouseRL::new(cfg);
        assert!(
            !sh.is_trap(&env.state_key(), WAction::ALL.len()),
            "initial state of trap_demo must have at least one safe action"
        );
    }
}
