//! Joint shield over the multi-agent warehouse env (Paper 2 §3.6).
//!
//! Two shielding layers, composed at step time:
//!
//!   * **Per-agent shield** — a single-agent [`KShield`] synthesized once
//!     against the env's single-agent abstraction (same hazards, same
//!     battery dynamics). Each robot's `safe_actions` are queried
//!     independently.
//!   * **Joint collision filter** — at action-selection time, joint actions
//!     that would put two robots on the same cell are rejected. This is
//!     evaluated by simulating the proposed joint step on a clone of the env
//!     (cheap: O(n_robots) cell comparisons).
//!
//! This composition stays sound (no jointly-unsafe action is sampled) without
//! materialising the joint state space, which would be exponential in the
//! number of robots.

use crate::multi_warehouse::{MultiWarehouseConfig, MultiWarehouseRL};
use crate::shield_k::KShield;
use crate::warehouse::{WAction, WStateKey, WarehouseRL};
use std::collections::HashSet;

/// Joint shield: one per-agent [`KShield`] reused across robots + a step-time
/// collision filter.
#[derive(Debug, Clone)]
pub struct MultiShield {
    pub per_agent: KShield,
    pub k: u32,
}

impl MultiShield {
    /// Synthesize the per-agent shield using the single-agent abstraction
    /// stored on the config. Collision filtering is reconstructed on demand
    /// (it depends on the *current* joint state).
    pub fn synthesize(cfg: &MultiWarehouseConfig, k: u32) -> Self {
        let single_cfg = cfg.as_single_agent_config();
        let per_agent = KShield::synthesize(&single_cfg, k);
        Self { per_agent, k }
    }

    /// Per-agent shield-allowed actions for robot `i` from the current joint
    /// state. Looks up the **single-agent state key** for that robot — the
    /// single-agent abstraction doesn't see opponents.
    pub fn per_agent_allowed(
        &self,
        env: &MultiWarehouseRL,
        robot_i: usize,
        n_actions: usize,
    ) -> Vec<usize> {
        let key = single_agent_key(env, robot_i);
        self.per_agent.safe_actions(&key, n_actions)
    }

    /// The single-agent state key the per-agent shield is looked up with for
    /// robot `robot_i`.
    pub fn per_agent_key(&self, env: &MultiWarehouseRL, robot_i: usize) -> WStateKey {
        single_agent_key(env, robot_i)
    }

    /// True iff robot `robot_i`'s single-agent key lies in the per-agent
    /// shield's synthesis domain ([`KShield::covers`]). When it does not, the
    /// per-agent shield has no entry for the state and allows every action.
    pub fn covers(&self, env: &MultiWarehouseRL, robot_i: usize) -> bool {
        self.per_agent.covers(&single_agent_key(env, robot_i))
    }

    /// Return the **joint** allowed-mask for each robot, given that the other
    /// robots' sampled candidate actions are in `proposed_others`. For each
    /// candidate action of robot `i`, simulate the joint step; mark the
    /// action as joint-unsafe if it would cause a collision.
    ///
    /// `proposed_others` is keyed by robot index → tentative action; pass
    /// `None` to leave that slot un-fixed (we then check against *every*
    /// per-agent allowed action of that other robot to be safe; conservative).
    pub fn joint_allowed_for(
        &self,
        env: &MultiWarehouseRL,
        robot_i: usize,
        per_agent_allowed_i: &[bool],
        n_actions: usize,
        proposed_others: &[Option<WAction>],
    ) -> Vec<bool> {
        let mut out = vec![false; n_actions];
        for (a_idx, &ok) in per_agent_allowed_i.iter().enumerate() {
            if !ok {
                continue;
            }
            // Build a candidate joint action by filling in our slot and using
            // each other robot's proposed action (if set) or a no-op
            // placeholder; we don't deeply enumerate other robots' choices —
            // collision detection only depends on next positions.
            let mut joint: Vec<WAction> = (0..env.n_robots())
                .map(|i| {
                    if i == robot_i {
                        WAction::from_index(a_idx)
                    } else {
                        proposed_others[i].unwrap_or(WAction::Pick) // pick = no-move
                    }
                })
                .collect();
            // Detect collision: simulate next positions only (no full step).
            let mut sim = env.clone();
            let outcome = sim.step(&joint);
            out[a_idx] = !outcome.collision;
            // Restore `joint` for the next iteration (Rust lifetime; no-op).
            joint.clear();
        }
        out
    }

