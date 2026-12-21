//! Domain model for ASP planning.
//!
//! A domain defines the world model including fluents (state variables),
//! actions (state transitions), and constraints.

use crate::error::{AspError, AspResult};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use tokio::fs;

/// A fluent (state variable) in the domain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fluent {
    /// Fluent name.
    pub name: String,

    /// Parameter types.
    pub parameters: Vec<ParameterSpec>,

    /// Whether this is an inertial fluent (persists unless changed).
    pub inertial: bool,

    /// Human-readable description.
    pub description: Option<String>,
}

impl Fluent {
    /// Create a new fluent.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parameters: Vec::new(),
            inertial: true,
            description: None,
        }
    }

    /// Add a parameter.
    pub fn with_parameter(mut self, name: impl Into<String>, type_name: impl Into<String>) -> Self {
        self.parameters.push(ParameterSpec {
            name: name.into(),
            type_name: type_name.into(),
        });
        self
    }

    /// Set whether the fluent is inertial.
    pub fn with_inertial(mut self, inertial: bool) -> Self {
        self.inertial = inertial;
        self
    }

    /// Add a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Generate ASP representation.
    ///
    /// Fluents are vocabulary only — the `holds`/inertia machinery does not need
    /// a `fluent/1` predicate, and `#fluent(...)` is **not** a valid clingo
    /// directive (it aborts program loading). So we emit a documentation comment
    /// recording the fluent's signature.
    pub fn to_asp(&self) -> String {
        if self.parameters.is_empty() {
            format!("% fluent: {}/0", self.name)
        } else {
            let params: Vec<String> = self
                .parameters
                .iter()
                .map(|p| p.type_name.clone())
                .collect();
            format!(
                "% fluent: {}({}) [{}-ary]",
                self.name,
                params.join(", "),
                self.parameters.len()
            )
        }
    }
}

/// A parameter specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterSpec {
    /// Parameter name.
    pub name: String,

    /// Parameter type.
    pub type_name: String,
}

/// An action that can change the world state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    /// Action name.
    pub name: String,

    /// Parameters.
    pub parameters: Vec<ParameterSpec>,

    /// Preconditions (fluents that must hold).
    pub preconditions: Vec<String>,

    /// Positive effects (fluents that become true).
    pub add_effects: Vec<String>,

    /// Negative effects (fluents that become false).
    pub delete_effects: Vec<String>,

    /// Duration in time steps (for temporal planning).
    pub duration: u32,

    /// Cost for optimization.
    pub cost: u32,

    /// Human-readable description.
    pub description: Option<String>,
}

impl Action {
    /// Create a new action.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parameters: Vec::new(),
            preconditions: Vec::new(),
            add_effects: Vec::new(),
            delete_effects: Vec::new(),
            duration: 1,
            cost: 1,
            description: None,
        }
    }

    /// Add a parameter.
    pub fn with_parameter(mut self, name: impl Into<String>, type_name: impl Into<String>) -> Self {
        self.parameters.push(ParameterSpec {
            name: name.into(),
            type_name: type_name.into(),
        });
        self
    }

    /// Add a precondition.
    pub fn with_precondition(mut self, predicate: impl Into<String>) -> Self {
        self.preconditions.push(predicate.into());
        self
    }

    /// Add a positive effect.
    pub fn with_add_effect(mut self, predicate: impl Into<String>) -> Self {
        self.add_effects.push(predicate.into());
        self
    }

    /// Add a negative effect.
    pub fn with_delete_effect(mut self, predicate: impl Into<String>) -> Self {
        self.delete_effects.push(predicate.into());
        self
    }

    /// Set the duration.
    pub fn with_duration(mut self, duration: u32) -> Self {
        self.duration = duration;
        self
    }

    /// Set the cost.
    pub fn with_cost(mut self, cost: u32) -> Self {
        self.cost = cost;
        self
    }

    /// Add a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Generate parameter list for ASP.
    fn param_list(&self) -> String {
        if self.parameters.is_empty() {
            String::new()
        } else {
            let params: Vec<&str> = self.parameters.iter().map(|p| p.name.as_str()).collect();
            format!("({})", params.join(", "))
        }
    }

    /// Generate ASP representation.
    pub fn to_asp(&self) -> String {
        let mut lines = Vec::new();
        let action_term = format!("{}{}", self.name, self.param_list());

        // Action declaration
        lines.push(format!("action({}).", action_term));

        // Preconditions
        for pre in &self.preconditions {
            lines.push(format!(
                ":- occurs({}, T), not holds({}, T).",
                action_term, pre
            ));
        }

        // Add effects
        for eff in &self.add_effects {
            lines.push(format!(
                "holds({}, T+1) :- occurs({}, T).",
                eff, action_term
            ));
        }

        // Delete effects
        for eff in &self.delete_effects {
            lines.push(format!(
                "-holds({}, T+1) :- occurs({}, T).",
                eff, action_term
            ));
        }

        // Cost
        if self.cost != 1 {
            lines.push(format!("cost({}, {}).", action_term, self.cost));
        }

        lines.join("\n")
    }
}

