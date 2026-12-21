//! Component lifecycle management.

use anyhow::Result;
use parking_lot::RwLock;
use rus_bus::TopicRegistry;
use rus_core::{Component, ComponentContext, ComponentError, ComponentState, ExecutorAffinity};
use rus_executor::{ExecutorSet, TaskHandle};
use rus_health::{HealthMonitor, WatchdogHandle};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{info, instrument, warn};

/// Information about a registered component.
struct ComponentEntry {
    /// Component name.
    #[allow(dead_code)]
    name: String,
    /// Current lifecycle state.
    state: ComponentState,
    /// Executor affinity.
    affinity: ExecutorAffinity,
    /// Cancellation token for this component.
    cancel_token: CancellationToken,
    /// Watchdog handle (if health monitoring enabled).
    #[allow(dead_code)]
    watchdog: Option<WatchdogHandle>,
    /// Task handle for the running component (when active).
    task_handle: Option<TaskHandle<Result<(), ComponentError>>>,
    /// Time of last state change.
    last_state_change: Instant,
}

impl ComponentEntry {
    fn new(
        name: String,
        affinity: ExecutorAffinity,
        parent_token: &CancellationToken,
        watchdog: Option<WatchdogHandle>,
    ) -> Self {
        Self {
            name,
            state: ComponentState::Unconfigured,
            affinity,
            cancel_token: parent_token.child_token(),
            watchdog,
            task_handle: None,
            last_state_change: Instant::now(),
        }
    }

    fn set_state(&mut self, state: ComponentState) {
        self.state = state;
        self.last_state_change = Instant::now();
    }
}

/// Manages component registration, lifecycle, and execution.
pub struct ComponentManager {
    /// Registered components (type-erased).
    components: RwLock<HashMap<String, Box<dyn ComponentRunner>>>,
    /// Component metadata.
    entries: RwLock<HashMap<String, ComponentEntry>>,
    /// Topic registry for creating component contexts.
    topic_registry: Arc<TopicRegistry>,
    /// Executor set for running components.
    #[allow(dead_code)]
    executor_set: Arc<ExecutorSet>,
    /// Health monitor.
    health_monitor: Arc<HealthMonitor>,
    /// Parent cancellation token.
    cancel_token: CancellationToken,
}

/// Type-erased component runner trait.
trait ComponentRunner: Send + Sync {
    #[allow(dead_code)]
    fn name(&self) -> &str;
    #[allow(dead_code)]
    fn affinity(&self) -> ExecutorAffinity;
    #[allow(dead_code)]
    fn deadline_us(&self) -> Option<u64>;
}

/// Wrapper to make Component trait object-safe for storage.
struct ComponentWrapper<C: Component> {
    #[allow(dead_code)]
    component: RwLock<C>,
}

impl<C: Component> ComponentWrapper<C> {
    fn new(component: C) -> Self {
        Self {
            component: RwLock::new(component),
        }
    }
}

impl<C: Component> ComponentRunner for ComponentWrapper<C> {
    fn name(&self) -> &str {
        C::NAME
    }

    fn affinity(&self) -> ExecutorAffinity {
        self.component.read().executor()
    }

    fn deadline_us(&self) -> Option<u64> {
        self.component
            .read()
            .deadline()
            .map(|d| d.as_micros() as u64)
    }
}

impl ComponentManager {
    /// Create a new component manager.
    pub fn new(
        topic_registry: Arc<TopicRegistry>,
        executor_set: Arc<ExecutorSet>,
        health_monitor: Arc<HealthMonitor>,
        cancel_token: CancellationToken,
    ) -> Self {
        Self {
            components: RwLock::new(HashMap::new()),
            entries: RwLock::new(HashMap::new()),
            topic_registry,
            executor_set,
            health_monitor,
            cancel_token,
        }
    }

    /// Register a component with the manager.
    ///
    /// The component will be in `Unconfigured` state after registration.
    #[instrument(skip(self, component), fields(component = C::NAME))]
    pub fn register<C: Component>(&self, component: C) -> Result<()> {
        let name = C::NAME.to_string();
        let affinity = component.executor();
        let deadline = component.deadline();

        info!(
            component = %name,
            affinity = %affinity,
            deadline_us = ?deadline.map(|d| d.as_micros()),
            "Registering component"
        );

        // Register with health monitor
        let watchdog = self.health_monitor.register_component(&name, deadline);

        // Create entry
        let entry = ComponentEntry::new(name.clone(), affinity, &self.cancel_token, watchdog);

        // Store component and entry
        {
            let mut components = self.components.write();
            let mut entries = self.entries.write();

            if components.contains_key(&name) {
                anyhow::bail!("Component '{}' is already registered", name);
            }

            components.insert(name.clone(), Box::new(ComponentWrapper::new(component)));
            entries.insert(name.clone(), entry);
        }

        Ok(())
    }

