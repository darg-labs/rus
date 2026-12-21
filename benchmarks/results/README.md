# Benchmark results

| File | Produced by | Run |
|---|---|---|
| `shield_latency_synthesis.csv` | `cargo run --release -p rus-rl --example shield_latency_bench` | 2026-12-17, code at `9f3baa9`, Rust 1.100.1, 12th Gen Intel(R) Core(TM) i9-12950HX (24 logical CPUs), Linux x86-64, shared machine under load |
| `shield_latency_lookup.csv` | same run | same |
| `rl_shield_demo.csv` | `CLINGO_PATH=$PWD/tools/clingo cargo run --release -p rus-rl --example shield_demo` | 2026-12-17, same code and machine, Clingo 5.8.3 |

Two further latency runs and the full console output are in
[`receipts/shield/`](../../receipts/shield). Across the three runs, synthesis at
`n=12, k=7` took 68.5–71.9 ms and the median lookup was 27–43 ns depending on
`k`. The machine was shared and loaded, so treat the timings as indicative.
