//! Cryptographic key store for SROS2 security.
//!
//! Manages cryptographic keys and certificates for secure communication.

use crate::error::{SecurityError, SecurityResult};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use parking_lot::RwLock;
use ring::signature::{Ed25519KeyPair, KeyPair};
use ring::{rand, signature};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{debug, info, warn};
use zeroize::Zeroizing;

/// Type of cryptographic key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyType {
    /// Identity key for signing.
    Identity,
    /// Permissions key.
    Permissions,
    /// Governance key.
    Governance,
    /// Session key for encryption.
    Session,
}

impl std::fmt::Display for KeyType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyType::Identity => write!(f, "identity"),
            KeyType::Permissions => write!(f, "permissions"),
            KeyType::Governance => write!(f, "governance"),
            KeyType::Session => write!(f, "session"),
        }
    }
}

/// A stored key entry.
#[derive(Clone)]
pub struct KeyEntry {
    /// Key type.
    pub key_type: KeyType,

    /// Node name (if applicable).
    pub node_name: Option<String>,

    /// Public key bytes.
    pub public_key: Vec<u8>,

    /// Private key bytes (zeroized on drop).
    private_key: Option<Zeroizing<Vec<u8>>>,

    /// Certificate chain (PEM format).
    pub certificate_chain: Option<String>,

    /// When the key was created.
    pub created_at: std::time::Instant,

    /// When the key expires.
    pub expires_at: Option<std::time::Instant>,
}

impl KeyEntry {
    /// Create a new key entry.
    pub fn new(key_type: KeyType, public_key: Vec<u8>) -> Self {
        Self {
            key_type,
            node_name: None,
            public_key,
            private_key: None,
            certificate_chain: None,
            created_at: std::time::Instant::now(),
            expires_at: None,
        }
    }

    /// Set the private key.
    pub fn with_private_key(mut self, private_key: Vec<u8>) -> Self {
        self.private_key = Some(Zeroizing::new(private_key));
        self
    }

    /// Set the node name.
    pub fn with_node_name(mut self, name: impl Into<String>) -> Self {
        self.node_name = Some(name.into());
        self
    }

    /// Set expiration.
    pub fn with_expiration(mut self, duration: std::time::Duration) -> Self {
        self.expires_at = Some(std::time::Instant::now() + duration);
        self
    }

    /// Check if the key has expired.
    pub fn is_expired(&self) -> bool {
        if let Some(expires_at) = self.expires_at {
            std::time::Instant::now() > expires_at
        } else {
            false
        }
    }

    /// Get the private key if available.
    pub fn private_key(&self) -> Option<&[u8]> {
        self.private_key.as_ref().map(|k| k.as_slice())
    }

    /// Check if this entry has a private key.
    pub fn has_private_key(&self) -> bool {
        self.private_key.is_some()
    }

    /// Get public key as base64.
    pub fn public_key_base64(&self) -> String {
        BASE64.encode(&self.public_key)
    }
}

impl std::fmt::Debug for KeyEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyEntry")
            .field("key_type", &self.key_type)
            .field("node_name", &self.node_name)
            .field(
                "public_key",
                &format!(
                    "{}... ({} bytes)",
                    &self.public_key_base64()[..8.min(self.public_key_base64().len())],
                    self.public_key.len()
                ),
            )
            .field("has_private_key", &self.private_key.is_some())
            .field("has_certificate", &self.certificate_chain.is_some())
            .finish()
    }
}

/// Cryptographic key store.
pub struct KeyStore {
    /// Keys indexed by ID.
    keys: Arc<RwLock<HashMap<String, KeyEntry>>>,

    /// Path to keystore directory.
    keystore_path: Option<PathBuf>,

    /// Random number generator.
    rng: rand::SystemRandom,
}

impl KeyStore {
    /// Create a new key store.
    pub fn new() -> Self {
        Self {
            keys: Arc::new(RwLock::new(HashMap::new())),
            keystore_path: None,
            rng: rand::SystemRandom::new(),
        }
    }

    /// Create a key store with a directory path.
    pub fn with_path(path: impl AsRef<Path>) -> Self {
        Self {
            keys: Arc::new(RwLock::new(HashMap::new())),
            keystore_path: Some(path.as_ref().to_path_buf()),
            rng: rand::SystemRandom::new(),
        }
    }

    /// Load keys from the keystore directory.
    pub fn load(&self) -> SecurityResult<usize> {
        let path = self
            .keystore_path
            .as_ref()
            .ok_or_else(|| SecurityError::KeyNotFound("No keystore path configured".to_string()))?;

        if !path.exists() {
            return Err(SecurityError::KeyNotFound(format!(
                "Keystore directory does not exist: {}",
                path.display()
            )));
        }

        let mut loaded = 0;

        // Load CA certificate
        let ca_cert_path = path.join("ca.cert.pem");
        if ca_cert_path.exists() {
            if let Ok(cert) = std::fs::read_to_string(&ca_cert_path) {
                let mut entry = KeyEntry::new(KeyType::Governance, Vec::new());
                entry.certificate_chain = Some(cert);
                self.store("ca", entry)?;
                loaded += 1;
                info!("Loaded CA certificate");
            }
        }

        // Load node keys
        let enclaves_path = path.join("enclaves");
        if enclaves_path.exists() {
            loaded += self.load_enclaves(&enclaves_path)?;
        }

        debug!(count = loaded, "Loaded keys from keystore");
        Ok(loaded)
    }

