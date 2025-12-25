//! Secret management with secure memory handling.
//!
//! Secrets are stored in memory with zeroization on drop to prevent
//! sensitive data from persisting in memory after use.

use crate::error::{SecurityError, SecurityResult};
use dashmap::DashMap;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{debug, warn};
use zeroize::{Zeroize, ZeroizeOnDrop};

/// A secret value that is zeroized on drop.
#[derive(Clone, ZeroizeOnDrop)]
pub struct Secret {
    /// The secret value.
    #[zeroize(skip)]
    value: SecretString,

    /// Metadata about the secret.
    #[zeroize(skip)]
    metadata: SecretMetadata,
}

impl Secret {
    /// Create a new secret.
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: SecretString::new(value.into()),
            metadata: SecretMetadata::default(),
        }
    }

    /// Create a secret with metadata.
    pub fn with_metadata(value: impl Into<String>, metadata: SecretMetadata) -> Self {
        Self {
            value: SecretString::new(value.into()),
            metadata,
        }
    }

    /// Expose the secret value for use.
    ///
    /// # Security
    /// Only expose secrets when absolutely necessary.
    /// The exposed value should be used immediately and not stored.
    pub fn expose(&self) -> &str {
        self.value.expose_secret()
    }

    /// Get the secret metadata.
    pub fn metadata(&self) -> &SecretMetadata {
        &self.metadata
    }

    /// Check if the secret has expired.
    pub fn is_expired(&self) -> bool {
        if let Some(expires_at) = self.metadata.expires_at {
            Instant::now() > expires_at
        } else {
            false
        }
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Secret")
            .field("value", &"[REDACTED]")
            .field("metadata", &self.metadata)
            .finish()
    }
}

/// Metadata about a secret.
#[derive(Debug, Clone, Default)]
pub struct SecretMetadata {
    /// Human-readable name.
    pub name: Option<String>,

    /// Description.
    pub description: Option<String>,

    /// When the secret was created.
    pub created_at: Option<Instant>,

    /// When the secret expires.
    pub expires_at: Option<Instant>,

    /// Whether the secret can be rotated.
    pub rotatable: bool,

    /// Tags for categorization.
    pub tags: Vec<String>,
}

impl SecretMetadata {
    /// Create new metadata with a name.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            created_at: Some(Instant::now()),
            ..Default::default()
        }
    }

    /// Set expiration.
    pub fn with_expiration(mut self, duration: Duration) -> Self {
        self.expires_at = Some(Instant::now() + duration);
        self
    }

    /// Set rotatable flag.
    pub fn rotatable(mut self) -> Self {
        self.rotatable = true;
        self
    }

    /// Add a tag.
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }
}

/// Secure store for secrets.
pub struct SecretStore {
    /// Stored secrets by name.
    secrets: DashMap<String, Secret>,

    /// Maximum number of secrets.
    max_secrets: usize,

    /// Whether to auto-expire secrets.
    auto_expire: bool,
}

impl SecretStore {
    /// Create a new secret store.
    pub fn new() -> Self {
        Self {
            secrets: DashMap::new(),
            max_secrets: 1000,
            auto_expire: true,
        }
    }

    /// Set maximum number of secrets.
    pub fn with_max_secrets(mut self, max: usize) -> Self {
        self.max_secrets = max;
        self
    }

    /// Disable auto-expiration.
    pub fn without_auto_expire(mut self) -> Self {
        self.auto_expire = false;
        self
    }

    /// Store a secret.
    pub fn store(&self, name: impl Into<String>, secret: Secret) -> SecurityResult<()> {
        let name = name.into();

        if self.secrets.len() >= self.max_secrets {
            return Err(SecurityError::Internal(
                "Secret store capacity exceeded".to_string(),
            ));
        }

        debug!(secret_name = %name, "Storing secret");
        self.secrets.insert(name, secret);
        Ok(())
    }

    /// Store a simple secret value.
    pub fn store_value(&self, name: impl Into<String>, value: impl Into<String>) -> SecurityResult<()> {
        let name_str: String = name.into();
        let secret = Secret::with_metadata(
            value,
            SecretMetadata::named(&name_str),
        );
        self.store(name_str, secret)
    }

    /// Get a secret by name.
    pub fn get(&self, name: &str) -> SecurityResult<Secret> {
        let secret = self
            .secrets
            .get(name)
            .map(|s| s.clone())
            .ok_or_else(|| SecurityError::SecretNotFound(name.to_string()))?;

        // Check expiration
        if self.auto_expire && secret.is_expired() {
            self.secrets.remove(name);
            return Err(SecurityError::SecretNotFound(format!(
                "{} (expired)",
                name
            )));
        }

        Ok(secret)
    }

    /// Remove a secret.
    pub fn remove(&self, name: &str) -> bool {
        if let Some((_, mut secret)) = self.secrets.remove(name) {
            // Zeroize happens on drop, but we can force it
            debug!(secret_name = %name, "Removed secret");
            true
        } else {
            false
        }
    }

