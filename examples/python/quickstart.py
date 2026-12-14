import gymnasium as gym
import numpy as np

import rus_gym  # registers the Rus/* environment IDs

env = gym.make("Rus/Blocks5-v0")
obs, info = env.reset(seed=1000)
print(env.unwrapped.describe())

# A masked-random policy: only skills whose preconditions hold.
rng = np.random.default_rng(0)
episode_return, terminated, truncated = 0.0, False, False
while not (terminated or truncated):
    action = int(rng.choice(np.flatnonzero(info["action_mask"])))
    obs, reward, terminated, truncated, info = env.step(action)
    episode_return += reward
print(f"random:  success={info['success']} after {info['steps']} skills, "
      f"{info['goals_satisfied']}/{info['goals_total']} subgoals, return {episode_return:.2f}")

# The same task, solved by breadth-first search over the exact world model.
obs, info = env.reset(seed=1000)
plan = env.unwrapped.world.shortest_plan()
episode_return = 0.0
for action in plan:
    obs, reward, terminated, truncated, info = env.step(action)
    episode_return += reward
print(f"planner: success={info['success']} after {info['steps']} skills, "
      f"return {episode_return:.2f}")
print("plan:", ", ".join(env.unwrapped.action_names[a] for a in plan))