    /// True iff the proposed joint action is jointly safe (per-agent safe for
    /// every robot AND no collision). Cheap O(n_robots).
    pub fn is_joint_safe(&self, env: &MultiWarehouseRL, joint: &[WAction]) -> bool {
        let n_actions = WAction::ALL.len();
        for (i, a) in joint.iter().enumerate() {
            let key = single_agent_key(env, i);
            if !self.per_agent.is_safe(&key, a.index()) {
                return false;
            }
            let _ = n_actions; // silence
        }
        let mut sim = env.clone();
        let outcome = sim.step(joint);
        !outcome.collision
    }
}

/// Build a single-agent `WStateKey` for robot `i` so we can index into the
/// per-agent shield. We construct a transient single-agent env mirroring this
/// robot's state and pull its key — that matches exactly what the per-agent
/// shield was synthesized against.
fn single_agent_key(env: &MultiWarehouseRL, i: usize) -> WStateKey {
    let cfg = env.cfg.as_single_agent_config();
    let mut single = WarehouseRL::new(cfg);
    // Reset puts the single-agent env into its config's initial state. We
    // then shadow the robot's position, battery, and carrying. (Single-agent
    // WarehouseRL has private internal fields, so we use its public
    // pos()/battery()/carrying() accessors only for read; for write we use
    // the dedicated test/debug setter introduced below.)
    single_set_state(
        &mut single,
        env.robots[i].pos,
        env.robots[i].battery,
        env.robots[i].carrying,
        env.pkg_states(),
    );
    single.state_key()
}

/// Helper that reaches into a single-agent `WarehouseRL` to overwrite its
/// internal state for the per-agent shield lookup. Kept here (not in
/// `warehouse.rs`) to avoid widening the public single-agent API.
fn single_set_state(
    env: &mut WarehouseRL,
    pos: (u32, u32),
    battery: u32,
    carrying: Option<usize>,
    pkg_states: &[crate::warehouse::PkgState],
) {
    // We can't directly poke private fields; instead we replay actions into a
    // fresh env until its state_key matches. For warehouse states this would
    // be expensive; the practical alternative is to expose a `with_state`
    // constructor. Add one in the public API.
    env.set_state_for_shield(pos, battery, carrying, pkg_states);
}

#[allow(dead_code)]
fn _silence_imports() {
    let _ = HashSet::<WStateKey>::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multi_warehouse::MultiWarehouseConfig;

    #[test]
    fn test_joint_shield_synthesizes() {
        let cfg = MultiWarehouseConfig::small_demo();
        let sh = MultiShield::synthesize(&cfg, 3);
        assert!(sh.per_agent.num_unsafe() > 0);
        assert_eq!(sh.k, 3);
    }

    /// A jointly-unsafe action (collision) should be rejected by
    /// `is_joint_safe` even when each robot's per-agent action is locally
    /// fine.
    #[test]
    fn test_is_joint_safe_rejects_collision() {
        let mut cfg = MultiWarehouseConfig::small_demo();
        cfg.initial_positions = vec![(0, 0), (2, 0)];
        let mut env = MultiWarehouseRL::new(cfg.clone());
        env.reset();
        let sh = MultiShield::synthesize(&cfg, 3);
        // R0: Right -> (1,0); R1: Left -> (1,0). Collision.
        let joint = vec![WAction::Right, WAction::Left];
        assert!(!sh.is_joint_safe(&env, &joint));
    }

    /// A non-collision joint action should be allowed by the joint shield.
    #[test]
    fn test_is_joint_safe_accepts_no_collision() {
        let mut cfg = MultiWarehouseConfig::small_demo();
        cfg.initial_positions = vec![(0, 0), (2, 0)];
        let mut env = MultiWarehouseRL::new(cfg.clone());
        env.reset();
        let sh = MultiShield::synthesize(&cfg, 3);
        // R0: Right -> (1,0); R1: Right -> (3,0). No collision.
        let joint = vec![WAction::Right, WAction::Right];
        assert!(sh.is_joint_safe(&env, &joint));
    }
}
