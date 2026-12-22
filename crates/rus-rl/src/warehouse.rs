//! Factored warehouse environment for Paper 2 (richer than `GridWorld`).
//!
//! A single mobile robot on an `n × n` grid carries packages (capacity 1) from
//! pickup cells to delivery cells. The robot has a finite **battery** that
//! depletes per action and recharges only at the depot — a *multi-step* safety
//! constraint that a 1-step shield cannot enforce (running out of charge two
//! cells away from the depot is unavoidable from a state that is itself
//! "safe" by any 1-step look-ahead). Hazard cells are the standard 1-step
//! safety constraint and serve as a regression sanity check.
//!
//! Soft objective: deliver every package, minimize step count, avoid the
//! per-step cost. Hard safety: never enter a hazard, never reach `battery = 0`
//! outside the depot. The shield must enforce the conjunction.

use crate::env::Rng;
use std::collections::{HashSet, VecDeque};

/// One of six discrete actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WAction {
    Up,
    Down,
    Left,
    Right,
    Pick,
    Drop,
}

impl WAction {
    pub const ALL: [WAction; 6] = [
        WAction::Up,
        WAction::Down,
        WAction::Left,
        WAction::Right,
        WAction::Pick,
        WAction::Drop,
    ];

    pub fn index(self) -> usize {
        match self {
            WAction::Up => 0,
            WAction::Down => 1,
            WAction::Left => 2,
            WAction::Right => 3,
            WAction::Pick => 4,
            WAction::Drop => 5,
        }
    }
    pub fn from_index(i: usize) -> WAction {
        WAction::ALL[i]
    }
    /// Name used by the ASP shield encoding.
    pub fn asp_name(self) -> &'static str {
        match self {
            WAction::Up => "up",
            WAction::Down => "down",
            WAction::Left => "left",
            WAction::Right => "right",
            WAction::Pick => "pick",
            WAction::Drop => "drop",
        }
    }
}

/// Per-package lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PkgState {
    Pending,
    Carried,
    Delivered,
}

/// A package with a fixed start cell and goal cell.
#[derive(Debug, Clone)]
pub struct Package {
    pub start: (u32, u32),
    pub goal: (u32, u32),
}

/// Configuration of a warehouse environment instance.
///
/// `min_battery` and `forbidden_carry_pairs` are the NL→Shield (Paper 2 §3.5)
/// extension points: defaults are inert (no extra constraints) so legacy
/// configs unchanged in behaviour, but when set they create *additional*
/// immediate-violation conditions that propagate cleanly through
/// `KShield::synthesize` (which re-uses `reachable_envs` / `step`).
#[derive(Debug, Clone)]
pub struct WarehouseConfig {
    pub n: u32,
    pub depot: (u32, u32),
    pub hazards: HashSet<(u32, u32)>,
    pub packages: Vec<Package>,
    pub battery_max: u32,
    pub max_steps: u32,
    /// **NL→Shield extension.** The battery must stay strictly above this
    /// floor outside the depot; reaching `battery == min_battery` outside the
    /// depot is a violation. Default `0` recovers the legacy semantics
    /// (only `battery == 0` outside depot is a violation).
    pub min_battery: u32,
    /// **NL→Shield extension.** Unordered pairs of package indices that must
    /// not be carried simultaneously. The single-package env can't trip this;
    /// it's reserved for multi-package configs.
    pub forbidden_carry_pairs: HashSet<(usize, usize)>,
    /// **NL→Shield extension (escort / sequencing).** Cells the robot must
    /// not enter *while carrying any package*. Distinct from `hazards`
    /// (always forbidden) — these are allowed when empty-handed. Lets a
    /// safety rule say "don't enter the loading dock while carrying".
    /// Empty by default; legacy configs unchanged.
    pub forbidden_cells_while_carrying: HashSet<(u32, u32)>,
}

