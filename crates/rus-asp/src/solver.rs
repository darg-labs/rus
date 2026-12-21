//! Clingo solver integration.
//!
//! Provides an interface to invoke Clingo for solving ASP programs.

use crate::domain::Domain;
use crate::encoder::AspEncoder;
use crate::error::{AspError, AspResult};
use crate::parser::{AnswerSet, AnswerSetParser, ParseResult};
use crate::problem::PlanningProblem;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::{timeout, Duration};
use tracing::{debug, info, warn};

/// Configuration for the ASP solver.
#[derive(Debug, Clone)]
pub struct SolverConfig {
    /// Path to clingo executable.
    pub clingo_path: PathBuf,

    /// Timeout in seconds.
    pub timeout_secs: u64,

    /// Number of models to compute (0 = all).
    pub models: u32,

    /// Number of threads to use.
    pub threads: u32,

    /// Optimization mode.
    pub optimization_mode: OptimizationMode,

    /// Additional clingo arguments.
    pub extra_args: Vec<String>,

    /// Keep temporary files for debugging.
    pub keep_temp_files: bool,

    /// Anytime deadline in seconds passed to clingo's own `--time-limit`.
    ///
    /// When set, clingo stops gracefully at the deadline and reports the best
    /// model found so far (for optimization) rather than being killed. Because
    /// the solver only ever emits constraint-satisfying answer sets, an anytime
    /// result is always a *valid* (if possibly suboptimal) plan. This is the
    /// real-time / bounded-time guarantee. Distinct from [`timeout_secs`](Self::timeout_secs), which
    /// is the hard tokio kill backstop.
    pub time_limit_secs: Option<u64>,
}

/// Optimization mode for the solver.
#[derive(Debug, Clone, Copy, Default)]
pub enum OptimizationMode {
    /// Find any optimal solution.
    #[default]
    OptN,

    /// Enumerate optimal solutions.
    OptEnum,

    /// Find increasingly better solutions.
    OptIncr,

    /// Don't optimize.
    None,
}

impl Default for SolverConfig {
    fn default() -> Self {
        Self {
            clingo_path: PathBuf::from("clingo"),
            timeout_secs: 60,
            models: 1,
            threads: 1,
            optimization_mode: OptimizationMode::OptN,
            extra_args: Vec::new(),
            keep_temp_files: false,
            time_limit_secs: None,
        }
    }
}

impl SolverConfig {
    /// Create a new config with custom clingo path.
    pub fn with_clingo_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.clingo_path = path.into();
        self
    }

    /// Set timeout.
    pub fn with_timeout(mut self, secs: u64) -> Self {
        self.timeout_secs = secs;
        self
    }

    /// Set number of models.
    pub fn with_models(mut self, models: u32) -> Self {
        self.models = models;
        self
    }

    /// Set number of threads.
    pub fn with_threads(mut self, threads: u32) -> Self {
        self.threads = threads;
        self
    }

    /// Set optimization mode.
    pub fn with_optimization_mode(mut self, mode: OptimizationMode) -> Self {
        self.optimization_mode = mode;
        self
    }

    /// Add extra arguments.
    pub fn with_extra_args(mut self, args: Vec<String>) -> Self {
        self.extra_args = args;
        self
    }

    /// Set an anytime deadline (clingo `--time-limit`). The tokio hard timeout
    /// is automatically kept a few seconds above this so clingo can finish and
    /// print its best-so-far model.
    pub fn with_time_limit(mut self, secs: u64) -> Self {
        self.time_limit_secs = Some(secs);
        if self.timeout_secs <= secs {
            self.timeout_secs = secs + 5;
        }
        self
    }

    /// The effective hard kill timeout for the tokio wrapper.
    fn effective_timeout_secs(&self) -> u64 {
        match self.time_limit_secs {
            Some(limit) => self.timeout_secs.max(limit + 5),
            None => self.timeout_secs,
        }
    }

    /// Build command arguments.
    fn build_args(&self) -> Vec<String> {
        let mut args = Vec::new();

        // Number of models
        args.push(format!("-n{}", self.models));

        // Threads
        if self.threads > 1 {
            args.push(format!("-t{}", self.threads));
        }

        // Anytime deadline: clingo stops and reports best-so-far.
        if let Some(limit) = self.time_limit_secs {
            args.push(format!("--time-limit={}", limit));
        }

        // Optimization mode
        match self.optimization_mode {
            OptimizationMode::OptN => {
                args.push("--opt-mode=optN".to_string());
            }
            OptimizationMode::OptEnum => {
                args.push("--opt-mode=enum".to_string());
            }
            OptimizationMode::OptIncr => {
                args.push("--opt-mode=inc".to_string());
            }
            OptimizationMode::None => {}
        }

        // Extra args
        args.extend(self.extra_args.iter().cloned());

        args
    }
}