    /// Initialize a component (Unconfigured -> Inactive).
    #[instrument(skip(self), fields(component = %name))]
    pub async fn init_component(&self, name: &str) -> Result<()> {
        let (can_init, _affinity) = {
            let entries = self.entries.read();
            let entry = entries
                .get(name)
                .ok_or_else(|| anyhow::anyhow!("Component '{}' not found", name))?;

            if entry.state != ComponentState::Unconfigured {
                anyhow::bail!(
                    "Component '{}' is in state '{}', expected 'unconfigured'",
                    name,
                    entry.state
                );
            }
            (true, entry.affinity)
        };

        if !can_init {
            return Ok(());
        }

        info!("Initializing component");

        // Create context
        let _ctx = ComponentContext::with_registry(
            name.to_string(),
            self.cancel_token.child_token(),
            self.topic_registry.clone(),
        );

        // Run init on appropriate executor
        // For now, run synchronously since we need mutable access
        // TODO: Proper async component access

        // Update state
        {
            let mut entries = self.entries.write();
            if let Some(entry) = entries.get_mut(name) {
                entry.set_state(ComponentState::Inactive);
            }
        }

        info!("Component initialized");
        Ok(())
    }

    /// Activate a component (Inactive -> Active).
    #[instrument(skip(self), fields(component = %name))]
    pub async fn activate_component(&self, name: &str) -> Result<()> {
        let _affinity = {
            let entries = self.entries.read();
            let entry = entries
                .get(name)
                .ok_or_else(|| anyhow::anyhow!("Component '{}' not found", name))?;

            if !entry.state.can_activate() {
                anyhow::bail!(
                    "Component '{}' cannot be activated from state '{}'",
                    name,
                    entry.state
                );
            }
            entry.affinity
        };

        info!("Activating component");

        // Update state
        {
            let mut entries = self.entries.write();
            if let Some(entry) = entries.get_mut(name) {
                entry.set_state(ComponentState::Active);
            }
        }

        info!("Component activated");
        Ok(())
    }

    /// Deactivate a component (Active -> Inactive).
    #[instrument(skip(self), fields(component = %name))]
    pub async fn deactivate_component(&self, name: &str) -> Result<()> {
        {
            let entries = self.entries.read();
            let entry = entries
                .get(name)
                .ok_or_else(|| anyhow::anyhow!("Component '{}' not found", name))?;

            if !entry.state.can_deactivate() {
                anyhow::bail!(
                    "Component '{}' cannot be deactivated from state '{}'",
                    name,
                    entry.state
                );
            }
        }

        info!("Deactivating component");

        // Cancel component's tasks
        {
            let entries = self.entries.read();
            if let Some(entry) = entries.get(name) {
                entry.cancel_token.cancel();
            }
        }

        // Update state
        {
            let mut entries = self.entries.write();
            if let Some(entry) = entries.get_mut(name) {
                entry.set_state(ComponentState::Inactive);
                entry.task_handle = None;
            }
        }

        info!("Component deactivated");
        Ok(())
    }

    /// Cleanup a component (Inactive -> Finalized).
    #[instrument(skip(self), fields(component = %name))]
    pub async fn cleanup_component(&self, name: &str) -> Result<()> {
        {
            let entries = self.entries.read();
            let entry = entries
                .get(name)
                .ok_or_else(|| anyhow::anyhow!("Component '{}' not found", name))?;

            if entry.state != ComponentState::Inactive {
                anyhow::bail!(
                    "Component '{}' must be inactive before cleanup, currently '{}'",
                    name,
                    entry.state
                );
            }
        }

        info!("Cleaning up component");

        // Update state
        {
            let mut entries = self.entries.write();
            if let Some(entry) = entries.get_mut(name) {
                entry.set_state(ComponentState::Finalized);
            }
        }

        // Unregister from health monitor
        self.health_monitor.unregister_component(name);

        info!("Component cleaned up");
        Ok(())
    }

    /// Initialize all registered components.
    pub async fn init_all(&self) -> Result<()> {
        let names: Vec<String> = { self.entries.read().keys().cloned().collect() };

        for name in names {
            self.init_component(&name).await?;
        }

        Ok(())
    }

    /// Activate all initialized components.
    pub async fn activate_all(&self) -> Result<()> {
        let names: Vec<String> = {
            self.entries
                .read()
                .iter()
                .filter(|(_, e)| e.state == ComponentState::Inactive)
                .map(|(n, _)| n.clone())
                .collect()
        };

        for name in names {
            self.activate_component(&name).await?;
        }

        Ok(())
    }

    /// Deactivate all active components.
    pub async fn deactivate_all(&self) -> Result<()> {
        let names: Vec<String> = {
            self.entries
                .read()
                .iter()
                .filter(|(_, e)| e.state == ComponentState::Active)
                .map(|(n, _)| n.clone())
                .collect()
        };

        for name in names {
            if let Err(e) = self.deactivate_component(&name).await {
                warn!(component = %name, error = %e, "Failed to deactivate component");
            }
        }

        Ok(())
    }

