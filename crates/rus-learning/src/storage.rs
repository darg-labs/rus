//! Episode storage with rolling window and compression.
//!
//! Provides on-robot storage for episodes with automatic cleanup
//! and optional compression.

use crate::episode::{Episode, EpisodeId, EpisodeStatus};
use crate::error::{LearningError, LearningResult};
use chrono::{DateTime, Duration, Utc};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::fs;
use tracing::{debug, info, warn};

/// Configuration for episode storage.
#[derive(Debug, Clone)]
pub struct StorageConfig {
    /// Base directory for storage.
    pub base_path: PathBuf,

    /// Maximum number of episodes to keep.
    pub max_episodes: usize,

    /// Maximum storage size in bytes.
    pub max_size_bytes: u64,

    /// Maximum age for episodes (older are deleted).
    pub max_age: Duration,

    /// Whether to compress stored episodes.
    pub compress: bool,

    /// Whether to sync to disk immediately.
    pub sync_on_write: bool,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            base_path: PathBuf::from("./episodes"),
            max_episodes: 1000,
            max_size_bytes: 100 * 1024 * 1024, // 100 MB
            max_age: Duration::days(30),
            compress: true,
            sync_on_write: false,
        }
    }
}

impl StorageConfig {
    /// Create a new config with base path.
    pub fn new(base_path: impl Into<PathBuf>) -> Self {
        Self {
            base_path: base_path.into(),
            ..Default::default()
        }
    }

    /// Set maximum episodes.
    pub fn with_max_episodes(mut self, max: usize) -> Self {
        self.max_episodes = max;
        self
    }

    /// Set maximum size.
    pub fn with_max_size(mut self, bytes: u64) -> Self {
        self.max_size_bytes = bytes;
        self
    }

    /// Set maximum age.
    pub fn with_max_age(mut self, age: Duration) -> Self {
        self.max_age = age;
        self
    }

    /// Enable/disable compression.
    pub fn with_compression(mut self, compress: bool) -> Self {
        self.compress = compress;
        self
    }
}

/// Index entry for an episode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeIndexEntry {
    /// Episode ID.
    pub id: EpisodeId,

    /// File path.
    pub path: String,

    /// Creation timestamp.
    pub created_at: DateTime<Utc>,

    /// Episode status.
    pub status: EpisodeStatus,

    /// File size in bytes.
    pub size_bytes: u64,

    /// Whether compressed.
    pub compressed: bool,

    /// Tags for filtering.
    pub tags: Vec<String>,
}

/// Episode index for fast lookups.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EpisodeIndex {
    /// Entries by ID.
    entries: HashMap<EpisodeId, EpisodeIndexEntry>,

    /// Last updated timestamp.
    pub updated_at: DateTime<Utc>,

    /// Total size in bytes.
    pub total_size_bytes: u64,
}

impl EpisodeIndex {
    /// Create a new empty index.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            updated_at: Utc::now(),
            total_size_bytes: 0,
        }
    }

    /// Add an entry.
    pub fn add(&mut self, entry: EpisodeIndexEntry) {
        self.total_size_bytes += entry.size_bytes;
        self.entries.insert(entry.id, entry);
        self.updated_at = Utc::now();
    }

    /// Remove an entry.
    pub fn remove(&mut self, id: &EpisodeId) -> Option<EpisodeIndexEntry> {
        let entry = self.entries.remove(id);
        if let Some(ref e) = entry {
            self.total_size_bytes = self.total_size_bytes.saturating_sub(e.size_bytes);
        }
        self.updated_at = Utc::now();
        entry
    }

    /// Get an entry.
    pub fn get(&self, id: &EpisodeId) -> Option<&EpisodeIndexEntry> {
        self.entries.get(id)
    }

    /// Get all entries.
    pub fn entries(&self) -> impl Iterator<Item = &EpisodeIndexEntry> {
        self.entries.values()
    }

    /// Get entry count.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Get oldest entries for cleanup.
    pub fn oldest(&self, count: usize) -> Vec<EpisodeId> {
        let mut entries: Vec<_> = self.entries.values().collect();
        entries.sort_by_key(|e| e.created_at);
        entries.into_iter().take(count).map(|e| e.id).collect()
    }

    /// Get entries older than a timestamp.
    pub fn older_than(&self, timestamp: DateTime<Utc>) -> Vec<EpisodeId> {
        self.entries
            .values()
            .filter(|e| e.created_at < timestamp)
            .map(|e| e.id)
            .collect()
    }

    /// Filter entries by tag.
    pub fn with_tag(&self, tag: &str) -> Vec<&EpisodeIndexEntry> {
        self.entries
            .values()
            .filter(|e| e.tags.contains(&tag.to_string()))
            .collect()
    }
}

