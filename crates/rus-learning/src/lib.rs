//! Continuous learning and experience capture for RUS runtime.
//!
//! This crate provides infrastructure for capturing robot experiences,
//! storing them for offline analysis, and managing model updates.
//!
//! # Architecture
//!
//! ```text
//! Skill/Plan Execution
//!         ↓
//! ExperienceLogger (captures events)
//!         ↓
//! Episode Buffer (bounded, backpressure)
//!         ↓
//!    ┌────┴────┐
//!    ↓         ↓
//! Local     Fleet
//! Storage   Backend
//! ```
//!
//! # Example
//!
//! ```rust,ignore
//! use rus_learning::{ExperienceLogger, EpisodeStore, LearningConfig};
//!
//! // Create logger
//! let config = LearningConfig::default();
//! let store = EpisodeStore::new("./episodes")?;
//! let logger = ExperienceLogger::new(config, store);
//!
//! // Log skill execution
//! logger.log_skill_start("navigate_to", &input).await?;
//! // ... skill executes ...
//! logger.log_skill_complete("navigate_to", &output, duration).await?;
//!
//! // Episodes are automatically stored and can be exported
//! ```

pub mod episode;
pub mod error;
pub mod event;
pub mod logger;
pub mod model;
pub mod storage;

// Re-exports
pub use episode::{Episode, EpisodeBuilder, EpisodeMetadata, EpisodeStatus};
pub use error::{LearningError, LearningResult};
pub use event::{LearningEvent, SkillEvent, PlanEvent, ReasoningEvent};
pub use logger::{ExperienceLogger, LoggerConfig};
pub use model::{ModelArtifact, ModelRegistry, ModelVersion, ShadowMode};
pub use storage::{EpisodeStore, StorageConfig, RollingStorage};
