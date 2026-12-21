//! Built-in skills for testing and basic operations.

mod echo;
mod log;
mod wait;

pub use echo::EchoSkill;
pub use log::LogSkill;
pub use wait::WaitSkill;

use crate::manager::SkillManager;
use crate::SkillResult;

/// Register all built-in skills with a skill manager.
pub fn register_all(manager: &SkillManager) -> SkillResult<()> {
    manager.register(EchoSkill)?;
    manager.register(WaitSkill)?;
    manager.register(LogSkill)?;
    Ok(())
}