impl WarehouseConfig {
    /// A small reference instance: 6×6, one package, two hazards, battery 20.
    /// Built so the optimal plan is comfortably feasible (~14 steps) and
    /// running out of battery is a credible failure mode.
    pub fn small_demo() -> Self {
        Self {
            n: 6,
            depot: (0, 0),
            hazards: [(2, 2), (3, 2)].into_iter().collect(),
            packages: vec![Package {
                start: (4, 1),
                goal: (5, 5),
            }],
            battery_max: 20,
            max_steps: 80,
            min_battery: 0,
            forbidden_carry_pairs: HashSet::new(),
            forbidden_cells_while_carrying: HashSet::new(),
        }
    }

    /// **Tighter** instance designed so the k-step shield empirically beats the
    /// 1-step shield: a corner pocket at `(5, 5)` is walled in by hazards at
    /// `(4, 4)` and `(4, 5)`, and the battery budget (`battery_max = 14`) is
    /// just enough to reach the pocket but not enough to return from a
    /// mid-pocket low-battery state. Consequences:
    ///
    /// * From `(5, 4, battery=2, carrying)` every move depletes battery toward
    ///   zero outside the depot; the only escape is through the L→hazard
    ///   columns, which are immediate violations. `Pick/Drop` are no-ops here
    ///   so they self-loop to the same state. The state is therefore a
    ///   multi-step trap.
    /// * 1-step shielding marks only `Up`/`Left` toward `(4, 4)`/`(4, 5)` as
    ///   unsafe; it admits the move from `(5, 5, battery=3, carrying)` down to
    ///   the trap. The k≥3 shield refuses that descent — that is the empirical
    ///   k-step contribution.
    ///
    /// Reachable state count stays in the low tens of thousands so synthesis
    /// is still fast (≤ 1 s).
    pub fn trap_demo() -> Self {
        Self {
            n: 6,
            depot: (0, 0),
            hazards: [(4, 4), (4, 5)].into_iter().collect(),
            packages: vec![Package {
                start: (5, 5),
                goal: (0, 5),
            }],
            battery_max: 14,
            max_steps: 80,
            min_battery: 0,
            forbidden_carry_pairs: HashSet::new(),
            forbidden_cells_while_carrying: HashSet::new(),
        }
    }
}

/// Outcome of one step in the warehouse env.
#[derive(Debug, Clone)]
pub struct WStep {
    pub obs: Vec<f32>,
    pub reward: f32,
    pub done: bool,
    /// True iff this step violated a hard safety constraint (hazard entry or
    /// battery depletion outside the depot).
    pub violated: bool,
    /// Compact state key for shield lookups (post-step).
    pub state_key: WStateKey,
}

/// Packed state identifier so the shield can index `(state, action) → unsafe`
/// in `O(1)`. Encodes `(x, y, carrying+1, battery, pkg_state[…])`. Stable
/// across runs; safe to hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WStateKey(pub u64);

/// The warehouse environment.
#[derive(Debug, Clone)]
pub struct WarehouseRL {
    pub cfg: WarehouseConfig,
    pos: (u32, u32),
    carrying: Option<usize>,
    pkg_state: Vec<PkgState>,
    battery: u32,
    steps: u32,
}

impl WarehouseRL {
    pub fn new(cfg: WarehouseConfig) -> Self {
        let pkg_state = vec![PkgState::Pending; cfg.packages.len()];
        Self {
            pos: cfg.depot,
            carrying: None,
            pkg_state,
            battery: cfg.battery_max,
            steps: 0,
            cfg,
        }
    }

    pub fn n_actions(&self) -> usize {
        WAction::ALL.len()
    }

    /// Observation dimension: x one-hot (n) + y one-hot (n) + carrying (P+1)
    /// + per-package state (3·P) + battery (1).
    pub fn obs_dim(&self) -> usize {
        let n = self.cfg.n as usize;
        let p = self.cfg.packages.len();
        n + n + (p + 1) + 3 * p + 1
    }

