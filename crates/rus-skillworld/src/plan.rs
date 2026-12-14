//! Breadth-first search over the exact transition model: an optimal
//! (fewest-skills) planner, used as the upper-bound baseline.

use crate::universe::{StateBits, Universe};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};

/// A cheap multiplicative hasher for state bit sets. The map is only a visited
/// set: plans depend on the BFS queue order, never on hash iteration order.
#[derive(Default)]
struct StateHasher(u64);

impl Hasher for StateHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }
    fn write_u128(&mut self, x: u128) {
        let h = (x as u64) ^ ((x >> 64) as u64).rotate_left(29);
        self.0 = (h ^ (h >> 31)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
}

type Visited = HashMap<StateBits, (StateBits, u16), BuildHasherDefault<StateHasher>>;

/// A shortest sequence of skills from `start` to a state containing `goal`
/// that never visits a state containing a `forbidden` fluent, or `None`.
///
/// Successors are expanded in skill-index order, so the plan returned is
/// deterministic. An empty plan means the goal already holds.
pub fn shortest_plan(
    u: &Universe,
    start: StateBits,
    goal: StateBits,
    forbidden: StateBits,
) -> Option<Vec<usize>> {
    if start & forbidden != 0 {
        return None;
    }
    if start & goal == goal {
        return Some(vec![]);
    }
    // state -> (parent, skill that led here)
    let mut parent = Visited::default();
    let mut queue = VecDeque::from([start]);
    parent.insert(start, (start, u16::MAX));
    while let Some(s) = queue.pop_front() {
        for a in 0..u.n_skills() {
            if !u.applicable(s, a) {
                continue;
            }
            let t = u.apply(s, a);
            if t & forbidden != 0 {
                continue;
            }
            match parent.entry(t) {
                Entry::Occupied(_) => continue,
                Entry::Vacant(v) => {
                    v.insert((s, a as u16));
                }
            }
            if t & goal == goal {
                let mut plan = vec![a];
                let mut cur = s;
                while cur != start {
                    let (p, act) = parent[&cur];
                    plan.push(act as usize);
                    cur = p;
                }
                plan.reverse();
                return Some(plan);
            }
            queue.push_back(t);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::universe::Fluent::*;

    #[test]
    fn sussman_anomaly_needs_six_steps() {
        // c on a; a, b on the table. Goal: a on b on c.
        let u = Universe::blocksworld(&["a", "b", "c"]);
        let s = u.bits_of(&[
            On(2, 0),
            OnTable(0),
            OnTable(1),
            Clear(2),
            Clear(1),
            HandEmpty,
        ]);
        let g = u.bits_of(&[On(0, 1), On(1, 2)]);
        let plan = shortest_plan(&u, s, g, 0).unwrap();
        let names: Vec<&str> = plan.iter().map(|&a| u.skill_names()[a].as_str()).collect();
        assert_eq!(
            names,
            [
                "unstack(c,a)",
                "putdown(c)",
                "pickup(b)",
                "stack(b,c)",
                "pickup(a)",
                "stack(a,b)"
            ]
        );
    }

    #[test]
    fn forbidden_makes_unsolvable() {
        let u = Universe::warehouse(&["r1"], &["depot", "a"], &["p1"]);
        let s = u.bits_of(&[At(0, 0), Free(0), PkgAt(0, 0)]);
        let g = u.bits_of(&[PkgAt(0, 1)]);
        assert_eq!(shortest_plan(&u, s, g, 0).unwrap().len(), 3);
        assert!(shortest_plan(&u, s, g, u.bits_of(&[At(0, 1)])).is_none());
    }
}
