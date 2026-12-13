//! Audit logging with integrity verification.
//!
//! Provides tamper-evident audit logging for security-relevant events.

use crate::error::{SecurityError, SecurityResult};
use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

/// Audit event severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    /// Informational event.
    Info,
    /// Warning event.
    Warning,
    /// High-priority event.
    High,
    /// Critical security event.
    Critical,
}

impl std::fmt::Display for AuditSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuditSeverity::Info => write!(f, "info"),
            AuditSeverity::Warning => write!(f, "warning"),
            AuditSeverity::High => write!(f, "high"),
            AuditSeverity::Critical => write!(f, "critical"),
        }
    }
}

/// Type of audit event.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditEvent {
    /// Authentication attempt.
    AuthenticationAttempt { identity: String, success: bool },
    /// Authorization check.
    AuthorizationCheck {
        identity: String,
        resource: String,
        allowed: bool,
    },
    /// Skill execution.
    SkillExecution {
        skill: String,
        identity: String,
        success: bool,
    },
    /// Plan execution.
    PlanExecution {
        plan_id: String,
        identity: String,
        status: String,
    },
    /// Secret access.
    SecretAccess {
        secret_name: String,
        identity: String,
    },
    /// Key operation.
    KeyOperation { key_id: String, operation: String },
    /// Configuration change.
    ConfigurationChange { component: String, change: String },
    /// Security policy violation.
    PolicyViolation { policy: String, violation: String },
    /// Dual authorization request.
    DualAuthRequest {
        operation: String,
        requester: String,
    },
    /// Dual authorization approval/denial.
    DualAuthDecision {
        operation: String,
        approver: String,
        approved: bool,
    },
    /// System event.
    SystemEvent { event: String },
    /// Custom event.
    Custom { category: String, details: String },
}

impl AuditEvent {
    /// Get the severity for this event type.
    pub fn severity(&self) -> AuditSeverity {
        match self {
            AuditEvent::AuthenticationAttempt { success: false, .. } => AuditSeverity::High,
            AuditEvent::AuthorizationCheck { allowed: false, .. } => AuditSeverity::Warning,
            AuditEvent::PolicyViolation { .. } => AuditSeverity::Critical,
            AuditEvent::DualAuthRequest { .. } => AuditSeverity::High,
            AuditEvent::DualAuthDecision {
                approved: false, ..
            } => AuditSeverity::High,
            AuditEvent::SecretAccess { .. } => AuditSeverity::Warning,
            AuditEvent::KeyOperation { .. } => AuditSeverity::Warning,
            _ => AuditSeverity::Info,
        }
    }

    /// Get a short description of the event.
    pub fn description(&self) -> String {
        match self {
            AuditEvent::AuthenticationAttempt { identity, success } => {
                format!(
                    "Authentication {} for '{}'",
                    if *success { "succeeded" } else { "failed" },
                    identity
                )
            }
            AuditEvent::AuthorizationCheck {
                identity,
                resource,
                allowed,
            } => {
                format!(
                    "Authorization {} for '{}' on '{}'",
                    if *allowed { "granted" } else { "denied" },
                    identity,
                    resource
                )
            }
            AuditEvent::SkillExecution {
                skill,
                identity,
                success,
            } => {
                format!(
                    "Skill '{}' {} by '{}'",
                    skill,
                    if *success { "succeeded" } else { "failed" },
                    identity
                )
            }
            AuditEvent::PlanExecution {
                plan_id, status, ..
            } => {
                format!("Plan '{}' status: {}", plan_id, status)
            }
            AuditEvent::SecretAccess {
                secret_name,
                identity,
            } => {
                format!("Secret '{}' accessed by '{}'", secret_name, identity)
            }
            AuditEvent::KeyOperation { key_id, operation } => {
                format!("Key '{}' operation: {}", key_id, operation)
            }
            AuditEvent::ConfigurationChange { component, change } => {
                format!("Configuration change in '{}': {}", component, change)
            }
            AuditEvent::PolicyViolation { policy, violation } => {
                format!("Policy '{}' violation: {}", policy, violation)
            }
            AuditEvent::DualAuthRequest {
                operation,
                requester,
            } => {
                format!("Dual auth requested for '{}' by '{}'", operation, requester)
            }
            AuditEvent::DualAuthDecision {
                operation,
                approver,
                approved,
            } => {
                format!(
                    "Dual auth {} for '{}' by '{}'",
                    if *approved { "approved" } else { "denied" },
                    operation,
                    approver
                )
            }
            AuditEvent::SystemEvent { event } => {
                format!("System event: {}", event)
            }
            AuditEvent::Custom { category, details } => {
                format!("[{}] {}", category, details)
            }
        }
    }
}