    /// Load enclave keys.
    fn load_enclaves(&self, path: &Path) -> SecurityResult<usize> {
        let mut loaded = 0;

        for entry in std::fs::read_dir(path).map_err(SecurityError::IoError)? {
            let entry = entry.map_err(SecurityError::IoError)?;
            let entry_path = entry.path();

            if entry_path.is_dir() {
                let node_name = entry_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();

                // Load identity certificate
                let cert_path = entry_path.join("cert.pem");
                let key_path = entry_path.join("key.pem");

                if cert_path.exists() {
                    let cert =
                        std::fs::read_to_string(&cert_path).map_err(SecurityError::IoError)?;

                    let mut key_entry =
                        KeyEntry::new(KeyType::Identity, Vec::new()).with_node_name(&node_name);
                    key_entry.certificate_chain = Some(cert);

                    // Load private key if available
                    if key_path.exists() {
                        let key_data = std::fs::read(&key_path).map_err(SecurityError::IoError)?;
                        key_entry = key_entry.with_private_key(key_data);
                    }

                    let key_id = format!("{}:{}", node_name, KeyType::Identity);
                    self.store(&key_id, key_entry)?;
                    loaded += 1;

                    debug!(node = %node_name, "Loaded node identity key");
                }
            }
        }

        Ok(loaded)
    }

    /// Generate a new Ed25519 key pair.
    pub fn generate_key_pair(
        &self,
        key_type: KeyType,
        node_name: Option<&str>,
    ) -> SecurityResult<KeyEntry> {
        let pkcs8_bytes = Ed25519KeyPair::generate_pkcs8(&self.rng)
            .map_err(|e| SecurityError::Internal(format!("Key generation failed: {}", e)))?;

        let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8_bytes.as_ref())
            .map_err(|e| SecurityError::Internal(format!("Invalid key pair: {}", e)))?;

        let public_key = key_pair.public_key().as_ref().to_vec();

        let mut entry =
            KeyEntry::new(key_type, public_key).with_private_key(pkcs8_bytes.as_ref().to_vec());

        if let Some(name) = node_name {
            entry = entry.with_node_name(name);
        }

        debug!(key_type = %key_type, node = ?node_name, "Generated new key pair");

        Ok(entry)
    }

    /// Store a key entry.
    pub fn store(&self, id: &str, entry: KeyEntry) -> SecurityResult<()> {
        let mut keys = self.keys.write();
        debug!(key_id = %id, key_type = %entry.key_type, "Storing key");
        keys.insert(id.to_string(), entry);
        Ok(())
    }

    /// Get a key entry by ID.
    pub fn get(&self, id: &str) -> SecurityResult<KeyEntry> {
        let keys = self.keys.read();
        keys.get(id)
            .cloned()
            .ok_or_else(|| SecurityError::KeyNotFound(id.to_string()))
    }

    /// Get keys by type.
    pub fn get_by_type(&self, key_type: KeyType) -> Vec<KeyEntry> {
        let keys = self.keys.read();
        keys.values()
            .filter(|e| e.key_type == key_type)
            .cloned()
            .collect()
    }

    /// Get keys for a node.
    pub fn get_for_node(&self, node_name: &str) -> Vec<KeyEntry> {
        let keys = self.keys.read();
        keys.values()
            .filter(|e| e.node_name.as_deref() == Some(node_name))
            .cloned()
            .collect()
    }

    /// Remove a key.
    pub fn remove(&self, id: &str) -> bool {
        let mut keys = self.keys.write();
        keys.remove(id).is_some()
    }

    /// List all key IDs.
    pub fn list(&self) -> Vec<String> {
        let keys = self.keys.read();
        keys.keys().cloned().collect()
    }

    /// Get the number of stored keys.
    pub fn len(&self) -> usize {
        let keys = self.keys.read();
        keys.len()
    }

    /// Check if the store is empty.
    pub fn is_empty(&self) -> bool {
        let keys = self.keys.read();
        keys.is_empty()
    }

    /// Clear expired keys.
    pub fn cleanup_expired(&self) -> usize {
        let mut keys = self.keys.write();
        let before = keys.len();

        keys.retain(|id, entry| {
            if entry.is_expired() {
                debug!(key_id = %id, "Removing expired key");
                false
            } else {
                true
            }
        });

        before - keys.len()
    }

    /// Sign data using a key.
    pub fn sign(&self, key_id: &str, data: &[u8]) -> SecurityResult<Vec<u8>> {
        let entry = self.get(key_id)?;

        let private_key = entry.private_key().ok_or_else(|| {
            SecurityError::InvalidKey(format!("Key '{}' has no private key", key_id))
        })?;

        let key_pair = Ed25519KeyPair::from_pkcs8(private_key)
            .map_err(|e| SecurityError::InvalidKey(format!("Invalid key: {}", e)))?;

        let signature = key_pair.sign(data);

        Ok(signature.as_ref().to_vec())
    }

    /// Verify a signature.
    pub fn verify(&self, key_id: &str, data: &[u8], sig: &[u8]) -> SecurityResult<bool> {
        let entry = self.get(key_id)?;

        let public_key = signature::UnparsedPublicKey::new(&signature::ED25519, &entry.public_key);

        match public_key.verify(data, sig) {
            Ok(()) => Ok(true),
            Err(_) => Ok(false),
        }
    }
}

