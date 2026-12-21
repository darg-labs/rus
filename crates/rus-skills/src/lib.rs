//! Skill system and plan execution for the RUS runtime.
//!
//! This crate provides:
//! - [`Skill`] trait for defining robot capabilities
//! - [`SkillSchema`] for JSON Schema generation (LLM tool definitions)
//! - [`SkillManager`] for skill registration and invocation
//! - [`Plan`] schema and [`PlanExecutor`] for sequential execution
//! - [`SkillBridge`] for exposing skills as ROS 2 actions
//!
//! # Example
//!
//! ```ignore
//! use rus_skills::{Skill, SkillContext, SkillResult, SafetyLevel};
//!
//! struct NavigateSkill;
//!
//! #[async_trait::async_trait]
//! impl Skill for NavigateSkill {
//!     fn name(&self) -> &'static str { "navigate_to" }
//!     fn safety_level(&self) -> SafetyLevel { SafetyLevel::LowRisk }
//!
//!     async fn execute(&self, ctx: SkillContext, input: serde_json::Value) -> SkillResult {
//!         // Implementation
//!     }
//! }
//! ```

pub mod bridge;
pub mod builtin;
pub mod error;
pub mod executor;
pub mod handle;
pub mod manager;
pub mod plan;
pub mod schema;
pub mod skill;
pub mod types;

pub use bridge::SkillBridge;
pub use error::{SkillError, SkillResult};
pub use executor::PlanExecutor;
pub use handle::{SkillHandle, SkillStatus};
pub use manager::SkillManager;
pub use plan::{Plan, PlanStatus, PlanStep, Postcondition, Precondition};
pub use schema::{ParameterSchema, ParameterType, SkillSchema};
pub use skill::{Skill, SkillContext};
pub use types::{SafetyLevel, SkillId, SkillMetadata};