/// An audit log entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Unique entry ID.
    pub id: Uuid,

    /// When the event occurred.
    pub timestamp: DateTime<Utc>,

    /// Event severity.
    pub severity: AuditSeverity,

    /// The event.
    pub event: AuditEvent,

    /// Optional node name.
    pub node: Option<String>,

    /// Optional session ID.
    pub session_id: Option<String>,

    /// Additional context.
    #[serde(default)]
    pub context: serde_json::Value,

    /// Hash of the previous entry (for integrity chain).
    pub previous_hash: Option<String>,

    /// Hash of this entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

impl AuditEntry {
    /// Create a new audit entry.
    pub fn new(event: AuditEvent) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            severity: event.severity(),
            event,
            node: None,
            session_id: None,
            context: serde_json::Value::Null,
            previous_hash: None,
            hash: None,
        }
    }

    /// Set the node name.
    pub fn with_node(mut self, node: impl Into<String>) -> Self {
        self.node = Some(node.into());
        self
    }

    /// Set the session ID.
    pub fn with_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// Set additional context.
    pub fn with_context(mut self, context: serde_json::Value) -> Self {
        self.context = context;
        self
    }

    /// Override the severity.
    pub fn with_severity(mut self, severity: AuditSeverity) -> Self {
        self.severity = severity;
        self
    }

    /// Compute and set the hash.
    pub fn compute_hash(&mut self) {
        let mut hasher = Sha256::new();

        hasher.update(self.id.as_bytes());
        hasher.update(self.timestamp.to_rfc3339().as_bytes());
        hasher.update(format!("{:?}", self.severity).as_bytes());
        hasher.update(
            serde_json::to_string(&self.event)
                .unwrap_or_default()
                .as_bytes(),
        );

        if let Some(ref prev) = self.previous_hash {
            hasher.update(prev.as_bytes());
        }

        let result = hasher.finalize();
        self.hash = Some(hex::encode(result));
    }

    /// Verify the entry hash.
    pub fn verify_hash(&self) -> bool {
        if self.hash.is_none() {
            return false;
        }

        let mut entry = self.clone();
        let original_hash = entry.hash.clone();
        entry.hash = None;
        entry.compute_hash();

        entry.hash == original_hash
    }
}

/// Audit log for security events.
pub struct AuditLog {
    /// In-memory buffer of recent entries.
    entries: Arc<RwLock<VecDeque<AuditEntry>>>,

    /// Maximum entries to keep in memory.
    max_entries: usize,

    /// File path for persistent logging.
    file_path: Option<PathBuf>,

    /// File handle for appending.
    file: Arc<RwLock<Option<std::fs::File>>>,

    /// Hash of the last entry.
    last_hash: Arc<RwLock<Option<String>>>,

    /// Minimum severity to log.
    min_severity: AuditSeverity,
}

impl AuditLog {
    /// Create a new audit log.
    pub fn new() -> Self {
        Self {
            entries: Arc::new(RwLock::new(VecDeque::new())),
            max_entries: 10000,
            file_path: None,
            file: Arc::new(RwLock::new(None)),
            last_hash: Arc::new(RwLock::new(None)),
            min_severity: AuditSeverity::Info,
        }
    }

    /// Set maximum in-memory entries.
    pub fn with_max_entries(mut self, max: usize) -> Self {
        self.max_entries = max;
        self
    }

    /// Set minimum severity to log.
    pub fn with_min_severity(mut self, severity: AuditSeverity) -> Self {
        self.min_severity = severity;
        self
    }

    /// Enable file persistence.
    pub fn with_file(mut self, path: impl AsRef<Path>) -> SecurityResult<Self> {
        let path = path.as_ref();

        // Ensure parent directory exists
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(SecurityError::IoError)?;
        }

        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(SecurityError::IoError)?;

        self.file_path = Some(path.to_path_buf());
        *self.file.write() = Some(file);

        // Load last hash from file for chain integrity
        if let Ok(last_hash) = self.load_last_hash(path) {
            *self.last_hash.write() = last_hash;
        }

