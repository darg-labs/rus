//! Deterministic RL substrate with an ASP-synthesized real-time safety shield.
//!
//! Paper 2 thesis: the answer-set world model used for planning (see
//! `rus-neuroplan`) is reused as a runtime shield over a reinforcement-learning
//! policy. The shield is *synthesized by Clingo* from the safety constraint
//! ([`Shield::from_grid_asp`]) and enforced in O(1), giving **zero**
//! hard-constraint violations during training and deployment — while runs stay
//! bit-exact reproducible for auditing.
//!
//! ```no_run
//! # async fn demo() -> Result<(), String> {
//! use rus_rl::{GridWorld, Shield, TrainConfig, train};
//! let grid = GridWorld::new(6, (0,0), (5,5), [(2,0),(2,1),(2,2),(2,3)], 120);
//! let shield = Shield::from_grid_asp(&grid, "clingo").await?;
//! let shielded = train(&grid, Some(&shield), &TrainConfig::default());
//! assert_eq!(shielded.total_violations, 0);
//! # Ok(()) }
//! ```

pub mod agent;
pub mod agent_cpo;
pub mod agent_cpo_faithful;
pub mod agent_ctde_mappo;
pub mod agent_dqn;
pub mod agent_ippo;
pub mod agent_mappo;
pub mod agent_ppo;
pub mod agent_ppo_lagrangian;
pub mod env;
pub mod multi_shield;
pub mod multi_warehouse;
pub mod nl_shield;
pub mod point_circle;
pub mod rollout;
pub mod seeded_init;
pub mod shield;
pub mod shield_k;
pub mod train;
pub mod train_multi_warehouse;
pub mod train_point_circle;
pub mod train_warehouse;
pub mod warehouse;

pub use agent::QLearner;
pub use agent_dqn::{Dqn, DqnConfig, Transition};
pub use agent_ppo::{Ppo, PpoConfig};
pub use agent_ppo_lagrangian::{LagrangianConfig, PpoLagrangian};
pub use env::{Action, GridWorld, Rng, StepOutcome};
pub use rollout::Rollout;
pub use shield::Shield;
pub use shield_k::KShield;
pub use train::{train, TrainConfig, TrainStats};
pub use train_warehouse::{
    train_warehouse_dqn, train_warehouse_ppo, train_warehouse_ppo_lagrangian, PpoBaseline,
    WarehouseEpisode, WarehouseTrainConfig,
};
pub use warehouse::{Package, PkgState, WAction, WStateKey, WStep, WarehouseConfig, WarehouseRL};
