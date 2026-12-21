//! The neural demos are bit-reproducible for a fixed seed.
//!
//! Each test runs one training family twice in the same process, with the
//! demo's configuration but fewer episodes, and requires the per-episode
//! results to be identical, floats compared by their bits (`{:?}` prints an
//! `f32` exactly). The four families are the ones behind
//! `warehouse_dqn_demo`, `warehouse_ppo_demo`, `point_circle_demo` and
//! `multi_warehouse_demo`, so this covers every network the demos build:
//! DQN (online and target), PPO (also inside PPO-Lagrangian, CPO and faithful
//! CPO) and IPPO.
//!
//! Before seeded initialisation, two runs differed from the first update on:
//! candle draws initial weights from an unseeded thread-local RNG.

use rus_rl::agent_ppo::PpoConfig;
use rus_rl::multi_warehouse::MultiWarehouseConfig;
use rus_rl::point_circle::PointCircleConfig;
use rus_rl::train_multi_warehouse::{train_multi, MultiBaseline, MultiTrainConfig};
use rus_rl::train_point_circle::{train_point_circle, PCBaseline, PCTrainConfig};
use rus_rl::{
    train_warehouse_dqn, train_warehouse_ppo, train_warehouse_ppo_lagrangian, DqnConfig, KShield,
    LagrangianConfig, PpoBaseline, WarehouseConfig, WarehouseTrainConfig,
};

fn demo_ppo() -> PpoConfig {
    PpoConfig {
        hidden: 64,
        epochs: 4,
        minibatch: 64,
        ..Default::default()
    }
}

fn warehouse() -> WarehouseConfig {
    let mut cfg = WarehouseConfig::small_demo();
    cfg.battery_max = 20;
    cfg.max_steps = 80;
    cfg
}

fn twice<T: std::fmt::Debug>(f: impl Fn() -> T) {
    let a = format!("{:?}", f());
    let b = format!("{:?}", f());
    assert!(a.len() > 100, "suspiciously short result: {a}");
    assert_eq!(a, b, "two runs with the same seed differ");
}

#[test]
fn warehouse_dqn_is_bit_reproducible() {
    let shield = KShield::synthesize(&warehouse(), 3);
    twice(|| {
        let cfg = WarehouseTrainConfig {
            episodes: 12,
            seed: 2,
            reward_penalty: 0.0,
            dqn: DqnConfig {
                hidden: 64,
                batch_size: 64,
                min_buffer: 200,
                buffer_size: 20_000,
                epsilon_decay_steps: 1_000,
                target_update_freq: 100,
                ..DqnConfig::default()
            },
        };
        let mut out = train_warehouse_dqn(warehouse(), cfg.clone(), None, "unshielded").unwrap();
        out.extend(train_warehouse_dqn(warehouse(), cfg, Some(&shield), "shield_k").unwrap());
        out
    });
}

#[test]
fn warehouse_ppo_is_bit_reproducible() {
    twice(|| {
        let cfg = WarehouseTrainConfig {
            episodes: 8,
            seed: 3,
            reward_penalty: -50.0,
            ..Default::default()
        };
        let mut out = train_warehouse_ppo(
            warehouse(),
            cfg.clone(),
            demo_ppo(),
            128,
            None,
            "ppo",
            PpoBaseline::Vanilla,
        )
        .unwrap();
        let lag = LagrangianConfig {
            cost_budget: 0.0,
            lambda_lr: 0.05,
            lambda_init: 0.0,
        };
        out.extend(
            train_warehouse_ppo_lagrangian(warehouse(), cfg, demo_ppo(), lag, 128, None, "lag")
                .unwrap(),
        );
        out
    });
}

#[test]
fn point_circle_is_bit_reproducible() {
    twice(|| {
        let cfg = PCTrainConfig {
            episodes: 4,
            seed: 1,
            rollout_len: 128,
        };
        let mut out = Vec::new();
        for (b, label) in [
            (PCBaseline::Ppo, "ppo"),
            (PCBaseline::PpoLagrangian, "ppo_lagrangian"),
            (PCBaseline::Cpo, "cpo"),
            (PCBaseline::CpoFaithful, "cpo_faithful"),
        ] {
            out.extend(
                train_point_circle(
                    PointCircleConfig::default(),
                    cfg.clone(),
                    demo_ppo(),
                    b,
                    label,
                )
                .unwrap(),
            );
        }
        out
    });
}

#[test]
fn multi_warehouse_ippo_is_bit_reproducible() {
    twice(|| {
        let cfg = MultiTrainConfig {
            episodes: 4,
            seed: 1,
            reward_penalty: -50.0,
            rollout_len: 128,
        };
        let mut out = train_multi(
            MultiWarehouseConfig::small_demo(),
            cfg.clone(),
            demo_ppo(),
            MultiBaseline::Unshielded,
            "unshielded_ippo",
        )
        .unwrap();
        out.extend(
            train_multi(
                MultiWarehouseConfig::small_demo(),
                cfg,
                demo_ppo(),
                MultiBaseline::JointShield,
                "joint_shield_ippo",
            )
            .unwrap(),
        );
        out
    });
}