/// A domain constraint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Constraint {
    /// Constraint name.
    pub name: String,

    /// The constraint expression in ASP format.
    pub expression: String,

    /// Whether this is a state constraint or action constraint.
    pub constraint_type: ConstraintType,

    /// Human-readable description.
    pub description: Option<String>,
}

/// Type of constraint.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
pub enum ConstraintType {
    /// Must hold in every state.
    #[default]
    State,

    /// Must hold for every action.
    Action,

    /// Must hold for action sequences.
    Trajectory,
}

impl Constraint {
    /// Create a state constraint.
    pub fn state(name: impl Into<String>, expression: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            expression: expression.into(),
            constraint_type: ConstraintType::State,
            description: None,
        }
    }

    /// Create an action constraint.
    pub fn action(name: impl Into<String>, expression: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            expression: expression.into(),
            constraint_type: ConstraintType::Action,
            description: None,
        }
    }

    /// Add a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Generate ASP representation.
    pub fn to_asp(&self) -> String {
        format!("% Constraint: {}\n{}", self.name, self.expression)
    }
}

/// Type definition in the domain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeDef {
    /// Type name.
    pub name: String,

    /// Parent type (for inheritance).
    pub parent: Option<String>,

    /// Static instances of this type.
    pub instances: Vec<String>,
}

impl TypeDef {
    /// Create a new type.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parent: None,
            instances: Vec::new(),
        }
    }

    /// Set parent type.
    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    /// Add instances.
    pub fn with_instances(mut self, instances: Vec<String>) -> Self {
        self.instances = instances;
        self
    }

    /// Generate ASP representation.
    pub fn to_asp(&self) -> String {
        let mut lines = Vec::new();

        // Type inheritance
        if let Some(ref parent) = self.parent {
            lines.push(format!("{}(X) :- {}(X).", parent, self.name));
        }

        // Instances
        for instance in &self.instances {
            lines.push(format!("{}({}).", self.name, instance));
        }

        lines.join("\n")
    }
}

/// A complete domain model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Domain {
    /// Domain name.
    pub name: String,

    /// Version string.
    pub version: String,

    /// Human-readable description.
    pub description: Option<String>,

    /// Type definitions.
    pub types: Vec<TypeDef>,

    /// Fluents.
    pub fluents: Vec<Fluent>,

    /// Actions.
    pub actions: Vec<Action>,

    /// Constraints.
    pub constraints: Vec<Constraint>,

    /// Raw ASP code to include.
    pub raw_asp: Option<String>,

    /// Creation timestamp.
    pub created_at: DateTime<Utc>,

    /// Last modified timestamp.
    pub modified_at: DateTime<Utc>,

    /// Metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

