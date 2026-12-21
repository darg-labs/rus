//! Model artifact registry and deployment management.
//!
//! Manages model versions, shadow mode testing, and staged rollouts.

use crate::error::{LearningError, LearningResult};
use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;
use tracing::info;

/// Model version identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelVersion {
    /// Major version.
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Patch version.
    pub patch: u32,
    /// Optional pre-release tag.
    pub prerelease: Option<String>,
}

impl ModelVersion {
    /// Create a new version.
    pub fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
            prerelease: None,
        }
    }

    /// Add prerelease tag.
    pub fn with_prerelease(mut self, tag: impl Into<String>) -> Self {
        self.prerelease = Some(tag.into());
        self
    }

    /// Parse from string.
    pub fn parse(s: &str) -> LearningResult<Self> {
        let (version_part, prerelease) = if let Some(idx) = s.find('-') {
            (&s[..idx], Some(s[idx + 1..].to_string()))
        } else {
            (s, None)
        };

        let parts: Vec<&str> = version_part.split('.').collect();
        if parts.len() != 3 {
            return Err(LearningError::invalid_artifact(format!(
                "Invalid version format: {}",
                s
            )));
        }

        let major = parts[0]
            .parse()
            .map_err(|_| LearningError::invalid_artifact("Invalid major version"))?;
        let minor = parts[1]
            .parse()
            .map_err(|_| LearningError::invalid_artifact("Invalid minor version"))?;
        let patch = parts[2]
            .parse()
            .map_err(|_| LearningError::invalid_artifact("Invalid patch version"))?;

        Ok(Self {
            major,
            minor,
            patch,
            prerelease,
        })
    }

    /// Check if this is a prerelease version.
    pub fn is_prerelease(&self) -> bool {
        self.prerelease.is_some()
    }
}

impl std::fmt::Display for ModelVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(ref pre) = self.prerelease {
            write!(f, "{}.{}.{}-{}", self.major, self.minor, self.patch, pre)
        } else {
            write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
        }
    }
}

impl PartialOrd for ModelVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ModelVersion {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match self.major.cmp(&other.major) {
            std::cmp::Ordering::Equal => {}
            ord => return ord,
        }
        match self.minor.cmp(&other.minor) {
            std::cmp::Ordering::Equal => {}
            ord => return ord,
        }
        match self.patch.cmp(&other.patch) {
            std::cmp::Ordering::Equal => {}
            ord => return ord,
        }
        // Prerelease versions are less than non-prerelease
        match (&self.prerelease, &other.prerelease) {
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(a), Some(b)) => a.cmp(b),
            (None, None) => std::cmp::Ordering::Equal,
        }
    }
}

/// Model status in the registry.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelStatus {
    /// Model is registered but not deployed.
    Registered,
    /// Model is in shadow mode testing.
    Shadow,
    /// Model is deployed as canary.
    Canary,
    /// Model is the active production model.
    Active,
    /// Model is deprecated.
    Deprecated,
    /// Model has been removed.
    Removed,
}

/// A model artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelArtifact {
    /// Model name.
    pub name: String,

    /// Version.
    pub version: ModelVersion,

    /// Current status.
    pub status: ModelStatus,

    /// SHA-256 checksum of the model file.
    pub checksum: String,

    /// File path.
    pub path: PathBuf,

    /// File size in bytes.
    pub size_bytes: u64,

    /// Model type (e.g., "onnx", "torch", "tflite").
    pub model_type: String,

    /// Input schema.
    pub input_schema: Option<serde_json::Value>,

    /// Output schema.
    pub output_schema: Option<serde_json::Value>,

    /// Compatible runtime versions.
    pub compatible_versions: Vec<String>,

    /// Performance metrics from testing.
    pub metrics: Option<ModelMetrics>,

    /// Creation timestamp.
    pub created_at: DateTime<Utc>,

    /// Last updated timestamp.
    pub updated_at: DateTime<Utc>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Performance metrics for a model.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelMetrics {
    /// Average inference latency in milliseconds.
    pub avg_latency_ms: f64,

    /// 95th percentile latency.
    pub p95_latency_ms: f64,

    /// Throughput (inferences per second).
    pub throughput: f64,

    /// Memory usage in bytes.
    pub memory_bytes: u64,

    /// Accuracy or other quality metric.
    pub accuracy: Option<f64>,

    /// Number of test samples.
    pub test_samples: usize,
}