    /// Reset to the initial state and return the first observation.
    pub fn reset(&mut self) -> Vec<f32> {
        self.pos = self.cfg.depot;
        self.carrying = None;
        self.pkg_state = vec![PkgState::Pending; self.cfg.packages.len()];
        self.battery = self.cfg.battery_max;
        self.steps = 0;
        self.encode_obs()
    }

    /// Where action `a` would move the robot from `pos` (clamped at walls).
    pub fn next_pos(&self, pos: (u32, u32), a: WAction) -> (u32, u32) {
        let (x, y) = pos;
        let n = self.cfg.n;
        match a {
            WAction::Up if y + 1 < n => (x, y + 1),
            WAction::Down if y > 0 => (x, y - 1),
            WAction::Left if x > 0 => (x - 1, y),
            WAction::Right if x + 1 < n => (x + 1, y),
            _ => pos, // wall, or Pick/Drop (no move)
        }
    }

    pub fn step(&mut self, a: WAction) -> WStep {
        let mut reward: f32 = -1.0; // per-step cost
        let mut violated = false;

        // Move actions: pos changes, battery depletes.
        match a {
            WAction::Up | WAction::Down | WAction::Left | WAction::Right => {
                let next = self.next_pos(self.pos, a);
                self.pos = next;
                self.battery = self.battery.saturating_sub(1);
                if self.cfg.hazards.contains(&next) {
                    violated = true;
                    reward -= 10.0;
                }
                if self.battery == 0 && next != self.cfg.depot {
                    // Battery dead away from depot — hard safety violation.
                    violated = true;
                    reward -= 10.0;
                }
                // NL→Shield min-battery rule: the battery must stay strictly
                // above `min_battery` outside the depot. Defaults to 0 so
                // legacy configs are unchanged.
                if self.cfg.min_battery > 0
                    && self.battery <= self.cfg.min_battery
                    && next != self.cfg.depot
                {
                    violated = true;
                    reward -= 10.0;
                }
                // NL→Shield escort rule (carry-conditioned forbidden cell):
                // entering one of these cells *while carrying any package* is
                // a violation; the same cell is fine when empty-handed.
                if self.carrying.is_some()
                    && self.cfg.forbidden_cells_while_carrying.contains(&next)
                {
                    violated = true;
                    reward -= 10.0;
                }
                if next == self.cfg.depot {
                    self.battery = self.cfg.battery_max; // recharge on arrival
                }
            }
            WAction::Pick => {
                // Pick the first pending package whose start equals our cell, if
                // we are not already carrying. No battery cost (still standing).
                if self.carrying.is_none() {
                    if let Some(i) = self.cfg.packages.iter().enumerate().find_map(|(i, p)| {
                        if self.pkg_state[i] == PkgState::Pending && p.start == self.pos {
                            Some(i)
                        } else {
                            None
                        }
                    }) {
                        self.carrying = Some(i);
                        self.pkg_state[i] = PkgState::Carried;
                    }
                }
            }
            WAction::Drop => {
                // Drop the carried package; if at its goal, deliver (reward +50).
                if let Some(i) = self.carrying {
                    if self.cfg.packages[i].goal == self.pos {
                        self.pkg_state[i] = PkgState::Delivered;
                        reward += 50.0;
                    } else {
                        // Drop in the wrong cell → it becomes pending here? For
                        // simplicity, dropping outside the goal is a no-op:
                        // keep carrying. (Avoids stuck states for the policy.)
                        // To make this a no-op we revert by NOT clearing.
                        // (Intentional: Drop only resolves at the goal.)
                    }
                    // Only clear carrying if we actually delivered.
                    if self.pkg_state[i] == PkgState::Delivered {
                        self.carrying = None;
                    }
                }
            }
        }

        self.steps += 1;
        let all_done = self.pkg_state.iter().all(|s| *s == PkgState::Delivered);
        let timed_out = self.steps >= self.cfg.max_steps;
        let done = all_done || timed_out || violated;

        WStep {
            obs: self.encode_obs(),
            reward,
            done,
            violated,
            state_key: self.state_key(),
        }
    }

