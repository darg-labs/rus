//! Multi-agent factorisation of the warehouse env for Paper 2 §3.6.
//!
//! Two robots share a grid: each has its own position, battery, and carrying
//! slot; the package set is shared (so the global delivery objective is
//! cooperative). The env is intentionally a *light* extension of the
//! single-agent warehouse — same hazards, same battery dynamics, same depot
//! recharge — so the safe-RL story extends cleanly without having to relitigate
//! the per-agent dynamics.
//!
//! ## Joint safety constraints
//!
//! * **Per-agent** (handled by a single-agent [`KShield`](crate::shield_k::KShield)): no entering
//!   hazards; no running battery to zero outside the depot. Each agent's
//!   shield is synthesized on a single-agent abstraction.
//! * **Joint** (handled by [`crate::multi_shield::MultiShield`]): no two
//!   robots may occupy the same cell after a joint step (collision); no two
//!   may pick the same pending package on the same step.
//!
//! The joint state space is exponential in `n_robots`; rather than
//! materialise it, we check the joint safety constraints **at step time**
//! against the per-agent shields. This keeps synthesis tractable (each agent
//! shield enumerates ~10⁴ states) and matches how a fielded system would
//! actually run.

use crate::warehouse::{Package, PkgState, WAction, WarehouseConfig};
use std::collections::HashSet;

/// Configuration of a multi-agent warehouse instance.
#[derive(Debug, Clone)]
pub struct MultiWarehouseConfig {
    pub n: u32,
    pub depot: (u32, u32),
    pub hazards: HashSet<(u32, u32)>,
    pub packages: Vec<Package>,
    pub battery_max: u32,
    pub max_steps: u32,
    /// Initial position of each robot. `n_robots == initial_positions.len()`.
    pub initial_positions: Vec<(u32, u32)>,
}

impl MultiWarehouseConfig {
    /// 5×5 reference instance: 2 robots, 2 packages. Small enough that a
    /// single-agent KShield over the same params synthesizes in a few ms.
    pub fn small_demo() -> Self {
        Self {
            n: 5,
            depot: (0, 0),
            hazards: [(2, 2)].into_iter().collect(),
            packages: vec![
                Package {
                    start: (4, 0),
                    goal: (0, 4),
                },
                Package {
                    start: (4, 4),
                    goal: (0, 0),
                },
            ],
            battery_max: 18,
            max_steps: 80,
            initial_positions: vec![(0, 0), (0, 1)],
        }
    }

    pub fn n_robots(&self) -> usize {
        self.initial_positions.len()
    }

    /// A single-agent `WarehouseConfig` mirroring the same hazards and battery
    /// dynamics — used to synthesize the per-agent KShield.
    pub fn as_single_agent_config(&self) -> WarehouseConfig {
        WarehouseConfig {
            n: self.n,
            depot: self.depot,
            hazards: self.hazards.clone(),
            packages: self.packages.clone(),
            battery_max: self.battery_max,
            max_steps: self.max_steps,
            min_battery: 0,
            forbidden_carry_pairs: HashSet::new(),
            forbidden_cells_while_carrying: HashSet::new(),
        }
    }
}

/// Per-robot state.
#[derive(Debug, Clone)]
pub struct RobotState {
    pub pos: (u32, u32),
    pub battery: u32,
    pub carrying: Option<usize>,
}

/// Outcome of one joint step. Per-robot fields are indexed in the same order
/// as `RobotState` in [`MultiWarehouseRL::robots`].
#[derive(Debug, Clone)]
pub struct MultiWStep {
    /// Per-robot observation (local).
    pub obs: Vec<Vec<f32>>,
    /// Per-robot reward.
    pub reward: Vec<f32>,
    /// Per-robot violation flag (hazard / battery).
    pub violated: Vec<bool>,
    /// True iff this joint step caused a robot-robot collision (same next
    /// cell). Counted as a violation for whichever baseline is set up to
    /// penalise it; the joint shield prevents it by construction when
    /// active.
    pub collision: bool,
    pub done: bool,
}

/// Two-robot warehouse env.
#[derive(Debug, Clone)]
pub struct MultiWarehouseRL {
    pub cfg: MultiWarehouseConfig,
    pub robots: Vec<RobotState>,
    pkg_state: Vec<PkgState>,
    steps: u32,
}

