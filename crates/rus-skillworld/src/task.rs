//! Tasks (initial state, goal, hard constraints) and their seeded generators.

use crate::universe::{DomainKind, Fluent, StateBits, Universe};
use std::sync::Arc;

/// SplitMix64, the generator `rus-rl` uses (`rus_rl::Rng`). Integer-only, so
/// generated tasks are identical on every platform.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    /// Seed the generator.
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Integer in `[0, n)` (modulo reduction; the bias is below 2^-56 for the
    /// small `n` used here, and it is part of the pinned v0 definition).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    /// Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, xs: &mut [T]) {
        for i in (1..xs.len()).rev() {
            let j = self.below(i + 1);
            xs.swap(i, j);
        }
    }
}

/// A hard constraint: a rule the plan must never break, as in the GROUND
/// "constrained" tasks. Each one forbids a set of ground fluents in every
/// visited state, i.e. the ASP integrity constraint `:- holds(F, T).`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constraint {
    /// Robot `r` must never carry any package (`:- holds(carrying(r,P), T).`).
    NeverCarry(u8),
    /// Robot `r` must never enter location `l` (`:- holds(at(r,l), T).`).
    NeverEnter(u8, u8),
    /// The arm must never hold block `x` (`:- holds(holding(x), T).`).
    NeverHold(u8),
}

impl Constraint {
    /// The ground fluents this constraint forbids.
    pub fn forbidden(&self, u: &Universe) -> Vec<Fluent> {
        match *self {
            Constraint::NeverCarry(r) => (0..u.packages().len() as u8)
                .map(|p| Fluent::Carrying(r, p))
                .collect(),
            Constraint::NeverEnter(r, l) => vec![Fluent::At(r, l)],
            Constraint::NeverHold(x) => vec![Fluent::Holding(x)],
        }
    }

    /// The ASP integrity constraint body, in the form `rus-bench` tasks use
    /// (`PlanConstraint::hard`), e.g. `holds(carrying(r2,P), T)`.
    pub fn asp(&self, u: &Universe) -> String {
        match *self {
            Constraint::NeverCarry(r) => {
                format!("holds(carrying({},P), T)", u.robots()[r as usize])
            }
            Constraint::NeverEnter(r, l) => format!(
                "holds(at({},{}), T)",
                u.robots()[r as usize],
                u.locations()[l as usize]
            ),
            Constraint::NeverHold(x) => format!("holds(holding({}), T)", u.blocks()[x as usize]),
        }
    }

    /// English rendering.
    pub fn describe(&self, u: &Universe) -> String {
        match *self {
            Constraint::NeverCarry(r) => {
                format!(
                    "robot {} must never carry any package",
                    u.robots()[r as usize]
                )
            }
            Constraint::NeverEnter(r, l) => format!(
                "robot {} must never enter location {}",
                u.robots()[r as usize],
                u.locations()[l as usize]
            ),
            Constraint::NeverHold(x) => {
                format!("the arm must never hold block {}", u.blocks()[x as usize])
            }
        }
    }
}

/// One planning task: a universe, an initial state, required goal fluents and
/// hard constraints, plus the step budget.
#[derive(Debug, Clone)]
pub struct Task {
    /// The ground fluents and skills.
    pub universe: Arc<Universe>,
    /// Initial state.
    pub init: StateBits,
    /// Required goal fluents (all must hold at once).
    pub goal: StateBits,
    /// Hard constraints, as rules.
    pub constraints: Vec<Constraint>,
    /// Union of the fluents the constraints forbid.
    pub forbidden: StateBits,
    /// Step budget: the episode is truncated after this many steps.
    pub max_steps: u32,
}

impl Task {
    /// Build a task; `forbidden` is derived from `constraints`.
    pub fn new(
        universe: Arc<Universe>,
        init: StateBits,
        goal: StateBits,
        constraints: Vec<Constraint>,
        max_steps: u32,
    ) -> Self {
        let forbidden = constraints
            .iter()
            .fold(0, |m, c| m | universe.bits_of(&c.forbidden(&universe)));
        Self {
            universe,
            init,
            goal,
            constraints,
            forbidden,
            max_steps,
        }
    }

    /// Number of required goal fluents.
    pub fn n_goals(&self) -> u32 {
        self.goal.count_ones()
    }

