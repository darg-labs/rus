"""Where the analysis scripts write their figures and tables.

Default: ``figures/`` at the repository root. Override with the
``--out-dir DIR`` flag (accepted by every script in this directory) or the
``RUS_FIGURES_DIR`` environment variable; the flag wins. The flag is removed
from ``sys.argv`` so each script's own argument handling never sees it.
"""

from __future__ import annotations

import os
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT = REPO_ROOT / "figures"
ENV_VAR = "RUS_FIGURES_DIR"


def out_dir(argv: list[str] | None = None) -> Path:
    """Resolve the output directory, consuming ``--out-dir`` from ``argv``."""
    argv = sys.argv if argv is None else argv
    chosen = None
    i = 1
    while i < len(argv):
        a = argv[i]
        if a == "--out-dir":
            if i + 1 >= len(argv):
                raise SystemExit("--out-dir needs a directory")
            chosen = argv[i + 1]
            del argv[i : i + 2]
            continue
        if a.startswith("--out-dir="):
            chosen = a.split("=", 1)[1]
            del argv[i]
            continue
        i += 1
    if chosen is None:
        chosen = os.environ.get(ENV_VAR)
    return Path(chosen).expanduser().resolve() if chosen else DEFAULT
