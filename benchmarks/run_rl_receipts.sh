#!/usr/bin/env bash
# Re-run the rus-rl demos behind the tables in crates/rus-rl/README.md and
# write the receipts to receipts/rl/: one directory of CSVs per run, the trap
# counts, and summary.md (all runs side by side, with the range).
#
#   bash benchmarks/run_rl_receipts.sh [N_RUNS]   # default 5; ~1 min per run on a laptop CPU
#
# The DQN demo runs 200 episodes per seed (RUS_RL_EPISODES=200); the others
# use their defaults (3 seeds each). The demos are bit-reproducible for a
# fixed seed (crates/rus-rl/tests/determinism.rs); the runs are repeated to
# show it, and the summary records whether every run's CSVs are identical.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
runs=${1:-5}
out=receipts/rl
cargo build --release -q -p rus-rl --examples
bin=${CARGO_TARGET_DIR:-$root/target}/release/examples
mkdir -p "$out"
{
  echo "# rus-rl receipts"
  echo
  echo "- code: \`$(git rev-parse --short HEAD)$(git diff --quiet HEAD -- crates || echo +dirty)\`"
  echo "- date: $(date -u +%Y-%m-%d)"
  echo "- rustc: $(rustc --version)"
  echo "- CPU: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //'), $(nproc --all) logical CPUs, $(uname -s) $(uname -m)"
  echo "- candle-core: $(grep -A1 '^name = "candle-core"' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')"
  echo "- RAYON_NUM_THREADS: ${RAYON_NUM_THREADS:-unset}"
  echo
  echo "## k-step shield on WarehouseConfig::trap_demo()"
  echo
  echo '```'
  "$bin/shield_trap_counts"
  echo '```'
  echo
} > "$out/header.tmp"
for i in $(seq 1 "$runs"); do
  d="$out/run$i"
  rm -rf "$d" && mkdir -p "$d"
  ( cd "$d"
    RUS_RL_EPISODES=200 "$bin/warehouse_dqn_demo" 2> dqn.log
    "$bin/warehouse_ppo_demo" 2> ppo.log
    "$bin/point_circle_demo" 2> point_circle.log
    "$bin/multi_warehouse_demo" 2> multi_warehouse.log
    mv benchmarks/results/*.csv . && rm -r benchmarks )
  echo "run $i done" >&2
done
{
  cat "$out/header.tmp"
  echo "## Demo runs ($runs independent runs)"
  echo
  echo "Warehouse tables: total violations over 3 seeds × all training episodes."
  echo "PointCircle: mean over the last 10 episodes of each of 3 seeds."
  echo "Multi-warehouse: totals over 3 seeds × 80 episodes."
  echo
  python3 benchmarks/analysis/rl_receipts.py $(for i in $(seq 1 "$runs"); do echo "$out/run$i"; done)
  echo
  echo "## Byte-for-byte check across runs"
  echo
  echo '```'
  for f in warehouse_rl warehouse_ppo point_circle multi_warehouse; do
    n=$(for i in $(seq 1 "$runs"); do sha256sum < "$out/run$i/$f.csv"; done | sort -u | wc -l)
    if [ "$n" = 1 ]; then echo "$f.csv: identical in all $runs runs ($(sha256sum < "$out/run1/$f.csv" | cut -c1-16))"
    else echo "$f.csv: $n different versions across $runs runs"; fi
  done
  echo '```'
} > "$out/summary.md"
rm "$out/header.tmp"
cat "$out/summary.md"
