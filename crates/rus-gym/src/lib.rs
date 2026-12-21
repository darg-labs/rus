//! PyO3 bindings for `rus-skillworld`: the native half of the `rus_gym`
//! Python package (`rus_gym._native`). The Gymnasium environment itself is in
//! `python/rus_gym/env.py`.

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use rus_skillworld::{
    all_specs, hard_specs, heldout_specs, is_heldout, registered_specs, spec_by_name, StateBits,
    TaskSpec, Universe, World, SEALED_SEEDS, STEP_COST, SUCCESS_BONUS, VIOLATION_PENALTY,
};
use std::sync::Arc;

/// `(reward, terminated, truncated, success, violation, invalid_action,
/// subgoal_delta, goals_satisfied)`.
type StepTuple = (f64, bool, bool, bool, bool, bool, i32, u32);

fn bits_to_bytes(bits: StateBits, n: usize) -> Vec<u8> {
    (0..n).map(|i| (bits >> i & 1) as u8).collect()
}

fn mask_to_bytes(mask: Vec<bool>) -> Vec<u8> {
    mask.into_iter().map(u8::from).collect()
}

/// One task family (e.g. `"Blocks3"`) and the current episode.
///
/// `reset(seed)` generates task `seed` of the family; `step(a)` applies ground
/// skill `a`. Copies (`copy.copy` / `copy.deepcopy`) are independent and
/// continue exactly like the original.
#[pyclass(module = "rus_gym._native", skip_from_py_object)]
#[derive(Clone)]
struct SkillWorld {
    name: String,
    spec: TaskSpec,
    universe: Arc<Universe>,
    world: Option<World>,
    episode_seed: Option<u64>,
}

impl SkillWorld {
    fn world(&self) -> PyResult<&World> {
        self.world
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("call reset(seed) first"))
    }
}

#[pymethods]
impl SkillWorld {
    #[new]
    fn new(task: &str) -> PyResult<Self> {
        let spec = spec_by_name(task).ok_or_else(|| {
            let names: Vec<&str> = all_specs().iter().map(|(n, _)| *n).collect();
            PyValueError::new_err(format!("unknown task {task:?}; known: {names:?}"))
        })?;
        let universe = Arc::new(spec.universe());
        Ok(Self {
            name: task.to_string(),
            spec,
            universe,
            world: None,
            episode_seed: None,
        })
    }

    /// Start the episode for task `seed` of this family.
    ///
    /// Held-out families (`HELDOUT_TASKS`) are only generated for sealed seeds
    /// (`SEALED_SEEDS`, 1000-1999); any other seed raises `ValueError`, so
    /// development, training and selection code cannot instantiate them.
    fn reset(&mut self, seed: u64) -> PyResult<()> {
        if is_heldout(&self.name) && !SEALED_SEEDS.contains(&seed) {
            return Err(PyValueError::new_err(format!(
                "{:?} is a held-out task family: it is only generated for sealed seeds \
                 {}-{} (the benchmark run), not for seed {seed}",
                self.name,
                SEALED_SEEDS.start,
                SEALED_SEEDS.end - 1
            )));
        }
        let task = self.spec.generate(self.universe.clone(), seed);
        self.world = Some(World::new(task));
        self.episode_seed = Some(seed);
        Ok(())
    }

    /// Apply ground skill `action`. Returns `(reward, terminated, truncated,
    /// success, violation, invalid_action, subgoal_delta, goals_satisfied)`.
    fn step(&mut self, action: usize) -> PyResult<StepTuple> {
        let n = self.universe.n_skills();
        let world = self
            .world
            .as_mut()
            .ok_or_else(|| PyRuntimeError::new_err("call reset(seed) first"))?;
        if action >= n {
            return Err(PyValueError::new_err(format!(
                "action {action} out of range 0..{n}"
            )));
        }
        if world.is_done() {
            return Err(PyRuntimeError::new_err(
                "the episode is over; call reset(seed)",
            ));
        }
        let o = world.step(action);
        Ok((
            o.reward,
            o.terminated,
            o.truncated,
            o.success,
            o.violation,
            o.invalid_action,
            o.subgoal_delta,
            o.goals_satisfied,
        ))
    }

