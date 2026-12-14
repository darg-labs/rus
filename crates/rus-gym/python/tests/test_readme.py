"""The README quickstart must be the exact code CI runs (examples/python/quickstart.py)."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]


def test_readme_quickstart_is_the_tested_example():
    example = (ROOT / "examples" / "python" / "quickstart.py").read_text().strip()
    readme = (ROOT / "README.md").read_text()
    assert f"```python\n{example}\n```" in readme
