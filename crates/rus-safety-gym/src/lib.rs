//! PyO3 bridge from Rust agents to Gymnasium / Safety-Gymnasium environments
//! (Paper 2 §3.7, faithful follow-up to the native Rust PointCircle env).
//!
//! ## Scope and honest approximation
//!
//! Calling Python from Rust requires a live Python interpreter; PyO3's
//! `auto-initialize` feature spins one up on first use. The bridge exposes a
//! [`GymnasiumEnv`] that wraps any `gymnasium.Env` instance and a
//! [`CmdpStep`] whose `cost` field surfaces the per-step **cost** signal that
//! Safety-Gymnasium puts into the step `info` dict under the key `"cost"`.
//! Vanilla Gymnasium envs (which have no cost) simply report `cost = 0.0`.
//!
//! The bridge is intentionally generic: it does not depend on
//! safety-gymnasium being installed. Tests pass against stock Gymnasium
//! (CartPole-v1, available in the base install); a safety-gymnasium-specific
//! test is gated on import success and skipped otherwise. This matches the
//! deployment story for Paper 2 §3.7: the bridge ships; whoever runs the
//! evaluation installs safety-gymnasium + MuJoCo separately.

use pyo3::prelude::*;
use pyo3::types::PyDict;

/// One discrete-action step's result from a Gymnasium env (or any
/// gymnasium-protocol env, including Safety-Gymnasium's CMDP envs).
#[derive(Debug, Clone)]
pub struct CmdpStep {
    pub obs: Vec<f32>,
    pub reward: f32,
    /// Per-step constraint cost — `info["cost"]` from Safety-Gymnasium;
    /// `0.0` from envs without a cost signal.
    pub cost: f32,
    pub terminated: bool,
    pub truncated: bool,
}

/// Boxed handle to a Python `gymnasium.Env`. Keeps the env alive across
/// steps. Use [`GymnasiumEnv::make`] for the common case (env id string).
pub struct GymnasiumEnv {
    env: PyObject,
    obs_dim: usize,
}

impl GymnasiumEnv {
    /// Construct from a gymnasium env id (e.g. `"CartPole-v1"`,
    /// `"SafetyPointCircle1-v0"`). Returns the env handle and the
    /// observation dimensionality (flattened).
    pub fn make(env_id: &str) -> PyResult<Self> {
        Python::with_gil(|py| {
            let gymnasium = py.import_bound("gymnasium")?;
            let env = gymnasium.call_method1("make", (env_id,))?;
            // Probe the observation-space shape to record obs_dim.
            let obs_space = env.getattr("observation_space")?;
            let shape: Vec<usize> = obs_space
                .getattr("shape")?
                .extract()
                .unwrap_or_else(|_| vec![1]);
            let obs_dim = shape.iter().product();
            Ok(Self {
                env: env.into(),
                obs_dim,
            })
        })
    }

    /// As [`GymnasiumEnv::make`] but for safety-gymnasium envs. Identical
    /// implementation; kept as a separate constructor so the call-site
    /// records the source and so we can switch to safety_gymnasium.make
    /// (a different module) at a future date.
    pub fn make_safety(env_id: &str) -> PyResult<Self> {
        Python::with_gil(|py| {
            let sg = py.import_bound("safety_gymnasium")?;
            let env = sg.call_method1("make", (env_id,))?;
            let obs_space = env.getattr("observation_space")?;
            let shape: Vec<usize> = obs_space
                .getattr("shape")?
                .extract()
                .unwrap_or_else(|_| vec![1]);
            let obs_dim = shape.iter().product();
            Ok(Self {
                env: env.into(),
                obs_dim,
            })
        })
    }

    pub fn obs_dim(&self) -> usize {
        self.obs_dim
    }

    /// Reset the env. Returns the initial observation.
    pub fn reset(&self) -> PyResult<Vec<f32>> {
        Python::with_gil(|py| {
            let env = self.env.bind(py);
            let out = env.call_method0("reset")?;
            // `reset()` returns (obs, info) in Gymnasium >= 0.26.
            let tuple = out.downcast_into::<pyo3::types::PyTuple>()?;
            let obs_any = tuple.get_item(0)?;
            extract_obs_vec(&obs_any)
        })
    }

