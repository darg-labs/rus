//! Paper 2 latency benchmark — defends the "real-time, O(1) lookup" claim with
//! measured numbers.
//!
//! Two suites:
//!   1. **Synthesis** — `KShield::synthesize` wall-clock as the env grid grows
//!      and `k` deepens. Sweeps `n ∈ {4, 6, 8, 10, 12}` × `k ∈ {1, 3, 5, 7}`.
//!      We rebuild a synthetic warehouse config at each `n` (small, centred
//!      hazard cluster + one package) so the family scales smoothly.
//!   2. **Runtime lookup** — 10⁶ random `is_safe(state_key, action_idx)`
//!      calls on a fixed shield; reports per-call median + p99.
//!
//! ```bash
//! cargo run --release -p rus-rl --example shield_latency_bench
//! ```
//!
//! Writes `benchmarks/results/shield_latency_synthesis.csv` (n, k, reachable,
//! unsafe_pairs, synth_ms) and `benchmarks/results/shield_latency_lookup.csv`
//! (k, mean_ns, median_ns, p99_ns). Both feed
//! `benchmarks/analysis/shield_latency.py`.

use rus_rl::{KShield, Package, WAction, WStateKey, WarehouseConfig, WarehouseRL};
use std::collections::HashSet;
use std::io::Write;
use std::time::Instant;

/// A synthetic warehouse config of grid size `n × n` with a centred hazard
/// pair, a single package, and a battery just generous enough for the optimal
/// plan to be feasible while leaving the k-step shield room to find traps.
fn synthetic_cfg(n: u32) -> WarehouseConfig {
    let mid = n / 2;
    let h1 = ((mid).min(n - 1), (mid).min(n - 1));
    let h2 = ((mid + 1).min(n - 1), (mid).min(n - 1));
    let package = Package {
        start: (n - 1, n - 1),
        goal: (0, n - 1),
    };
    WarehouseConfig {
        n,
        depot: (0, 0),
        hazards: [h1, h2].into_iter().collect(),
        packages: vec![package],
        // Battery scales with grid perimeter, capped so synthesis stays
        // sub-second for n ≤ 12.
        battery_max: (n * 3).max(8),
        max_steps: 80,
        min_battery: 0,
        forbidden_carry_pairs: Default::default(),
        forbidden_cells_while_carrying: Default::default(),
    }
}

