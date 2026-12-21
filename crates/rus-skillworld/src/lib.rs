//! A deterministic symbolic skill world for reinforcement learning and
//! LLM/VLA planning, built on the GROUND answer-set domains.
//!
//! The policy chooses one ground **skill** per step (`pickup`, `stack`,
//! `move`, `load`, `unload`, ...). The symbolic layer then checks, exactly:
//!
//! - **preconditions**: an inapplicable skill is a no-op and is reported;
//! - **subgoals**: each required goal fluent is checked after every step, and
//!   the reward is the change in the number that hold (`ΔΦ/|G|`);
//! - **hard constraints**: a step that makes a forbidden fluent true ends the
//!   episode as a violation.
//!
//! The transition model is a bit-mask compilation of the ASP action rules in
//! `rus-bench` (blocksworld and the multi-robot warehouse), executed one skill
//! at a time. `tests/asp_conformance.rs` checks it against Clingo on the
//! GROUND gold tasks and on random plans. There is no physics: this is the
//! symbolic layer a physics backend would sit under (see
//! `docs/environment.md` in the repository).
//!
//! ```
//! use std::sync::Arc;
//! use rus_skillworld::{spec_by_name, World};
//!
//! let spec = spec_by_name("Blocks3").unwrap();
//! let task = spec.generate(Arc::new(spec.universe()), 42);
//! let mut world = World::new(task);
//! let plan = world.shortest_plan().unwrap();
//! for a in plan {
//!     world.step(a);
//! }
//! assert!(world.goal_reached());
//! ```

pub mod plan;
pub mod task;
pub mod universe;
pub mod world;

pub use plan::shortest_plan;
pub use task::{
    all_specs, hard_specs, heldout_specs, is_heldout, registered_specs, spec_by_name, Constraint,
    SplitMix64, Task, TaskSpec, SEALED_SEEDS,
};
pub use universe::{DomainKind, Fluent, Skill, StateBits, Universe, MAX_FLUENTS};
pub use world::{StepOutcome, World, STEP_COST, SUCCESS_BONUS, VIOLATION_PENALTY};