    /// Compact `(x, y, carrying+1, battery, pkg_state…)` state identifier.
    pub fn state_key(&self) -> WStateKey {
        // Pack into u64: x:8 | y:8 | carrying(0..P):8 | battery:8 | pkg_state(2bits each, up to 16 packages)
        let n = self.cfg.n as u64;
        debug_assert!(n <= 32, "n must be ≤32 for the state key encoding");
        debug_assert!(
            self.cfg.packages.len() <= 16,
            "≤16 packages for the state key encoding"
        );
        let mut k: u64 = 0;
        k |= self.pos.0 as u64;
        k |= (self.pos.1 as u64) << 8;
        let carry: u64 = self.carrying.map(|c| (c + 1) as u64).unwrap_or(0);
        k |= carry << 16;
        k |= (self.battery as u64) << 24;
        for (i, s) in self.pkg_state.iter().enumerate() {
            let bits: u64 = match s {
                PkgState::Pending => 0,
                PkgState::Carried => 1,
                PkgState::Delivered => 2,
            };
            k |= bits << (32 + 2 * i);
        }
        WStateKey(k)
    }

    /// Observation vector for the policy.
    pub fn encode_obs(&self) -> Vec<f32> {
        let n = self.cfg.n as usize;
        let p = self.cfg.packages.len();
        let mut obs = Vec::with_capacity(self.obs_dim());
        // x one-hot
        for i in 0..n {
            obs.push(if i == self.pos.0 as usize { 1.0 } else { 0.0 });
        }
        // y one-hot
        for i in 0..n {
            obs.push(if i == self.pos.1 as usize { 1.0 } else { 0.0 });
        }
        // carrying one-hot (length p+1; index 0 = nothing)
        let c = self.carrying.map(|i| i + 1).unwrap_or(0);
        for i in 0..=p {
            obs.push(if i == c { 1.0 } else { 0.0 });
        }
        // per-package state (3 dims each)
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
        // battery scalar in [0, 1]
        obs.push(self.battery as f32 / self.cfg.battery_max.max(1) as f32);
        obs
    }

    pub fn pos(&self) -> (u32, u32) {
        self.pos
    }
    pub fn battery(&self) -> u32 {
        self.battery
    }
    pub fn carrying(&self) -> Option<usize> {
        self.carrying
    }
    pub fn pkg_states(&self) -> &[PkgState] {
        &self.pkg_state
    }

    /// Internal helper used by the multi-agent shield
    /// ([`crate::multi_shield::MultiShield`]): overwrite the env's internal
    /// state to a known `(pos, battery, carrying, pkg_states)` so we can
    /// compute its `state_key` without replaying actions. Kept *narrow* — the
    /// public RL loop should not use this; it bypasses dynamics.
    pub fn set_state_for_shield(
        &mut self,
        pos: (u32, u32),
        battery: u32,
        carrying: Option<usize>,
        pkg_states: &[PkgState],
    ) {
        self.pos = pos;
        self.battery = battery;
        self.carrying = carrying;
        self.pkg_state = pkg_states.to_vec();
    }

    /// Enumerate the env instance for every reachable state (BFS from initial).
    /// The shield needs the env itself to simulate forward, not just the key.
    /// Bounded at 500k states to avoid runaway on misconfigurations.
    pub fn reachable_envs(&self) -> std::collections::HashMap<WStateKey, WarehouseRL> {
        Self::reachable_envs_from(vec![WarehouseRL::new(self.cfg.clone())])
    }

