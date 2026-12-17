"""Every interval quoted in the README and docs comes from the committed results.

CLAIMS.md maps each number in the README and docs to its evidence. For the
baseline results this test makes the mapping mechanical: every "mean ± CI"
string in the files below must appear verbatim in the generated results file.
"""

import re
from pathlib import Path

HERE = Path(__file__).resolve()
ROOT = HERE.parents[4]
RESULTS = HERE.parents[1] / "results" / "baselines_v0.md"
DOCS = [ROOT / "README.md", ROOT / "docs" / "baselines.md", ROOT / "docs" / "environment.md"]
INTERVAL = re.compile(r"[+-]?\d+(?:\.\d+)? ± \d+(?:\.\d+)?")


def test_every_interval_in_the_docs_is_in_the_results():
    results = RESULTS.read_text()
    missing = []
    for doc in DOCS:
        for value in sorted(set(INTERVAL.findall(doc.read_text()))):
            if value not in results and value.lstrip("+") not in results:
                missing.append(f"{doc.relative_to(ROOT)}: {value}")
    assert not missing, "intervals with no source in " + str(RESULTS.relative_to(ROOT)) + ":\n  " + "\n  ".join(missing)


def test_claims_ledger_exists_and_cites_the_results():
    claims = (ROOT / "CLAIMS.md").read_text()
    assert str(RESULTS.relative_to(ROOT)) in claims
