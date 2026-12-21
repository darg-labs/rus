# rus-skillworld

A deterministic symbolic skill world over the GROUND domains (blocks world and
the multi-robot warehouse). A policy executes one ground skill per step, and
the world checks preconditions, goal fluents and hard constraints exactly. The
reward is computed from those checks:

```
r = ΔΦ/|G| − 0.01 + 1·success − 1·violation
```

- `Universe`: ground fluents and skills, with every ASP action rule of
  `rus-bench` compiled to pre/add/delete bit masks.
- `TaskSpec` / `registered_specs()`: seeded task generators behind the
  `Rus/*-v0` Gymnasium IDs.
- `World`: an episode (`step`, `action_mask`, `shield_mask`, `shortest_plan`).
- `shortest_plan`: breadth-first optimal planner, which gives an exact upper
  bound on return.

`tests/asp_conformance.rs` checks the step function against Clingo
(`rus_asp::AspSolver::validate_plan`) on the GROUND gold tasks and on generated
plans:

```bash
pip install clingo
RUS_REQUIRE_CLINGO=1 CLINGO_PATH="$PWD/tools/clingo" \
  cargo test -p rus-skillworld --test asp_conformance -- --nocapture
```

The Gymnasium package is [`rus-gym`](../rus-gym). The contract is in
[`docs/environment.md`](../../docs/environment.md).