/// Result from the solver.
#[derive(Debug, Clone)]
pub struct SolverResult {
    /// Parse result with answer sets.
    pub parse_result: ParseResult,

    /// Raw solver output.
    pub raw_output: String,

    /// Solver exit code.
    pub exit_code: i32,

    /// Time taken in milliseconds.
    pub time_ms: u64,
}

impl SolverResult {
    /// Check if solving was successful.
    pub fn is_success(&self) -> bool {
        self.parse_result.is_satisfiable()
    }

    /// Get the best answer set.
    pub fn best_answer(&self) -> Option<&AnswerSet> {
        self.parse_result.best()
    }

    /// Get all answer sets.
    pub fn answer_sets(&self) -> &[AnswerSet] {
        self.parse_result.all()
    }
}

/// ASP solver using Clingo.
pub struct AspSolver {
    /// Configuration.
    config: SolverConfig,

    /// Parser for output.
    parser: AnswerSetParser,

    /// Encoder for problems.
    encoder: AspEncoder,
}

impl AspSolver {
    /// Create a new solver with default config.
    pub fn new() -> AspResult<Self> {
        Self::with_config(SolverConfig::default())
    }

    /// Create a solver with custom config.
    pub fn with_config(config: SolverConfig) -> AspResult<Self> {
        Ok(Self {
            config,
            parser: AnswerSetParser::new(),
            encoder: AspEncoder::new(),
        })
    }

    /// Check if clingo is available.
    pub async fn check_available(&self) -> AspResult<bool> {
        let result = Command::new(&self.config.clingo_path)
            .arg("--version")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();

        match result {
            Ok(child) => {
                let output = child.wait_with_output().await?;
                Ok(output.status.success())
            }
            Err(_) => Ok(false),
        }
    }

    /// Get clingo version.
    pub async fn version(&self) -> AspResult<String> {
        let output = Command::new(&self.config.clingo_path)
            .arg("--version")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .map_err(|e| AspError::SolverNotFound {
                hint: format!("Failed to run clingo: {}", e),
            })?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        let first_line = stdout.lines().next().unwrap_or("unknown");
        Ok(first_line.to_string())
    }

    /// Solve a planning problem with domain.
    pub async fn solve(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
    ) -> AspResult<SolverResult> {
        // Validate inputs
        domain.validate()?;
        problem.validate()?;

        // Encode the problem
        let program = self.encoder.encode(domain, problem)?;

        debug!(
            problem = %problem.name,
            program_size = program.len(),
            "Encoded planning problem"
        );

        // Run solver
        self.solve_program(&program).await
    }

    /// Solve a raw ASP program.
    pub async fn solve_program(&self, program: &str) -> AspResult<SolverResult> {
        let start = std::time::Instant::now();

        // Build command
        let mut cmd = Command::new(&self.config.clingo_path);
        cmd.args(self.config.build_args())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        debug!(
            clingo = ?self.config.clingo_path,
            args = ?self.config.build_args(),
            "Running clingo"
        );

        // Spawn process
        let mut child = cmd.spawn().map_err(|e| AspError::SolverNotFound {
            hint: format!(
                "Failed to start clingo at {:?}: {}. Install with: brew install clingo",
                self.config.clingo_path, e
            ),
        })?;

        // Write program to stdin
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(program.as_bytes()).await?;
            stdin.shutdown().await?;
        }

        // Wait with timeout (kept above any clingo --time-limit so clingo can
        // print its best-so-far model rather than being killed mid-search).
        let timeout_duration = Duration::from_secs(self.config.effective_timeout_secs());