impl Domain {
    /// Create a new domain.
    pub fn new(name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            name: name.into(),
            version: "1.0.0".to_string(),
            description: None,
            types: Vec::new(),
            fluents: Vec::new(),
            actions: Vec::new(),
            constraints: Vec::new(),
            raw_asp: None,
            created_at: now,
            modified_at: now,
            metadata: HashMap::new(),
        }
    }

    /// Set the version.
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    /// Set the description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Add a type.
    pub fn with_type(mut self, type_def: TypeDef) -> Self {
        self.types.push(type_def);
        self
    }

    /// Add a fluent.
    pub fn with_fluent(mut self, fluent: Fluent) -> Self {
        self.fluents.push(fluent);
        self
    }

    /// Add an action.
    pub fn with_action(mut self, action: Action) -> Self {
        self.actions.push(action);
        self
    }

    /// Add a constraint.
    pub fn with_constraint(mut self, constraint: Constraint) -> Self {
        self.constraints.push(constraint);
        self
    }

    /// Add raw ASP code.
    pub fn with_raw_asp(mut self, code: impl Into<String>) -> Self {
        self.raw_asp = Some(code.into());
        self
    }

    /// Get an action by name.
    pub fn get_action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.name == name)
    }

    /// Get a fluent by name.
    pub fn get_fluent(&self, name: &str) -> Option<&Fluent> {
        self.fluents.iter().find(|f| f.name == name)
    }

    /// Validate the domain.
    pub fn validate(&self) -> AspResult<()> {
        if self.name.is_empty() {
            return Err(AspError::invalid_domain("Domain name is required"));
        }

        // Check for duplicate action names
        let mut action_names = std::collections::HashSet::new();
        for action in &self.actions {
            if !action_names.insert(&action.name) {
                return Err(AspError::invalid_domain(format!(
                    "Duplicate action name: {}",
                    action.name
                )));
            }
        }

        // Check for duplicate fluent names
        let mut fluent_names = std::collections::HashSet::new();
        for fluent in &self.fluents {
            if !fluent_names.insert(&fluent.name) {
                return Err(AspError::invalid_domain(format!(
                    "Duplicate fluent name: {}",
                    fluent.name
                )));
            }
        }

        Ok(())
    }

    /// Generate complete ASP encoding of the domain.
    pub fn to_asp(&self) -> String {
        let mut parts = Vec::new();

        // Header
        parts.push(format!(
            "% Domain: {}\n% Version: {}\n",
            self.name, self.version
        ));

        // Time steps
        parts.push("% Time steps\ntime(0..horizon).".to_string());

        // Types
        if !self.types.is_empty() {
            parts.push("\n% Types".to_string());
            for type_def in &self.types {
                parts.push(type_def.to_asp());
            }
        }

        // Fluents
        if !self.fluents.is_empty() {
            parts.push("\n% Fluents".to_string());
            for fluent in &self.fluents {
                parts.push(fluent.to_asp());
            }
        }

        // Inertia axiom
        parts.push("\n% Inertia".to_string());
        parts.push(
            "holds(F, T+1) :- holds(F, T), not -holds(F, T+1), time(T), time(T+1).".to_string(),
        );
        parts.push(
            "-holds(F, T+1) :- -holds(F, T), not holds(F, T+1), time(T), time(T+1).".to_string(),
        );

        // Actions. When raw ASP is supplied, the author owns the action rules
        // (the structural encoder names parameters as constants, which cannot
        // express object-quantified schemas), so we only emit structural action
        // rules when there is no raw ASP. `actions`/`fluents` remain populated
        // for vocabulary and grounding checks regardless.
        if !self.actions.is_empty() && self.raw_asp.is_none() {
            parts.push("\n% Actions".to_string());
            for action in &self.actions {
                parts.push(action.to_asp());
            }
        }

        // Action choice
        parts.push("\n% Action choice".to_string());
        parts.push("{ occurs(A, T) : action(A) } :- time(T), T < horizon.".to_string());

        // Constraints
        if !self.constraints.is_empty() {
            parts.push("\n% Constraints".to_string());
            for constraint in &self.constraints {
                parts.push(constraint.to_asp());
            }
        }

        // Raw ASP
        if let Some(ref raw) = self.raw_asp {
            parts.push("\n% Custom rules".to_string());
            parts.push(raw.clone());
        }

        parts.join("\n")
    }
}

impl Default for Domain {
    fn default() -> Self {
        Self::new("default")
    }
}

/// Loader for domain files.
pub struct DomainLoader {
    /// Search paths for domain files.
    search_paths: Vec<std::path::PathBuf>,

    /// Cached domains.
    cache: parking_lot::RwLock<HashMap<String, Domain>>,
}

impl DomainLoader {
    /// Create a new domain loader.
    pub fn new() -> Self {
        Self {
            search_paths: Vec::new(),
            cache: parking_lot::RwLock::new(HashMap::new()),
        }
    }

    /// Add a search path.
    pub fn with_search_path(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.search_paths.push(path.into());
        self
    }