impl ModelArtifact {
    /// Create a new model artifact.
    pub fn new(
        name: impl Into<String>,
        version: ModelVersion,
        path: impl Into<PathBuf>,
        model_type: impl Into<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            name: name.into(),
            version,
            status: ModelStatus::Registered,
            checksum: String::new(),
            path: path.into(),
            size_bytes: 0,
            model_type: model_type.into(),
            input_schema: None,
            output_schema: None,
            compatible_versions: Vec::new(),
            metrics: None,
            created_at: now,
            updated_at: now,
            metadata: HashMap::new(),
        }
    }

    /// Compute checksum from file.
    pub async fn compute_checksum(&mut self) -> LearningResult<()> {
        let content = fs::read(&self.path).await?;
        let mut hasher = Sha256::new();
        hasher.update(&content);
        self.checksum = hex::encode(hasher.finalize());
        self.size_bytes = content.len() as u64;
        Ok(())
    }

    /// Verify checksum.
    pub async fn verify_checksum(&self) -> LearningResult<bool> {
        let content = fs::read(&self.path).await?;
        let mut hasher = Sha256::new();
        hasher.update(&content);
        let computed = hex::encode(hasher.finalize());
        Ok(computed == self.checksum)
    }

    /// Get full identifier.
    pub fn identifier(&self) -> String {
        format!("{}@{}", self.name, self.version)
    }

    /// Set input schema.
    pub fn with_input_schema(mut self, schema: serde_json::Value) -> Self {
        self.input_schema = Some(schema);
        self
    }

    /// Set output schema.
    pub fn with_output_schema(mut self, schema: serde_json::Value) -> Self {
        self.output_schema = Some(schema);
        self
    }

    /// Add compatible version.
    pub fn with_compatible_version(mut self, version: impl Into<String>) -> Self {
        self.compatible_versions.push(version.into());
        self
    }

    /// Set metrics.
    pub fn with_metrics(mut self, metrics: ModelMetrics) -> Self {
        self.metrics = Some(metrics);
        self
    }
}

/// Configuration for shadow mode.
#[derive(Debug, Clone)]
pub struct ShadowModeConfig {
    /// Percentage of requests to route to shadow model (0-100).
    pub sample_rate: u32,

    /// Whether to log shadow predictions.
    pub log_predictions: bool,

    /// Whether to compare with production.
    pub compare_with_production: bool,

    /// Maximum shadow duration.
    pub max_duration: std::time::Duration,
}

impl Default for ShadowModeConfig {
    fn default() -> Self {
        Self {
            sample_rate: 100,
            log_predictions: true,
            compare_with_production: true,
            max_duration: std::time::Duration::from_secs(24 * 3600), // 24 hours
        }
    }
}

/// Shadow mode controller.
pub struct ShadowMode {
    /// Configuration.
    config: ShadowModeConfig,

    /// Shadow model.
    shadow_model: ModelArtifact,

    /// Production model.
    #[allow(dead_code)]
    production_model: ModelArtifact,

    /// Start timestamp.
    started_at: DateTime<Utc>,

    /// Comparison results.
    comparisons: Arc<RwLock<Vec<ShadowComparison>>>,
}

/// Comparison result from shadow mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowComparison {
    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Input hash (for deduplication).
    pub input_hash: String,

    /// Production output.
    pub production_output: serde_json::Value,

    /// Shadow output.
    pub shadow_output: serde_json::Value,

    /// Whether outputs match.
    pub outputs_match: bool,

    /// Production latency.
    pub production_latency_ms: u64,

    /// Shadow latency.
    pub shadow_latency_ms: u64,
}

impl ShadowMode {
    /// Create new shadow mode.
    pub fn new(
        config: ShadowModeConfig,
        shadow_model: ModelArtifact,
        production_model: ModelArtifact,
    ) -> Self {
        Self {
            config,
            shadow_model,
            production_model,
            started_at: Utc::now(),
            comparisons: Arc::new(RwLock::new(Vec::new())),
        }
    }

