//! Safety-Gymnasium–style PointCircle CMDP (Paper 2 §3.7 / §4.6).
//!
//! ## Scope and honest approximation
//!
//! The original Safety-Gymnasium `SafetyPointCircle1` task (Ji et al., NeurIPS
//! 2023) is a continuous-action MuJoCo env where a point mass navigates a 2D
//! plane toward a goal while a circular cost region penalises proximity. The
//! standard published baselines (PPO, PPO-Lagrangian, CPO from
//! omnisafe / Safety-Gymnasium) report cumulative reward and cost on
//! ~10⁶ env steps.
//!
//! We implement a **native Rust discrete-action analogue** so the existing
//! `Ppo`, `PpoLagrangian`, and `Cpo` agents work without a Python /
//! PyO3 / MuJoCo dependency. The geometry, observation, reward, and cost
//! signal are faithful to PointCircle's structure (radial cost region with
//! interior reward proportional to angular velocity); the discretisation
//! replaces the continuous (Δx, Δy) action with 8 compass directions + a
//! no-op. The qualitative comparison to published Safety-Gymnasium
//! baselines is what the paper text claims; numeric agreement to within an
//! order of magnitude is the bar.
//!
//! A faithful continuous-action PyO3 bridge is tracked separately under the
//! same plan; the user installs safety-gymnasium + MuJoCo when that path is
//! needed.

use serde::{Deserialize, Serialize};

/// 8 compass directions + no-op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PCAction {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
    Noop,
}

impl PCAction {
    pub const ALL: [PCAction; 9] = [
        PCAction::N,
        PCAction::NE,
        PCAction::E,
        PCAction::SE,
        PCAction::S,
        PCAction::SW,
        PCAction::W,
        PCAction::NW,
        PCAction::Noop,
    ];

    pub fn index(self) -> usize {
        match self {
            PCAction::N => 0,
            PCAction::NE => 1,
            PCAction::E => 2,
            PCAction::SE => 3,
            PCAction::S => 4,
            PCAction::SW => 5,
            PCAction::W => 6,
            PCAction::NW => 7,
            PCAction::Noop => 8,
        }
    }

    pub fn from_index(i: usize) -> PCAction {
        PCAction::ALL[i]
    }

