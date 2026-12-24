# rus roadmap

What we are working on, in three horizons. Every line is an open issue; pick
one up by commenting on it (see [`CONTRIBUTING.md`](CONTRIBUTING.md)). The
same issues, with their area, size and priority, are on the
[Darg Labs roadmap board](https://github.com/orgs/darg-labs/projects/1).
Nothing goes on this page without an issue.

The phase-by-phase architecture plan for the runtime (core infrastructure,
ROS 2 compatibility, skills, reasoning, security, learning, and the research
program behind the two papers) is in [`docs/ROADMAP.md`](docs/ROADMAP.md).
This page is the list of open work; that page is the design history and the
long-term plan.

## Now

- Run the GROUND baseline matrix on pinned local models and commit the JSONL. ([#29](https://github.com/darg-labs/rus/issues/29))
- Run the ROS 2 compatibility tests and the Nav2 demo on a real ROS 2 Jazzy install. ([#30](https://github.com/darg-labs/rus/issues/30))
- Make the testing guide describe the ROS 2 tests that actually exist. ([#33](https://github.com/darg-labs/rus/issues/33))
- Check the hard-band and held-out baseline files byte for byte in CI. ([#34](https://github.com/darg-labs/rus/issues/34))
- Name the constraint-aware policy as best when baselines tie. ([#35](https://github.com/darg-labs/rus/issues/35))
- Implement the `restart` and `safe_state` failure actions the health-monitor docs describe. ([#62](https://github.com/darg-labs/rus/issues/62))
- Make `rus-runtime --config` fail on a missing file instead of validating the defaults. ([#49](https://github.com/darg-labs/rus/issues/49))
- Harden the Nav2 bridge: load locations from a file and refuse plans that failed validation. ([#50](https://github.com/darg-labs/rus/issues/50), [#51](https://github.com/darg-labs/rus/issues/51))
- Keep action results and abort reasons in rus-ros2, and test `#[derive(Message)]`. ([#56](https://github.com/darg-labs/rus/issues/56), [#53](https://github.com/darg-labs/rus/issues/53))
- Report which hard rule ended an episode, and stop rus-bench counting model failures as infrastructure. ([#55](https://github.com/darg-labs/rus/issues/55), [#52](https://github.com/darg-labs/rus/issues/52))
- Re-run the rus-rl receipts on another CPU to test bit-equality across machines. ([#57](https://github.com/darg-labs/rus/issues/57))
- Clear the RustSec advisories in the workspace and Nav2-bridge lock files, and check advisories in CI. ([#68](https://github.com/darg-labs/rus/issues/68))

## Next

- Verify the local Ollama path for the LLM demos and commit a receipt. ([#36](https://github.com/darg-labs/rus/issues/36))
- Pin and smoke-test the Python dependencies of the figure scripts. ([#37](https://github.com/darg-labs/rus/issues/37))
- Evaluate an LLM skill-planning agent on the skill-world environments. ([#38](https://github.com/darg-labs/rus/issues/38))
- Add a held-out warehouse generator setting that only the benchmark runs. ([#39](https://github.com/darg-labs/rus/issues/39))
- Add a partial-goal blocks family where the scripted procedure is not optimal. ([#40](https://github.com/darg-labs/rus/issues/40))
- Find out why a small local model writes contradictory GROUND goals, and whether repair can fix it. ([#41](https://github.com/darg-labs/rus/issues/41))
- Build the ROS 2 code path against ROS 2 Jazzy in CI. ([#42](https://github.com/darg-labs/rus/issues/42))
- Close the loop with Nav2: send goals through NavigateToPose and wait for each result. ([#59](https://github.com/darg-labs/rus/issues/59))
- Add a behaviour-cloning baseline from planner demonstrations, and PPO under the shield mask on WarehouseSafe. ([#63](https://github.com/darg-labs/rus/issues/63), [#64](https://github.com/darg-labs/rus/issues/64))
- Add two more training seeds to the MaskablePPO baseline. ([#65](https://github.com/darg-labs/rus/issues/65))
- Write a first-shielded-episode tutorial, and ship type stubs for the Gymnasium package. ([#58](https://github.com/darg-labs/rus/issues/58), [#54](https://github.com/darg-labs/rus/issues/54))
- Test the GROUND harness in CI with a mock provider. ([#67](https://github.com/darg-labs/rus/issues/67))
- Serve the `Rus/*-v0` tasks over OpenEnv, following WareMax's server ([#69](https://github.com/darg-labs/rus/issues/69)).

## Later

- Add a partially observed warehouse environment. ([#43](https://github.com/darg-labs/rus/issues/43))
- Find out why faithful CPO does not learn on PointCircle within the demo budget. ([#44](https://github.com/darg-labs/rus/issues/44))
- Add a per-robot multi-agent warehouse with concurrent steps. ([#45](https://github.com/darg-labs/rus/issues/45))
- Test the Gymnasium package on macOS and Linux arm64 in CI. ([#46](https://github.com/darg-labs/rus/issues/46))
- Run multi-robot plans on namespaced Nav2 stacks, one per robot. ([#60](https://github.com/darg-labs/rus/issues/60))
- Add a MuJoCo blocks environment grounded in poses and contacts. ([#61](https://github.com/darg-labs/rus/issues/61))
- Report the shielded-RL demo tables over 10 training seeds with intervals. ([#66](https://github.com/darg-labs/rus/issues/66))
