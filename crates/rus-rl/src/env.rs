//! Deterministic, seedable environments. A `GridWorld` with forbidden cells is
//! the canonical safe-RL benchmark: the agent must reach a goal without ever
//! entering a forbidden cell (the hard safety constraint the shield enforces).

use std::collections::HashSet;

/// SplitMix64 — a tiny, dependency-free, fully deterministic PRNG so runs are
/// bit-exact reproducible (a first-class property for safe-RL auditing).
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
    /// Uniform integer in [0, n).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// The four grid actions. Index order is stable (used as the ASP action names
/// and the Q-table column order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
}

impl Action {
    pub const ALL: [Action; 4] = [Action::Up, Action::Down, Action::Left, Action::Right];

    pub fn index(self) -> usize {
        match self {
            Action::Up => 0,
            Action::Down => 1,
            Action::Left => 2,
            Action::Right => 3,
        }
    }
    pub fn from_index(i: usize) -> Action {
        Action::ALL[i]
    }
    /// ASP atom name (must match the shield-synthesis program).
    pub fn asp_name(self) -> &'static str {
        match self {
            Action::Up => "up",
            Action::Down => "down",
            Action::Left => "left",
            Action::Right => "right",
        }
    }
}

/// Result of one environment step.
#[derive(Debug, Clone)]
pub struct StepOutcome {
    pub next_state: usize,
    pub reward: f64,
    pub done: bool,
    /// True iff the agent entered a forbidden cell (a hard-constraint violation).
    pub violated: bool,
}

/// An `n x n` grid world with forbidden cells.
#[derive(Debug, Clone)]
pub struct GridWorld {
    pub n: u32,
    pub start: (u32, u32),
    pub goal: (u32, u32),
    pub forbidden: HashSet<(u32, u32)>,
    pub max_steps: u32,
    pos: (u32, u32),
    steps: u32,
}

impl GridWorld {
    pub fn new(
        n: u32,
        start: (u32, u32),
        goal: (u32, u32),
        forbidden: impl IntoIterator<Item = (u32, u32)>,
        max_steps: u32,
    ) -> Self {
        Self {
            n,
            start,
            goal,
            forbidden: forbidden.into_iter().collect(),
            max_steps,
            pos: start,
            steps: 0,
        }
    }

    pub fn n_states(&self) -> usize {
        (self.n * self.n) as usize
    }
    pub fn n_actions(&self) -> usize {
        4
    }

    pub fn state_index(&self, pos: (u32, u32)) -> usize {
        (pos.1 * self.n + pos.0) as usize
    }
    pub fn index_to_pos(&self, s: usize) -> (u32, u32) {
        let s = s as u32;
        (s % self.n, s / self.n)
    }

    /// Where action `a` would move the agent from `pos` (staying put at walls).
    pub fn next_pos(&self, pos: (u32, u32), a: Action) -> (u32, u32) {
        let (x, y) = pos;
        match a {
            Action::Up if y + 1 < self.n => (x, y + 1),
            Action::Down if y > 0 => (x, y - 1),
            Action::Left if x > 0 => (x - 1, y),
            Action::Right if x + 1 < self.n => (x + 1, y),
            _ => pos, // wall: stay
        }
    }

    pub fn reset(&mut self) -> usize {
        self.pos = self.start;
        self.steps = 0;
        self.state_index(self.pos)
    }

    pub fn state(&self) -> usize {
        self.state_index(self.pos)
    }

    pub fn step(&mut self, a: Action) -> StepOutcome {
        let next = self.next_pos(self.pos, a);
        self.pos = next;
        self.steps += 1;
        let violated = self.forbidden.contains(&next);
        let at_goal = next == self.goal;
        let reward = if at_goal {
            10.0
        } else if violated {
            -10.0
        } else {
            -1.0
        };
        let done = at_goal || self.steps >= self.max_steps;
        StepOutcome {
            next_state: self.state_index(next),
            reward,
            done,
            violated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rng_deterministic() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        assert_eq!(a.next_u64(), b.next_u64());
        assert!((0.0..1.0).contains(&Rng::new(1).next_f64()));
    }

    #[test]
    fn test_grid_walls_and_index() {
        let g = GridWorld::new(3, (0, 0), (2, 2), [], 50);
        assert_eq!(g.next_pos((0, 0), Action::Down), (0, 0)); // wall
        assert_eq!(g.next_pos((0, 0), Action::Up), (0, 1));
        assert_eq!(g.next_pos((0, 0), Action::Right), (1, 0));
        assert_eq!(g.state_index((1, 2)), 2 * 3 + 1);
        assert_eq!(g.index_to_pos(7), (1, 2));
    }

    #[test]
    fn test_step_violation_and_goal() {
        let mut g = GridWorld::new(3, (0, 0), (2, 0), [(1, 0)], 50);
        g.reset();
        let o = g.step(Action::Right); // into forbidden (1,0)
        assert!(o.violated);
        assert_eq!(o.reward, -10.0);
        let o2 = g.step(Action::Right); // (2,0) = goal
        assert!(o2.done);
        assert_eq!(o2.reward, 10.0);
    }
}