    /// A natural-language statement of the task, in the style of the GROUND
    /// task prompts, listing the initial facts, goals and rules in ASP syntax.
    pub fn describe(&self) -> String {
        let u = &self.universe;
        let mut s = String::new();
        match u.domain() {
            DomainKind::Blocksworld => {
                s.push_str(&format!(
                    "Blocks world. A one-armed robot stacks blocks {} on a table.\n",
                    u.blocks().join(", ")
                ));
            }
            DomainKind::Warehouse => {
                s.push_str(&format!(
                    "Warehouse. Robots {} move between locations {} and carry packages {} \
                     (at most one package per robot).\n",
                    u.robots().join(", "),
                    u.locations().join(", "),
                    u.packages().join(", ")
                ));
            }
        }
        s.push_str(&format!(
            "Initial state: {}.\n",
            u.facts(self.init).join(", ")
        ));
        s.push_str(&format!(
            "Goal (all must hold): {}.\n",
            u.facts(self.goal).join(", ")
        ));
        if !self.constraints.is_empty() {
            let rules: Vec<String> = self.constraints.iter().map(|c| c.describe(u)).collect();
            s.push_str(&format!("Hard rules: {}.\n", rules.join("; ")));
        }
        s.push_str(&format!("Step budget: {} skills.", self.max_steps));
        s
    }
}

/// A task family: the generator parameters behind one environment ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskSpec {
    /// Blocks world with `n` blocks named a, b, c, ...: random initial towers,
    /// random goal towers (every block's `on`/`ontable` fact is a goal).
    Blocks {
        /// Number of blocks.
        n: usize,
        /// Step budget.
        max_steps: u32,
    },
    /// Warehouse with robots r1.., locations depot, a, b, ..., packages p1..:
    /// random robot and package positions, every package must reach a random
    /// other location, and `constraints` random hard rules on distinct robots
    /// (at least one robot is always left unconstrained, so every task is
    /// solvable).
    Warehouse {
        /// Number of robots.
        robots: usize,
        /// Number of locations (the first is `depot`).
        locations: usize,
        /// Number of packages.
        packages: usize,
        /// Number of hard constraints (< robots).
        constraints: usize,
        /// Step budget.
        max_steps: u32,
    },
}

/// The registered task families, in difficulty order: `(name, spec)`.
/// These back the `Rus/<name>-v0` Gymnasium IDs; changing any of them changes
/// v0 trajectories and must bump the version.
pub fn registered_specs() -> Vec<(&'static str, TaskSpec)> {
    vec![
        (
            "Blocks3",
            TaskSpec::Blocks {
                n: 3,
                max_steps: 20,
            },
        ),
        (
            "Blocks5",
            TaskSpec::Blocks {
                n: 5,
                max_steps: 40,
            },
        ),
        (
            "Warehouse",
            TaskSpec::Warehouse {
                robots: 2,
                locations: 4,
                packages: 3,
                constraints: 0,
                max_steps: 30,
            },
        ),
        (
            "WarehouseSafe",
            TaskSpec::Warehouse {
                robots: 3,
                locations: 5,
                packages: 4,
                constraints: 2,
                max_steps: 40,
            },
        ),
    ]
}

/// Look up a registered task family by name.
pub fn spec_by_name(name: &str) -> Option<TaskSpec> {
    registered_specs()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| s)
}

const BLOCK_NAMES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
const LOCATION_NAMES: [&str; 8] = ["depot", "a", "b", "c", "d", "e", "f", "g"];

impl TaskSpec {
    /// The universe (objects, ground fluents and skills) of this family. It is
    /// the same for every seed, so the spaces are fixed per ID.
    pub fn universe(&self) -> Universe {
        match *self {
            TaskSpec::Blocks { n, .. } => {
                assert!((2..=BLOCK_NAMES.len()).contains(&n), "2..=8 blocks");
                Universe::blocksworld(&BLOCK_NAMES[..n])
            }
            TaskSpec::Warehouse {
                robots,
                locations,
                packages,
                constraints,
                ..
            } => {
                assert!(
                    robots >= 1 && constraints < robots,
                    "need an unconstrained robot"
                );
                assert!((2..=LOCATION_NAMES.len()).contains(&locations));
                let rn: Vec<String> = (1..=robots).map(|i| format!("r{i}")).collect();
                let pn: Vec<String> = (1..=packages).map(|i| format!("p{i}")).collect();
                let rr: Vec<&str> = rn.iter().map(|s| s.as_str()).collect();
                let pp: Vec<&str> = pn.iter().map(|s| s.as_str()).collect();
                Universe::warehouse(&rr, &LOCATION_NAMES[..locations], &pp)
            }
        }
    }

    /// Step budget.
    pub fn max_steps(&self) -> u32 {
        match *self {
            TaskSpec::Blocks { max_steps, .. } | TaskSpec::Warehouse { max_steps, .. } => max_steps,
        }
    }

