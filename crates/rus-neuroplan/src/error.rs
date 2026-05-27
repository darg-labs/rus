//! Errors for the GROUND planner.

use thiserror::Error;

/// Errors raised by the GROUND planner. Infrastructure failures (LLM, solver)
/// surface as errors; *planning* failures (UNSAT, ungrounded) are reported in
/// [`crate::GroundResult`] instead.
#[derive(Debug, Error)]
pub enum NeuroError {
    /// The LLM backend failed.
    #[error("reasoning backend error: {0}")]
    Reasoning(#[from] rus_reasoning::ReasoningError),

    /// The ASP solver failed (e.g. clingo not found, timeout).
    #[error("ASP solver error: {0}")]
    Asp(#[from] rus_asp::AspError),

    /// The model produced no usable problem schema.
    #[error("synthesis failed: {0}")]
    Synthesis(String),

    /// An internal invariant was violated.
    #[error("internal error: {0}")]
    Internal(String),
}
