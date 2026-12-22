"""Every interval quoted in the README and docs comes from the committed results.

CLAIMS.md maps each number in the README and docs to its evidence. For the
baseline results this test makes the mapping mechanical: every "mean ± CI"
string in the files below must appear verbatim in the generated results file.
"""

import re
from pathlib import Path

HERE = Path(__file__).resolve()
ROOT = HERE.parents[4]
RESULTS_DIR = HERE.parents[1] / "results"
RESULTS = RESULTS_DIR / "baselines_v0.md"
# The hard-band, held-out and learned (PPO) suites (benchmark.py --suite hard / heldout / ppo).
ALL_RESULTS = [RESULTS, RESULTS_DIR / "baselines_hard_v0.md", RESULTS_DIR / "baselines_heldout_v0.md",
               RESULTS_DIR / "ppo_v0.md"]  # benchmark.py --suite ppo
DOCS = [ROOT / "README.md", ROOT / "docs" / "baselines.md", ROOT / "docs" / "environment.md"]
INTERVAL = re.compile(r"[+-]?\d+(?:\.\d+)? ± \d+(?:\.\d+)?")


def test_every_interval_in_the_docs_is_in_the_results():
    results = "\n".join(p.read_text() for p in ALL_RESULTS)
    missing = []
    for doc in DOCS:
        for value in sorted(set(INTERVAL.findall(doc.read_text()))):
            if value not in results and value.lstrip("+") not in results:
                missing.append(f"{doc.relative_to(ROOT)}: {value}")
    assert not missing, "intervals with no source in the results files:\n  " + "\n  ".join(missing)


def test_claims_ledger_exists_and_cites_the_results():
    claims = (ROOT / "CLAIMS.md").read_text()
    for p in ALL_RESULTS:
        assert str(p.relative_to(ROOT)) in claims, p.name
