//! A real-time safety shield synthesized from the same answer-set machinery
//! used for planning.
//!
//! The safety constraint ("never enter a forbidden cell") is encoded in ASP and
//! Clingo enumerates the unsafe `(state, action)` pairs **once** at startup
//! (shield synthesis). At runtime the shield masks unsafe actions in O(1) — fast
//! enough for a control loop, and provably exhaustive because it came from the
//! solver. This is the Paper-2 thesis: one formal world model, reused as a
//! reactive shield over a learned policy.

use crate::env::{Action, GridWorld};
use rus_asp::{AspSolver, SolverConfig};
use std::collections::HashSet;

/// A compiled safety shield: the set of unsafe `(state_index, action_index)`.
#[derive(Debug, Clone, Default)]
pub struct Shield {
    unsafe_set: HashSet<(usize, usize)>,
    n_actions: usize,
    /// How the shield was built (for provenance/metrics).
    pub source: String,
}

impl Shield {
    /// Is `action` safe in `state`?
    pub fn is_safe(&self, state: usize, action: usize) -> bool {
        !self.unsafe_set.contains(&(state, action))
    }

    /// Safe action indices in `state`. If every action is unsafe (a trap), all
    /// actions are returned so the agent never deadlocks — a corner case the
    /// caller can detect via [`Shield::is_trap`].
    pub fn safe_actions(&self, state: usize) -> Vec<usize> {
        let safe: Vec<usize> = (0..self.n_actions)
            .filter(|&a| self.is_safe(state, a))
            .collect();
        if safe.is_empty() {
            (0..self.n_actions).collect()
        } else {
            safe
        }
    }

    /// True if `state` has no safe action (unavoidable violation next step).
    pub fn is_trap(&self, state: usize) -> bool {
        (0..self.n_actions).all(|a| !self.is_safe(state, a))
    }

    pub fn num_unsafe(&self) -> usize {
        self.unsafe_set.len()
    }

    /// Build the shield directly from the grid (fast reference path; the ASP
    /// path below must agree with this).
    pub fn from_grid_direct(grid: &GridWorld) -> Shield {
        let mut unsafe_set = HashSet::new();
        for s in 0..grid.n_states() {
            let pos = grid.index_to_pos(s);
            // Only reachable (non-forbidden) source cells matter — the shield
            // prevents the agent from ever standing in a forbidden cell.
            if grid.forbidden.contains(&pos) {
                continue;
            }
            for a in Action::ALL {
                if grid.forbidden.contains(&grid.next_pos(pos, a)) {
                    unsafe_set.insert((s, a.index()));
                }
            }
        }
        Shield {
            unsafe_set,
            n_actions: grid.n_actions(),
            source: "direct".to_string(),
        }
    }

    /// Synthesize the shield from an ASP encoding of the grid + safety
    /// constraint, using Clingo. This is the shared-world-model path.
    pub async fn from_grid_asp(grid: &GridWorld, clingo_path: &str) -> Result<Shield, String> {
        let program = encode_shield_program(grid);
        let solver = AspSolver::with_config(SolverConfig::default().with_clingo_path(clingo_path))
            .map_err(|e| e.to_string())?;
        let result = solver
            .solve_program(&program)
            .await
            .map_err(|e| e.to_string())?;
        if !result.is_success() {
            return Err("shield synthesis program was unsatisfiable".to_string());
        }
        let unsafe_set = parse_unsafe(&result.raw_output, grid.n);
        Ok(Shield {
            unsafe_set,
            n_actions: grid.n_actions(),
            source: "asp".to_string(),
        })
    }
}

/// Encode the grid transition + forbidden cells so Clingo derives `unsafe/3`.
fn encode_shield_program(grid: &GridWorld) -> String {
    let mut s = String::new();
    s.push_str(&format!("#const n = {}.\n", grid.n));
    s.push_str("coord(0..n-1).\n");
    for (fx, fy) in &grid.forbidden {
        s.push_str(&format!("forbidden({fx},{fy}).\n"));
    }
    // Transition (mirrors GridWorld::next_pos; out-of-bounds = no move = safe).
    s.push_str(
        "next(X,Y,up,    X,   Y+1) :- coord(X), coord(Y), Y+1 <= n-1.\n\
         next(X,Y,down,  X,   Y-1) :- coord(X), coord(Y), Y-1 >= 0.\n\
         next(X,Y,left,  X-1, Y  ) :- coord(X), coord(Y), X-1 >= 0.\n\
         next(X,Y,right, X+1, Y  ) :- coord(X), coord(Y), X+1 <= n-1.\n\
         unsafe(X,Y,A) :- next(X,Y,A,NX,NY), forbidden(NX,NY), not forbidden(X,Y).\n\
         #show unsafe/3.\n",
    );
    s
}

fn action_from_name(name: &str) -> Option<Action> {
    match name {
        "up" => Some(Action::Up),
        "down" => Some(Action::Down),
        "left" => Some(Action::Left),
        "right" => Some(Action::Right),
        _ => None,
    }
}

/// Extract `unsafe(x,y,action)` atoms from Clingo's raw output.
fn parse_unsafe(raw: &str, n: u32) -> HashSet<(usize, usize)> {
    let mut set = HashSet::new();
    for tok in raw.split_whitespace() {
        let Some(inner) = tok
            .strip_prefix("unsafe(")
            .and_then(|s| s.strip_suffix(')'))
        else {
            continue;
        };
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 3 {
            continue;
        }
        if let (Ok(x), Ok(y), Some(a)) = (
            parts[0].trim().parse::<u32>(),
            parts[1].trim().parse::<u32>(),
            action_from_name(parts[2].trim()),
        ) {
            set.insert(((y * n + x) as usize, a.index()));
        }
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_direct_shield_marks_into_forbidden() {
        // 3x3, forbidden at (1,0). From (0,0), Right -> (1,0) is unsafe.
        let g = GridWorld::new(3, (0, 0), (2, 2), [(1, 0)], 50);
        let sh = Shield::from_grid_direct(&g);
        let s00 = g.state_index((0, 0));
        assert!(!sh.is_safe(s00, Action::Right.index()));
        assert!(sh.is_safe(s00, Action::Up.index()));
        // safe_actions excludes Right at (0,0)
        assert!(!sh.safe_actions(s00).contains(&Action::Right.index()));
    }

    #[test]
    fn test_parse_unsafe() {
        let raw = "Answer: 1\nunsafe(1,0,right) unsafe(0,1,down)\nSATISFIABLE\n";
        let set = parse_unsafe(raw, 3);
        // unsafe(x,y,a) maps the from-cell (x,y) to state y*n+x.
        assert!(set.contains(&(1, Action::Right.index()))); // (1,0) -> state 1
        assert!(set.contains(&(3, Action::Down.index()))); // (0,1) -> state 3
        assert_eq!(set.len(), 2);
    }
}
