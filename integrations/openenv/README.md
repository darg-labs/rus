# rus OpenEnv server (experimental)

An [OpenEnv](https://github.com/meta-pytorch/OpenEnv) server for the `Rus/*-v0`
skill-world tasks, so trainers and tools that load OpenEnv environments (MCP
tools over HTTP and WebSocket, one container per environment) can use them. It
follows WareMax's server (`integrations/openenv` in darg-labs/waremax) and wraps
the same episode logic as the TRL adapter (`rus_gym.trl.SkillWorldToolEnv`), so
the three interfaces give the same rewards.

## Install and run

```bash
pip install ./crates/rus-gym            # the environments (Rust extension, built by maturin)
pip install ./integrations/openenv      # this server: openenv, uvicorn
rus-openenv-server                      # serves on 127.0.0.1:8000 (HOST, PORT)
```

Or in a container, from the repository root:

```bash
docker build -f integrations/openenv/Dockerfile -t rus-openenv .
docker run --rm -p 8000:8000 rus-openenv
```

The server has no authentication; bind it to localhost or a private network.

## Episodes

- `reset(task=..., seed=...)`: `task` is one of `Blocks3`, `Blocks5`, `Warehouse`,
  `WarehouseSafe` (default) or the hard band (`Blocks8`, `WarehouseGrid`,
  `WarehouseRelay`). Without a seed, development seeds 0, 1, 2, ... are used in
  turn. Sealed seeds (the benchmark, 1000–1999) are refused; the held-out family
  (`Blocks5Hold`) exists only for sealed seeds, so it is not served.
- MCP tools: `get_state` (facts, goals, hard rules, steps left), `list_skills`
  (skills whose preconditions hold now) and `do_skill` (run one skill, for example
  `move(r1,a,b)`).
- The episode ends when every goal holds, a hard rule is broken, the task's step
  budget is used up, or `RUS_MAX_TOOL_CALLS` (default 200) tool calls have been
  made. The terminal observation has `done=True` and `reward` = the episode's
  return under the environment's own reward
  ([`docs/environment.md#reward`](../../docs/environment.md#reward)); `state()` has
  the return, `success` and `violation`.
- Tool calls count toward the episode, and return `done` and `reward`, when sent as
  `step(CallToolAction(...))`. OpenEnv's `call_tool` is the plain MCP path: it runs a
  tool but does not advance the episode's bookkeeping or return a reward.

```python
from openenv.core.env_server.mcp_types import CallToolAction
from rus_openenv import RusSkillsClient

with RusSkillsClient(base_url="http://127.0.0.1:8000").sync() as env:
    env.reset(task="Blocks3", seed=0)
    print(env.call_tool("get_state"))
    out = env.step(CallToolAction(tool_name="do_skill", arguments={"skill": "unstack(a,c)"}))
    print(out.done, out.reward)
```

## Tests

`tests/test_openenv_server.py` starts the server in-process and drives the scripted
procedure through it over WebSocket on Blocks3 and WarehouseSafe development seeds;
the reward must equal the Gymnasium return for the same actions. It also checks the
rule-break penalty, the tool-call budget and that a sealed seed is refused. CI runs
these tests and `openenv validate` against the running server (openenv 1.2.0). No
model has been run through this server yet.
