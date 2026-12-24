"""FastAPI app serving :class:`RusSkillsEnvironment` over HTTP/WebSocket and MCP.

    uvicorn rus_openenv.app:app --host 127.0.0.1 --port 8000
    # or: rus-openenv-server  /  python -m rus_openenv.app

Environment variables: ``RUS_TASK`` (default ``WarehouseSafe``),
``RUS_MAX_TOOL_CALLS`` (default 200), ``MAX_CONCURRENT_ENVS`` (default 8),
``HOST`` and ``PORT``. ``reset`` can choose the task and seed per episode.
The server has no authentication; bind it to localhost or a private network.
"""

from __future__ import annotations

import os
from functools import partial
from typing import Optional

from openenv.core.env_server.http_server import create_app
from openenv.core.env_server.mcp_types import CallToolAction, CallToolObservation
from openenv.core.env_server.types import Observation

from rus_openenv.environment import RusSkillsEnvironment, RusSkillsState


def build_app(task: Optional[str] = None, max_tool_calls: Optional[int] = None,
              max_concurrent_envs: Optional[int] = None):
    factory = partial(
        RusSkillsEnvironment,
        task=task or os.getenv("RUS_TASK", "WarehouseSafe"),
        max_tool_calls=max_tool_calls or int(os.getenv("RUS_MAX_TOOL_CALLS", "200")),
    )
    factory()  # fail at start-up, not on the first reset, if the defaults are invalid
    return create_app(
        factory,
        CallToolAction,
        CallToolObservation,
        env_name="rus_skills",
        max_concurrent_envs=max_concurrent_envs or int(os.getenv("MAX_CONCURRENT_ENVS", "8")),
        state_cls=RusSkillsState,
        reset_observation_cls=Observation,
    )


app = build_app()


def main() -> None:
    import uvicorn

    uvicorn.run(app, host=os.getenv("HOST", "127.0.0.1"), port=int(os.getenv("PORT", "8000")))


if __name__ == "__main__":
    main()