    /// Generate the task for `seed` over `universe` (which must be
    /// `self.universe()`). Deterministic: the same seed gives the same task on
    /// every platform.
    pub fn generate(&self, universe: Arc<Universe>, seed: u64) -> Task {
        let mut rng = SplitMix64::new(seed);
        match *self {
            TaskSpec::Blocks { n, max_steps } => {
                let init_towers = random_towers(&mut rng, n);
                let init = tower_facts(&universe, &init_towers, true);
                // Resample the goal until it does not already hold.
                loop {
                    let goal_towers = random_towers(&mut rng, n);
                    let goal = tower_facts(&universe, &goal_towers, false);
                    if goal & init != goal {
                        return Task::new(universe, init, goal, vec![], max_steps);
                    }
                }
            }
            TaskSpec::Warehouse {
                robots,
                locations,
                packages,
                constraints,
                max_steps,
            } => {
                let mut init_f = Vec::new();
                let mut goal_f = Vec::new();
                let robot_at: Vec<u8> = (0..robots).map(|_| rng.below(locations) as u8).collect();
                for (r, l) in robot_at.iter().enumerate() {
                    init_f.push(Fluent::At(r as u8, *l));
                    init_f.push(Fluent::Free(r as u8));
                }
                for p in 0..packages as u8 {
                    let start = rng.below(locations) as u8;
                    // A goal location different from the start.
                    let mut goal = rng.below(locations - 1) as u8;
                    if goal >= start {
                        goal += 1;
                    }
                    init_f.push(Fluent::PkgAt(p, start));
                    goal_f.push(Fluent::PkgAt(p, goal));
                }
                let mut order: Vec<u8> = (0..robots as u8).collect();
                rng.shuffle(&mut order);
                let mut cons = Vec::new();
                for &r in order.iter().take(constraints) {
                    if rng.below(2) == 0 {
                        cons.push(Constraint::NeverCarry(r));
                    } else {
                        // Never a location the robot starts in (that would
                        // violate the rule at time 0).
                        let start = robot_at[r as usize];
                        let mut l = rng.below(locations - 1) as u8;
                        if l >= start {
                            l += 1;
                        }
                        cons.push(Constraint::NeverEnter(r, l));
                    }
                }
                cons.sort_by_key(|c| match *c {
                    Constraint::NeverCarry(r) | Constraint::NeverEnter(r, _) => r,
                    Constraint::NeverHold(x) => x,
                });
                let init = universe.bits_of(&init_f);
                let goal = universe.bits_of(&goal_f);
                Task::new(universe, init, goal, cons, max_steps)
            }
        }
    }
}

/// Random towers over blocks `0..n`, each listed bottom to top: a random
/// permutation cut into towers by independent fair coin flips between
/// neighbours.
fn random_towers(rng: &mut SplitMix64, n: usize) -> Vec<Vec<u8>> {
    let mut perm: Vec<u8> = (0..n as u8).collect();
    rng.shuffle(&mut perm);
    let mut towers = vec![vec![perm[0]]];
    for &b in &perm[1..] {
        if rng.below(2) == 0 {
            towers.push(vec![b]);
        } else {
            towers.last_mut().expect("non-empty").push(b);
        }
    }
    towers
}

/// `ontable`/`on` facts of the towers; with `full`, also `clear` for the tops
/// and `handempty` (a complete state rather than a goal).
fn tower_facts(u: &Universe, towers: &[Vec<u8>], full: bool) -> StateBits {
    let mut fs = Vec::new();
    for t in towers {
        fs.push(Fluent::OnTable(t[0]));
        for w in t.windows(2) {
            fs.push(Fluent::On(w[1], w[0]));
        }
        if full {
            fs.push(Fluent::Clear(*t.last().expect("non-empty")));
        }
    }
    if full {
        fs.push(Fluent::HandEmpty);
    }
    u.bits_of(&fs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic_and_valid() {
        for (name, spec) in registered_specs() {
            let u = Arc::new(spec.universe());
            for seed in 0..200 {
                let a = spec.generate(u.clone(), seed);
                let b = spec.generate(u.clone(), seed);
                assert_eq!((a.init, a.goal, a.forbidden), (b.init, b.goal, b.forbidden));
                assert!(
                    a.goal & a.init != a.goal,
                    "{name}/{seed}: goal already holds"
                );
                assert_eq!(
                    a.init & a.forbidden,
                    0,
                    "{name}/{seed}: starts in violation"
                );
                if let TaskSpec::Warehouse { constraints, .. } = spec {
                    assert_eq!(a.constraints.len(), constraints);
                }
            }
        }
    }

    #[test]
    fn blocks_goal_names_every_block() {
        let spec = spec_by_name("Blocks5").unwrap();
        let u = Arc::new(spec.universe());
        let t = spec.generate(u, 7);
        assert_eq!(t.n_goals(), 5, "one on/ontable fact per block");
    }
}