    /// Check if shadow mode is still active.
    pub fn is_active(&self) -> bool {
        let elapsed = Utc::now() - self.started_at;
        elapsed
            < chrono::Duration::from_std(self.config.max_duration).unwrap_or(chrono::Duration::MAX)
    }

    /// Record a comparison.
    pub fn record_comparison(&self, comparison: ShadowComparison) {
        self.comparisons.write().push(comparison);
    }

    /// Get comparison statistics.
    pub fn statistics(&self) -> ShadowStatistics {
        let comparisons = self.comparisons.read();

        let total = comparisons.len();
        let matches = comparisons.iter().filter(|c| c.outputs_match).count();
        let match_rate = if total > 0 {
            matches as f64 / total as f64
        } else {
            0.0
        };

        let prod_latencies: Vec<f64> = comparisons
            .iter()
            .map(|c| c.production_latency_ms as f64)
            .collect();
        let shadow_latencies: Vec<f64> = comparisons
            .iter()
            .map(|c| c.shadow_latency_ms as f64)
            .collect();

        let avg_prod_latency = if !prod_latencies.is_empty() {
            prod_latencies.iter().sum::<f64>() / prod_latencies.len() as f64
        } else {
            0.0
        };

        let avg_shadow_latency = if !shadow_latencies.is_empty() {
            shadow_latencies.iter().sum::<f64>() / shadow_latencies.len() as f64
        } else {
            0.0
        };

        ShadowStatistics {
            total_comparisons: total,
            match_rate,
            avg_production_latency_ms: avg_prod_latency,
            avg_shadow_latency_ms: avg_shadow_latency,
            duration_hours: (Utc::now() - self.started_at).num_hours() as f64,
        }
    }

    /// Check if shadow model should be promoted.
    pub fn should_promote(&self, min_samples: usize, min_match_rate: f64) -> bool {
        let stats = self.statistics();
        stats.total_comparisons >= min_samples && stats.match_rate >= min_match_rate
    }
}

/// Statistics from shadow mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShadowStatistics {
    /// Total comparisons made.
    pub total_comparisons: usize,
    /// Output match rate.
    pub match_rate: f64,
    /// Average production latency.
    pub avg_production_latency_ms: f64,
    /// Average shadow latency.
    pub avg_shadow_latency_ms: f64,
    /// Duration in hours.
    pub duration_hours: f64,
}

/// Model registry for managing model artifacts.
pub struct ModelRegistry {
    /// Base path for model storage.
    #[allow(dead_code)]
    base_path: PathBuf,

    /// Registered models by name.
    models: Arc<RwLock<HashMap<String, Vec<ModelArtifact>>>>,

    /// Active model for each name.
    active: Arc<RwLock<HashMap<String, ModelVersion>>>,

    /// Active shadow modes.
    shadow_modes: Arc<RwLock<HashMap<String, ShadowMode>>>,
}