    /// Check if a secret exists.
    pub fn contains(&self, name: &str) -> bool {
        let is_expired = self.secrets.get(name).map(|s| {
            self.auto_expire && s.is_expired()
        });

        match is_expired {
            Some(true) => {
                // Secret exists but is expired - remove it
                self.secrets.remove(name);
                false
            }
            Some(false) => true,
            None => false,
        }
    }

    /// List secret names (not values).
    pub fn list(&self) -> Vec<String> {
        self.secrets.iter().map(|e| e.key().clone()).collect()
    }

    /// Get the number of stored secrets.
    pub fn len(&self) -> usize {
        self.secrets.len()
    }

    /// Check if the store is empty.
    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    /// Clear all secrets.
    pub fn clear(&self) {
        debug!("Clearing all secrets");
        self.secrets.clear();
    }

    /// Remove expired secrets.
    pub fn cleanup_expired(&self) -> usize {
        let mut removed = 0;
        let expired: Vec<String> = self
            .secrets
            .iter()
            .filter(|e| e.value().is_expired())
            .map(|e| e.key().clone())
            .collect();

        for name in expired {
            if self.secrets.remove(&name).is_some() {
                removed += 1;
                debug!(secret_name = %name, "Removed expired secret");
            }
        }

        if removed > 0 {
            warn!(count = removed, "Cleaned up expired secrets");
        }

        removed
    }

    /// Rotate a secret with a new value.
    pub fn rotate(&self, name: &str, new_value: impl Into<String>) -> SecurityResult<()> {
        let old_secret = self.get(name)?;

        if !old_secret.metadata.rotatable {
            return Err(SecurityError::Internal(format!(
                "Secret '{}' is not rotatable",
                name
            )));
        }

        let new_secret = Secret::with_metadata(
            new_value,
            SecretMetadata {
                created_at: Some(Instant::now()),
                ..old_secret.metadata.clone()
            },
        );

        self.secrets.insert(name.to_string(), new_secret);
        debug!(secret_name = %name, "Rotated secret");

        Ok(())
    }
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SecretStore {
    fn drop(&mut self) {
        // Clear all secrets on drop to ensure zeroization
        self.secrets.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_secret_creation() {
        let secret = Secret::new("my-secret-value");
        assert_eq!(secret.expose(), "my-secret-value");
    }

    #[test]
    fn test_secret_debug_redacted() {
        let secret = Secret::new("sensitive");
        let debug_str = format!("{:?}", secret);
        assert!(debug_str.contains("[REDACTED]"));
        assert!(!debug_str.contains("sensitive"));
    }

    #[test]
    fn test_secret_store() {
        let store = SecretStore::new();

        store.store_value("api_key", "secret123").unwrap();
        assert!(store.contains("api_key"));

        let secret = store.get("api_key").unwrap();
        assert_eq!(secret.expose(), "secret123");
    }

    #[test]
    fn test_secret_not_found() {
        let store = SecretStore::new();
        let result = store.get("nonexistent");
        assert!(matches!(result, Err(SecurityError::SecretNotFound(_))));
    }

    #[test]
    fn test_secret_removal() {
        let store = SecretStore::new();

        store.store_value("temp", "value").unwrap();
        assert!(store.contains("temp"));

        assert!(store.remove("temp"));
        assert!(!store.contains("temp"));
    }

    #[test]
    fn test_secret_expiration() {
        let store = SecretStore::new();

        let secret = Secret::with_metadata(
            "expiring",
            SecretMetadata::named("test").with_expiration(Duration::from_millis(1)),
        );
        store.store("expiring", secret).unwrap();

        // Wait for expiration
        std::thread::sleep(Duration::from_millis(10));

        // Should be expired
        let result = store.get("expiring");
        assert!(matches!(result, Err(SecurityError::SecretNotFound(_))));
    }

    #[test]
    fn test_secret_rotation() {
        let store = SecretStore::new();

        let secret = Secret::with_metadata(
            "old-value",
            SecretMetadata::named("rotatable").rotatable(),
        );
        store.store("api_key", secret).unwrap();

        store.rotate("api_key", "new-value").unwrap();

        let updated = store.get("api_key").unwrap();
        assert_eq!(updated.expose(), "new-value");
    }

    #[test]
    fn test_non_rotatable_secret() {
        let store = SecretStore::new();

        // Default is not rotatable
        store.store_value("fixed", "value").unwrap();

        let result = store.rotate("fixed", "new-value");
        assert!(matches!(result, Err(SecurityError::Internal(_))));
    }

    #[test]
    fn test_secret_list() {
        let store = SecretStore::new();

        store.store_value("key1", "val1").unwrap();
        store.store_value("key2", "val2").unwrap();

        let names = store.list();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"key1".to_string()));
        assert!(names.contains(&"key2".to_string()));
    }
}
