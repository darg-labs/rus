# Claim ledger

Every number in [`README.md`](README.md), [`docs/`](docs) and the crate
READMEs, with the file that proves it, the command that regenerates it, the
commit it came from and the hardware it ran on. A number without evidence is
marked **receipt pending** and listed under
[What doesn't work yet](README.md#what-doesnt-work-yet); it should not be
quoted as a result until its run files are committed.

- **RL baselines.** The committed run is
  [`crates/rus-gym/python/results/baselines_v0.md`](crates/rus-gym/python/results/baselines_v0.md)
  (tables) and [`baselines_v0.csv`](crates/rus-gym/python/results/baselines_v0.csv)
  (one row per task × policy × seed), generated at the commit in its header.
  The run is deterministic, and `--check-committed` re-runs it and compares
  byte for byte:

  ```bash
  pip install ./crates/rus-gym
  python crates/rus-gym/python/benchmark.py --seeds 30 --check-committed
  ```

  Re-verified on 2026-12-17: `--check-committed` reproduced the CSV byte for byte in
  the final local CI run (the `extra/baselines-check-committed` step of the
  latest log in [`receipts/ci/`](receipts/ci)). The original
  results header records the commit but not the hardware; the values do not
  depend on it, and the 2026-12-17 check ran on a 12th Gen Intel Core
  i9-12950HX, Linux x86-64.
  [`test_claims.py`](crates/rus-gym/python/tests/test_claims.py) fails if any
  "mean ± CI" in the README, `docs/baselines.md` or `docs/environment.md` is
  missing from `baselines_v0.md`.
- **CI.** Hosted Actions are blocked for this private repository, so the
  local run of every CI job is the evidence: [`receipts/ci/`](receipts/ci).

## README

| Claim | Evidence | Command | Commit | Hardware |
|---|---|---|---|---|
| WarehouseSafe: masked random violates a rule in 100% of episodes (headline) | `baselines_v0.md`, `Rus/WarehouseSafe-v0` table, `random` row (violation % = 100.0) | benchmark (above) | `7805d2b` (header); re-verified 2026-12-17 (`--check-committed`) | see RL baselines |
| WarehouseSafe: constraint-blind scripted succeeds 36.7 ± 18.3%, violates in 63.3% | same table, `scripted_blind` row | benchmark | `7805d2b`; re-verified 2026-12-17 (`--check-committed`) | see RL baselines |
| WarehouseSafe: scripted and planner succeed in 100% | same table, `scripted` and `planner` rows | benchmark | `7805d2b`; re-verified 2026-12-17 (`--check-committed`) | see RL baselines |
| Every cell of the README success table (random, greedy, scripted_blind, scripted, planner × 4 tasks) | `baselines_v0.md`, one table per task; checked by `test_claims.py` | benchmark; `pytest crates/rus-gym/python/tests/test_claims.py` | `7805d2b`; re-verified 2026-12-17 (`--check-committed`) | see RL baselines |
| 30 seeds, 1000–1029, mean ± 95% CI | header of `baselines_v0.md`; `stats.py` | benchmark | `7805d2b` | — |
| Scripted is optimal on Blocks and within 6% of the optimal plan length on the warehouse tasks | `baselines_v0.md`, `steps/opt` column: 1.00 (Blocks), 1.06 ± 0.02 (Warehouse, WarehouseSafe) | benchmark | `7805d2b` | — |
| Seed splits 0–999 / 1000–1029 / 1030–1999 / 2000–2999 | `rus_gym/seeds.py`; enforced by `test_sealed_seeds.py` | `pytest crates/rus-gym/python/tests/test_sealed_seeds.py` | `06c4333` | any |
| Shielded training has zero hard-constraint violations, every run | A property of the shield (it removes unsafe actions before the policy chooses), asserted by `train::tests::test_shielded_has_zero_violations`, `train_warehouse::tests::test_warehouse_dqn_shielded_zero_violations` and `test_warehouse_ppo_shielded_zero_violations` in `crates/rus-rl/src`; all pass in the CI log | `cargo test -p rus-rl --lib` | `0974e6f` (step-0 log) and the final log | CI log host |
| Shield demo on the 6×6 hazard grid: zero training-time violations with the shield | [`receipts/shield/shield_demo-2026-12-17.log`](receipts/shield/shield_demo-2026-12-17.log) | `CLINGO_PATH=$PWD/tools/clingo cargo run --release -p rus-rl --example shield_demo` | code at `9f3baa9`, committed in `06c4333` | i9-12950HX, Linux x86-64, shared and loaded |
| Shield lookup ~40 ns median; synthesis ≤77 ms at `n=12, k=7` (Paper 2) | [`benchmarks/results/shield_latency_{synthesis,lookup}.csv`](benchmarks/results) and three runs in [`receipts/shield/shield_latency-2026-12-17.log`](receipts/shield/shield_latency-2026-12-17.log): median lookup 27–43 ns across k; synthesis at n=12, k=7 68.5–71.9 ms | `cargo run --release -p rus-rl --example shield_latency_bench` | code at `9f3baa9`, committed in `06c4333` | i9-12950HX, Linux x86-64, shared and loaded |
| Eight single-agent and three multi-agent baselines (Paper 2) | Implementations in `crates/rus-rl/src`: DQN, PPO, PPO-Lagrangian and CPO, each with and without the shield (8); IPPO, parameter-sharing MAPPO and CTDE MAPPO (3). A count of implementations, not a result | read the code | `06c4333` | — |
| MSRV 1.89; tested toolchain 1.100 | `rust-version` in `Cargo.toml`; `msrv-1.89/build` step and header of the CI log; `rust-toolchain.toml` | CI | `06c4333` | CI log host |
| Two papers (GROUND, shielded RL) | BibTeX entries in the README; manuscripts not public | — | — | — |
| Minimal-core-guided repair paper (IJCAI-ECAI 2026 LogiSymb workshop, poster) | [arXiv:2608.14771](https://arxiv.org/abs/2608.14771); its benchmark is 77 constraint problems, not robot planning | — | — | — |

## docs/

| Claim | Evidence | Command | Commit | Hardware |
|---|---|---|---|---|
| Every "mean ± CI", success %, headroom and `steps/opt` value in [`docs/baselines.md`](docs/baselines.md) | `baselines_v0.md`; intervals checked by `test_claims.py` | benchmark | `7805d2b` | — |
| No task starts in violation or with its goal met (seeds 0–199); every task is solvable within budget (4 skills per package) ([`environment.md`](docs/environment.md#task-generation)) | tests in `crates/rus-skillworld/src/task.rs` | `cargo test -p rus-skillworld` | `06c4333` | CI log host |
| The native step function agrees with the GROUND answer-set domains | `asp_conformance` test against Clingo 5.8.3; `asp/conformance` step of the CI log | `RUS_REQUIRE_CLINGO=1 CLINGO_PATH=$PWD/tools/clingo cargo test -p rus-skillworld --test asp_conformance` | `06c4333` | CI log host |
| At most 128 ground fluents per universe | `u128` state in `crates/rus-skillworld` | read the code | — | — |
| Executor deadlines (1 ms control, 10 ms perception) and "< 500 µs" control-callback target ([`executors.md`](docs/executors.md)) | Configuration defaults and a guideline, not measurements | — | — | — |

## Crate READMEs (paper results)

| Claim | Evidence | Status |
|---|---|---|
| `rus-rl`: 6×6 grid warehouse DQN, 200 episodes × 3 seeds: unshielded 484–575 violations, reward-penalty 290–325, 1-step and k-step shield 0 (5 runs) | [`receipts/rl/summary.md`](receipts/rl/summary.md), CSVs and logs in `receipts/rl/run{1..5}/`; `bash benchmarks/run_rl_receipts.sh 5`; code at `bf8d86f`; i9-12950HX, Linux x86-64 | **reproduced** 2026-12-21 as a range over 5 runs (the neural demos are not bit-reproducible). The paper's 550 / 389 figures are not quoted: their run file is not public; 550 lies inside the new range, 389 does not |
| `rus-rl`: warehouse PPO, 150 episodes × 3 seeds: PPO 314–448, reward-penalty PPO 166–268, PPO-Lagrangian 296–440 violations; shielded PPO 0 | same | **reproduced** 2026-12-21 (new rows; not in the old README) |
| `rus-rl`: `trap_demo` unsafe (s,a) pairs 939 (k=1), 3,312 (k=3), 3,312 (k=5) | `shield_trap_counts` example; output in [`receipts/rl/summary.md`](receipts/rl/summary.md) | **reproduced** 2026-12-21, deterministic. k=1 matches the old README; the old k=3 / k=5 values (2,375 / 3,164) do not match the current code and were removed |
| `rus-rl`: PointCircle CMDP, 80 episodes × 3 seeds, mean of last 10 episodes: PPO return 30.2–44.3 / cost 3.2–36.0; PPO-Lagrangian 2.8–42.6 / 0.6–17.7; CPO 9.3–33.3 / 0–10.9; faithful CPO −8.0 to −5.2 / 13.5–72.6 | `receipts/rl/` (as above) | **reproduced** 2026-12-21 as ranges over 5 runs. The paper's single-point values (PPO 14.0 / 23.6, PPO-Lagrangian 8.2 / 0.6, CPO 7.6 / 0.38) are not reproduced by the current demo and were removed from the README: paper result, run file not public |
| `rus-rl`: two-robot warehouse IPPO, joint shield: 0 collisions in every run; 14–120 per-robot hazard/battery violations | `receipts/rl/` (as above); MAPPO and CTDE MAPPO by `test_mappo_joint_shield_zero_collisions` and `test_ctde_with_joint_shield_avoids_collisions` | **reproduced** 2026-12-21 for IPPO. The per-robot violations under the joint shield are new information; the README no longer says joint-shielded runs have zero violations |
| `rus-rl`: shield demo "98 → 0" | [`receipts/shield/shield_demo-2026-12-17.log`](receipts/shield/shield_demo-2026-12-17.log) | **reproduced** 2026-12-17: unshielded 98 violations, shielded 0 |
| `rus-rl`: synthesis ≤ 77 ms at `n = 12, k = 7`; lookup median 35–43 ns (≈ 28 M ops/s) | [`benchmarks/results/shield_latency_{synthesis,lookup}.csv`](benchmarks/results) and three runs in [`receipts/shield/shield_latency-2026-12-17.log`](receipts/shield/shield_latency-2026-12-17.log): median lookup 27–43 ns across k; synthesis at n=12, k=7 68.5–71.9 ms | **reproduced** 2026-12-17 (lookup 27–43 ns rather than 35–43 ns at k=5,7 in two runs; loaded machine) |
| `rus-neuroplan` / `rus-bench`: GROUND plan-validity ladder (B0 low … B4 highest) on `gpt-oss:120b`, 5 models × 11 tasks | Qualitative; no committed JSONL. Hosted Ollama Cloud tags; registry digests on 2026-12-17 in [`receipts/models/ollama-2026-12-17.json`](receipts/models/ollama-2026-12-17.json) (they pin `ollama pull` weights, not hosted inference) | **receipt pending**; re-running needs paid hosted calls |
