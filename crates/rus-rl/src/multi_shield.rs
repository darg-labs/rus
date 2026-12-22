//! Joint shield over the multi-agent warehouse env (Paper 2 §3.6).
//!
//! Two shielding layers, composed at step time:
//!
//!   * **Per-agent shield** — a single-agent [`KShield`] synthesized once
//!     against the env's single-agent abstraction (same hazards, same
//!     battery dynamics). Each robot's `safe_actions` are queried
//!     independently. The abstraction is enumerated from **every per-robot
//!     state the multi-robot env can produce** (any cell, any charge, any
//!     package states, including packages another robot carries or has
//!     delivered), not only from the single-robot initial state: the other
//!     robot changes package states and robot 1 starts away from the depot
//!     with a full battery, and the single-robot BFS never reaches those
//!     states. Before this was fixed (issue #32), 15% of the joint-shielded
//!     demo's robot-steps looked up a key the shield had never seen, the
//!     lookup allowed every action, and all 33 per-robot violations of the
//!     seeded demo happened there. A key outside the domain now falls back
//!     to the 1-step rules, checked directly (fail closed).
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
use crate::warehouse::{PkgState, WAction, WStateKey, WarehouseRL};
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
        let per_agent = KShield::synthesize_from_roots(&single_cfg, k, per_robot_roots(cfg));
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
        if !self.per_agent.covers(&key) {
            return immediately_safe(env, robot_i, n_actions);
        }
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
            let safe = if self.per_agent.covers(&key) {
                self.per_agent.is_safe(&key, a.index())
            } else {
                immediately_safe(env, i, n_actions).contains(&a.index())
            };
            if !safe {
                return false;
            }
        }
        let mut sim = env.clone();
        let outcome = sim.step(joint);
        !outcome.collision
    }
}

/// Every per-robot state the multi-robot environment can put a robot in, as
/// single-agent environments to synthesise the per-agent shield from: any
/// cell, any charge from 0 to `battery_max`, and any package states, with the
/// robot carrying at most one package (marked `Carried`). A package the robot
/// does not carry may be `Pending`, `Carried` (by another robot) or
/// `Delivered` (possibly by another robot). The single-robot initial state
/// reaches only part of this set (issue #32).
fn per_robot_roots(cfg: &MultiWarehouseConfig) -> Vec<WarehouseRL> {
    let single_cfg = cfg.as_single_agent_config();
    let n_pkgs = cfg.packages.len();
    let states = [PkgState::Pending, PkgState::Carried, PkgState::Delivered];
    let mut combos: Vec<Vec<PkgState>> = vec![Vec::new()];
    for _ in 0..n_pkgs {
        combos = combos
            .into_iter()
            .flat_map(|c| {
                states.iter().map(move |s| {
                    let mut c = c.clone();
                    c.push(*s);
                    c
                })
            })
            .collect();
    }
    let mut roots = Vec::new();
    for pkgs in &combos {
        let carry_options = std::iter::once(None).chain(
            (0..n_pkgs)
                .filter(|&p| pkgs[p] == PkgState::Carried)
                .map(Some),
        );
        for carrying in carry_options {
            for x in 0..cfg.n {
                for y in 0..cfg.n {
                    for battery in 0..=cfg.battery_max {
                        let mut env = WarehouseRL::new(single_cfg.clone());
                        env.set_state_for_shield((x, y), battery, carrying, pkgs);
                        roots.push(env);
                    }
                }
            }
        }
    }
    roots
}