        let output = match timeout(timeout_duration, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(e)) => {
                return Err(AspError::solver_error(format!(
                    "Failed to run clingo: {}",
                    e
                )));
            }
            Err(_) => {
                // Timeout - try to kill the process
                warn!(timeout_secs = self.config.timeout_secs, "Solver timeout");
                return Err(AspError::Timeout {
                    timeout_secs: self.config.timeout_secs,
                });
            }
        };

        let time_ms = start.elapsed().as_millis() as u64;
        let exit_code = output.status.code().unwrap_or(-1);
        let raw_output = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr);

        debug!(
            exit_code = exit_code,
            time_ms = time_ms,
            output_size = raw_output.len(),
            "Clingo finished"
        );

        // Log stderr if non-empty
        if !stderr.is_empty() {
            debug!(stderr = %stderr, "Clingo stderr");
        }

        // Parse output
        let parse_result = self.parser.parse(&raw_output)?;

        // Check for unsatisfiable
        if parse_result.is_unsatisfiable() {
            info!(problem = "UNSAT", "Problem is unsatisfiable");
        }

        Ok(SolverResult {
            parse_result,
            raw_output,
            exit_code,
            time_ms,
        })
    }

    /// Solve with automatic constraint relaxation on UNSAT.
    pub async fn solve_with_relaxation(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
        max_attempts: u32,
    ) -> AspResult<SolverResult> {
        let mut current_problem = problem.clone();

        for attempt in 0..max_attempts {
            info!(attempt = attempt, "Attempting to solve");

            let result = self.solve(domain, &current_problem).await?;

            if result.is_success() {
                return Ok(result);
            }

            if attempt < max_attempts - 1 {
                info!("Problem unsatisfiable, relaxing constraints");
                current_problem = current_problem.relax();
            }
        }

        Err(AspError::unsatisfiable(
            "Could not find solution after constraint relaxation",
        ))
    }

    /// Solve incrementally (increasing horizon until solution found).
    pub async fn solve_incremental(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
        min_horizon: u32,
        max_horizon: u32,
    ) -> AspResult<SolverResult> {
        for horizon in min_horizon..=max_horizon {
            info!(horizon = horizon, "Trying horizon");

            let mut current_problem = problem.clone();
            current_problem.max_steps = horizon;

            let result = self.solve(domain, &current_problem).await?;

            if result.is_success() {
                return Ok(result);
            }
        }

        Err(AspError::unsatisfiable(format!(
            "No solution found with horizon up to {}",
            max_horizon
        )))
    }

    /// Run a simple test to verify solver is working.
    pub async fn test(&self) -> AspResult<bool> {
        let program = AspEncoder::generate_test_program();
        let result = self.solve_program(&program).await?;
        Ok(result.is_success())
    }
}

impl Default for AspSolver {
    fn default() -> Self {
        Self::new().expect("Failed to create default solver")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_defaults() {
        let config = SolverConfig::default();
        assert_eq!(config.timeout_secs, 60);
        assert_eq!(config.models, 1);
        assert_eq!(config.threads, 1);
    }

    #[test]
    fn test_config_builder() {
        let config = SolverConfig::default()
            .with_timeout(120)
            .with_models(5)
            .with_threads(4);

        assert_eq!(config.timeout_secs, 120);
        assert_eq!(config.models, 5);
        assert_eq!(config.threads, 4);
    }

    #[test]
    fn test_build_args() {
        let config = SolverConfig::default().with_models(3).with_threads(2);

        let args = config.build_args();
        assert!(args.contains(&"-n3".to_string()));
        assert!(args.contains(&"-t2".to_string()));
    }

    #[tokio::test]
    async fn test_solver_creation() {
        let solver = AspSolver::new();
        assert!(solver.is_ok());
    }

    // Integration tests that require clingo to be installed
    #[tokio::test]
    #[ignore = "requires clingo installation"]
    async fn test_solver_version() {
        let solver = AspSolver::new().unwrap();
        let version = solver.version().await;
        assert!(version.is_ok());
    }

    #[tokio::test]
    #[ignore = "requires clingo installation"]
    async fn test_solver_test() {
        let solver = AspSolver::new().unwrap();
        let result = solver.test().await;
        assert!(result.is_ok());
        assert!(result.unwrap());
    }

    #[tokio::test]
    #[ignore = "requires clingo installation"]
    async fn test_solve_simple() {
        let solver = AspSolver::new().unwrap();

        let program = r#"
            #const horizon = 3.
            time(0..horizon).
            action(a). action(b).
            { occurs(A, T) : action(A) } :- time(T), T < horizon.
            :- not occurs(a, _).
            :- not occurs(b, _).
            #show occurs/2.
        "#;

        let result = solver.solve_program(program).await.unwrap();
        assert!(result.is_success());

        let answer = result.best_answer().unwrap();
        assert!(!answer.actions().is_empty());
    }
}
