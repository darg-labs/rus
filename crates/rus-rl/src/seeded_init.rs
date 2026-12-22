//! Seeded weight initialisation for the candle networks.
//!
//! candle's CPU backend draws initial weights from the thread-local `rand`
//! RNG and cannot be seeded (`Device::Cpu.set_seed` returns an error), so a
//! network built through a [`VarBuilder`](candle_nn::VarBuilder) starts from
//! different weights in every process. That was the main reason the neural
//! demos gave different numbers for the same seed.
//!
//! [`seed_varmap`] overwrites every variable of a [`VarMap`] with values drawn
//! from the crate's SplitMix64 [`Rng`], using the same distributions that
//! [`candle_nn::linear()`] uses (Kaiming-normal weights for ReLU, fan-in;
//! uniform biases in `±1/sqrt(fan_in)`). Variables are visited in name order
//! (the map is a `HashMap`, whose iteration order changes from run to run) and
//! each variable gets its own stream derived from the seed and its name, so
//! the result does not depend on how many other layers the map holds.

use crate::env::Rng;
use candle_core::{Device, Tensor};
use candle_nn::VarMap;

/// FNV-1a over the bytes of `s`: a stable (not hash-randomised) name hash.
fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Standard normal by Box-Muller from two uniforms.
fn normal(rng: &mut Rng) -> f64 {
    // `1 - u` is in (0, 1], so the log is finite.
    let u1 = 1.0 - rng.next_f64();
    let u2 = rng.next_f64();
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

/// Re-initialise every variable in `vmap` deterministically from `seed`.
///
/// Expects the layout [`candle_nn::linear()`] creates: `<prefix>.weight` of
/// shape `(out, in)` and `<prefix>.bias` of shape `(out,)`. Any other
/// variable is left as it is (none of the crate's networks has one).
pub fn seed_varmap(vmap: &VarMap, seed: u64) -> candle_core::Result<()> {
    let data = vmap.data().lock().unwrap();
    let mut names: Vec<&String> = data.keys().collect();
    names.sort();
    for name in names {
        let var = &data[name];
        let dims = var.as_tensor().dims().to_vec();
        let fan_in = if let Some(prefix) = name.strip_suffix(".bias") {
            // The bias bound uses the fan-in of the matching weight.
            match data.get(&format!("{prefix}.weight")) {
                Some(w) => w.as_tensor().dims()[1],
                None => continue,
            }
        } else if name.ends_with(".weight") && dims.len() == 2 {
            dims[1]
        } else {
            continue;
        };
        let mut rng = Rng::new(seed ^ fnv1a(name));
        let n: usize = dims.iter().product();
        let values: Vec<f32> = if name.ends_with(".bias") {
            let bound = 1.0 / (fan_in as f64).sqrt();
            (0..n)
                .map(|_| (bound * (2.0 * rng.next_f64() - 1.0)) as f32)
                .collect()
        } else {
            // Kaiming normal, fan-in, ReLU gain sqrt(2): std = sqrt(2 / fan_in).
            let std = (2.0 / fan_in as f64).sqrt();
            (0..n).map(|_| (std * normal(&mut rng)) as f32).collect()
        };
        var.set(&Tensor::from_vec(values, dims.as_slice(), &Device::Cpu)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use candle_core::DType;
    use candle_nn::{linear, VarBuilder};

    fn build(seed: u64) -> Vec<(String, Vec<f32>)> {
        let vmap = VarMap::new();
        let vb = VarBuilder::from_varmap(&vmap, DType::F32, &Device::Cpu);
        let _l1 = linear(5, 16, vb.pp("l1")).unwrap();
        let _l2 = linear(16, 3, vb.pp("l2")).unwrap();
        seed_varmap(&vmap, seed).unwrap();
        let data = vmap.data().lock().unwrap();
        let mut out: Vec<(String, Vec<f32>)> = data
            .iter()
            .map(|(k, v)| {
                let t = v
                    .as_tensor()
                    .flatten_all()
                    .unwrap()
                    .to_vec1::<f32>()
                    .unwrap();
                (k.clone(), t)
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    #[test]
    fn same_seed_same_weights_bit_for_bit() {
        let a = build(7);
        let b = build(7);
        assert_eq!(a.len(), 4);
        for ((na, va), (nb, vb)) in a.iter().zip(&b) {
            assert_eq!(na, nb);
            let ba: Vec<u32> = va.iter().map(|x| x.to_bits()).collect();
            let bb: Vec<u32> = vb.iter().map(|x| x.to_bits()).collect();
            assert_eq!(ba, bb, "{na}");
        }
        assert_ne!(build(8)[0].1, a[0].1);
    }

    #[test]
    fn distributions_match_candle_linear() {
        let w = build(3);
        let (_, l1_bias) = &w[0]; // "l1.bias", fan-in 5
        let bound = 1.0 / 5f32.sqrt();
        assert!(l1_bias.iter().all(|x| x.abs() <= bound));
        let (name, l1_w) = &w[1];
        assert_eq!(name, "l1.weight");
        let var: f32 = l1_w.iter().map(|x| x * x).sum::<f32>() / l1_w.len() as f32;
        // Expected variance 2/5 = 0.4; 80 samples, so a loose band.
        assert!((0.2..0.7).contains(&var), "variance {var}");
    }
}
