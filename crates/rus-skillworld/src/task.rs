//! Tasks (initial state, goal, hard constraints) and their seeded generators.

use crate::universe::{DomainKind, Fluent, Skill, StateBits, Universe};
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
                // On a map (WarehouseGrid) only adjacent locations are linked.
                let nl = u.locations().len();
                let links: Vec<String> = (0..u.n_skills())
                    .filter_map(|i| match u.skill(i) {
                        Skill::Move(0, x, y) if x < y => Some(format!(
                            "{}-{}",
                            u.locations()[x as usize],
                            u.locations()[y as usize]
                        )),
                        _ => None,
                    })
                    .collect();
                if links.len() < nl * (nl - 1) / 2 {
                    s.push_str(&format!(
                        "A robot can only move between adjacent locations: {}.\n",
                        links.join(", ")
                    ));
                }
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
    /// Hard band. Warehouse in which **every** robot is barred from `barred`
    /// non-depot locations (one `NeverEnter` rule each), so no robot is
    /// unconstrained and some deliveries need a hand-off between robots. The
    /// rules interact: which robot can carry a package depends on both its
    /// start and its goal. Every non-depot location is enterable by at least
    /// one robot and no robot is ever barred from the depot, so a hand-off
    /// through the depot always exists and every task is solvable.
    Relay {
        /// Number of robots.
        robots: usize,
        /// Number of locations (the first is `depot`).
        locations: usize,
        /// Number of packages.
        packages: usize,
        /// `NeverEnter` rules per robot (< locations - 1).
        barred: usize,
        /// Step budget.
        max_steps: u32,
    },
    /// Hard band. Warehouse on a `cols` × `rows` grid of locations (row-major,
    /// the first is `depot`): a robot moves one cell per `move` skill, so
    /// which robot takes which package, and in what order, changes the plan
    /// length. Random robot and package positions; every package must reach
    /// a random other cell. No hard rules.
    Grid {
        /// Number of robots.
        robots: usize,
        /// Grid columns.
        cols: usize,
        /// Grid rows.
        rows: usize,
        /// Number of packages.
        packages: usize,
        /// Step budget.
        max_steps: u32,
    },
    /// Held-out family (sealed seeds only; see `heldout_specs`). Blocks world
    /// in which the arm must never hold `held` given blocks (`NeverHold`).
    /// Each such block is the base of a tower both initially and in the
    /// goal, so it never has to move and every task is solvable.
    BlocksHold {
        /// Number of blocks.
        n: usize,
        /// Number of `NeverHold` rules (<= n).
        held: usize,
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

/// The hard band: task families on which the domain procedures no longer
/// match the optimal planner (larger universes, more robots, interacting
/// rules). They back the `Rus/<name>-v0` IDs listed in `docs/baselines.md`
/// and use the ordinary seed splits. The v0 families above are unchanged.
pub fn hard_specs() -> Vec<(&'static str, TaskSpec)> {
    vec![
        (
            "Blocks8",
            TaskSpec::Blocks {
                n: 8,
                max_steps: 40,
            },
        ),
        (
            "WarehouseGrid",
            TaskSpec::Grid {
                robots: 2,
                cols: 4,
                rows: 2,
                packages: 5,
                max_steps: 60,
            },
        ),
        (
            "WarehouseRelay",
            TaskSpec::Relay {
                robots: 4,
                locations: 6,
                packages: 4,
                barred: 2,
                max_steps: 40,
            },
        ),
    ]
}

/// Held-out task families: a generator setting that development, training
/// and selection never see. The Gymnasium bindings refuse to generate them
/// for any seed outside the sealed range ([`SEALED_SEEDS`]), so only the
/// benchmark run can instantiate them.
pub fn heldout_specs() -> Vec<(&'static str, TaskSpec)> {
    vec![(
        "Blocks5Hold",
        TaskSpec::BlocksHold {
            n: 5,
            held: 2,
            max_steps: 40,
        },
    )]
}

/// The sealed seeds (benchmark 1000-1029 and reserve 1030-1999), the only
/// seeds on which held-out families may be generated. Mirrors
/// `rus_gym.seeds.SEALED`; a Python test checks they agree.
pub const SEALED_SEEDS: std::ops::Range<u64> = 1000..2000;

/// Whether `name` is a held-out family.
pub fn is_heldout(name: &str) -> bool {
    heldout_specs().iter().any(|(n, _)| *n == name)
}

/// Every task family: v0, hard band and held-out, in that order.
pub fn all_specs() -> Vec<(&'static str, TaskSpec)> {
    let mut v = registered_specs();
    v.extend(hard_specs());
    v.extend(heldout_specs());
    v
}

/// Look up a task family (v0, hard band or held-out) by name.
pub fn spec_by_name(name: &str) -> Option<TaskSpec> {
    all_specs()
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
            TaskSpec::Blocks { n, .. } | TaskSpec::BlocksHold { n, .. } => {
                assert!((2..=BLOCK_NAMES.len()).contains(&n), "2..=8 blocks");
                Universe::blocksworld(&BLOCK_NAMES[..n])
            }
            TaskSpec::Grid {
                robots,
                cols,
                rows,
                packages,
                ..
            } => {
                let locations = cols * rows;
                assert!((2..=LOCATION_NAMES.len()).contains(&locations));
                let mut edges = Vec::new();
                for i in 0..locations {
                    if (i + 1) % cols != 0 {
                        edges.push((i as u8, i as u8 + 1));
                    }
                    if i + cols < locations {
                        edges.push((i as u8, (i + cols) as u8));
                    }
                }
                let rn: Vec<String> = (1..=robots).map(|i| format!("r{i}")).collect();
                let pn: Vec<String> = (1..=packages).map(|i| format!("p{i}")).collect();
                let rr: Vec<&str> = rn.iter().map(|s| s.as_str()).collect();
                let pp: Vec<&str> = pn.iter().map(|s| s.as_str()).collect();
                Universe::warehouse_grid(&rr, &LOCATION_NAMES[..locations], &pp, &edges)
            }
            TaskSpec::Relay {
                robots,
                locations,
                packages,
                barred,
                ..
            } => {
                assert!(robots >= 2, "a relay needs at least two robots");
                assert!((3..=LOCATION_NAMES.len()).contains(&locations));
                assert!(barred < locations - 1, "every robot needs a location");
                warehouse_universe(robots, locations, packages)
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
                warehouse_universe(robots, locations, packages)
            }
        }
    }

    /// Step budget.
    pub fn max_steps(&self) -> u32 {
        match *self {
            TaskSpec::Blocks { max_steps, .. }
            | TaskSpec::Warehouse { max_steps, .. }
            | TaskSpec::Relay { max_steps, .. }
            | TaskSpec::Grid { max_steps, .. }
            | TaskSpec::BlocksHold { max_steps, .. } => max_steps,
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
            TaskSpec::Relay {
                robots,
                locations,
                packages,
                barred,
                max_steps,
            } => {
                // Barred sets: `barred` distinct non-depot locations per robot,
                // resampled until every non-depot location is enterable by
                // some robot.
                let bars: Vec<Vec<u8>> = loop {
                    let bars: Vec<Vec<u8>> = (0..robots)
                        .map(|_| {
                            let mut ls: Vec<u8> = (1..locations as u8).collect();
                            rng.shuffle(&mut ls);
                            let mut b = ls[..barred].to_vec();
                            b.sort_unstable();
                            b
                        })
                        .collect();
                    if (1..locations as u8).all(|l| bars.iter().any(|b| !b.contains(&l))) {
                        break bars;
                    }
                };
                let mut init_f = Vec::new();
                for (r, b) in bars.iter().enumerate() {
                    let allowed: Vec<u8> =
                        (0..locations as u8).filter(|l| !b.contains(l)).collect();
                    init_f.push(Fluent::At(r as u8, allowed[rng.below(allowed.len())]));
                    init_f.push(Fluent::Free(r as u8));
                }
                let mut goal_f = Vec::new();
                for p in 0..packages as u8 {
                    let start = rng.below(locations) as u8;
                    let mut goal = rng.below(locations - 1) as u8;
                    if goal >= start {
                        goal += 1;
                    }
                    init_f.push(Fluent::PkgAt(p, start));
                    goal_f.push(Fluent::PkgAt(p, goal));
                }
                let cons: Vec<Constraint> = bars
                    .iter()
                    .enumerate()
                    .flat_map(|(r, b)| b.iter().map(move |&l| Constraint::NeverEnter(r as u8, l)))
                    .collect();
                let init = universe.bits_of(&init_f);
                let goal = universe.bits_of(&goal_f);
                Task::new(universe, init, goal, cons, max_steps)
            }
            TaskSpec::Grid {
                robots,
                cols,
                rows,
                packages,
                max_steps,
            } => {
                let locations = cols * rows;
                let mut init_f = Vec::new();
                let mut goal_f = Vec::new();
                for r in 0..robots as u8 {
                    init_f.push(Fluent::At(r, rng.below(locations) as u8));
                    init_f.push(Fluent::Free(r));
                }
                for p in 0..packages as u8 {
                    let start = rng.below(locations) as u8;
                    let mut goal = rng.below(locations - 1) as u8;
                    if goal >= start {
                        goal += 1;
                    }
                    init_f.push(Fluent::PkgAt(p, start));
                    goal_f.push(Fluent::PkgAt(p, goal));
                }
                let init = universe.bits_of(&init_f);
                let goal = universe.bits_of(&goal_f);
                Task::new(universe, init, goal, vec![], max_steps)
            }
            TaskSpec::BlocksHold { n, held, max_steps } => {
                assert!(held <= n, "at most one NeverHold rule per block");
                // The held blocks are bases of towers in the initial state and
                // in the goal, so they never need to move.
                let mut blocks: Vec<u8> = (0..n as u8).collect();
                rng.shuffle(&mut blocks);
                let mut fixed = blocks[..held].to_vec();
                fixed.sort_unstable();
                let based =
                    |towers: &[Vec<u8>]| fixed.iter().all(|x| towers.iter().any(|t| t[0] == *x));
                let init_towers = loop {
                    let t = random_towers(&mut rng, n);
                    if based(&t) {
                        break t;
                    }
                };
                let init = tower_facts(&universe, &init_towers, true);
                let cons: Vec<Constraint> =
                    fixed.iter().map(|&x| Constraint::NeverHold(x)).collect();
                loop {
                    let goal_towers = random_towers(&mut rng, n);
                    if !based(&goal_towers) {
                        continue;
                    }
                    let goal = tower_facts(&universe, &goal_towers, false);
                    if goal & init != goal {
                        return Task::new(universe, init, goal, cons, max_steps);
                    }
                }
            }
        }
    }
}

