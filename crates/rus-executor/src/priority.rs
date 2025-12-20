//! Thread priority management.

use rus_core::ExecutorAffinity;
use tracing::{debug, warn};

/// Set the priority for the current thread based on executor affinity.
///
/// On Linux, this attempts to use real-time scheduling for Control executors
/// and nice values for other executors. On other platforms or when privileges
/// are insufficient, this is a best-effort operation.
pub fn set_thread_priority(affinity: ExecutorAffinity) {
    let nice_value = affinity.nice_value();

    #[cfg(target_os = "linux")]
    {
        if affinity.is_realtime() {
            // Try to set SCHED_FIFO for real-time scheduling
            if try_set_realtime_priority() {
                debug!(
                    executor = affinity.name(),
                    "Set SCHED_FIFO real-time scheduling"
                );
                return;
            }
            warn!(
                executor = affinity.name(),
                "Failed to set SCHED_FIFO, falling back to nice value"
            );
        }

        // Fall back to nice values
        if try_set_nice(nice_value) {
            debug!(
                executor = affinity.name(),
                nice = nice_value,
                "Set thread nice value"
            );
        } else {
            warn!(
                executor = affinity.name(),
                nice = nice_value,
                "Failed to set thread nice value"
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        debug!(
            executor = affinity.name(),
            "Thread priority not supported on this platform"
        );
        let _ = nice_value; // Suppress unused warning
    }
}

/// Try to set SCHED_FIFO real-time scheduling (Linux only).
#[cfg(target_os = "linux")]
fn try_set_realtime_priority() -> bool {
    use std::mem::MaybeUninit;

    unsafe {
        let mut param: MaybeUninit<libc::sched_param> = MaybeUninit::zeroed();
        (*param.as_mut_ptr()).sched_priority = 50; // Mid-range RT priority

        let result = libc::sched_setscheduler(0, libc::SCHED_FIFO, param.as_ptr());
        result == 0
    }
}

/// Try to set the nice value for the current thread (Linux only).
#[cfg(target_os = "linux")]
fn try_set_nice(nice: i32) -> bool {
    unsafe {
        // Reset errno before calling
        *libc::__errno_location() = 0;
        let result = libc::nice(nice);
        // nice() returns -1 on error, but -1 is also a valid nice value
        // so we need to check errno
        result != -1 || *libc::__errno_location() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_priority_does_not_panic() {
        // Just verify it doesn't panic - actual effects depend on privileges
        set_thread_priority(ExecutorAffinity::Control);
        set_thread_priority(ExecutorAffinity::Perception);
        set_thread_priority(ExecutorAffinity::Cognitive);
        set_thread_priority(ExecutorAffinity::Learning);
    }
}