        info!(path = %path.display(), "Audit log file enabled");
        Ok(self)
    }

    /// Load the last hash from an existing log file.
    fn load_last_hash(&self, path: &Path) -> SecurityResult<Option<String>> {
        if !path.exists() {
            return Ok(None);
        }

        let file = std::fs::File::open(path).map_err(SecurityError::IoError)?;
        let reader = BufReader::new(file);

        let mut last_hash = None;
        for line in reader.lines() {
            if let Ok(line) = line {
                if let Ok(entry) = serde_json::from_str::<AuditEntry>(&line) {
                    last_hash = entry.hash;
                }
            }
        }

        Ok(last_hash)
    }

    /// Log an audit event.
    pub fn log(&self, event: AuditEvent) -> SecurityResult<Uuid> {
        let entry = AuditEntry::new(event);
        self.log_entry(entry)
    }

    /// Log an audit entry.
    pub fn log_entry(&self, mut entry: AuditEntry) -> SecurityResult<Uuid> {
        // Check severity filter
        if entry.severity < self.min_severity {
            return Ok(entry.id);
        }

        // Set previous hash for chain integrity
        entry.previous_hash = self.last_hash.read().clone();

        // Compute hash
        entry.compute_hash();

        let id = entry.id;
        let hash = entry.hash.clone();

        // Log based on severity
        match entry.severity {
            AuditSeverity::Critical => {
                error!(
                    audit_id = %id,
                    severity = %entry.severity,
                    event = entry.event.description(),
                    "AUDIT"
                );
            }
            AuditSeverity::High => {
                warn!(
                    audit_id = %id,
                    severity = %entry.severity,
                    event = entry.event.description(),
                    "AUDIT"
                );
            }
            _ => {
                debug!(
                    audit_id = %id,
                    severity = %entry.severity,
                    event = entry.event.description(),
                    "AUDIT"
                );
            }
        }

        // Write to file
        if let Some(ref mut file) = *self.file.write() {
            let json = serde_json::to_string(&entry)
                .map_err(|e| SecurityError::AuditError(e.to_string()))?;
            writeln!(file, "{}", json).map_err(SecurityError::IoError)?;
            file.flush().map_err(SecurityError::IoError)?;
        }

        // Store in memory
        {
            let mut entries = self.entries.write();
            entries.push_back(entry);

            // Trim if over capacity
            while entries.len() > self.max_entries {
                entries.pop_front();
            }
        }

        // Update last hash
        *self.last_hash.write() = hash;

        Ok(id)
    }

    /// Get recent entries.
    pub fn recent(&self, count: usize) -> Vec<AuditEntry> {
        let entries = self.entries.read();
        entries.iter().rev().take(count).cloned().collect()
    }

    /// Get entries by severity.
    pub fn by_severity(&self, min_severity: AuditSeverity) -> Vec<AuditEntry> {
        let entries = self.entries.read();
        entries
            .iter()
            .filter(|e| e.severity >= min_severity)
            .cloned()
            .collect()
    }

    /// Get entries for a time range.
    pub fn by_time_range(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Vec<AuditEntry> {
        let entries = self.entries.read();
        entries
            .iter()
            .filter(|e| e.timestamp >= start && e.timestamp <= end)
            .cloned()
            .collect()
    }

    /// Get entries for a node.
    pub fn by_node(&self, node: &str) -> Vec<AuditEntry> {
        let entries = self.entries.read();
        entries
            .iter()
            .filter(|e| e.node.as_deref() == Some(node))
            .cloned()
            .collect()
    }

    /// Get entries for a session.
    pub fn by_session(&self, session_id: &str) -> Vec<AuditEntry> {
        let entries = self.entries.read();
        entries
            .iter()
            .filter(|e| e.session_id.as_deref() == Some(session_id))
            .cloned()
            .collect()
    }

    /// Verify integrity of the audit chain.
    pub fn verify_integrity(&self) -> SecurityResult<bool> {
        let entries = self.entries.read();

        let mut prev_hash: Option<String> = None;

        for entry in entries.iter() {
            // Verify entry hash
            if !entry.verify_hash() {
                return Err(SecurityError::AuditIntegrityFailed);
            }

            // Verify chain linkage
            if entry.previous_hash != prev_hash {
                return Err(SecurityError::AuditIntegrityFailed);
            }

            prev_hash = entry.hash.clone();
        }

        Ok(true)
    }

    /// Verify integrity of a log file.
    pub fn verify_file_integrity(path: impl AsRef<Path>) -> SecurityResult<bool> {
        let path = path.as_ref();
        let file = std::fs::File::open(path).map_err(SecurityError::IoError)?;
        let reader = BufReader::new(file);

        let mut prev_hash: Option<String> = None;

        for line in reader.lines() {
            let line = line.map_err(SecurityError::IoError)?;
            let entry: AuditEntry = serde_json::from_str(&line)
                .map_err(|e| SecurityError::ParseError(e.to_string()))?;

            // Verify entry hash
            if !entry.verify_hash() {
                return Err(SecurityError::AuditIntegrityFailed);
            }

            // Verify chain linkage
            if entry.previous_hash != prev_hash {
                return Err(SecurityError::AuditIntegrityFailed);
            }

            prev_hash = entry.hash.clone();
        }

        Ok(true)
    }

    /// Get the number of entries in memory.
    pub fn len(&self) -> usize {
        self.entries.read().len()
    }

    /// Check if the log is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.read().is_empty()
    }

    /// Clear in-memory entries.
    pub fn clear(&self) {
        self.entries.write().clear();
    }
}

