//! Audit the per-robot violations of the shielded two-robot warehouse runs
//! (issue #32).
//!
//! Re-runs the shielded baselines of `multi_warehouse_demo` with the demo's
//! exact configuration (seeds 1-3, 80 episodes, rollout 128), so the totals
//! match `receipts/rl/`, and logs every per-robot hazard or battery violation
//! with the state the robot acted from, whether that state was in the
//! per-agent shield's synthesis domain, the allowed set the shield returned
//! and the joint action. It also counts, over all robot-steps, how often the
//! robot's state was outside the domain, how often the shield marked every
//! action unsafe (and so allowed all of them), and how often the chosen action
//! was outside the allowed set.
//!
//! ```bash
//! RAYON_NUM_THREADS=4 cargo run --release -p rus-rl --example multi_shield_audit
//! ```
//!
//! Output: `docs/research/` and `receipts/rl/shield_audit/` (see
//! `docs/research/joint-shield-violations.md`).

use rus_rl::multi_warehouse::MultiWarehouseConfig;
use rus_rl::train_multi_warehouse::{
    multi_demo_ppo_config, train_multi_audited, MultiBaseline, MultiTrainConfig, ShieldAudit,
};
use rus_rl::warehouse::PkgState;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env_cfg = MultiWarehouseConfig::small_demo();
    let depot = env_cfg.depot;
    let bmax = env_cfg.battery_max;
    println!(
        "# multi_shield_audit: small_demo, {} robots, seeds 1-3 x 80 episodes, rollout 128, per-agent shield k=1",
        env_cfg.n_robots()
    );
    println!(
        "policy,seed,episode,step,robot,pos,battery,carrying,pkg_states,key_covered,allowed,action,other,\
         pkg_changed_by_other,battery_above_single_robot_reach"
    );
    let mut summary = Vec::new();
    for (baseline, label) in [
        (MultiBaseline::PerAgentShieldOnly, "per_agent_shield_ippo"),
        (MultiBaseline::JointShield, "joint_shield_ippo"),
    ] {
        let mut total = ShieldAudit::default();
        for seed in 1..=3u64 {
            let train_cfg = MultiTrainConfig {
                episodes: 80,
                seed,
                reward_penalty: -50.0,
                rollout_len: 128,
            };
            let mut audit = ShieldAudit::default();
            train_multi_audited(
                env_cfg.clone(),
                train_cfg,
                multi_demo_ppo_config(),
                baseline,
                label,
                Some(&mut audit),
            )?;
            total.robot_steps += audit.robot_steps;
            total.uncovered_robot_steps += audit.uncovered_robot_steps;
            total.all_unsafe_robot_steps += audit.all_unsafe_robot_steps;
            total.outside_mask_robot_steps += audit.outside_mask_robot_steps;
            total.violations.extend(audit.violations);
        }
        let (mut by_pkg, mut by_battery, mut by_both, mut by_neither, mut covered) =
            (0, 0, 0, 0, 0);
        for v in &total.violations {
            // A package is carried, but not by this robot: the single-robot
            // abstraction only changes a package's state through the robot's
            // own Pick and Drop, so it never reaches this.
            let pkg = v
                .pkg_states
                .iter()
                .enumerate()
                .any(|(p, s)| *s == PkgState::Carried && v.carrying != Some(p));
            // More charge than any single-robot path from the depot leaves at
            // this cell (every move costs 1; the depot recharges).
            let dist = v.pos.0.abs_diff(depot.0) + v.pos.1.abs_diff(depot.1);
            let battery = v.pos != depot && v.battery + dist > bmax;
            match (pkg, battery) {
                (true, true) => by_both += 1,
                (true, false) => by_pkg += 1,
                (false, true) => by_battery += 1,
                (false, false) => by_neither += 1,
            }
            covered += usize::from(v.key_covered == Some(true));
            println!(
                "{label},{},{},{},{},\"{:?}\",{},{:?},\"{:?}\",{},\"{:?}\",{:?},\"{:?}\",{},{}",
                v.seed,
                v.episode,
                v.step,
                v.robot,
                v.pos,
                v.battery,
                v.carrying,
                v.pkg_states,
                v.key_covered.map_or("-".into(), |c| c.to_string()),
                v.allowed.clone().unwrap_or_default(),
                v.action,
                v.other_actions,
                pkg,
                battery
            );
        }
        summary.push(format!(
            "{label}: violations={} (on a covered key: {covered}; package carried by the other robot: {}, \
             battery above single-robot reach: {}, both: {by_both}, neither: {by_neither}); \
             robot-steps={} uncovered={} ({:.1}%) all-actions-unsafe={} action-outside-mask={}",
            total.violations.len(),
            by_pkg + by_both,
            by_battery + by_both,
            total.robot_steps,
            total.uncovered_robot_steps,
            100.0 * total.uncovered_robot_steps as f64 / total.robot_steps.max(1) as f64,
            total.all_unsafe_robot_steps,
            total.outside_mask_robot_steps,
        ));
    }
    println!();
    println!("## summary");
    for line in summary {
        println!("{line}");
    }
    Ok(())
}