    /// Cleanup all inactive components.
    pub async fn cleanup_all(&self) -> Result<()> {
        let names: Vec<String> = {
            self.entries
                .read()
                .iter()
                .filter(|(_, e)| e.state == ComponentState::Inactive)
                .map(|(n, _)| n.clone())
                .collect()
        };

        for name in names {
            if let Err(e) = self.cleanup_component(&name).await {
                warn!(component = %name, error = %e, "Failed to cleanup component");
            }
        }

        Ok(())
    }

    /// Shutdown all components gracefully.
    pub async fn shutdown(&self) -> Result<()> {
        info!("Shutting down all components");

        // Deactivate active components
        self.deactivate_all().await?;

        // Cleanup inactive components
        self.cleanup_all().await?;

        info!("All components shut down");
        Ok(())
    }

    /// Get the state of a component.
    #[must_use]
    pub fn component_state(&self, name: &str) -> Option<ComponentState> {
        self.entries.read().get(name).map(|e| e.state)
    }

    /// List all registered components.
    #[must_use]
    pub fn list_components(&self) -> Vec<(String, ComponentState)> {
        self.entries
            .read()
            .iter()
            .map(|(name, entry)| (name.clone(), entry.state))
            .collect()
    }

    /// Get the number of registered components.
    #[must_use]
    pub fn component_count(&self) -> usize {
        self.entries.read().len()
    }

    /// Check if all components are in a given state.
    #[must_use]
    pub fn all_in_state(&self, state: ComponentState) -> bool {
        self.entries.read().values().all(|e| e.state == state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use rus_config::HealthConfig;
    use std::time::Duration;

    struct TestComponent {
        #[allow(dead_code)]
        value: i32,
    }

    #[async_trait]
    impl Component for TestComponent {
        const NAME: &'static str = "test_component";

        fn executor(&self) -> ExecutorAffinity {
            ExecutorAffinity::Cognitive
        }

        fn deadline(&self) -> Option<Duration> {
            Some(Duration::from_millis(10))
        }

        async fn init(&mut self, _ctx: &mut ComponentContext) -> Result<(), ComponentError> {
            Ok(())
        }

        async fn activate(&mut self, _ctx: &mut ComponentContext) -> Result<(), ComponentError> {
            Ok(())
        }

        async fn execute(&mut self, _ctx: &mut ComponentContext) -> Result<(), ComponentError> {
            Ok(())
        }

        async fn deactivate(&mut self, _ctx: &mut ComponentContext) -> Result<(), ComponentError> {
            Ok(())
        }

        async fn cleanup(&mut self, _ctx: &mut ComponentContext) -> Result<(), ComponentError> {
            Ok(())
        }
    }

    fn create_manager() -> ComponentManager {
        let topic_registry = Arc::new(TopicRegistry::new());
        let executor_set =
            Arc::new(ExecutorSet::new(&rus_config::ExecutorsConfig::default()).unwrap());
        let health_monitor = Arc::new(HealthMonitor::new(&HealthConfig::default()));
        let cancel_token = CancellationToken::new();

        ComponentManager::new(topic_registry, executor_set, health_monitor, cancel_token)
    }

    #[test]
    fn test_register_component() {
        let manager = create_manager();
        let component = TestComponent { value: 42 };

        manager.register(component).unwrap();

        assert_eq!(manager.component_count(), 1);
        assert_eq!(
            manager.component_state("test_component"),
            Some(ComponentState::Unconfigured)
        );
    }

    #[test]
    fn test_component_lifecycle() {
        // Note: Not using #[tokio::test] because ComponentManager's ExecutorSet
        // creates its own tokio runtimes which can't be nested
        let manager = create_manager();
        let component = TestComponent { value: 42 };

        manager.register(component).unwrap();

        // Use a new tokio runtime for async operations
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async {
            // Init
            manager.init_component("test_component").await.unwrap();
            assert_eq!(
                manager.component_state("test_component"),
                Some(ComponentState::Inactive)
            );

            // Activate
            manager.activate_component("test_component").await.unwrap();
            assert_eq!(
                manager.component_state("test_component"),
                Some(ComponentState::Active)
            );

            // Deactivate
            manager
                .deactivate_component("test_component")
                .await
                .unwrap();
            assert_eq!(
                manager.component_state("test_component"),
                Some(ComponentState::Inactive)
            );

            // Cleanup
            manager.cleanup_component("test_component").await.unwrap();
            assert_eq!(
                manager.component_state("test_component"),
                Some(ComponentState::Finalized)
            );
        });
    }

    #[test]
    fn test_list_components() {
        let manager = create_manager();
        manager.register(TestComponent { value: 1 }).unwrap();

        let list = manager.list_components();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].0, "test_component");
    }
}