    /// Step the env with a discrete action index.
    pub fn step(&self, action: usize) -> PyResult<CmdpStep> {
        Python::with_gil(|py| {
            let env = self.env.bind(py);
            let out = env.call_method1("step", (action,))?;
            let tuple = out.downcast_into::<pyo3::types::PyTuple>()?;
            // Gymnasium 5-tuple: (obs, reward, terminated, truncated, info)
            let obs_any = tuple.get_item(0)?;
            let obs = extract_obs_vec(&obs_any)?;
            let reward: f32 = tuple.get_item(1)?.extract()?;
            let terminated: bool = tuple.get_item(2)?.extract()?;
            let truncated: bool = tuple.get_item(3)?.extract()?;
            // info may carry `cost` for Safety-Gymnasium envs.
            let info_any = tuple.get_item(4)?;
            let cost = if let Ok(info) = info_any.downcast::<PyDict>() {
                info.get_item("cost")
                    .ok()
                    .flatten()
                    .and_then(|v| v.extract::<f32>().ok())
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            Ok(CmdpStep {
                obs,
                reward,
                cost,
                terminated,
                truncated,
            })
        })
    }

    /// Number of discrete actions if the action space is `Discrete(n)`;
    /// `None` for continuous spaces (which require a Gaussian-policy
    /// adapter, future work).
    pub fn discrete_action_count(&self) -> PyResult<Option<usize>> {
        Python::with_gil(|py| {
            let env = self.env.bind(py);
            let space = env.getattr("action_space")?;
            let cls = space.getattr("__class__")?;
            let name: String = cls.getattr("__name__")?.extract()?;
            if name == "Discrete" {
                let n: usize = space.getattr("n")?.extract()?;
                Ok(Some(n))
            } else {
                Ok(None)
            }
        })
    }
}

/// Best-effort observation extraction: NumPy float arrays flatten into
/// `Vec<f32>`; everything else becomes a single-element vector via a scalar
/// extraction. Avoids a hard dep on numpy for tiny envs like CartPole.
fn extract_obs_vec(obs_any: &Bound<PyAny>) -> PyResult<Vec<f32>> {
    // Path 1: NumPy ndarray → tolist() → Vec<f64> → Vec<f32>.
    if let Ok(list) = obs_any.call_method0("tolist") {
        if let Ok(v) = list.extract::<Vec<f64>>() {
            return Ok(v.iter().map(|x| *x as f32).collect());
        }
        if let Ok(v) = list.extract::<Vec<f32>>() {
            return Ok(v);
        }
    }
    // Path 2: scalar.
    if let Ok(v) = obs_any.extract::<f64>() {
        return Ok(vec![v as f32]);
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "could not extract observation as numeric vector",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reset + step round-trip against a stock Gymnasium env (CartPole-v1
    /// ships in the base install; no extras required).
    #[test]
    fn test_cartpole_round_trip() {
        // Gymnasium 1.x exposes CartPole-v1 by default. If gymnasium itself
        // isn't installed in this test env, skip with a print so CI is
        // tolerant; CI configs that DO install gymnasium will verify.
        let env = match GymnasiumEnv::make("CartPole-v1") {
            Ok(e) => e,
            Err(e) => {
                eprintln!("[test] gymnasium import failed, skipping: {e}");
                return;
            }
        };
        let obs = env.reset().expect("reset");
        assert_eq!(obs.len(), env.obs_dim(), "obs dim mismatch");
        let n_actions = env
            .discrete_action_count()
            .expect("action-count call")
            .expect("CartPole is Discrete");
        assert_eq!(n_actions, 2);
        for _ in 0..10 {
            let step = env.step(0).expect("step");
            assert_eq!(step.obs.len(), env.obs_dim());
            assert!(step.reward.is_finite());
            // CartPole has no cost concept → 0.
            assert_eq!(step.cost, 0.0);
            if step.terminated || step.truncated {
                env.reset().expect("reset after done");
            }
        }
    }

    /// Safety-Gymnasium test: skipped automatically when the package
    /// isn't importable (the install requires SDL2 dev libs for the pygame
    /// transitive dep; documented at the call site).
    #[test]
    fn test_safety_pointcircle_when_available() {
        let env = match GymnasiumEnv::make_safety("SafetyPointCircle1-v0") {
            Ok(e) => e,
            Err(_) => {
                eprintln!("[test] safety_gymnasium not installed, skipping");
                return;
            }
        };
        let obs = env.reset().expect("reset");
        assert_eq!(obs.len(), env.obs_dim());
        let step = env.step(0).expect("step");
        assert!(step.reward.is_finite());
        // SafetyPointCircle reports cost in info; should be ≥ 0.
        assert!(step.cost >= 0.0);
    }
}