/// Episode store for persisting episodes to disk.
pub struct EpisodeStore {
    /// Configuration.
    config: StorageConfig,

    /// Episode index.
    index: Arc<RwLock<EpisodeIndex>>,

    /// Whether initialized.
    initialized: bool,
}

impl EpisodeStore {
    /// Create a new episode store.
    pub async fn new(config: StorageConfig) -> LearningResult<Self> {
        // Create directory if it doesn't exist
        fs::create_dir_all(&config.base_path).await?;

        let mut store = Self {
            config,
            index: Arc::new(RwLock::new(EpisodeIndex::new())),
            initialized: false,
        };

        // Load existing index
        store.load_index().await?;
        store.initialized = true;

        Ok(store)
    }

    /// Create with default config at path.
    pub async fn at_path(path: impl Into<PathBuf>) -> LearningResult<Self> {
        Self::new(StorageConfig::new(path)).await
    }

    /// Load or create the index.
    async fn load_index(&mut self) -> LearningResult<()> {
        let index_path = self.config.base_path.join("index.json");

        if index_path.exists() {
            let content = fs::read_to_string(&index_path).await?;
            let index: EpisodeIndex = serde_json::from_str(&content)?;
            *self.index.write() = index;
            debug!(entries = self.index.read().len(), "Loaded episode index");
        } else {
            // Scan directory for episodes
            self.rebuild_index().await?;
        }

        Ok(())
    }

    /// Rebuild index from disk.
    async fn rebuild_index(&mut self) -> LearningResult<()> {
        let mut index = EpisodeIndex::new();
        let mut entries = fs::read_dir(&self.config.base_path).await?;

        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();

            if path
                .extension()
                .map(|e| e == "json" || e == "gz")
                .unwrap_or(false)
            {
                if let Ok(episode) = self.load_episode_from_path(&path).await {
                    let metadata = entry.metadata().await?;
                    let entry = EpisodeIndexEntry {
                        id: episode.id,
                        path: path.to_string_lossy().to_string(),
                        created_at: episode.started_at,
                        status: episode.status,
                        size_bytes: metadata.len(),
                        compressed: path.extension().map(|e| e == "gz").unwrap_or(false),
                        tags: episode.metadata.tags.clone(),
                    };
                    index.add(entry);
                }
            }
        }

        *self.index.write() = index;
        self.save_index().await?;

