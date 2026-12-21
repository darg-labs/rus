//! Unsafe `(state, action)` pairs of the k-step shield on
//! `WarehouseConfig::trap_demo()` for k = 1, 3, 5.
//!
//! ```bash
//! cargo run -q --release -p rus-rl --example shield_trap_counts
//! ```
//!
//! Prints one line per k. The difference between k = 3 and k = 1 is the number
//! of pairs that only the multi-step trap fixed-point catches.

use rus_rl::{KShield, WarehouseConfig};

fn main() {
    let cfg = WarehouseConfig::trap_demo();
    let mut first = None;
    println!("env,k,reachable_states,unsafe_pairs,more_than_k1");
    for k in [1u32, 3, 5] {
        let shield = KShield::synthesize(&cfg, k);
        let unsafe_pairs = shield.num_unsafe();
        let base = *first.get_or_insert(unsafe_pairs);
        println!(
            "trap_demo,{k},{},{unsafe_pairs},{}",
            shield.reachable_states,
            unsafe_pairs - base
        );
    }
}