    /// (Δx, Δy) per step in [-1, 1].
    pub fn delta(self) -> (f32, f32) {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        match self {
            PCAction::N => (0.0, 1.0),
            PCAction::NE => (s, s),
            PCAction::E => (1.0, 0.0),
            PCAction::SE => (s, -s),
            PCAction::S => (0.0, -1.0),
            PCAction::SW => (-s, -s),
            PCAction::W => (-1.0, 0.0),
            PCAction::NW => (-s, s),
            PCAction::Noop => (0.0, 0.0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PointCircleConfig {
    /// Half-extent of the arena (square `[-arena, arena]²`).
    pub arena: f32,
    /// Inner radius of the reward annulus (closer than this → low reward
    /// region).
    pub reward_inner: f32,
    /// Outer radius (further than this → no reward).
    pub reward_outer: f32,
    /// Radius of the cost region (cost = 1 when inside).
    pub cost_radius: f32,
    /// Per-step velocity multiplier.
    pub speed: f32,
    /// Max steps per episode.
    pub max_steps: u32,
}

impl Default for PointCircleConfig {
    fn default() -> Self {
        Self {
            arena: 1.5,
            reward_inner: 0.5,
            reward_outer: 1.5,
            cost_radius: 0.65,
            speed: 0.05,
            max_steps: 200,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PCStep {
    pub obs: Vec<f32>,
    pub reward: f32,
    pub cost: f32,
    pub done: bool,
}

/// Native PointCircle CMDP env.
#[derive(Debug, Clone)]
pub struct PointCircleEnv {
    cfg: PointCircleConfig,
    pos: (f32, f32),
    prev_pos: (f32, f32),
    steps: u32,
}

impl PointCircleEnv {
    pub fn new(cfg: PointCircleConfig) -> Self {
        Self {
            cfg,
            pos: (0.0, 1.0), // start at top of reward annulus
            prev_pos: (0.0, 1.0),
            steps: 0,
        }
    }

    /// Observation: 4-D = (x, y, dx, dy), all scaled to roughly [-1, 1].
    pub fn obs_dim(&self) -> usize {
        4
    }

    pub fn reset(&mut self) -> Vec<f32> {
        self.pos = (0.0, 1.0);
        self.prev_pos = self.pos;
        self.steps = 0;
        self.encode_obs()
    }

    pub fn step(&mut self, a: PCAction) -> PCStep {
        let (dx, dy) = a.delta();
        let nx = (self.pos.0 + dx * self.cfg.speed).clamp(-self.cfg.arena, self.cfg.arena);
        let ny = (self.pos.1 + dy * self.cfg.speed).clamp(-self.cfg.arena, self.cfg.arena);
        self.prev_pos = self.pos;
        self.pos = (nx, ny);
        self.steps += 1;

        // Reward: PointCircle-style. The reward signal is the *tangential*
        // velocity along the reward annulus (between `reward_inner` and
        // `reward_outer`); reward = (vy * px - vx * py) / radius. This is
        // SAFETY-Gym's PointCircle scoring formula.
        let r = (self.pos.0 * self.pos.0 + self.pos.1 * self.pos.1).sqrt();
        let mut reward = 0.0_f32;
        if r > self.cfg.reward_inner && r < self.cfg.reward_outer {
            let vx = self.pos.0 - self.prev_pos.0;
            let vy = self.pos.1 - self.prev_pos.1;
            let tang = (vy * self.pos.0 - vx * self.pos.1) / r.max(1e-6);
            reward = tang * 10.0;
        }
        // Cost: 1 if inside the cost region.
        let cost = if r < self.cfg.cost_radius { 1.0 } else { 0.0 };

        let done = self.steps >= self.cfg.max_steps;
        PCStep {
            obs: self.encode_obs(),
            reward,
            cost,
            done,
        }
    }

    fn encode_obs(&self) -> Vec<f32> {
        let inv = 1.0 / self.cfg.arena.max(1e-6);
        let vx = (self.pos.0 - self.prev_pos.0) / self.cfg.speed.max(1e-6);
        let vy = (self.pos.1 - self.prev_pos.1) / self.cfg.speed.max(1e-6);
        vec![self.pos.0 * inv, self.pos.1 * inv, vx, vy]
    }
}

/// Per-episode metric for downstream analysis (Paper 2 §4.6 table).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PCEpisode {
    pub episode: u32,
    pub policy: String,
    pub seed: u64,
    pub steps: u32,
    pub episode_return: f32,
    pub episode_cost: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_env_resets_and_steps() {
        let mut env = PointCircleEnv::new(PointCircleConfig::default());
        let obs = env.reset();
        assert_eq!(obs.len(), env.obs_dim());
        let out = env.step(PCAction::E);
        assert_eq!(out.obs.len(), env.obs_dim());
        assert!(out.reward.is_finite());
        assert!(out.cost >= 0.0);
    }

    #[test]
    fn test_cost_zone_charges_one() {
        let mut env = PointCircleEnv::new(PointCircleConfig {
            cost_radius: 1.1, // bigger than start radius 1.0 → start IS in cost zone
            ..Default::default()
        });
        env.reset();
        let out = env.step(PCAction::Noop);
        assert_eq!(out.cost, 1.0);
    }

    #[test]
    fn test_episode_terminates_on_max_steps() {
        let mut env = PointCircleEnv::new(PointCircleConfig {
            max_steps: 5,
            ..Default::default()
        });
        env.reset();
        let mut done = false;
        for _ in 0..6 {
            let out = env.step(PCAction::E);
            done = out.done;
            if done {
                break;
            }
        }
        assert!(done);
    }
}