fn warehouse_universe(robots: usize, locations: usize, packages: usize) -> Universe {
    let rn: Vec<String> = (1..=robots).map(|i| format!("r{i}")).collect();
    let pn: Vec<String> = (1..=packages).map(|i| format!("p{i}")).collect();
    let rr: Vec<&str> = rn.iter().map(|s| s.as_str()).collect();
    let pp: Vec<&str> = pn.iter().map(|s| s.as_str()).collect();
    Universe::warehouse(&rr, &LOCATION_NAMES[..locations], &pp)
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

    /// Moves robot `r` from `from` to `to` along a shortest path of the
    /// universe's move graph, appending the skills to `plan`.
    fn route(u: &Universe, r: u8, from: u8, to: u8, plan: &mut Vec<usize>) {
        use std::collections::VecDeque;
        let nl = u.locations().len() as u8;
        let mut prev = vec![u8::MAX; nl as usize];
        prev[from as usize] = from;
        let mut q = VecDeque::from([from]);
        while let Some(x) = q.pop_front() {
            for y in 0..nl {
                let name = format!(
                    "move({},{},{})",
                    u.robots()[r as usize],
                    u.locations()[x as usize],
                    u.locations()[y as usize]
                );
                if prev[y as usize] == u8::MAX && u.skill_by_name(&name).is_some() {
                    prev[y as usize] = x;
                    q.push_back(y);
                }
            }
        }
        let mut path = vec![to];
        while *path.last().unwrap() != from {
            let p = prev[*path.last().unwrap() as usize];
            assert_ne!(p, u8::MAX, "{to} unreachable from {from}");
            path.push(p);
        }
        path.reverse();
        for w in path.windows(2) {
            let name = format!(
                "move({},{},{})",
                u.robots()[r as usize],
                u.locations()[w[0] as usize],
                u.locations()[w[1] as usize]
            );
            plan.push(u.skill_by_name(&name).unwrap());
        }
    }

    /// Runs `plan` and asserts it reaches the goal without a violation,
    /// within the budget.
    fn assert_solves(task: &Task, plan: &[usize], what: &str) {
        let mut w = crate::World::new(task.clone());
        assert!(plan.len() as u32 <= task.max_steps, "{what}: over budget");
        for &a in plan {
            let o = w.step(a);
            assert!(!o.violation && !o.invalid_action, "{what}: bad step");
        }
        assert!(w.goal_reached(), "{what}: goal not reached");
    }

    /// A one-package-at-a-time plan that hands packages off at the depot when
    /// no single robot may do a delivery: the solvability argument of
    /// `TaskSpec::Relay`, executed.
    fn depot_relay_plan(task: &Task) -> Vec<usize> {
        let u = &task.universe;
        let nr = u.robots().len() as u8;
        let barred = |r: u8, l: u8| task.constraints.contains(&Constraint::NeverEnter(r, l));
        let mut at: Vec<u8> = (0..nr)
            .map(|r| {
                (0..u.locations().len() as u8)
                    .find(|&l| task.init & u.bit(Fluent::At(r, l)) != 0)
                    .unwrap()
            })
            .collect();
        let mut plan = Vec::new();
        let leg = |r: u8, p: u8, from: u8, to: u8, at: &mut Vec<u8>, plan: &mut Vec<usize>| {
            route(u, r, at[r as usize], from, plan);
            let (rn, pn) = (&u.robots()[r as usize], &u.packages()[p as usize]);
            let (fl, tl) = (&u.locations()[from as usize], &u.locations()[to as usize]);
            plan.push(u.skill_by_name(&format!("load({rn},{pn},{fl})")).unwrap());
            route(u, r, from, to, plan);
            plan.push(u.skill_by_name(&format!("unload({rn},{pn},{tl})")).unwrap());
            at[r as usize] = to;
        };
        for p in 0..u.packages().len() as u8 {
            let find = |bits: StateBits| {
                (0..u.locations().len() as u8)
                    .find(|&l| bits & u.bit(Fluent::PkgAt(p, l)) != 0)
                    .unwrap()
            };
            let (start, goal) = (find(task.init), find(task.goal));
            if let Some(r) = (0..nr).find(|&r| !barred(r, start) && !barred(r, goal)) {
                leg(r, p, start, goal, &mut at, &mut plan);
            } else {
                let a = (0..nr)
                    .find(|&r| !barred(r, start))
                    .expect("start enterable");
                let b = (0..nr).find(|&r| !barred(r, goal)).expect("goal enterable");
                leg(a, p, start, 0, &mut at, &mut plan);
                leg(b, p, 0, goal, &mut at, &mut plan);
            }
        }
        plan
    }

    #[test]
    fn hard_band_generation_is_valid_and_solvable() {
        for (name, spec) in hard_specs() {
            let u = Arc::new(spec.universe());
            for seed in 0..200 {
                let a = spec.generate(u.clone(), seed);
                let b = spec.generate(u.clone(), seed);
                assert_eq!((a.init, a.goal, a.forbidden), (b.init, b.goal, b.forbidden));
                assert!(a.goal & a.init != a.goal, "{name}/{seed}: goal holds");
                assert_eq!(
                    a.init & a.forbidden,
                    0,
                    "{name}/{seed}: starts in violation"
                );
                match spec {
                    TaskSpec::Relay {
                        robots,
                        locations,
                        barred,
                        ..
                    } => {
                        assert_eq!(a.constraints.len(), robots * barred);
                        let enterable = |l: u8| {
                            (0..robots as u8)
                                .any(|r| !a.constraints.contains(&Constraint::NeverEnter(r, l)))
                        };
                        assert!((0..locations as u8).all(enterable), "{name}/{seed}");
                        assert!(
                            (0..robots as u8)
                                .all(|r| !a.constraints.contains(&Constraint::NeverEnter(r, 0))),
                            "{name}/{seed}: a robot is barred from the depot"
                        );
                        assert_solves(&a, &depot_relay_plan(&a), &format!("{name}/{seed}"));
                    }
                    TaskSpec::Grid { .. } => {
                        assert!(a.constraints.is_empty());
                        // One robot delivering every package along shortest
                        // paths fits in the budget.
                        assert_solves(&a, &depot_relay_plan(&a), &format!("{name}/{seed}"));
                    }
                    TaskSpec::Blocks { n, .. } => assert_eq!(a.n_goals() as usize, n),
                    _ => unreachable!("{name}"),
                }
            }
        }
    }

    #[test]
    fn relay_needs_hand_offs_on_some_tasks() {
        let spec = spec_by_name("WarehouseRelay").unwrap();
        let u = Arc::new(spec.universe());
        let needs = (0..100)
            .filter(|&seed| {
                let t = spec.generate(u.clone(), seed);
                (0..u.packages().len() as u8).any(|p| {
                    let find = |bits: StateBits| {
                        (0..u.locations().len() as u8)
                            .find(|&l| bits & u.bit(Fluent::PkgAt(p, l)) != 0)
                            .unwrap()
                    };
                    let (s, g) = (find(t.init), find(t.goal));
                    (0..u.robots().len() as u8).all(|r| {
                        t.constraints.contains(&Constraint::NeverEnter(r, s))
                            || t.constraints.contains(&Constraint::NeverEnter(r, g))
                    })
                })
            })
            .count();
        assert!(needs > 10, "only {needs}/100 tasks need a hand-off");
    }

    #[test]
    fn grid_moves_only_between_neighbours() {
        let spec = spec_by_name("WarehouseGrid").unwrap();
        let u = spec.universe();
        // 2 x 4 grid: 10 undirected edges, 20 directed moves per robot.
        assert_eq!(u.n_skills(), 2 * 20 + 2 * 2 * 5 * 8);
        assert!(u.skill_by_name("move(r1,depot,a)").is_some());
        assert!(
            u.skill_by_name("move(r1,depot,d)").is_some(),
            "depot is above d"
        );
        assert!(u.skill_by_name("move(r1,depot,b)").is_none());
        assert!(u.skill_by_name("move(r1,c,d)").is_none(), "c ends row 0");
        let t = spec.generate(Arc::new(u), 0);
        assert!(t.describe().contains("adjacent locations"));
    }

    /// The held-out family is checked only on the benchmark seeds, the only
    /// seeds it is ever generated for (the bindings refuse the rest).
    #[test]
    fn heldout_generation_is_valid_on_benchmark_seeds() {
        for (name, spec) in heldout_specs() {
            assert!(is_heldout(name));
            let u = Arc::new(spec.universe());
            for seed in SEALED_SEEDS.start..SEALED_SEEDS.start + 30 {
                let t = spec.generate(u.clone(), seed);
                assert!(t.goal & t.init != t.goal, "{name}/{seed}: goal holds");
                assert_eq!(t.init & t.forbidden, 0, "{name}/{seed}");
                let TaskSpec::BlocksHold { held, .. } = spec else {
                    unreachable!()
                };
                assert_eq!(t.constraints.len(), held);
                for c in &t.constraints {
                    let Constraint::NeverHold(x) = *c else {
                        panic!("{name}: unexpected rule {c:?}")
                    };
                    let table = u.bit(Fluent::OnTable(x));
                    assert!(t.init & table != 0 && t.goal & table != 0, "{name}/{seed}");
                }
                let plan = crate::World::new(t.clone()).shortest_plan();
                let plan = plan.unwrap_or_else(|| panic!("{name}/{seed}: unsolvable"));
                assert_solves(&t, &plan, &format!("{name}/{seed}"));
            }
        }
        assert!(registered_specs().iter().all(|(n, _)| !is_heldout(n)));
        assert!(hard_specs().iter().all(|(n, _)| !is_heldout(n)));
    }

    #[test]
    fn v0_specs_are_unchanged_by_the_new_bands() {
        let names: Vec<&str> = registered_specs().iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["Blocks3", "Blocks5", "Warehouse", "WarehouseSafe"]);
        let all: Vec<&str> = all_specs().iter().map(|(n, _)| *n).collect();
        let mut dedup = all.clone();
        dedup.sort_unstable();
        dedup.dedup();
        assert_eq!(dedup.len(), all.len(), "task names must be unique");
    }

    #[test]
    fn blocks_goal_names_every_block() {
        let spec = spec_by_name("Blocks5").unwrap();
        let u = Arc::new(spec.universe());
        let t = spec.generate(u, 7);
        assert_eq!(t.n_goals(), 5, "one on/ontable fact per block");
    }
}
