# Contributing to rus

Thank you for helping. rus is an open-research project of Darg Labs, a
physical-AI lab in Scotland. It is research software: every claim it makes
has to be backed by something you can re-run. This guide says how to get set
up, how to pick up work, and what a pull request needs.

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).
Security problems go through [`SECURITY.md`](SECURITY.md), never a public
issue.

## Set up and run the tests (three commands)

You need Rust (the toolchain in `rust-toolchain.toml` installs itself through
[rustup](https://rustup.rs)) and Python 3.10–3.13. ROS 2 is not needed.

```bash
git clone https://github.com/darg-labs/rus.git && cd rus
cargo test --workspace --lib --tests
python3 -m venv .venv && . .venv/bin/activate && pip install ./crates/rus-gym pytest && pytest crates/rus-gym/python/tests
```

`rus-safety-gym` links libpython through PyO3 0.29 (CPython 3.8–3.15): the
`cargo test` step needs the shared `libpython` of the interpreter it builds
against. Point `PYO3_PYTHON` at another interpreter if your default `python3`
has none, and make its `libpython` findable, e.g. through `LD_LIBRARY_PATH`.

CI runs the same plus `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, an MSRV (1.89) build and the Clingo
conformance test ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)).
The ROS 2 code path needs ROS 2 Jazzy; see
[`docs/ros2-integration.md`](docs/ros2-integration.md).

## Where to start

- **[Good first issues](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22good+first+issue%22)**: small, with exact file pointers and a checkable "Done when".
- **By track**: every issue carries one `track:` label, so you can filter by the kind of work you like: [robotics integration](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+robotics-integration%22), [robot safety](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+robot-safety%22), [robot learning](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+robot-learning%22) and [benchmarks and data](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+benchmarks-and-data%22). The same labels are used across Darg Labs, so an [org-wide search](https://github.com/search?q=org%3Adarg-labs+is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22&type=issues) finds starting points in every project.
- **Larger work**: [help wanted](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22help+wanted%22) issues, for example the ROS 2 and Nav2 bridge, a MuJoCo backend and the runtime's failure handling, and the open questions labelled [`research`](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3Aresearch) and [`benchmark`](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3Abenchmark).

## Find and claim an issue

- The work we want help with is in [`ROADMAP.md`](ROADMAP.md) and on the
  [Darg Labs roadmap board](https://github.com/orgs/darg-labs/projects/1).
- New here? Start with
  [`good first issue`](https://github.com/darg-labs/rus/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22).
  Each issue says its size (`size: S` under two hours, `M` about a day, `L`
  several days) and its contributor track (`track: ...`).
- **To claim an issue, comment on it** ("I'd like to take this"). A
  maintainer will assign it to you. If you stop, say so on the issue so
  someone else can pick it up.
- For something that has no issue yet, open one first and describe the
  problem before writing code.

## The quality bar

These rules apply to every change, from a typo fix to a new environment.

- **Receipts.** A number in the README, `docs/` or a crate README must come
  from a committed run file (CSV, JSONL or log) with the command, the commit
  and the hardware that produced it. Put run logs in `receipts/` and
  benchmark tables in the results directories.
- **A `CLAIMS.md` row for every number.** Add or update the row in
  [`CLAIMS.md`](CLAIMS.md) in the same PR. A number you cannot back yet does
  not go in a README; say "paper result, run file not public" or leave it
  out. `crates/rus-gym/python/tests/test_claims.py` checks the benchmark
  intervals mechanically.
- **Sealed seeds are never used for selection.** Seeds 1000–1999 are
  sealed: only `crates/rus-gym/python/benchmark.py` runs them. Train and
  develop on 0–999 and select checkpoints, hyper-parameters and prompts on
  2000–2999 (`rus_gym.seeds`). Held-out families (`Rus/Blocks5Hold-v0`) are
  run only by the benchmark. `test_sealed_seeds.py` and `test_bands.py` fail
  if development code names a sealed seed or a held-out family.
- **Keep "What doesn't work yet" honest.** If your change fixes a limitation
  in the README's [What doesn't work yet](README.md#what-doesnt-work-yet)
  section, update it; if it finds a new one, add it.
- **Say exactly what was tested.** "Tested on the stub backend", "run once on
  one machine", "in toy grid worlds": not "production-ready" or "safe by
  construction".
- **Never remove a capability** to make a test pass or a claim true; fix the
  claim instead.

## Pull requests

- **Small PRs.** One issue, one concern. Large changes are easier to land as
  a series.
- **CI green.** A PR is reviewed once CI passes.
- Link the issue (`Fixes #123`), describe what you ran, and attach or commit
  the receipts for any new number.
- Expect review comments; at least one maintainer approval is needed.

## Development workflow

### Branch naming

- `feature/description` - New features
- `fix/description` - Bug fixes
- `docs/description` - Documentation only
- `refactor/description` - Code refactoring

### Commit messages

Follow conventional commits:

```
type(scope): short description

Longer description if needed.

Fixes #123
```

Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `chore`

Examples:
```
feat(skills): add timeout configuration per skill
fix(ros-bridge): handle reconnection after DDS restart
docs(api): document SkillHandle cancellation behavior
```

### Pull request checklist

- [ ] Code is formatted (`cargo fmt --all`)
- [ ] Lints pass (`cargo clippy --workspace --all-targets -- -D warnings`)
- [ ] All tests pass (`cargo test --workspace --lib --tests`, and the Python tests if you touched `crates/rus-gym`)
- [ ] New code has tests
- [ ] Every new number has a receipt and a `CLAIMS.md` row
- [ ] Documentation updated if needed

## Code style

### Rust conventions

- Follow the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- Use `rustfmt` with default settings
- Address all `clippy` warnings

### Naming

| Item | Convention | Example |
|------|------------|---------|
| Types | PascalCase | `SkillHandle` |
| Functions | snake_case | `execute_plan` |
| Constants | SCREAMING_SNAKE | `MAX_RETRIES` |
| Modules | snake_case | `skill_executor` |

### Documentation

- All public items must have doc comments
- Use `///` for item docs, `//!` for module docs
- Include examples for complex APIs:

```rust
/// Executes a skill and returns a handle for monitoring.
///
/// # Arguments
///
/// * `name` - The registered skill name
/// * `input` - JSON input matching the skill's schema
///
/// # Example
///
/// ```
/// let handle = manager.invoke("navigate_to", json!({"x": 1.0, "y": 2.0})).await?;
/// let result = handle.result().await?;
/// ```
pub async fn invoke(&self, name: &str, input: Value) -> Result<SkillHandle, SkillError>
```

### Error handling

- Use `Result<T, E>` for fallible operations
- Define specific error types per module
- Use `thiserror` for error definitions
- Avoid `.unwrap()` and `.expect()` in library code

### Testing

- Unit tests go in the same file: `#[cfg(test)] mod tests { ... }`
- Integration tests go in `tests/`
- Use descriptive test names: `test_skill_cancellation_propagates_to_component`
- Test error cases, not just happy paths

## Architecture decisions

Major changes should follow this process:

1. Open an issue describing the problem
2. Propose solutions with trade-offs
3. Get agreement from the maintainers on the issue
4. Record the decision in the PR description and, if it changes a contract, in `docs/`
5. Implement

## Documentation contributions

Documentation is as important as code. To contribute docs:

1. Follow the existing style in `docs/`
2. Use clear, concise language
3. Include code examples where helpful
4. Test any commands or code snippets

### Building docs locally

```bash
cargo doc --workspace --no-deps --open
```

The Markdown in `docs/` is read on GitHub; there is no separate site
generator.

## Review process

1. All PRs require at least one approval
2. CI must pass (tests, formatting, lints)
3. Maintainers may request changes
4. Squash merge is preferred for clean history

### Review criteria

- Correctness: Does it work as intended?
- Safety: Could it cause runtime failures?
- Performance: Are there obvious inefficiencies?
- Maintainability: Is the code clear and well-structured?
- Testing: Are edge cases covered?

## Release process

There are no releases yet. When there are, they will follow semantic
versioning; contributors don't need to update version numbers.

## Getting help

- **Questions**: open an issue
- **Bugs**: open an issue (the bug template asks for the crate, the commit and a reproduction)
- **Security issues**: report privately as described in [`SECURITY.md`](SECURITY.md) (do not open public issues)

## Licence

rus is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions. There is no
CLA and no DCO sign-off: you do not need `Signed-off-by` lines.