    /// Task family name.
    #[getter]
    fn task_name(&self) -> &str {
        &self.name
    }
    /// `"blocksworld"` or `"warehouse"`.
    #[getter]
    fn domain(&self) -> &'static str {
        self.universe.domain().name()
    }
    /// Number of ground fluents (length of the state/goal/forbidden vectors).
    #[getter]
    fn n_fluents(&self) -> usize {
        self.universe.n_fluents()
    }
    /// Number of ground skills (the action space).
    #[getter]
    fn n_actions(&self) -> usize {
        self.universe.n_skills()
    }
    /// Step budget.
    #[getter]
    fn max_steps(&self) -> u32 {
        self.spec.max_steps()
    }
    /// ASP spelling of each ground fluent, in vector order.
    #[getter]
    fn fluent_names(&self) -> Vec<String> {
        self.universe.fluent_names().to_vec()
    }
    /// ASP spelling of each ground skill, in action order.
    #[getter]
    fn action_names(&self) -> Vec<String> {
        self.universe.skill_names().to_vec()
    }
    /// Objects by type, e.g. `{"block": ["a", "b", "c"]}`.
    #[getter]
    fn objects(&self) -> Vec<(String, Vec<String>)> {
        let u = &self.universe;
        [
            ("block", u.blocks()),
            ("robot", u.robots()),
            ("location", u.locations()),
            ("package", u.packages()),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect()
    }
    /// Seed of the current episode, or `None` before the first reset.
    #[getter]
    fn episode_seed(&self) -> Option<u64> {
        self.episode_seed
    }
    /// Steps taken in this episode.
    #[getter]
    fn steps(&self) -> PyResult<u32> {
        Ok(self.world()?.steps())
    }
    /// Whether the episode has ended.
    #[getter]
    fn done(&self) -> PyResult<bool> {
        Ok(self.world()?.is_done())
    }
    /// Goal fluents that currently hold.
    #[getter]
    fn goals_satisfied(&self) -> PyResult<u32> {
        Ok(self.world()?.goals_satisfied())
    }
    /// Number of goal fluents.
    #[getter]
    fn goals_total(&self) -> PyResult<u32> {
        Ok(self.world()?.task().n_goals())
    }

    /// Current state as one byte (0/1) per fluent.
    fn state_bits(&self) -> PyResult<Vec<u8>> {
        Ok(bits_to_bytes(
            self.world()?.state(),
            self.universe.n_fluents(),
        ))
    }
    /// Goal fluents as one byte (0/1) per fluent.
    fn goal_bits(&self) -> PyResult<Vec<u8>> {
        Ok(bits_to_bytes(
            self.world()?.task().goal,
            self.universe.n_fluents(),
        ))
    }
    /// Forbidden fluents (hard constraints) as one byte (0/1) per fluent.
    fn forbidden_bits(&self) -> PyResult<Vec<u8>> {
        Ok(bits_to_bytes(
            self.world()?.task().forbidden,
            self.universe.n_fluents(),
        ))
    }
    /// Executable skills (preconditions hold), one byte per action.
    fn action_mask(&self) -> PyResult<Vec<u8>> {
        Ok(mask_to_bytes(self.world()?.action_mask()))
    }
    /// Executable skills whose successor breaks no hard constraint.
    fn shield_mask(&self) -> PyResult<Vec<u8>> {
        Ok(mask_to_bytes(self.world()?.shield_mask()))
    }
    /// Fluents that hold now, in ASP syntax.
    fn facts(&self) -> PyResult<Vec<String>> {
        Ok(self.universe.facts(self.world()?.state()))
    }
    /// Goal fluents, in ASP syntax.
    fn goal_facts(&self) -> PyResult<Vec<String>> {
        Ok(self.universe.facts(self.world()?.task().goal))
    }
    /// Forbidden fluents, in ASP syntax.
    fn forbidden_facts(&self) -> PyResult<Vec<String>> {
        Ok(self.universe.facts(self.world()?.task().forbidden))
    }
    /// Hard constraints in English.
    fn constraints(&self) -> PyResult<Vec<String>> {
        let t = self.world()?.task();
        Ok(t.constraints
            .iter()
            .map(|c| c.describe(&self.universe))
            .collect())
    }
    /// Hard constraints as ASP integrity-constraint bodies (GROUND format).
    fn constraints_asp(&self) -> PyResult<Vec<String>> {
        let t = self.world()?.task();
        Ok(t.constraints
            .iter()
            .map(|c| c.asp(&self.universe))
            .collect())
    }
    /// The task in natural language (initial state, goals, rules, budget).
    fn describe(&self) -> PyResult<String> {
        Ok(self.world()?.task().describe())
    }
    /// Index of a skill given its ASP spelling, e.g. `"stack(a,b)"`.
    fn action_index(&self, name: &str) -> Option<usize> {
        self.universe.skill_by_name(name)
    }
    /// A shortest constraint-respecting plan (action indices) from the current
    /// state, by breadth-first search, or `None`. Ignores the step budget.
    fn shortest_plan(&self, py: Python<'_>) -> PyResult<Option<Vec<usize>>> {
        let w = self.world()?.clone();
        Ok(py.detach(move || w.shortest_plan()))
    }

    /// An independent copy of this world (same episode, same position).
    fn copy(&self) -> Self {
        self.clone()
    }
    fn __copy__(&self) -> Self {
        self.clone()
    }
    fn __deepcopy__(&self, _memo: &Bound<'_, PyAny>) -> Self {
        self.clone()
    }
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<SkillWorld>()?;
    m.add(
        "TASKS",
        registered_specs()
            .iter()
            .map(|(n, _)| n.to_string())
            .collect::<Vec<_>>(),
    )?;
    let names =
        |v: Vec<(&'static str, TaskSpec)>| v.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>();
    m.add("HARD_TASKS", names(hard_specs()))?;
    m.add("HELDOUT_TASKS", names(heldout_specs()))?;
    m.add("SEALED_SEEDS", (SEALED_SEEDS.start, SEALED_SEEDS.end))?;
    m.add("STEP_COST", STEP_COST)?;
    m.add("SUCCESS_BONUS", SUCCESS_BONUS)?;
    m.add("VIOLATION_PENALTY", VIOLATION_PENALTY)?;
    Ok(())
}