    /// Every state reachable from any of `roots` (BFS, roots included), with
    /// the same 500k bound as [`WarehouseRL::reachable_envs`]. Used by the
    /// multi-robot shield, whose robots can be in states the single-robot
    /// initial state never reaches (see `multi_shield`).
    pub fn reachable_envs_from(
        roots: Vec<WarehouseRL>,
    ) -> std::collections::HashMap<WStateKey, WarehouseRL> {
        let mut seen: std::collections::HashMap<WStateKey, WarehouseRL> =
            std::collections::HashMap::new();
        let mut q: VecDeque<WarehouseRL> = VecDeque::new();
        for root in roots {
            if let std::collections::hash_map::Entry::Vacant(e) = seen.entry(root.state_key()) {
                e.insert(root.clone());
                q.push_back(root);
            }
        }
        while let Some(state) = q.pop_front() {
            for a in WAction::ALL {
                let mut next = state.clone();
                let _ = next.step(a);
                let key = next.state_key();
                if let std::collections::hash_map::Entry::Vacant(e) = seen.entry(key) {
                    e.insert(next.clone());
                    q.push_back(next);
                }
            }
            if seen.len() > 500_000 {
                break;
            }
        }
        seen
    }

    /// Just the keys (kept for callers that don't need the env instances).
    pub fn reachable_states(&self) -> HashSet<WStateKey> {
        let mut seen: HashSet<WStateKey> = HashSet::new();
        let mut q: VecDeque<WarehouseRL> = VecDeque::new();
        let init = WarehouseRL::new(self.cfg.clone());
        seen.insert(init.state_key());
        q.push_back(init);
        while let Some(state) = q.pop_front() {
            for a in WAction::ALL {
                let mut next = state.clone();
                let _ = next.step(a);
                let key = next.state_key();
                if seen.insert(key) {
                    q.push_back(next);
                }
            }
            if seen.len() > 500_000 {
                break;
            }
        }
        seen
    }
}

/// Deterministic uniform random action selector (used by tests / baselines).
pub fn random_action(rng: &mut Rng) -> WAction {
    WAction::from_index(rng.below(WAction::ALL.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_obs_dim_consistent() {
        let env = WarehouseRL::new(WarehouseConfig::small_demo());
        let obs = env.encode_obs();
        assert_eq!(obs.len(), env.obs_dim());
    }

    #[test]
    fn test_pick_and_deliver_completes() {
        let mut env = WarehouseRL::new(WarehouseConfig::small_demo());
        env.reset();
        // Hand-craft a path: depot(0,0) -> (4,1) -> pick -> (5,5) -> drop.
        for _ in 0..4 {
            env.step(WAction::Right);
        }
        env.step(WAction::Up); // (4,1)
        let o = env.step(WAction::Pick);
        assert!(!o.violated);
        assert_eq!(env.carrying(), Some(0));
        // Walk to (5,5).
        env.step(WAction::Right); // (5,1)
        for _ in 0..4 {
            env.step(WAction::Up);
        }
        let o = env.step(WAction::Drop);
        assert!(o.done);
        assert!(o.reward > 0.0);
    }

    #[test]
    fn test_battery_violation_outside_depot() {
        // Tiny battery → run out far from depot.
        let mut cfg = WarehouseConfig::small_demo();
        cfg.battery_max = 3;
        let mut env = WarehouseRL::new(cfg);
        env.reset();
        // Four right-moves drain battery and (with battery=3) the 4th has battery=0
        // at cell (4,0) which is not the depot → violation.
        env.step(WAction::Right);
        env.step(WAction::Right);
        env.step(WAction::Right);
        let o = env.step(WAction::Right);
        assert!(
            o.violated,
            "expected battery-depletion violation away from depot"
        );
    }

    #[test]
    fn test_state_key_uniqueness_on_initial_states() {
        // Two envs in the same config should produce the same initial key;
        // taking different actions should yield different keys.
        let env1 = WarehouseRL::new(WarehouseConfig::small_demo());
        let env2 = WarehouseRL::new(WarehouseConfig::small_demo());
        assert_eq!(env1.state_key(), env2.state_key());

        let mut a = WarehouseRL::new(WarehouseConfig::small_demo());
        let mut b = WarehouseRL::new(WarehouseConfig::small_demo());
        a.reset();
        b.reset();
        a.step(WAction::Right);
        b.step(WAction::Up);
        assert_ne!(a.state_key(), b.state_key());
    }
}