impl Default for KeyStore {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for KeyStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys = self.keys.read();
        f.debug_struct("KeyStore")
            .field("path", &self.keystore_path)
            .field("key_count", &keys.len())
            .field("keys", &keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_entry_creation() {
        let entry = KeyEntry::new(KeyType::Identity, vec![1, 2, 3]);
        assert_eq!(entry.key_type, KeyType::Identity);
        assert!(!entry.has_private_key());
        assert!(!entry.is_expired());
    }

    #[test]
    fn test_key_entry_with_private_key() {
        let entry = KeyEntry::new(KeyType::Identity, vec![1, 2, 3]).with_private_key(vec![4, 5, 6]);

        assert!(entry.has_private_key());
        assert_eq!(entry.private_key(), Some(&[4u8, 5, 6][..]));
    }

    #[test]
    fn test_key_expiration() {
        let entry = KeyEntry::new(KeyType::Session, vec![1, 2, 3])
            .with_expiration(std::time::Duration::from_millis(1));

        std::thread::sleep(std::time::Duration::from_millis(10));
        assert!(entry.is_expired());
    }

    #[test]
    fn test_keystore_operations() {
        let store = KeyStore::new();

        let entry = KeyEntry::new(KeyType::Identity, vec![1, 2, 3]).with_node_name("test_node");

        store.store("test", entry).unwrap();

        assert!(store.get("test").is_ok());
        assert_eq!(store.len(), 1);
        assert!(!store.is_empty());

        let retrieved = store.get("test").unwrap();
        assert_eq!(retrieved.key_type, KeyType::Identity);
        assert_eq!(retrieved.node_name, Some("test_node".to_string()));
    }

    #[test]
    fn test_key_not_found() {
        let store = KeyStore::new();
        let result = store.get("nonexistent");
        assert!(matches!(result, Err(SecurityError::KeyNotFound(_))));
    }

    #[test]
    fn test_generate_and_sign() {
        let store = KeyStore::new();

        let entry = store
            .generate_key_pair(KeyType::Identity, Some("signer"))
            .unwrap();
        store.store("signer", entry).unwrap();

        let data = b"test message";
        let signature = store.sign("signer", data).unwrap();

        // Signature should be 64 bytes for Ed25519
        assert_eq!(signature.len(), 64);
    }

    #[test]
    fn test_get_by_type() {
        let store = KeyStore::new();

        store
            .store("id1", KeyEntry::new(KeyType::Identity, vec![1]))
            .unwrap();
        store
            .store("id2", KeyEntry::new(KeyType::Identity, vec![2]))
            .unwrap();
        store
            .store("session", KeyEntry::new(KeyType::Session, vec![3]))
            .unwrap();

        let identity_keys = store.get_by_type(KeyType::Identity);
        assert_eq!(identity_keys.len(), 2);

        let session_keys = store.get_by_type(KeyType::Session);
        assert_eq!(session_keys.len(), 1);
    }

    #[test]
    fn test_get_for_node() {
        let store = KeyStore::new();

        store
            .store(
                "k1",
                KeyEntry::new(KeyType::Identity, vec![1]).with_node_name("robot1"),
            )
            .unwrap();
        store
            .store(
                "k2",
                KeyEntry::new(KeyType::Permissions, vec![2]).with_node_name("robot1"),
            )
            .unwrap();
        store
            .store(
                "k3",
                KeyEntry::new(KeyType::Identity, vec![3]).with_node_name("robot2"),
            )
            .unwrap();

        let robot1_keys = store.get_for_node("robot1");
        assert_eq!(robot1_keys.len(), 2);

        let robot2_keys = store.get_for_node("robot2");
        assert_eq!(robot2_keys.len(), 1);
    }

    #[test]
    fn test_cleanup_expired() {
        let store = KeyStore::new();

        store
            .store("valid", KeyEntry::new(KeyType::Identity, vec![1]))
            .unwrap();
        store
            .store(
                "expired",
                KeyEntry::new(KeyType::Session, vec![2])
                    .with_expiration(std::time::Duration::from_millis(1)),
            )
            .unwrap();

        std::thread::sleep(std::time::Duration::from_millis(10));

        let removed = store.cleanup_expired();
        assert_eq!(removed, 1);
        assert_eq!(store.len(), 1);
        assert!(store.get("valid").is_ok());
        assert!(store.get("expired").is_err());
    }
}