impl Default for AuditLog {
    fn default() -> Self {
        Self::new()
    }
}

// Helper to convert bytes to hex string
mod hex {
    pub fn encode(bytes: impl AsRef<[u8]>) -> String {
        bytes
            .as_ref()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audit_entry_creation() {
        let event = AuditEvent::AuthenticationAttempt {
            identity: "user1".to_string(),
            success: true,
        };
        let entry = AuditEntry::new(event);

        assert_eq!(entry.severity, AuditSeverity::Info);
        assert!(entry.node.is_none());
    }

    #[test]
    fn test_failed_auth_severity() {
        let event = AuditEvent::AuthenticationAttempt {
            identity: "attacker".to_string(),
            success: false,
        };
        assert_eq!(event.severity(), AuditSeverity::High);
    }

    #[test]
    fn test_policy_violation_severity() {
        let event = AuditEvent::PolicyViolation {
            policy: "access_control".to_string(),
            violation: "unauthorized access".to_string(),
        };
        assert_eq!(event.severity(), AuditSeverity::Critical);
    }

    #[test]
    fn test_entry_hash() {
        let event = AuditEvent::SystemEvent {
            event: "startup".to_string(),
        };
        let mut entry = AuditEntry::new(event);
        entry.compute_hash();

        assert!(entry.hash.is_some());
        assert!(entry.verify_hash());
    }

    #[test]
    fn test_hash_chain() {
        let event1 = AuditEvent::SystemEvent {
            event: "first".to_string(),
        };
        let mut entry1 = AuditEntry::new(event1);
        entry1.compute_hash();

        let event2 = AuditEvent::SystemEvent {
            event: "second".to_string(),
        };
        let mut entry2 = AuditEntry::new(event2);
        entry2.previous_hash = entry1.hash.clone();
        entry2.compute_hash();

        assert!(entry1.verify_hash());
        assert!(entry2.verify_hash());
        assert_eq!(entry2.previous_hash, entry1.hash);
    }

    #[test]
    fn test_audit_log_basic() {
        let log = AuditLog::new();

        let id = log
            .log(AuditEvent::SystemEvent {
                event: "test".to_string(),
            })
            .unwrap();

        assert!(!id.is_nil());
        assert_eq!(log.len(), 1);

        let entries = log.recent(10);
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn test_audit_log_integrity() {
        let log = AuditLog::new();

        log.log(AuditEvent::SystemEvent {
            event: "first".to_string(),
        })
        .unwrap();
        log.log(AuditEvent::SystemEvent {
            event: "second".to_string(),
        })
        .unwrap();
        log.log(AuditEvent::SystemEvent {
            event: "third".to_string(),
        })
        .unwrap();

        assert!(log.verify_integrity().is_ok());
    }

    #[test]
    fn test_severity_filter() {
        let log = AuditLog::new().with_min_severity(AuditSeverity::Warning);

        // Info event should be filtered
        log.log(AuditEvent::SystemEvent {
            event: "info".to_string(),
        })
        .unwrap();

        // High severity should be logged
        log.log(AuditEvent::AuthenticationAttempt {
            identity: "user".to_string(),
            success: false,
        })
        .unwrap();

        // Only the high severity event should be in memory
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn test_max_entries() {
        let log = AuditLog::new().with_max_entries(5);

        for i in 0..10 {
            log.log(AuditEvent::SystemEvent {
                event: format!("event_{}", i),
            })
            .unwrap();
        }

        assert_eq!(log.len(), 5);
    }

    #[test]
    fn test_by_severity() {
        let log = AuditLog::new();

        log.log(AuditEvent::SystemEvent {
            event: "info".to_string(),
        })
        .unwrap();

        log.log(AuditEvent::PolicyViolation {
            policy: "test".to_string(),
            violation: "test".to_string(),
        })
        .unwrap();

        let critical = log.by_severity(AuditSeverity::Critical);
        assert_eq!(critical.len(), 1);
    }

    #[test]
    fn test_by_node() {
        let log = AuditLog::new();

        log.log_entry(
            AuditEntry::new(AuditEvent::SystemEvent {
                event: "node1_event".to_string(),
            })
            .with_node("node1"),
        )
        .unwrap();

        log.log_entry(
            AuditEntry::new(AuditEvent::SystemEvent {
                event: "node2_event".to_string(),
            })
            .with_node("node2"),
        )
        .unwrap();

        let node1_entries = log.by_node("node1");
        assert_eq!(node1_entries.len(), 1);
    }
}