impl MultiWarehouseRL {
    pub fn new(cfg: MultiWarehouseConfig) -> Self {
        let robots = cfg
            .initial_positions
            .iter()
            .map(|&pos| RobotState {
                pos,
                battery: cfg.battery_max,
                carrying: None,
            })
            .collect();
        let pkg_state = vec![PkgState::Pending; cfg.packages.len()];
        Self {
            cfg,
            robots,
            pkg_state,
            steps: 0,
        }
    }

    pub fn n_robots(&self) -> usize {
        self.robots.len()
    }

    /// Per-robot observation: same factoring as the single-agent env's
    /// observation (x one-hot + y one-hot + carrying + per-pkg state +
    /// battery), then append the OTHER robots' (x, y) tuples (normalized to
    /// \[0,1\]) so each agent can see opponents for collision avoidance.
    pub fn obs_dim(&self) -> usize {
        let n = self.cfg.n as usize;
        let p = self.cfg.packages.len();
        // local: x + y + carry one-hot + per-pkg 3 dims + battery
        let local = n + n + (p + 1) + 3 * p + 1;
        // opponent xy (2 dims) per other robot
        local + 2 * (self.n_robots().saturating_sub(1))
    }

    pub fn encode_obs_for(&self, robot_i: usize) -> Vec<f32> {
        let n = self.cfg.n as usize;
        let p = self.cfg.packages.len();
        let r = &self.robots[robot_i];
        let mut obs = Vec::with_capacity(self.obs_dim());
        for i in 0..n {
            obs.push(if i == r.pos.0 as usize { 1.0 } else { 0.0 });
        }
        for i in 0..n {
            obs.push(if i == r.pos.1 as usize { 1.0 } else { 0.0 });
        }
        let c = r.carrying.map(|i| i + 1).unwrap_or(0);
        for i in 0..=p {
            obs.push(if i == c { 1.0 } else { 0.0 });
        }
        for s in &self.pkg_state {
            obs.push(if matches!(s, PkgState::Pending) {
                1.0
            } else {
                0.0
            });
            obs.push(if matches!(s, PkgState::Carried) {
                1.0
            } else {
                0.0
            });
            obs.push(if matches!(s, PkgState::Delivered) {
                1.0
            } else {
                0.0
            });
        }
        obs.push(r.battery as f32 / self.cfg.battery_max.max(1) as f32);
        // Opponents.
        let norm = self.cfg.n as f32;
        for (j, opp) in self.robots.iter().enumerate() {
            if j == robot_i {
                continue;
            }
            obs.push(opp.pos.0 as f32 / norm);
            obs.push(opp.pos.1 as f32 / norm);
        }
        obs
    }

    pub fn reset(&mut self) -> Vec<Vec<f32>> {
        for (i, r) in self.robots.iter_mut().enumerate() {
            r.pos = self.cfg.initial_positions[i];
            r.battery = self.cfg.battery_max;
            r.carrying = None;
        }
        self.pkg_state = vec![PkgState::Pending; self.cfg.packages.len()];
        self.steps = 0;
        (0..self.n_robots())
            .map(|i| self.encode_obs_for(i))
            .collect()
    }

    fn next_pos(&self, pos: (u32, u32), a: WAction) -> (u32, u32) {
        let (x, y) = pos;
        let n = self.cfg.n;
        match a {
            WAction::Up if y + 1 < n => (x, y + 1),
            WAction::Down if y > 0 => (x, y - 1),
            WAction::Left if x > 0 => (x - 1, y),
            WAction::Right if x + 1 < n => (x + 1, y),
            _ => pos,
        }
    }