    /// Load a domain from file.
    pub async fn load(&self, name: &str) -> AspResult<Domain> {
        // Check cache
        if let Some(domain) = self.cache.read().get(name) {
            return Ok(domain.clone());
        }

        // Search for file
        let file_path = self.find_domain_file(name).await?;

        // Load and parse
        let content = fs::read_to_string(&file_path).await?;
        let domain = self.parse_domain(&content)?;

        // Cache
        self.cache.write().insert(name.to_string(), domain.clone());

        Ok(domain)
    }

    /// Find domain file in search paths.
    async fn find_domain_file(&self, name: &str) -> AspResult<std::path::PathBuf> {
        // Try exact path first
        let path = Path::new(name);
        if path.exists() {
            return Ok(path.to_path_buf());
        }

        // Search in configured paths
        for search_path in &self.search_paths {
            let candidates = [
                search_path.join(name),
                search_path.join(format!("{}.toml", name)),
                search_path.join(format!("{}.lp", name)),
                search_path.join(format!("{}/domain.toml", name)),
            ];

            for candidate in &candidates {
                if candidate.exists() {
                    return Ok(candidate.clone());
                }
            }
        }

        Err(AspError::domain_not_found(name))
    }

    /// Parse domain from TOML content.
    fn parse_domain(&self, content: &str) -> AspResult<Domain> {
        // Try TOML first
        if let Ok(domain) = toml::from_str::<Domain>(content) {
            return Ok(domain);
        }

        // If not TOML, treat as raw ASP
        Ok(Domain::new("parsed").with_raw_asp(content))
    }

    /// Clear the cache.
    pub fn clear_cache(&self) {
        self.cache.write().clear();
    }

    /// Reload a specific domain.
    pub async fn reload(&self, name: &str) -> AspResult<Domain> {
        self.cache.write().remove(name);
        self.load(name).await
    }
}

impl Default for DomainLoader {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fluent_creation() {
        let fluent = Fluent::new("at")
            .with_parameter("obj", "object")
            .with_parameter("loc", "location")
            .with_description("Object is at location");

        assert_eq!(fluent.name, "at");
        assert_eq!(fluent.parameters.len(), 2);
        assert!(fluent.inertial);
    }

    #[test]
    fn test_action_creation() {
        let action = Action::new("move")
            .with_parameter("from", "location")
            .with_parameter("to", "location")
            .with_precondition("at(robot, from)")
            .with_add_effect("at(robot, to)")
            .with_delete_effect("at(robot, from)")
            .with_cost(2);

        assert_eq!(action.name, "move");
        assert_eq!(action.parameters.len(), 2);
        assert_eq!(action.preconditions.len(), 1);
        assert_eq!(action.add_effects.len(), 1);
        assert_eq!(action.delete_effects.len(), 1);
        assert_eq!(action.cost, 2);
    }

    #[test]
    fn test_domain_creation() {
        let domain = Domain::new("robot_domain")
            .with_version("1.0.0")
            .with_fluent(Fluent::new("at").with_parameter("obj", "object"))
            .with_action(Action::new("move").with_parameter("loc", "location"));

        assert_eq!(domain.name, "robot_domain");
        assert_eq!(domain.fluents.len(), 1);
        assert_eq!(domain.actions.len(), 1);
    }

    #[test]
    fn test_domain_validation() {
        let valid = Domain::new("test");
        assert!(valid.validate().is_ok());

        let empty = Domain {
            name: String::new(),
            ..Default::default()
        };
        assert!(empty.validate().is_err());
    }

    #[test]
    fn test_action_to_asp() {
        let action = Action::new("pickup")
            .with_parameter("obj", "object")
            .with_precondition("at(robot, L)")
            .with_precondition("at(obj, L)")
            .with_add_effect("holding(obj)")
            .with_delete_effect("at(obj, L)");

        let asp = action.to_asp();
        assert!(asp.contains("action(pickup(obj))"));
        assert!(asp.contains("occurs(pickup(obj), T)"));
        assert!(asp.contains("holds(holding(obj), T+1)"));
    }

    #[test]
    fn test_domain_to_asp() {
        let domain = Domain::new("test")
            .with_fluent(Fluent::new("at"))
            .with_action(Action::new("move"));

        let asp = domain.to_asp();
        assert!(asp.contains("% Domain: test"));
        assert!(asp.contains("time(0..horizon)"));
        assert!(asp.contains("% Inertia"));
        assert!(asp.contains("% Actions"));
    }
}