fn pct(xs: &mut [u128], q: f64) -> u128 {
    if xs.is_empty() {
        return 0;
    }
    xs.sort_unstable();
    let idx = ((xs.len() as f64 - 1.0) * q).round() as usize;
    xs[idx]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = std::path::PathBuf::from("benchmarks/results");
    std::fs::create_dir_all(&out_dir)?;

    // ===== Synthesis sweep =====
    let mut synth_csv = std::fs::File::create(out_dir.join("shield_latency_synthesis.csv"))?;
    writeln!(synth_csv, "n,k,reachable,unsafe_pairs,synth_ms")?;

    let ns: Vec<u32> = std::env::var("LAT_NS")
        .ok()
        .map(|s| s.split(',').filter_map(|t| t.parse().ok()).collect())
        .unwrap_or_else(|| vec![4, 6, 8, 10, 12]);
    let ks: Vec<u32> = std::env::var("LAT_KS")
        .ok()
        .map(|s| s.split(',').filter_map(|t| t.parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 3, 5, 7]);

    eprintln!("[latency] synthesis sweep: n={:?} × k={:?}", ns, ks);
    for &n in &ns {
        let cfg = synthetic_cfg(n);
        for &k in &ks {
            // Warm a run to seed any allocator caches.
            let _warm = KShield::synthesize(&cfg, k);
            let t0 = Instant::now();
            let sh = KShield::synthesize(&cfg, k);
            let dur = t0.elapsed();
            let ms = dur.as_secs_f64() * 1000.0;
            writeln!(
                synth_csv,
                "{},{},{},{},{:.3}",
                n,
                k,
                sh.reachable_states,
                sh.num_unsafe(),
                ms
            )?;
            eprintln!(
                "  n={n:>2} k={k:>2}: reachable={:>6} unsafe={:>6} synth={:.2}ms",
                sh.reachable_states,
                sh.num_unsafe(),
                ms
            );
        }
    }

    // ===== Runtime lookup =====
    // Use the n=8 mid-size shield for the lookup distribution. 10⁶ calls per k.
    let cfg = synthetic_cfg(8);
    let env_for_keys = WarehouseRL::new(cfg.clone());
    let reachable: Vec<WStateKey> = env_for_keys.reachable_envs().into_keys().collect();
    let n_actions = WAction::ALL.len();
    let n_lookups: usize = std::env::var("LAT_LOOKUPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000_000);
    let n_samples_for_dist: usize = 10_000;

    let mut lookup_csv = std::fs::File::create(out_dir.join("shield_latency_lookup.csv"))?;
    writeln!(
        lookup_csv,
        "k,reachable,unsafe_pairs,n_lookups,mean_ns,median_ns,p99_ns"
    )?;

    // Tiny xorshift for deterministic pseudo-random index generation
    // (we want a varied access pattern but the absolute keys don't matter).
    let mut x: u64 = 0xC0FFEE;
    let mut rand_index = |modulo: usize| -> usize {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x as usize) % modulo
    };

    for &k in &ks {
        let sh = KShield::synthesize(&cfg, k);
        // Generate the access pattern up front so the timing loop is tight.
        let pattern: Vec<(WStateKey, usize)> = (0..n_lookups)
            .map(|_| {
                let s = reachable[rand_index(reachable.len())];
                let a = rand_index(n_actions);
                (s, a)
            })
            .collect();

        // Warm the cache.
        let mut sink: u64 = 0;
        for &(s, a) in pattern.iter().take(10_000) {
            sink = sink.wrapping_add(sh.is_safe(&s, a) as u64);
        }
        let _ = std::hint::black_box(sink);

        // Tight loop, one timestamp around the whole batch for the mean.
        let t0 = Instant::now();
        let mut hits: u64 = 0;
        for &(s, a) in &pattern {
            hits = hits.wrapping_add(sh.is_safe(&s, a) as u64);
        }
        let total = t0.elapsed().as_nanos();
        let _ = std::hint::black_box(hits);
        let mean_ns = total / n_lookups as u128;

        // Sample per-call latency on a smaller subset so the per-iteration
        // measurement overhead (Instant::now ≈ 25 ns on this box) is amortized.
        let chunk = 32_usize;
        let mut chunk_ns: Vec<u128> = Vec::with_capacity(n_samples_for_dist / chunk);
        for slice in pattern.chunks(chunk).take(n_samples_for_dist / chunk) {
            let t = Instant::now();
            let mut h: u64 = 0;
            for &(s, a) in slice {
                h = h.wrapping_add(sh.is_safe(&s, a) as u64);
            }
            let dt = t.elapsed().as_nanos();
            let _ = std::hint::black_box(h);
            chunk_ns.push(dt / slice.len() as u128);
        }
        let median = pct(&mut chunk_ns.clone(), 0.5);
        let p99 = pct(&mut chunk_ns.clone(), 0.99);

        writeln!(
            lookup_csv,
            "{},{},{},{},{},{},{}",
            k,
            sh.reachable_states,
            sh.num_unsafe(),
            n_lookups,
            mean_ns,
            median,
            p99
        )?;
        eprintln!(
            "[latency] k={k} lookup mean={mean_ns}ns median={median}ns p99={p99}ns \
             ({n_lookups} calls)"
        );
    }

    eprintln!(
        "[latency] wrote shield_latency_synthesis.csv + shield_latency_lookup.csv to {}",
        out_dir.display()
    );

    // Silence unused warning from the import.
    let _ = HashSet::<WStateKey>::new();
    Ok(())
}
