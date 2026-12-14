//! GROUND benchmark library: the planning domains, the gold task set and the
//! result record. The `rus-bench` binary runs the baseline matrix over them;
//! other crates (e.g. `rus-skillworld`'s ASP conformance test) reuse the
//! domains and tasks as the single source of truth.

pub mod domains;
pub mod metrics;
pub mod tasks;