impl ModelRegistry {
    /// Create a new model registry.
    pub async fn new(base_path: impl Into<PathBuf>) -> LearningResult<Self> {
        let base_path = base_path.into();
        fs::create_dir_all(&base_path).await?;

        Ok(Self {
            base_path,
            models: Arc::new(RwLock::new(HashMap::new())),
            active: Arc::new(RwLock::new(HashMap::new())),
            shadow_modes: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// Register a model artifact.
    pub async fn register(&self, mut artifact: ModelArtifact) -> LearningResult<()> {
        // Compute checksum if not set
        if artifact.checksum.is_empty() {
            artifact.compute_checksum().await?;
        }

        // Verify file exists
        if !artifact.path.exists() {
            return Err(LearningError::invalid_artifact(format!(
                "Model file not found: {:?}",
                artifact.path
            )));
        }

        let name = artifact.name.clone();

        self.models
            .write()
            .entry(name.clone())
            .or_default()
            .push(artifact.clone());

        info!(
            model = %artifact.identifier(),
            "Registered model artifact"
        );

        Ok(())
    }

    /// Get all versions of a model.
    pub fn get_versions(&self, name: &str) -> Vec<ModelVersion> {
        self.models
            .read()
            .get(name)
            .map(|artifacts| artifacts.iter().map(|a| a.version.clone()).collect())
            .unwrap_or_default()
    }

    /// Get a specific model artifact.
    pub fn get(&self, name: &str, version: &ModelVersion) -> Option<ModelArtifact> {
        self.models
            .read()
            .get(name)
            .and_then(|artifacts| artifacts.iter().find(|a| &a.version == version).cloned())
    }

    /// Get the latest version of a model.
    pub fn get_latest(&self, name: &str) -> Option<ModelArtifact> {
        self.models.read().get(name).and_then(|artifacts| {
            artifacts
                .iter()
                .filter(|a| !a.version.is_prerelease())
                .max_by_key(|a| &a.version)
                .cloned()
        })
    }

    /// Get the active model.
    pub fn get_active(&self, name: &str) -> Option<ModelArtifact> {
        let version = self.active.read().get(name).cloned()?;
        self.get(name, &version)
    }

    /// Activate a model version.
    pub fn activate(&self, name: &str, version: &ModelVersion) -> LearningResult<()> {
        // Verify model exists
        if self.get(name, version).is_none() {
            return Err(LearningError::VersionNotFound {
                name: name.to_string(),
                version: version.to_string(),
            });
        }

        // Update status
        if let Some(artifacts) = self.models.write().get_mut(name) {
            for artifact in artifacts {
                if &artifact.version == version {
                    artifact.status = ModelStatus::Active;
                } else if artifact.status == ModelStatus::Active {
                    artifact.status = ModelStatus::Deprecated;
                }
            }
        }

        self.active
            .write()
            .insert(name.to_string(), version.clone());

        info!(model = %name, version = %version, "Activated model");
        Ok(())
    }

    /// Start shadow mode for a model.
    pub fn start_shadow_mode(
        &self,
        name: &str,
        shadow_version: &ModelVersion,
        config: ShadowModeConfig,
    ) -> LearningResult<()> {
        let production = self
            .get_active(name)
            .ok_or_else(|| LearningError::ModelNotFound {
                name: name.to_string(),
            })?;

        let shadow =
            self.get(name, shadow_version)
                .ok_or_else(|| LearningError::VersionNotFound {
                    name: name.to_string(),
                    version: shadow_version.to_string(),
                })?;

        let shadow_mode = ShadowMode::new(config, shadow, production);
        self.shadow_modes
            .write()
            .insert(name.to_string(), shadow_mode);

        // Update status
        if let Some(artifacts) = self.models.write().get_mut(name) {
            for artifact in artifacts {
                if &artifact.version == shadow_version {
                    artifact.status = ModelStatus::Shadow;
                }
            }
        }

        info!(
            model = %name,
            version = %shadow_version,
            "Started shadow mode"
        );

        Ok(())
    }

    /// Stop shadow mode.
    pub fn stop_shadow_mode(&self, name: &str) -> Option<ShadowStatistics> {
        let mode = self.shadow_modes.write().remove(name)?;
        let stats = mode.statistics();

        // Reset status
        if let Some(artifacts) = self.models.write().get_mut(name) {
            for artifact in artifacts {
                if artifact.status == ModelStatus::Shadow {
                    artifact.status = ModelStatus::Registered;
                }
            }
        }

        info!(model = %name, "Stopped shadow mode");
        Some(stats)
    }

    /// Promote shadow model to active.
    pub fn promote_shadow(&self, name: &str) -> LearningResult<()> {
        let mode = self
            .shadow_modes
            .read()
            .get(name)
            .ok_or_else(|| LearningError::ShadowModeError {
                message: format!("No shadow mode active for {}", name),
            })?
            .shadow_model
            .version
            .clone();

        // Stop shadow mode
        self.stop_shadow_mode(name);

        // Activate shadow version
        self.activate(name, &mode)?;

        info!(model = %name, version = %mode, "Promoted shadow model");
        Ok(())
    }

    /// List all registered models.
    pub fn list(&self) -> Vec<String> {
        self.models.read().keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_version_parsing() {
        let v = ModelVersion::parse("1.2.3").unwrap();
        assert_eq!(v.major, 1);
        assert_eq!(v.minor, 2);
        assert_eq!(v.patch, 3);
        assert!(!v.is_prerelease());

        let v = ModelVersion::parse("1.0.0-beta").unwrap();
        assert!(v.is_prerelease());
        assert_eq!(v.prerelease, Some("beta".to_string()));
    }

    #[test]
    fn test_version_ordering() {
        let v1 = ModelVersion::new(1, 0, 0);
        let v2 = ModelVersion::new(1, 0, 1);
        let v3 = ModelVersion::new(1, 1, 0);
        let v4 = ModelVersion::new(2, 0, 0);
        let v5 = ModelVersion::new(1, 0, 0).with_prerelease("beta");

        assert!(v1 < v2);
        assert!(v2 < v3);
        assert!(v3 < v4);
        assert!(v5 < v1); // prerelease < release
    }

    #[test]
    fn test_version_display() {
        let v = ModelVersion::new(1, 2, 3);
        assert_eq!(v.to_string(), "1.2.3");

        let v = ModelVersion::new(1, 0, 0).with_prerelease("alpha");
        assert_eq!(v.to_string(), "1.0.0-alpha");
    }

    #[test]
    fn test_model_artifact_identifier() {
        let artifact = ModelArtifact::new(
            "my_model",
            ModelVersion::new(1, 0, 0),
            "/path/to/model",
            "onnx",
        );

        assert_eq!(artifact.identifier(), "my_model@1.0.0");
    }

    #[tokio::test]
    async fn test_registry_creation() {
        let temp_dir = TempDir::new().unwrap();
        let registry = ModelRegistry::new(temp_dir.path()).await.unwrap();

        assert!(registry.list().is_empty());
    }

    #[tokio::test]
    async fn test_registry_register_and_get() {
        let temp_dir = TempDir::new().unwrap();

        // Create a test model file
        let model_path = temp_dir.path().join("test_model.onnx");
        fs::write(&model_path, "dummy model data").await.unwrap();

        let registry = ModelRegistry::new(temp_dir.path()).await.unwrap();

        let artifact = ModelArtifact::new(
            "test_model",
            ModelVersion::new(1, 0, 0),
            &model_path,
            "onnx",
        );

        registry.register(artifact).await.unwrap();

        let versions = registry.get_versions("test_model");
        assert_eq!(versions.len(), 1);

        let retrieved = registry.get("test_model", &ModelVersion::new(1, 0, 0));
        assert!(retrieved.is_some());
    }

    #[tokio::test]
    async fn test_registry_activate() {
        let temp_dir = TempDir::new().unwrap();
        let model_path = temp_dir.path().join("test_model.onnx");
        fs::write(&model_path, "dummy model data").await.unwrap();

        let registry = ModelRegistry::new(temp_dir.path()).await.unwrap();

        let artifact = ModelArtifact::new(
            "test_model",
            ModelVersion::new(1, 0, 0),
            &model_path,
            "onnx",
        );
        registry.register(artifact).await.unwrap();

        registry
            .activate("test_model", &ModelVersion::new(1, 0, 0))
            .unwrap();

        let active = registry.get_active("test_model");
        assert!(active.is_some());
        assert_eq!(active.unwrap().status, ModelStatus::Active);
    }

    #[test]
    fn test_shadow_statistics() {
        let shadow = ModelArtifact::new("test", ModelVersion::new(2, 0, 0), "/path", "onnx");
        let prod = ModelArtifact::new("test", ModelVersion::new(1, 0, 0), "/path", "onnx");

        let mode = ShadowMode::new(ShadowModeConfig::default(), shadow, prod);

        mode.record_comparison(ShadowComparison {
            timestamp: Utc::now(),
            input_hash: "hash1".to_string(),
            production_output: serde_json::json!(1),
            shadow_output: serde_json::json!(1),
            outputs_match: true,
            production_latency_ms: 10,
            shadow_latency_ms: 12,
        });

        mode.record_comparison(ShadowComparison {
            timestamp: Utc::now(),
            input_hash: "hash2".to_string(),
            production_output: serde_json::json!(2),
            shadow_output: serde_json::json!(3),
            outputs_match: false,
            production_latency_ms: 15,
            shadow_latency_ms: 14,
        });

        let stats = mode.statistics();
        assert_eq!(stats.total_comparisons, 2);
        assert_eq!(stats.match_rate, 0.5);
    }
}
