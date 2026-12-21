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

- Train a masked PPO agent on the development seeds and report it on the sealed benchmark. ([#28](https://github.com/darg-labs/rus/issues/28))
- Run the GROUND baseline matrix on pinned local models and commit the JSONL. ([#29](https://github.com/darg-labs/rus/issues/29))
- Run the ROS 2 compatibility tests and the Nav2 demo on a real ROS 2 Jazzy install. ([#30](https://github.com/darg-labs/rus/issues/30))
- Make the neural shielded-RL demos bit-reproducible for a fixed seed. ([#31](https://github.com/darg-labs/rus/issues/31))
- Explain, and fix or document, the per-robot violations under the joint shield. ([#32](https://github.com/darg-labs/rus/issues/32))
- Make the testing guide describe the ROS 2 tests that actually exist. ([#33](https://github.com/darg-labs/rus/issues/33))
- Check the hard-band and held-out baseline files byte for byte in CI. ([#34](https://github.com/darg-labs/rus/issues/34))
- Name the constraint-aware policy as best when baselines tie. ([#35](https://github.com/darg-labs/rus/issues/35))

## Next

- Verify the local Ollama path for the LLM demos and commit a receipt. ([#36](https://github.com/darg-labs/rus/issues/36))
- Pin and smoke-test the Python dependencies of the figure scripts. ([#37](https://github.com/darg-labs/rus/issues/37))
- Evaluate an LLM skill-planning agent on the skill-world environments. ([#38](https://github.com/darg-labs/rus/issues/38))
- Add a held-out warehouse generator setting that only the benchmark runs. ([#39](https://github.com/darg-labs/rus/issues/39))
- Add a partial-goal blocks family where the scripted procedure is not optimal. ([#40](https://github.com/darg-labs/rus/issues/40))
- Find out why a small local model writes contradictory GROUND goals, and whether repair can fix it. ([#41](https://github.com/darg-labs/rus/issues/41))
- Build the ROS 2 code path against ROS 2 Jazzy in CI. ([#42](https://github.com/darg-labs/rus/issues/42))

## Later

- Add a partially observed warehouse environment. ([#43](https://github.com/darg-labs/rus/issues/43))
- Find out why faithful CPO does not learn on PointCircle within the demo budget. ([#44](https://github.com/darg-labs/rus/issues/44))
- Add a per-robot multi-agent warehouse with concurrent steps. ([#45](https://github.com/darg-labs/rus/issues/45))
- Test the Gymnasium package on macOS and Linux arm64 in CI. ([#46](https://github.com/darg-labs/rus/issues/46))
