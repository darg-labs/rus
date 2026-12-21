//! A caching wrapper around any [`LlmProvider`] that makes LLM-driven pipelines
//! reproducible.
//!
//! The cloud LLM is non-deterministic, so a GROUND episode can't be replayed
//! bit-exactly. `CachingProvider` records each request→response to a JSON file;
//! in [`CacheMode::Replay`] it serves only from the cache (erroring on a miss),
//! so re-running an episode with the same cache + the (deterministic) Clingo
//! solver reproduces the exact same plan and certificate — the basis for
//! auditable, replayable neurosymbolic autonomy.

use super::{LlmProvider, LlmRequest, LlmResponse, StreamChunk};
use crate::error::{ReasoningError, ReasoningResult};
use async_trait::async_trait;
use parking_lot::Mutex;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use tokio_stream::Stream;

/// How the cache behaves on a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheMode {
    /// Use the cache if present, otherwise call the inner provider and store it.
    Auto,
    /// Always call the inner provider and overwrite the cache.
    Record,
    /// Serve only from the cache; a miss is an error (fully deterministic replay).
    Replay,
}

/// Caching wrapper for reproducible LLM-driven runs.
pub struct CachingProvider {
    inner: Arc<dyn LlmProvider>,
    cache: Mutex<HashMap<String, LlmResponse>>,
    path: PathBuf,
    mode: CacheMode,
}

impl CachingProvider {
    /// Wrap `inner`, backing the cache at `path` (loaded if it exists).
    pub fn new(inner: Arc<dyn LlmProvider>, path: impl Into<PathBuf>, mode: CacheMode) -> Self {
        let path = path.into();
        let cache = load(&path).unwrap_or_default();
        Self {
            inner,
            cache: Mutex::new(cache),
            path,
            mode,
        }
    }

    /// Number of cached entries.
    pub fn len(&self) -> usize {
        self.cache.lock().len()
    }
    pub fn is_empty(&self) -> bool {
        self.cache.lock().is_empty()
    }

    /// Persist the cache to disk.
    pub fn save(&self) -> ReasoningResult<()> {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let map = self.cache.lock();
        let json = serde_json::to_string_pretty(&*map)
            .map_err(|e| ReasoningError::Internal(e.to_string()))?;
        std::fs::write(&self.path, json).map_err(|e| ReasoningError::Internal(e.to_string()))
    }

    /// Stable key over the request's salient fields + the inner model id.
    fn key(&self, req: &LlmRequest) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.push(self.inner.model().to_string());
        parts.push(req.system.clone().unwrap_or_default());
        parts.push(serde_json::to_string(&req.messages).unwrap_or_default());
        parts.push(format!("{:?}", req.temperature));
        parts.push(format!("{:?}", req.max_tokens));
        if let Some(tools) = &req.tools {
            let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
            parts.push(names.join(","));
        }
        parts.push(serde_json::to_string(&req.tool_choice).unwrap_or_default());
        let mut h = DefaultHasher::new();
        parts.join("|").hash(&mut h);
        format!("{:016x}", h.finish())
    }
}

fn load(path: &Path) -> Option<HashMap<String, LlmResponse>> {
    let data = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

#[async_trait]
impl LlmProvider for CachingProvider {
    fn name(&self) -> &str {
        "caching"
    }
    fn model(&self) -> &str {
        self.inner.model()
    }

    async fn chat(&self, request: LlmRequest) -> ReasoningResult<LlmResponse> {
        let key = self.key(&request);

        if self.mode != CacheMode::Record {
            if let Some(hit) = self.cache.lock().get(&key).cloned() {
                return Ok(hit);
            }
        }
        if self.mode == CacheMode::Replay {
            return Err(ReasoningError::Internal(format!(
                "cache miss in replay mode for key {key}"
            )));
        }

        let resp = self.inner.chat(request).await?;
        self.cache.lock().insert(key, resp.clone());
        // Persist eagerly so a crash mid-run still leaves a usable cache.
        let _ = self.save();
        Ok(resp)
    }

    async fn chat_stream(
        &self,
        request: LlmRequest,
    ) -> ReasoningResult<Pin<Box<dyn Stream<Item = ReasoningResult<StreamChunk>> + Send>>> {
        self.inner.chat_stream(request).await
    }

    fn supports_tools(&self) -> bool {
        self.inner.supports_tools()
    }
    fn supports_streaming(&self) -> bool {
        self.inner.supports_streaming()
    }
    fn max_context_length(&self) -> usize {
        self.inner.max_context_length()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{LlmRequestBuilder, MockProvider};

    fn tmp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "rus_cache_test_{}_{}.json",
            name,
            std::process::id()
        ));
        p
    }

    #[tokio::test]
    async fn test_record_then_replay_is_deterministic() {
        let path = tmp_path("rec");
        let _ = std::fs::remove_file(&path);

        // Record against a mock.
        let rec = CachingProvider::new(Arc::new(MockProvider::new()), &path, CacheMode::Record);
        let req = LlmRequestBuilder::new().user("hello").build();
        let a = rec.chat(req.clone()).await.unwrap();
        rec.save().unwrap();
        assert_eq!(rec.len(), 1);

        // Replay from the saved cache with a fresh wrapper — no inner call needed.
        let replay = CachingProvider::new(Arc::new(MockProvider::new()), &path, CacheMode::Replay);
        let b = replay.chat(req).await.unwrap();
        assert_eq!(
            a.text(),
            b.text(),
            "replay must reproduce the recorded response"
        );

        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn test_replay_miss_errors() {
        let path = tmp_path("miss");
        let _ = std::fs::remove_file(&path);
        let replay = CachingProvider::new(Arc::new(MockProvider::new()), &path, CacheMode::Replay);
        let req = LlmRequestBuilder::new().user("uncached").build();
        assert!(replay.chat(req).await.is_err(), "replay miss must error");
    }
}
