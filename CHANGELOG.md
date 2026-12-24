# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Every number below has a row in [`CLAIMS.md`](CLAIMS.md).

## [Unreleased]

## [0.3.0] - 2026-12-24

### Added

- OpenEnv server for the `Rus/*-v0` tasks (MCP tools `get_state`, `list_skills`, `do_skill`), in `integrations/openenv` with an `openenv.yaml` manifest and a Dockerfile (#69).
- README: a "More from Darg Labs" section linking related projects, their docs and the org discussions, and links to the integrations and the contributor track near the top.
- A Colab quickstart notebook (`examples/notebooks/quickstart.ipynb`): seeded `Rus/WarehouseSafe-v0` episodes with the random, shielded-random and scripted baselines, printing returns and shield blocks, with a Colab badge in the README and a `notebook` CI workflow that executes it (on changes, weekly and on demand).
- RLlib and CleanRL-style PPO examples (`examples/python/rllib_ppo.py`, `examples/python/cleanrl_ppo.py`, `docs/rl-libraries.md`): `ray.tune.register_env` with RLlib's action-masking module, and a single-file masked PPO, both on development seeds only; pinned CPU lock `examples/python/requirements-rl.txt`; a CI job runs both for a few updates (plumbing only, no measured result).

### Changed

- `CITATION.cff` now carries the release version, its release date and the documentation site URL.

## [0.2.0] - 2026-12-24

### Added

- `rus_gym.trl`: the `Rus/*-v0` tasks as a TRL `environment_factory`
  environment for language-model planners (tools `get_state`, `list_skills`,
  `do_skill`; reward = the environment's own episode return), with
  development-seed training rows and a contract test that scripted rollouts
  through the tools match the Gymnasium returns (experimental).

### Changed

- Every crate, the Nav2 bridge and the rus-gym sdist and wheel now carry both
  licence texts (`LICENSE-MIT`, `LICENSE-APACHE`); they carried neither. The
  README and CONTRIBUTING use the standard dual-licence wording (receipts,
  results and the PPO policies follow the code licence), and CI checks
  dependency licences with `cargo deny`.
- CI and the docs site use newer `actions/checkout` and `actions/deploy-pages`
  (#47, #48).

## [0.1.0] - 2026-12-22

The initial public release. rus was developed in a private repository whose
history was squashed into this repository's first public commit, so this
entry summarises what the release can do rather than listing that history.
Nothing is published to crates.io or PyPI; build from source.

### Added

- **One answer-set world model, three jobs.** Domains written in Answer Set
  Programming and solved with Clingo (5.8.3 pinned in CI) check plans, shield
  learners and score environments:
  - `rus-neuroplan` (GROUND): a language model writes the task as ASP, it is
    checked against the domain and repaired from the solver's unsatisfiable
    cores (the minimal-core repair method of
    [arXiv:2608.14771](https://arxiv.org/abs/2608.14771)). `rus-asp` is the
    Clingo bridge; `rus-reasoning` provides the `LlmProvider` trait, an
    Ollama provider, a mock provider and record/replay caching.
  - `rus-rl`: a k-step shield synthesised from the same rules, which removes
    unsafe actions before the policy picks one. DQN, PPO, PPO-Lagrangian and
    CPO, each with and without the shield; IPPO, parameter-sharing MAPPO and
    CTDE MAPPO with a joint shield; a PointCircle CMDP; and a natural-language
    to shield demo (`nl_to_shield_demo`). Shield lookup measured at 27–43 ns
    median and synthesis at 68.5–71.9 ms for `n=12, k=7`, on a shared, loaded
    machine ([`receipts/shield/`](receipts/shield)).
  - `rus-skillworld`: the GROUND domains compiled to an exact step function,
    with task generators and a breadth-first optimal planner; a CI test checks
    it against Clingo.
- **Gymnasium environments** `Rus/*-v0` (`crates/rus-gym`, a PyO3 package,
  `pip install ./crates/rus-gym`): `Blocks3`, `Blocks5`, `Warehouse` and
  `WarehouseSafe`; a hard band (`Blocks8`, `WarehouseGrid`, `WarehouseRelay`);
  and a held-out family (`Blocks5Hold`, sealed seeds only). Rewards come only
  from the world's exact checks. Seed splits (0–999 development, 1000–1029
  sealed benchmark, 1030–1999 sealed reserve, 2000–2999 selection) are
  enforced by `test_sealed_seeds.py`. Contract in
  [`docs/environment.md`](docs/environment.md).
- **Baselines** over the 30 sealed seeds, mean ± 95% CI: masked random,
  greedy, a constraint-blind scripted policy, the scripted domain procedure
  and the optimal planner, with `benchmark.py --check-committed` to re-run and
  compare byte for byte
  ([`baselines_v0.md`](crates/rus-gym/python/results/baselines_v0.md),
  [`docs/baselines.md`](docs/baselines.md)). On `Rus/WarehouseSafe-v0` masked
  random breaks a hard rule in 100% of episodes and the constraint-blind
  policy succeeds in 36.7 ± 18.3%; the domain procedure and the planner
  succeed in 100%.
- **A learned baseline** ([#28](https://github.com/darg-labs/rus/issues/28)):
  MaskablePPO (`train_ppo.py`, `benchmark.py --suite ppo`), trained on
  development seeds and selected on 2000–2999. It matches the scripted
  procedure on Blocks3, trails it on Blocks5 and Warehouse, and never succeeds
  on WarehouseSafe (violations in 43.3% of episodes)
  ([`ppo_v0.md`](crates/rus-gym/python/results/ppo_v0.md)).
- **Shielded-RL receipts** ([`receipts/rl/`](receipts/rl/summary.md)): in a
  6×6 grid warehouse, DQN without a shield broke a hard rule 432 times in 200
  training episodes on each of 3 seeds, and none with the 1-step or k-step
  shield; re-run with `benchmarks/run_rl_receipts.sh`.
- **An experimental robot runtime**: an internal message bus (`rus-bus`),
  priority executors with deadline tracking (`rus-executor`), `robot.toml`
  configuration (`rus-config`), health monitoring and watchdog
  (`rus-health`), structured logging with secret redaction (`rus-logging`),
  a skill system and plan executor (`rus-skills`), security hooks
  (`rus-security`: SROS2 identities, secret vault, dual authorisation, signed
  audit logs), experience capture and a model registry (`rus-learning`), and
  a ROS 2 compatibility layer (`rus-ros2`, via `rclrs`) tested against a stub
  backend, with a `rus_nav2_bridge` colcon package.
- A local, pinned-model path for the LLM demos (llama.cpp or Ollama with a
  pinned Qwen2.5-3B-Instruct GGUF; [`docs/local-llm.md`](docs/local-llm.md)).
- [`CLAIMS.md`](CLAIMS.md), a ledger of every number in the README and docs
  with its evidence, command, commit and hardware; `test_claims.py` fails if a
  quoted interval is missing from the committed results.
- GitHub Actions CI (fmt, clippy, tests, MSRV 1.89 with `rus-rl` at 1.94, the
  Gymnasium package on Python 3.10 and 3.13, ASP conformance against Clingo)
  and a rustdoc site at <https://darg-labs.github.io/rus/>.
- `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `CITATION.cff`, issue and PR
  templates, and a [`ROADMAP.md`](ROADMAP.md) in which every line is an issue.
- `KShield::covers`, `KShield::synthesize_from_roots`,
  `WarehouseRL::reachable_envs_from`, `MultiShield::covers` and
  `train_multi_audited`, plus the `multi_shield_audit` example, which logs
  every per-robot violation of the shielded two-robot runs with what the
  shield said.

### Fixed

- The two-robot joint shield no longer allows per-robot hazard and battery
  violations ([#32](https://github.com/darg-labs/rus/issues/32)). Its
  per-robot shield was synthesised only on states one robot reaches alone,
  and allowed every action in states that only two robots produce (a package
  carried by the other robot; robot 1's extra charge). It is now synthesised
  over every per-robot state and fails closed outside its domain. Seeded
  demo: 33 per-robot violations, now 0, with 0 collisions; the per-robot
  shield alone goes from 16 to 0. Write-up in
  [`docs/research/joint-shield-violations.md`](docs/research/joint-shield-violations.md).
- The `rus-rl` neural demos are bit-reproducible for a fixed seed: network
  initialisation is now seeded, and `crates/rus-rl/tests/determinism.rs`
  checks every demo run twice
  ([#31](https://github.com/darg-labs/rus/issues/31)). The receipts in
  `receipts/rl/` were regenerated; five reruns gave byte-identical CSVs.

### Security

- Private vulnerability reporting through GitHub Security Advisories; see
  [`SECURITY.md`](SECURITY.md).
- `rus-rl` uses candle 0.11, the first release with a patched `zip`.
- Every GitHub Action is pinned to a full commit SHA, workflows default to
  read-only tokens, and Dependabot watches Cargo, the `rus-gym` uv lock and
  the Actions.
- OpenSSF Scorecard ([`scorecard.yml`](.github/workflows/scorecard.yml)) and
  CodeQL ([`codeql.yml`](.github/workflows/codeql.yml)) run on every push to
  `main` and weekly.

[Unreleased]: https://github.com/darg-labs/rus/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/darg-labs/rus/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/darg-labs/rus/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/darg-labs/rus/releases/tag/v0.1.0