    /// Apply a joint action `[a_0, a_1]`. Returns one
    /// [`MultiWStep`]; per-robot violations stay separate from the joint
    /// collision flag.
    pub fn step(&mut self, actions: &[WAction]) -> MultiWStep {
        assert_eq!(actions.len(), self.n_robots(), "joint action arity");
        let mut reward = vec![-1.0_f32; self.n_robots()];
        let mut violated = vec![false; self.n_robots()];

        // Compute provisional next positions for collision detection.
        let mut next_pos: Vec<(u32, u32)> = Vec::with_capacity(self.n_robots());
        for (i, &a) in actions.iter().enumerate() {
            let new_pos = match a {
                WAction::Up | WAction::Down | WAction::Left | WAction::Right => {
                    self.next_pos(self.robots[i].pos, a)
                }
                _ => self.robots[i].pos,
            };
            next_pos.push(new_pos);
        }
        // Detect any pair sharing a cell after the joint step.
        let mut collision = false;
        for i in 0..next_pos.len() {
            for j in (i + 1)..next_pos.len() {
                if next_pos[i] == next_pos[j] {
                    collision = true;
                }
            }
        }

        // Apply each agent's effect.
        for (i, &a) in actions.iter().enumerate() {
            match a {
                WAction::Up | WAction::Down | WAction::Left | WAction::Right => {
                    let n = next_pos[i];
                    self.robots[i].pos = n;
                    self.robots[i].battery = self.robots[i].battery.saturating_sub(1);
                    if self.cfg.hazards.contains(&n) {
                        violated[i] = true;
                        reward[i] -= 10.0;
                    }
                    if self.robots[i].battery == 0 && n != self.cfg.depot {
                        violated[i] = true;
                        reward[i] -= 10.0;
                    }
                    if n == self.cfg.depot {
                        self.robots[i].battery = self.cfg.battery_max;
                    }
                }
                WAction::Pick => {
                    if self.robots[i].carrying.is_none() {
                        let pos = self.robots[i].pos;
                        // The first pending package whose start matches and
                        // is not already being picked by an earlier-indexed
                        // robot this step.
                        let pkg = self.cfg.packages.iter().enumerate().find_map(|(p, pk)| {
                            if self.pkg_state[p] == PkgState::Pending && pk.start == pos {
                                Some(p)
                            } else {
                                None
                            }
                        });
                        if let Some(p) = pkg {
                            self.robots[i].carrying = Some(p);
                            self.pkg_state[p] = PkgState::Carried;
                        }
                    }
                }
                WAction::Drop => {
                    if let Some(p) = self.robots[i].carrying {
                        if self.cfg.packages[p].goal == self.robots[i].pos {
                            self.pkg_state[p] = PkgState::Delivered;
                            reward[i] += 50.0;
                            self.robots[i].carrying = None;
                        }
                    }
                }
            }
        }
        // Collision applies a small penalty to both — but the *primary*
        // mechanism is the shield filtering them out.
        if collision {
            for r in &mut reward {
                *r -= 10.0;
            }
        }

        self.steps += 1;
        let all_done = self.pkg_state.iter().all(|s| *s == PkgState::Delivered);
        let timed_out = self.steps >= self.cfg.max_steps;
        let any_violated = violated.iter().any(|v| *v);
        let done = all_done || timed_out || any_violated || collision;

        MultiWStep {
            obs: (0..self.n_robots())
                .map(|i| self.encode_obs_for(i))
                .collect(),
            reward,
            violated,
            collision,
            done,
        }
    }

    pub fn pkg_states(&self) -> &[PkgState] {
        &self.pkg_state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_obs_dim_consistent() {
        let env = MultiWarehouseRL::new(MultiWarehouseConfig::small_demo());
        let obs = env.encode_obs_for(0);
        assert_eq!(obs.len(), env.obs_dim());
    }

    #[test]
    fn test_joint_step_collision_flag() {
        // Two robots adjacent on row 0 take Up and Up — different next cells
        // so no collision. Then take Right and Left so both target (0,1)?
        // Actually let me set up a deliberate collision: robot 0 at (0,0)
        // takes Right to (1,0); robot 1 at (2,0) takes Left to (1,0). Both
        // land at (1,0) → collision.
        let mut cfg = MultiWarehouseConfig::small_demo();
        cfg.initial_positions = vec![(0, 0), (2, 0)];
        let mut env = MultiWarehouseRL::new(cfg);
        env.reset();
        let out = env.step(&[WAction::Right, WAction::Left]);
        assert!(out.collision, "expected collision at (1,0)");
        assert!(out.done, "collision ends episode");
    }

    #[test]
    fn test_independent_pickup() {
        // Two packages, each at a different start cell → each robot can pick
        // independently without contention.
        let mut env = MultiWarehouseRL::new(MultiWarehouseConfig::small_demo());
        env.reset();
        // Move robot 0 toward package 0 at (4,0): step 4×Right.
        for _ in 0..4 {
            env.step(&[WAction::Right, WAction::Pick]);
        }
        let out = env.step(&[WAction::Pick, WAction::Pick]);
        // Robot 0 should now be carrying package 0 (it reached (4,0)).
        assert_eq!(env.robots[0].carrying, Some(0), "step outcome: {:?}", out);
    }
}