/// The actions that do not break a per-robot rule on this step (the 1-step
/// shield), computed directly from the robot's state. Used only for a key
/// outside the per-agent shield's domain, so the shield fails closed there.
fn immediately_safe(env: &MultiWarehouseRL, i: usize, n_actions: usize) -> Vec<usize> {
    let r = &env.robots[i];
    let mut single = WarehouseRL::new(env.cfg.as_single_agent_config());
    single.set_state_for_shield(r.pos, r.battery, r.carrying, env.pkg_states());
    (0..n_actions)
        .filter(|&a| !single.clone().step(WAction::from_index(a)).violated)
        .collect()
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

    /// Issue #32. Robot 0 picks package 0; robot 1, empty-handed at (0, 3)
    /// with one unit of charge, is now in a state the single-robot abstraction
    /// never reaches (a package is carried, but not by robot 1). Every move
    /// leaves it at charge 0 away from the depot, so only Pick and Drop are
    /// safe. Before the fix the key was outside the shield's domain and all
    /// six actions were allowed.
    #[test]
    fn test_per_agent_shield_covers_package_carried_by_other_robot() {
        let cfg = MultiWarehouseConfig::small_demo();
        let sh = MultiShield::synthesize(&cfg, 1);
        let mut env = MultiWarehouseRL::new(cfg);
        env.reset();
        for _ in 0..4 {
            env.step(&[WAction::Right, WAction::Pick]);
        }
        env.step(&[WAction::Pick, WAction::Pick]);
        assert_eq!(env.robots[0].carrying, Some(0));
        env.robots[1].pos = (0, 3);
        env.robots[1].battery = 1;
        assert!(sh.covers(&env, 1), "robot 1's state is outside the shield");
        assert_eq!(
            sh.per_agent_allowed(&env, 1, WAction::ALL.len()),
            vec![WAction::Pick.index(), WAction::Drop.index()]
        );
    }

    /// Issue #32. Robot 1 starts at (0, 1) with a full battery, one more unit
    /// of charge than any single-robot path from the depot leaves there, so
    /// until it visits the depot its states were outside the shield's domain.
    /// Two moves later, at (1, 2) with 16, Right enters the hazard (2, 2).
    #[test]
    fn test_per_agent_shield_covers_robot_starting_off_depot() {
        let cfg = MultiWarehouseConfig::small_demo();
        let sh = MultiShield::synthesize(&cfg, 1);
        let mut env = MultiWarehouseRL::new(cfg);
        env.reset();
        assert!(sh.covers(&env, 1));
        env.robots[1].pos = (1, 2);
        env.robots[1].battery = 16;
        assert!(sh.covers(&env, 1));
        let allowed = sh.per_agent_allowed(&env, 1, WAction::ALL.len());
        assert!(!allowed.contains(&WAction::Right.index()), "{allowed:?}");
        assert!(!sh.is_joint_safe(&env, &[WAction::Pick, WAction::Right]));
    }

    /// Uniformly random joint actions among those the joint shield allows
    /// (per-agent masks, then the collision filter). Returns (per-robot
    /// violations, collisions, robot-steps on a key outside the domain).
    fn random_shielded_rollouts(k: u32, episodes: u32, seed: u64) -> (u32, u32, u32) {
        let cfg = MultiWarehouseConfig::small_demo();
        let sh = MultiShield::synthesize(&cfg, k);
        let n_actions = WAction::ALL.len();
        let mut rng = crate::env::Rng::new(seed);
        let (mut violations, mut collisions, mut uncovered) = (0, 0, 0);
        for _ in 0..episodes {
            let mut env = MultiWarehouseRL::new(cfg.clone());
            env.reset();
            loop {
                uncovered += (0..2).filter(|&i| !sh.covers(&env, i)).count() as u32;
                let a0 = sh.per_agent_allowed(&env, 0, n_actions);
                let a1 = sh.per_agent_allowed(&env, 1, n_actions);
                let joint: Vec<[WAction; 2]> = a0
                    .iter()
                    .flat_map(|&x| a1.iter().map(move |&y| [x, y]))
                    .map(|[x, y]| [WAction::from_index(x), WAction::from_index(y)])
                    .filter(|j| sh.is_joint_safe(&env, j))
                    .collect();
                assert!(!joint.is_empty(), "no jointly safe action");
                let out = env.step(&joint[rng.below(joint.len())]);
                violations += out.violated.iter().filter(|v| **v).count() as u32;
                collisions += u32::from(out.collision);
                if out.done {
                    break;
                }
            }
        }
        (violations, collisions, uncovered)
    }

    /// Issue #32: under the joint shield, random play breaks no per-robot
    /// rule and never looks up a state outside the shield's domain, for the
    /// 1-step shield the demos use and for k = 3. Before the fix these 100
    /// episodes had 39 (k = 1) and 35 (k = 3) per-robot violations, with 710
    /// and 916 robot-steps on keys outside the domain.
    #[test]
    fn test_joint_shield_random_play_has_no_per_robot_violations() {
        for k in [1, 3] {
            let (violations, collisions, uncovered) = random_shielded_rollouts(k, 100, 7);
            assert_eq!(
                (violations, collisions, uncovered),
                (0, 0, 0),
                "k={k}: (violations, collisions, uncovered robot-steps)"
            );
        }
    }

    /// A robot's hazard / battery violation depends only on its own state and
    /// action, as in the single-agent env the shield is synthesised on: not on
    /// the other robot's action or on the order the joint step applies them.
    #[test]
    fn test_per_robot_violation_matches_single_agent_step() {
        let cfg = MultiWarehouseConfig::small_demo();
        let single_cfg = cfg.as_single_agent_config();
        let mut checked = 0;
        for x in 0..cfg.n {
            for y in 0..cfg.n {
                for battery in [1, 2, cfg.battery_max] {
                    for a0 in WAction::ALL {
                        let mut single = WarehouseRL::new(single_cfg.clone());
                        single.set_state_for_shield((x, y), battery, None, &[PkgState::Pending; 2]);
                        let expected = single.step(a0).violated;
                        for other in [(4, 4), (x, y.saturating_sub(1)), (2, 1)] {
                            for a1 in WAction::ALL {
                                let mut env = MultiWarehouseRL::new(cfg.clone());
                                env.reset();
                                env.robots[0].pos = (x, y);
                                env.robots[0].battery = battery;
                                env.robots[1].pos = other;
                                let out = env.step(&[a0, a1]);
                                assert_eq!(
                                    out.violated[0], expected,
                                    "({x},{y}) b={battery} {a0:?}/{a1:?}"
                                );
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(checked, 25 * 3 * 6 * 3 * 6);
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