        info!(entries = self.index.read().len(), "Rebuilt episode index");
        Ok(())
    }

    /// Save the index to disk.
    async fn save_index(&self) -> LearningResult<()> {
        let index_path = self.config.base_path.join("index.json");
        let content = serde_json::to_string_pretty(&*self.index.read())?;
        fs::write(&index_path, content).await?;
        Ok(())
    }

    /// Store an episode.
    pub async fn store(&self, episode: &Episode) -> LearningResult<()> {
        // Validate episode
        episode.validate()?;

        // Generate filename
        let filename = if self.config.compress {
            format!("{}.json.gz", episode.id)
        } else {
            format!("{}.json", episode.id)
        };
        let path = self.config.base_path.join(&filename);

        // Serialize
        let json = episode.to_json()?;

        // Write (optionally compressed)
        if self.config.compress {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(json.as_bytes())?;
            let compressed = encoder.finish()?;
            fs::write(&path, &compressed).await?;
        } else {
            fs::write(&path, &json).await?;
        }

        // Update index
        let metadata = fs::metadata(&path).await?;
        let entry = EpisodeIndexEntry {
            id: episode.id,
            path: path.to_string_lossy().to_string(),
            created_at: episode.started_at,
            status: episode.status,
            size_bytes: metadata.len(),
            compressed: self.config.compress,
            tags: episode.metadata.tags.clone(),
        };
        self.index.write().add(entry);

        // Save index
        self.save_index().await?;

        // Run cleanup if needed
        self.cleanup().await?;

        debug!(id = %episode.id, "Stored episode");
        Ok(())
    }

    /// Load an episode by ID.
    pub async fn load(&self, id: &EpisodeId) -> LearningResult<Episode> {
        let entry = self
            .index
            .read()
            .get(id)
            .cloned()
            .ok_or_else(|| LearningError::EpisodeNotFound { id: id.to_string() })?;

        self.load_episode_from_path(Path::new(&entry.path)).await
    }

    /// Load episode from path.
    async fn load_episode_from_path(&self, path: &Path) -> LearningResult<Episode> {
        let content = fs::read(path).await?;

        let json = if path.extension().map(|e| e == "gz").unwrap_or(false) {
            let mut decoder = GzDecoder::new(&content[..]);
            let mut json = String::new();
            decoder.read_to_string(&mut json)?;
            json
        } else {
            String::from_utf8_lossy(&content).to_string()
        };

        Episode::from_json(&json)
    }

    /// Delete an episode.
    pub async fn delete(&self, id: &EpisodeId) -> LearningResult<()> {
        let entry = self
            .index
            .write()
            .remove(id)
            .ok_or_else(|| LearningError::EpisodeNotFound { id: id.to_string() })?;

        // Delete file
        fs::remove_file(&entry.path).await?;

        // Save index
        self.save_index().await?;

        debug!(id = %id, "Deleted episode");
        Ok(())
    }

    /// List all episode IDs.
    pub fn list(&self) -> Vec<EpisodeId> {
        self.index.read().entries().map(|e| e.id).collect()
    }

    /// Get episode count.
    pub fn count(&self) -> usize {
        self.index.read().len()
    }

    /// Get total storage size.
    pub fn size_bytes(&self) -> u64 {
        self.index.read().total_size_bytes
    }

    /// Run cleanup to enforce limits.
    pub async fn cleanup(&self) -> LearningResult<usize> {
        let mut deleted = 0;
        // Check age limit (scope the read guard so it is not held across await)
        let cutoff = Utc::now() - self.config.max_age;
        let old_episodes = self.index.read().older_than(cutoff);

        for id in old_episodes {
            if let Err(e) = self.delete(&id).await {
                warn!(id = %id, error = %e, "Failed to delete old episode");
            } else {
                deleted += 1;
            }
        }

        // Check count limit
        let count = self.index.read().len();
        if count > self.config.max_episodes {
            let to_delete = count - self.config.max_episodes;
            let oldest = self.index.read().oldest(to_delete);

            for id in oldest {
                if let Err(e) = self.delete(&id).await {
                    warn!(id = %id, error = %e, "Failed to delete oldest episode");
                } else {
                    deleted += 1;
                }
            }
        }

        // Check size limit
        while self.index.read().total_size_bytes > self.config.max_size_bytes {
            let oldest = self.index.read().oldest(1);
            if let Some(id) = oldest.first() {
                if let Err(e) = self.delete(id).await {
                    warn!(id = %id, error = %e, "Failed to delete for size limit");
                    break;
                }
                deleted += 1;
            } else {
                break;
            }
        }

        if deleted > 0 {
            info!(deleted = deleted, "Cleaned up episodes");
        }

        Ok(deleted)
    }

    /// Query episodes by status.
    pub fn by_status(&self, status: EpisodeStatus) -> Vec<EpisodeId> {
        self.index
            .read()
            .entries()
            .filter(|e| e.status == status)
            .map(|e| e.id)
            .collect()
    }

    /// Query episodes by tag.
    pub fn by_tag(&self, tag: &str) -> Vec<EpisodeId> {
        self.index
            .read()
            .with_tag(tag)
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    /// Export episodes for fleet backend.
    pub async fn export(
        &self,
        ids: &[EpisodeId],
        pseudonymize: bool,
    ) -> LearningResult<Vec<Episode>> {
        let mut episodes = Vec::new();

        for id in ids {
            let mut episode = self.load(id).await?;
            if pseudonymize {
                episode.pseudonymize();
            }
            episodes.push(episode);
        }

        Ok(episodes)
    }
}

/// Rolling storage with automatic rotation.
pub struct RollingStorage {
    /// Episode store.
    store: EpisodeStore,

    /// Current episode ID being written to.
    current_episode: Arc<RwLock<Option<EpisodeId>>>,
}

impl RollingStorage {
    /// Create new rolling storage.
    pub async fn new(config: StorageConfig) -> LearningResult<Self> {
        let store = EpisodeStore::new(config).await?;

        Ok(Self {
            store,
            current_episode: Arc::new(RwLock::new(None)),
        })
    }

    /// Get the underlying store.
    pub fn store(&self) -> &EpisodeStore {
        &self.store
    }

