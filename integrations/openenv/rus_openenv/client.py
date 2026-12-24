"""Typed OpenEnv client for the rus skill-world server.

    from openenv.core.env_server.mcp_types import CallToolAction
    from rus_openenv import RusSkillsClient

    with RusSkillsClient(base_url="http://127.0.0.1:8000").sync() as env:
        env.reset(task="Blocks3", seed=0)
        print(env.call_tool("list_skills"))
        out = env.step(CallToolAction(tool_name="do_skill", arguments={"skill": "unstack(a,c)"}))
        print(out.done, out.reward)
"""

from __future__ import annotations

from typing import Any, Dict

from openenv.core.mcp_client import MCPToolClient

from rus_openenv.environment import RusSkillsState


class RusSkillsClient(MCPToolClient):
    """``MCPToolClient`` whose ``state()`` returns the full :class:`RusSkillsState`."""

    def _parse_state(self, payload: Dict[str, Any]) -> RusSkillsState:
        return RusSkillsState(**payload)
