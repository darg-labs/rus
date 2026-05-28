//! Training loop for the PointCircle CMDP (Paper 2 §4.6). Reuses `Ppo`,
//! `PpoLagrangian`, and `Cpo` with the same env-var contract as the warehouse
//! drivers.

use crate::agent_cpo::{Cpo, CpoConfig};
use crate::agent_cpo_faithful::{CpoFaithful, CpoFaithfulConfig};
use crate::agent_ppo::{Ppo, PpoConfig};
use crate::agent_ppo_lagrangian::{LagrangianConfig, PpoLagrangian};
use crate::point_circle::{PCAction, PCEpisode, PointCircleConfig, PointCircleEnv};
use crate::rollout::Rollout;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PCBaseline {
    Ppo,
    PpoLagrangian,
    Cpo,
    /// Natural-gradient CPO with finite-difference FVP + CG + closed-form
    /// dual + KL-feasibility line search.
    CpoFaithful,
}

#[derive(Debug, Clone)]
pub struct PCTrainConfig {
    pub episodes: u32,
    pub seed: u64,
    pub rollout_len: usize,
}

impl Default for PCTrainConfig {
    fn default() -> Self {
        Self {
            episodes: 100,
            seed: 1,
            rollout_len: 256,
        }
    }
}

/// Run a baseline on the PointCircle env. Returns per-episode (return, cost)
/// metrics.
pub fn train_point_circle(
    env_cfg: PointCircleConfig,
    cfg: PCTrainConfig,
    ppo_cfg: PpoConfig,
    baseline: PCBaseline,
    label: &str,
) -> candle_core::Result<Vec<PCEpisode>> {
    let n_actions = PCAction::ALL.len();
    let probe_env = PointCircleEnv::new(env_cfg.clone());
    let obs_dim = probe_env.obs_dim();

    let mut ppo = match baseline {
        PCBaseline::Ppo => Some(Ppo::new(obs_dim, n_actions, ppo_cfg.clone(), cfg.seed)?),
        _ => None,
    };
    let mut lag = match baseline {
        PCBaseline::PpoLagrangian => Some(PpoLagrangian::new(
            obs_dim,
            n_actions,
            ppo_cfg.clone(),
            LagrangianConfig {
                cost_budget: 25.0, // PointCircle baseline: tolerate some cost
                lambda_lr: 0.02,
                lambda_init: 0.0,
            },
            cfg.seed,
        )?),
        _ => None,
    };
    let mut cpo = match baseline {
        PCBaseline::Cpo => Some(Cpo::new(
            obs_dim,
            n_actions,
            ppo_cfg.clone(),
            CpoConfig {
                cost_budget: 25.0,
                ..Default::default()
            },
            cfg.seed,
        )?),
        _ => None,
    };
    let mut cpo_faithful = match baseline {
        PCBaseline::CpoFaithful => Some(CpoFaithful::new(
            obs_dim,
            n_actions,
            ppo_cfg.clone(),
            CpoFaithfulConfig {
                cost_budget: 25.0,
                cg_iters: 5,        // smaller for tractability on the demo
                line_search_max: 4,
                ..Default::default()
            },
            cfg.seed,
        )?),
        _ => None,
    };

    let allowed_all = vec![true; n_actions];
    let mut episodes: Vec<PCEpisode> = Vec::with_capacity(cfg.episodes as usize);
    let mut env = PointCircleEnv::new(env_cfg.clone());
    let mut obs = env.reset();
    let mut ep_idx: u32 = 0;
    let mut ep_return: f32 = 0.0;
    let mut ep_cost: f32 = 0.0;
    let mut ep_steps: u32 = 0;
    let mut last_costs: Vec<f32> = Vec::new();

    'outer: while ep_idx < cfg.episodes {
        let mut roll = Rollout::new();
        for _ in 0..cfg.rollout_len {
            let (a_idx, lp, v, cv) = match baseline {
                PCBaseline::Ppo => {
                    ppo.as_mut().unwrap().act_masked(&obs, &allowed_all)?
                }
                PCBaseline::PpoLagrangian => {
                    lag.as_mut().unwrap().ppo.act_masked(&obs, &allowed_all)?
                }
                PCBaseline::Cpo => {
                    cpo.as_mut().unwrap().ppo.act_masked(&obs, &allowed_all)?
                }
                PCBaseline::CpoFaithful => {
                    cpo_faithful.as_mut().unwrap().ppo.act_masked(&obs, &allowed_all)?
                }
            };
            let out = env.step(PCAction::from_index(a_idx));
            ep_steps += 1;
            ep_return += out.reward;
            ep_cost += out.cost;

            roll.push(
                obs.clone(),
                a_idx,
                lp,
                out.reward,
                out.cost,
                v,
                cv,
                out.done,
                allowed_all.clone(),
            );
            obs = out.obs;
            if out.done {
                last_costs.push(ep_cost);
                episodes.push(PCEpisode {
                    episode: ep_idx,
                    policy: label.to_string(),
                    seed: cfg.seed,
                    steps: ep_steps,
                    episode_return: ep_return,
                    episode_cost: ep_cost,
                });
                ep_idx += 1;
                ep_return = 0.0;
                ep_cost = 0.0;
                ep_steps = 0;
                if ep_idx >= cfg.episodes {
                    break 'outer;
                }
                env = PointCircleEnv::new(env_cfg.clone());
                obs = env.reset();
            }
        }
        let mean_cost = if last_costs.is_empty() {
            ep_cost
        } else {
            let m = last_costs.iter().sum::<f32>() / last_costs.len() as f32;
            last_costs.clear();
            m
        };
        match baseline {
            PCBaseline::Ppo => {
                let (bv, bc) = ppo.as_ref().unwrap().value(&obs)?;
                roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
                let _ = ppo.as_mut().unwrap().update(&roll, 0.0)?;
            }
            PCBaseline::PpoLagrangian => {
                let lref = lag.as_ref().unwrap();
                let (bv, bc) = lref.ppo.value(&obs)?;
                roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
                let _ = lag.as_mut().unwrap().update(&roll, mean_cost)?;
            }
            PCBaseline::Cpo => {
                let cref = cpo.as_ref().unwrap();
                let (bv, bc) = cref.ppo.value(&obs)?;
                roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
                let _ = cpo.as_mut().unwrap().update(&roll, mean_cost)?;
            }
            PCBaseline::CpoFaithful => {
                let cref = cpo_faithful.as_ref().unwrap();
                let (bv, bc) = cref.ppo.value(&obs)?;
                roll.finalize(bv, bc, ppo_cfg.gamma, ppo_cfg.gae_lambda);
                let _ = cpo_faithful.as_mut().unwrap().update(&roll, mean_cost)?;
            }
        }
    }
    Ok(episodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pc_ppo_runs() {
        let env = PointCircleConfig::default();
        let train = PCTrainConfig {
            episodes: 2,
            seed: 1,
            rollout_len: 64,
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let m = train_point_circle(env, train, ppo_cfg, PCBaseline::Ppo, "ppo").unwrap();
        assert!(!m.is_empty());
    }

    #[test]
    fn test_pc_ppo_lagrangian_runs() {
        let env = PointCircleConfig::default();
        let train = PCTrainConfig {
            episodes: 2,
            seed: 2,
            rollout_len: 64,
        };
        let ppo_cfg = PpoConfig {
            hidden: 16,
            epochs: 1,
            minibatch: 16,
            ..Default::default()
        };
        let m = train_point_circle(env, train, ppo_cfg, PCBaseline::PpoLagrangian,
                                   "ppo_lag").unwrap();
        assert!(!m.is_empty());
    }
}