    /// Set current episode.
    pub fn set_current(&self, id: EpisodeId) {
        *self.current_episode.write() = Some(id);
    }

    /// Get current episode ID.
    pub fn current(&self) -> Option<EpisodeId> {
        *self.current_episode.read()
    }

    /// Clear current episode.
    pub fn clear_current(&self) {
        *self.current_episode.write() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episode::EpisodeBuilder;
    use crate::event::{LearningEvent, SkillEvent};
    use tempfile::TempDir;
    use uuid::Uuid;

    async fn create_test_store() -> (EpisodeStore, TempDir) {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::new(temp_dir.path()).with_compression(false);
        let store = EpisodeStore::new(config).await.unwrap();
        (store, temp_dir)
    }

    fn create_test_episode() -> Episode {
        let mut episode = EpisodeBuilder::skill_execution()
            .robot_id("test_robot")
            .environment("test_env")
            .tag("test")
            .build();

        episode.add_event(LearningEvent::Skill(SkillEvent::started(
            Uuid::new_v4(),
            "test_skill",
            None,
        )));

        episode.complete(EpisodeStatus::Succeeded);
        episode
    }

    #[tokio::test]
    async fn test_store_and_load() {
        let (store, _temp) = create_test_store().await;
        let episode = create_test_episode();
        let id = episode.id;

        store.store(&episode).await.unwrap();
        assert_eq!(store.count(), 1);

        let loaded = store.load(&id).await.unwrap();
        assert_eq!(loaded.id, episode.id);
        assert_eq!(loaded.metadata.robot_id, "test_robot");
    }

    #[tokio::test]
    async fn test_delete() {
        let (store, _temp) = create_test_store().await;
        let episode = create_test_episode();
        let id = episode.id;

        store.store(&episode).await.unwrap();
        assert_eq!(store.count(), 1);

        store.delete(&id).await.unwrap();
        assert_eq!(store.count(), 0);
    }

    #[tokio::test]
    async fn test_list_and_query() {
        let (store, _temp) = create_test_store().await;

        // Store multiple episodes
        for _ in 0..3 {
            let episode = create_test_episode();
            store.store(&episode).await.unwrap();
        }

        assert_eq!(store.count(), 3);
        assert_eq!(store.list().len(), 3);
        assert_eq!(store.by_status(EpisodeStatus::Succeeded).len(), 3);
        assert_eq!(store.by_tag("test").len(), 3);
    }

    #[tokio::test]
    async fn test_compressed_storage() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::new(temp_dir.path()).with_compression(true);
        let store = EpisodeStore::new(config).await.unwrap();

        let episode = create_test_episode();
        let id = episode.id;

        store.store(&episode).await.unwrap();

        let loaded = store.load(&id).await.unwrap();
        assert_eq!(loaded.id, episode.id);
    }

    #[tokio::test]
    async fn test_cleanup_by_count() {
        let temp_dir = TempDir::new().unwrap();
        let config = StorageConfig::new(temp_dir.path())
            .with_max_episodes(2)
            .with_compression(false);
        let store = EpisodeStore::new(config).await.unwrap();

        // Store 3 episodes
        for _ in 0..3 {
            let episode = create_test_episode();
            store.store(&episode).await.unwrap();
        }

        // Should have cleaned up to 2
        assert!(store.count() <= 2);
    }

    #[tokio::test]
    async fn test_export_with_pseudonymization() {
        let (store, _temp) = create_test_store().await;

        let mut episode = create_test_episode();
        episode.metadata.user_id = Some("real_user".to_string());
        let id = episode.id;

        store.store(&episode).await.unwrap();

        let exported = store.export(&[id], true).await.unwrap();
        assert_eq!(exported.len(), 1);
        assert_ne!(exported[0].metadata.user_id.as_ref().unwrap(), "real_user");
    }

    #[test]
    fn test_episode_index() {
        let mut index = EpisodeIndex::new();

        let entry = EpisodeIndexEntry {
            id: Uuid::new_v4(),
            path: "/test/path".to_string(),
            created_at: Utc::now(),
            status: EpisodeStatus::Succeeded,
            size_bytes: 1024,
            compressed: false,
            tags: vec!["test".to_string()],
        };

        index.add(entry.clone());
        assert_eq!(index.len(), 1);
        assert_eq!(index.total_size_bytes, 1024);

        index.remove(&entry.id);
        assert!(index.is_empty());
        assert_eq!(index.total_size_bytes, 0);
    }
}
