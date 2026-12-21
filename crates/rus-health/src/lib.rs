//! Health monitoring and watchdogs for the RUS runtime.
//!
//! This crate provides:
//! - Component health tracking
//! - Deadline monitoring
//! - Watchdog timers
//! - Failure recovery actions
//!
//! # Example
//!
//! ```ignore
//! use rus_health::{HealthMonitor, ComponentHealth};
//! use rus_config::HealthConfig;
//!
//! let config = HealthConfig::default();
//! let monitor = HealthMonitor::new(&config);
//!
//! monitor.register_component("motion_controller", Some(Duration::from_millis(1)));
//! monitor.report_execution("motion_controller", Duration::from_micros(800));
//! ```

pub mod deadline;
pub mod monitor;
pub mod watchdog;

pub use deadline::{DeadlineTracker, DeadlineViolation};
pub use monitor::{ComponentHealth, HealthMonitor, HealthStatus};
pub use watchdog::{Watchdog, WatchdogHandle};
