"""Seed splits for the ``Rus/*-v0`` environments.

The splits are disjoint, and every seed has exactly one use:

========== ============ =====================================================
split      seeds        use
========== ============ =====================================================
DEV        0-999        development: tests, examples, heuristic design,
                        debugging and training
BENCHMARK  1000-1029    sealed: only ``benchmark.py`` runs these, to produce
                        the committed results
RESERVED   1030-1999    sealed and never run: held back for a future
                        benchmark version
SELECTION  2000-2999    validation for learners: checkpoint, hyper-parameter
                        and prompt selection
========== ============ =====================================================

Training and selection code should draw seeds through :func:`dev_seeds` and
:func:`selection_seeds`, or pass them through :func:`check_not_sealed`; all
three raise :class:`SealedSeedError` on a sealed seed.
``tests/test_sealed_seeds.py`` fails if any module, example or test other than
``benchmark.py`` names a sealed seed. See ``docs/environment.md``.
"""

from __future__ import annotations

from collections.abc import Iterable

DEV = range(0, 1000)
BENCHMARK = range(1000, 1030)
RESERVED = range(1030, 2000)
SELECTION = range(2000, 3000)
SEALED = range(1000, 2000)  # BENCHMARK and RESERVED

__all__ = [
    "DEV", "BENCHMARK", "RESERVED", "SELECTION", "SEALED",
    "SealedSeedError", "is_sealed", "check_not_sealed", "dev_seeds", "selection_seeds",
]


class SealedSeedError(ValueError):
    """A sealed (benchmark or reserved) seed reached development or selection code."""


def is_sealed(seed: int) -> bool:
    return int(seed) in SEALED


def check_not_sealed(seeds: int | Iterable[int], purpose: str = "training") -> list[int]:
    """Return ``seeds`` as a list, or raise if any of them is sealed."""
    seeds = [int(seeds)] if isinstance(seeds, int) else [int(s) for s in seeds]
    bad = [s for s in seeds if is_sealed(s)]
    if bad:
        raise SealedSeedError(
            f"seeds {bad[:5]}{'...' if len(bad) > 5 else ''} are sealed "
            f"({SEALED.start}-{SEALED.stop - 1}) and must not be used for {purpose}"
        )
    return seeds


def _take(split: range, n: int, start: int, name: str) -> list[int]:
    first = split.start + start
    if n < 0 or start < 0 or first + n > split.stop:
        raise ValueError(f"{name} has {len(split)} seeds ({split.start}-{split.stop - 1}); "
                         f"asked for {n} from offset {start}")
    return list(range(first, first + n))


def dev_seeds(n: int, start: int = 0) -> list[int]:
    """``n`` development / training seeds, from offset ``start`` within DEV."""
    return _take(DEV, n, start, "DEV")


def selection_seeds(n: int, start: int = 0) -> list[int]:
    """``n`` selection (validation) seeds, from offset ``start`` within SELECTION."""
    return _take(SELECTION, n, start, "SELECTION")
