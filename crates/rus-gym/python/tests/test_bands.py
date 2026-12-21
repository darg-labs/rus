"""The hard band and the held-out families.

The hard band (``rus_gym.HARD_ENV_IDS``) uses the ordinary seed splits. The
held-out families (``rus_gym.HELDOUT_ENV_IDS``) are a generator setting that
development, training and selection must never see:

- the native world refuses to generate them for any seed outside the sealed
  range, so dev and selection seeds cannot reach them;
- no development file (package, tests, examples) other than ``benchmark.py``
  and the package's registration names them.
"""

import ast
from pathlib import Path

import gymnasium as gym
import pytest
from gymnasium.utils.env_checker import check_env

import rus_gym
from rus_gym import seeds
from rus_gym.policies import make_policy

HERE = Path(__file__).resolve()
PKG_DIR = HERE.parents[1] / "rus_gym"
ROOT = HERE.parents[4]
# Files allowed to name a held-out family: the benchmark (the only runner),
# the package registration, and this test.
ALLOWED = {
    (HERE.parents[1] / "benchmark.py").resolve(),
    (PKG_DIR / "__init__.py").resolve(),
    HERE,
}


def test_v0_ids_unchanged_and_new_ids_registered():
    assert rus_gym.ENV_IDS == [
        "Rus/Blocks3-v0", "Rus/Blocks5-v0", "Rus/Warehouse-v0", "Rus/WarehouseSafe-v0"]
    assert rus_gym.HARD_ENV_IDS == [
        "Rus/Blocks8-v0", "Rus/WarehouseGrid-v0", "Rus/WarehouseRelay-v0"]
    assert rus_gym.HELDOUT_ENV_IDS == ["Rus/Blocks5Hold-v0"]
    all_ids = rus_gym.ENV_IDS + rus_gym.HARD_ENV_IDS + rus_gym.HELDOUT_ENV_IDS
    assert len(set(all_ids)) == len(all_ids)
    for i in all_ids:
        assert i in gym.registry


@pytest.mark.parametrize("env_id", rus_gym.HARD_ENV_IDS)
def test_hard_band_check_env(env_id):
    env = gym.make(env_id)
    check_env(env.unwrapped, skip_render_check=True)
    env.close()


@pytest.mark.parametrize("env_id", ["Rus/WarehouseGrid-v0", "Rus/WarehouseRelay-v0"])
def test_scripted_solves_hard_warehouses_on_dev_seeds(env_id):
    env = gym.make(env_id)
    base = env.unwrapped
    for seed in seeds.dev_seeds(5):
        obs, info = env.reset(seed=seed)
        pol = make_policy("scripted")
        pol.reset(base, seed)
        term = trunc = False
        while not (term or trunc):
            obs, _, term, trunc, info = env.step(pol.act(base, obs, info))
        assert info["success"] and not info["violation"], (env_id, seed)


def test_relay_rules_bar_every_robot():
    env = gym.make("Rus/WarehouseRelay-v0")
    _, _ = env.reset(seed=seeds.dev_seeds(1)[0])
    rules = env.unwrapped.world.constraints()
    robots = dict(env.unwrapped.world.objects)["robot"]
    for r in robots:
        assert any(f"robot {r} must never enter" in c for c in rules), r


@pytest.mark.parametrize("env_id", rus_gym.HELDOUT_ENV_IDS)
def test_heldout_refuses_every_unsealed_seed(env_id):
    env = gym.make(env_id)
    probe = (seeds.dev_seeds(len(seeds.DEV))[::97] + seeds.selection_seeds(len(seeds.SELECTION))[::97]
             + [seeds.DEV.start, seeds.DEV.stop - 1, seeds.SELECTION.start, seeds.SELECTION.stop - 1,
                seeds.SELECTION.stop, 2**40])
    for s in probe:
        with pytest.raises(ValueError, match="held-out"):
            env.reset(seed=s)
    with pytest.raises(ValueError, match="held-out"):
        env.reset()  # an unseeded reset draws a random seed: refused too
    world = rus_gym.SkillWorld(env_id.split("/")[1].rsplit("-", 1)[0])
    with pytest.raises(ValueError, match="held-out"):
        world.reset(seeds.selection_seeds(1)[0])


def _development_files():
    files = set(PKG_DIR.rglob("*.py")) | set(HERE.parent.rglob("*.py"))
    files |= set((ROOT / "examples").rglob("*.py"))
    # Scripts beside benchmark.py, e.g. train_ppo.py (training and selection).
    files |= set(HERE.parents[1].glob("*.py"))
    return sorted(f.resolve() for f in files if f.resolve() not in ALLOWED)


def _heldout_mentions(path):
    names = set(rus_gym.HELDOUT_TASKS) | set(rus_gym.HELDOUT_ENV_IDS)
    tree = ast.parse(path.read_text(), filename=str(path))
    hits = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            if any(n in node.value for n in names):
                hits.append((node.lineno, node.value))
        elif isinstance(node, ast.Attribute) and node.attr in {"HELDOUT_TASKS", "HELDOUT_ENV_IDS"}:
            hits.append((node.lineno, node.attr))
        elif isinstance(node, ast.Name) and node.id in {"HELDOUT_TASKS", "HELDOUT_ENV_IDS"}:
            hits.append((node.lineno, node.id))
    return hits


def test_no_development_code_touches_a_heldout_family():
    files = _development_files()
    assert files
    found = [f"{p.relative_to(ROOT)}:{line}: {val}" for p in files for line, val in _heldout_mentions(p)]
    assert not found, (
        "held-out families are for benchmark.py only (on sealed seeds); "
        "development, training and selection code must not name them:\n  " + "\n  ".join(found))


def test_the_heldout_scan_catches_a_mention(tmp_path):
    bad = tmp_path / "bad.py"
    bad.write_text(
        'import gymnasium as gym\nenv = gym.make("Rus/Blocks5Hold-v0")\n'
        "import rus_gym\nfor t in rus_gym.HELDOUT_TASKS:\n    pass\n")
    assert sorted(line for line, _ in _heldout_mentions(bad)) == [2, 4]
