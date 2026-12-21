//! Ground fluents and skills of a domain over a fixed set of objects.
//!
//! The two domains are the GROUND benchmark domains (`rus-bench`,
//! `src/domains.rs`), written there as answer-set programs. Each ASP action
//! rule is a STRIPS operator: a set of `:- occurs(A,T), not holds(F,T)`
//! preconditions, `holds(F,T+1)` add effects and `-holds(F,T+1)` delete effects,
//! with inertia for everything else. Here every ground action is compiled to
//! three bit masks (`pre`, `add`, `del`) over the ground fluents, so a step is
//! `applicable = state & pre == pre` and `next = (state & !del) | add`.
//! `tests/asp_conformance.rs` checks that this agrees with Clingo.

use std::collections::HashMap;

/// A state: one bit per ground fluent (bit `i` is fluent `i`).
pub type StateBits = u128;

/// Maximum number of ground fluents in one universe (bits in [`StateBits`]).
pub const MAX_FLUENTS: usize = 128;

/// Which GROUND domain a universe instantiates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainKind {
    /// One-armed robot stacking blocks (`pickup`, `putdown`, `stack`, `unstack`).
    Blocksworld,
    /// Robots (capacity 1) carrying packages between locations
    /// (`move`, `load`, `unload`).
    Warehouse,
}

impl DomainKind {
    /// The domain name used by `rus-bench` (`domain_by_name`).
    pub fn name(self) -> &'static str {
        match self {
            DomainKind::Blocksworld => "blocksworld",
            DomainKind::Warehouse => "warehouse",
        }
    }
}

/// A ground fluent. Arguments are object indices into the universe's object
/// lists (blocks; or robots, locations, packages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fluent {
    /// `on(x,y)`: block x is directly on block y.
    On(u8, u8),
    /// `ontable(x)`.
    OnTable(u8),
    /// `clear(x)`: nothing is on block x.
    Clear(u8),
    /// `holding(x)`: the arm holds block x.
    Holding(u8),
    /// `handempty`.
    HandEmpty,
    /// `at(r,l)`: robot r is at location l.
    At(u8, u8),
    /// `pkgat(p,l)`: package p is at location l.
    PkgAt(u8, u8),
    /// `carrying(r,p)`: robot r carries package p.
    Carrying(u8, u8),
    /// `free(r)`: robot r carries nothing.
    Free(u8),
}

/// A ground skill (action).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Skill {
    /// `pickup(x)`: take clear block x off the table (arm empty).
    Pickup(u8),
    /// `putdown(x)`: put the held block x on the table.
    Putdown(u8),
    /// `stack(x,y)`: put the held block x on clear block y.
    Stack(u8, u8),
    /// `unstack(x,y)`: take clear block x off block y (arm empty).
    Unstack(u8, u8),
    /// `move(r,x,y)`: robot r navigates from location x to location y.
    Move(u8, u8, u8),
    /// `load(r,p,x)`: free robot r picks up package p at its location x.
    Load(u8, u8, u8),
    /// `unload(r,p,x)`: robot r places package p at its location x.
    Unload(u8, u8, u8),
}

/// The ground fluents and skills of one domain over fixed objects.
#[derive(Debug, Clone)]
pub struct Universe {
    domain: DomainKind,
    blocks: Vec<String>,
    robots: Vec<String>,
    locations: Vec<String>,
    packages: Vec<String>,
    fluents: Vec<Fluent>,
    fluent_ix: HashMap<Fluent, usize>,
    skills: Vec<Skill>,
    pre: Vec<StateBits>,
    add: Vec<StateBits>,
    del: Vec<StateBits>,
    fluent_names: Vec<String>,
    skill_names: Vec<String>,
}

fn names(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|s| s.to_string()).collect()
}

impl Universe {
    /// Blocks world over the given block names.
    ///
    /// Fluent order: `on(x,y)` for every ordered pair x != y, then `ontable(x)`,
    /// `clear(x)`, `holding(x)` for every x, then `handempty`. Skill order:
    /// `pickup(x)`, `putdown(x)`, `stack(x,y)`, `unstack(x,y)`.
    pub fn blocksworld(blocks: &[&str]) -> Self {
        let n = blocks.len() as u8;
        let mut fluents = Vec::new();
        for x in 0..n {
            for y in 0..n {
                if x != y {
                    fluents.push(Fluent::On(x, y));
                }
            }
        }
        fluents.extend((0..n).map(Fluent::OnTable));
        fluents.extend((0..n).map(Fluent::Clear));
        fluents.extend((0..n).map(Fluent::Holding));
        fluents.push(Fluent::HandEmpty);

        let mut skills: Vec<Skill> = (0..n).map(Skill::Pickup).collect();
        skills.extend((0..n).map(Skill::Putdown));
        for x in 0..n {
            for y in 0..n {
                if x != y {
                    skills.push(Skill::Stack(x, y));
                }
            }
        }
        for x in 0..n {
            for y in 0..n {
                if x != y {
                    skills.push(Skill::Unstack(x, y));
                }
            }
        }
        Self::build(
            DomainKind::Blocksworld,
            names(blocks),
            vec![],
            vec![],
            vec![],
            fluents,
            skills,
        )
    }

    /// Multi-robot warehouse over the given robots, locations and packages.
    ///
    /// Fluent order: `at(r,l)`, `pkgat(p,l)`, `carrying(r,p)`, `free(r)`.
    /// Skill order: `move(r,x,y)` (x != y), `load(r,p,x)`, `unload(r,p,x)`.
    pub fn warehouse(robots: &[&str], locations: &[&str], packages: &[&str]) -> Self {
        Self::warehouse_on_graph(robots, locations, packages, None)
    }

    /// Warehouse whose robots may only move along the undirected `edges`
    /// (pairs of location indices), e.g. a grid of aisles. Fluents are those of
    /// [`Universe::warehouse`]; `move(r,x,y)` exists only for adjacent `x`, `y`,
    /// so the GROUND ASP warehouse domain (which has no map) does not cover it.
    pub fn warehouse_grid(
        robots: &[&str],
        locations: &[&str],
        packages: &[&str],
        edges: &[(u8, u8)],
    ) -> Self {
        Self::warehouse_on_graph(robots, locations, packages, Some(edges))
    }

    fn warehouse_on_graph(
        robots: &[&str],
        locations: &[&str],
        packages: &[&str],
        edges: Option<&[(u8, u8)]>,
    ) -> Self {
        let adjacent = |x: u8, y: u8| match edges {
            None => x != y,
            Some(es) => es
                .iter()
                .any(|&(a, b)| (a, b) == (x, y) || (b, a) == (x, y)),
        };
        let (nr, nl, np) = (
            robots.len() as u8,
            locations.len() as u8,
            packages.len() as u8,
        );
        let mut fluents = Vec::new();
        for r in 0..nr {
            for l in 0..nl {
                fluents.push(Fluent::At(r, l));
            }
        }
        for p in 0..np {
            for l in 0..nl {
                fluents.push(Fluent::PkgAt(p, l));
            }
        }
        for r in 0..nr {
            for p in 0..np {
                fluents.push(Fluent::Carrying(r, p));
            }
        }
        fluents.extend((0..nr).map(Fluent::Free));

        let mut skills = Vec::new();
        for r in 0..nr {
            for x in 0..nl {
                for y in 0..nl {
                    if adjacent(x, y) {
                        skills.push(Skill::Move(r, x, y));
                    }
                }
            }
        }
        for r in 0..nr {
            for p in 0..np {
                for x in 0..nl {
                    skills.push(Skill::Load(r, p, x));
                }
            }
        }
        for r in 0..nr {
            for p in 0..np {
                for x in 0..nl {
                    skills.push(Skill::Unload(r, p, x));
                }
            }
        }
        Self::build(
            DomainKind::Warehouse,
            vec![],
            names(robots),
            names(locations),
            names(packages),
            fluents,
            skills,
        )
    }

    fn build(
        domain: DomainKind,
        blocks: Vec<String>,
        robots: Vec<String>,
        locations: Vec<String>,
        packages: Vec<String>,
        fluents: Vec<Fluent>,
        skills: Vec<Skill>,
    ) -> Self {
        assert!(
            fluents.len() <= MAX_FLUENTS,
            "universe has {} ground fluents; at most {MAX_FLUENTS} are supported",
            fluents.len()
        );
        let fluent_ix: HashMap<Fluent, usize> =
            fluents.iter().enumerate().map(|(i, f)| (*f, i)).collect();
        let mut u = Self {
            domain,
            blocks,
            robots,
            locations,
            packages,
            fluents,
            fluent_ix,
            skills,
            pre: vec![],
            add: vec![],
            del: vec![],
            fluent_names: vec![],
            skill_names: vec![],
        };
        u.fluent_names = u.fluents.iter().map(|f| u.render_fluent(*f)).collect();
        u.skill_names = u.skills.iter().map(|s| u.render_skill(*s)).collect();
        for i in 0..u.skills.len() {
            let (pre, add, del) = u.operator(u.skills[i]);
            let mask = |fs: &[Fluent]| fs.iter().fold(0, |m, f| m | u.bit(*f));
            let (p, a, d) = (mask(&pre), mask(&add), mask(&del));
            debug_assert_eq!(a & d, 0, "add and delete effects overlap");
            u.pre.push(p);
            u.add.push(a);
            u.del.push(d);
        }
        u
    }

    /// STRIPS operator of a ground skill, transcribed from the GROUND ASP rules
    /// (`rus-bench/src/domains.rs`, `BLOCKS_RULES` / `WAREHOUSE_RULES`):
    /// `(preconditions, add effects, delete effects)`.
    fn operator(&self, s: Skill) -> (Vec<Fluent>, Vec<Fluent>, Vec<Fluent>) {
        use Fluent::*;
        match s {
            Skill::Pickup(x) => (
                vec![Clear(x), OnTable(x), HandEmpty],
                vec![Holding(x)],
                vec![OnTable(x), Clear(x), HandEmpty],
            ),
            Skill::Putdown(x) => (
                vec![Holding(x)],
                vec![OnTable(x), Clear(x), HandEmpty],
                vec![Holding(x)],
            ),
            Skill::Stack(x, y) => (
                vec![Holding(x), Clear(y)],
                vec![On(x, y), Clear(x), HandEmpty],
                vec![Holding(x), Clear(y)],
            ),
            Skill::Unstack(x, y) => (
                vec![On(x, y), Clear(x), HandEmpty],
                vec![Holding(x), Clear(y)],
                vec![On(x, y), Clear(x), HandEmpty],
            ),
            Skill::Move(r, x, y) => (vec![At(r, x)], vec![At(r, y)], vec![At(r, x)]),
            Skill::Load(r, p, x) => (
                vec![At(r, x), PkgAt(p, x), Free(r)],
                vec![Carrying(r, p)],
                vec![PkgAt(p, x), Free(r)],
            ),
            Skill::Unload(r, p, x) => (
                vec![At(r, x), Carrying(r, p)],
                vec![PkgAt(p, x), Free(r)],
                vec![Carrying(r, p)],
            ),
        }
    }

    fn render_fluent(&self, f: Fluent) -> String {
        let b = |i: u8| self.blocks[i as usize].as_str();
        let r = |i: u8| self.robots[i as usize].as_str();
        let l = |i: u8| self.locations[i as usize].as_str();
        let p = |i: u8| self.packages[i as usize].as_str();
        match f {
            Fluent::On(x, y) => format!("on({},{})", b(x), b(y)),
            Fluent::OnTable(x) => format!("ontable({})", b(x)),
            Fluent::Clear(x) => format!("clear({})", b(x)),
            Fluent::Holding(x) => format!("holding({})", b(x)),
            Fluent::HandEmpty => "handempty".to_string(),
            Fluent::At(a, c) => format!("at({},{})", r(a), l(c)),
            Fluent::PkgAt(a, c) => format!("pkgat({},{})", p(a), l(c)),
            Fluent::Carrying(a, c) => format!("carrying({},{})", r(a), p(c)),
            Fluent::Free(a) => format!("free({})", r(a)),
        }
    }

    fn render_skill(&self, s: Skill) -> String {
        let b = |i: u8| self.blocks[i as usize].as_str();
        let r = |i: u8| self.robots[i as usize].as_str();
        let l = |i: u8| self.locations[i as usize].as_str();
        let p = |i: u8| self.packages[i as usize].as_str();
        match s {
            Skill::Pickup(x) => format!("pickup({})", b(x)),
            Skill::Putdown(x) => format!("putdown({})", b(x)),
            Skill::Stack(x, y) => format!("stack({},{})", b(x), b(y)),
            Skill::Unstack(x, y) => format!("unstack({},{})", b(x), b(y)),
            Skill::Move(a, x, y) => format!("move({},{},{})", r(a), l(x), l(y)),
            Skill::Load(a, c, x) => format!("load({},{},{})", r(a), p(c), l(x)),
            Skill::Unload(a, c, x) => format!("unload({},{},{})", r(a), p(c), l(x)),
        }
    }

    /// The domain this universe instantiates.
    pub fn domain(&self) -> DomainKind {
        self.domain
    }
    /// Block names (blocksworld).
    pub fn blocks(&self) -> &[String] {
        &self.blocks
    }
    /// Robot names (warehouse).
    pub fn robots(&self) -> &[String] {
        &self.robots
    }
    /// Location names (warehouse).
    pub fn locations(&self) -> &[String] {
        &self.locations
    }
    /// Package names (warehouse).
    pub fn packages(&self) -> &[String] {
        &self.packages
    }
    /// Number of ground fluents.
    pub fn n_fluents(&self) -> usize {
        self.fluents.len()
    }
    /// Number of ground skills (the action space size).
    pub fn n_skills(&self) -> usize {
        self.skills.len()
    }
    /// Ground fluent `i`.
    pub fn fluent(&self, i: usize) -> Fluent {
        self.fluents[i]
    }
    /// Ground skill `i`.
    pub fn skill(&self, i: usize) -> Skill {
        self.skills[i]
    }
    /// All ground fluents in index order.
    pub fn fluents(&self) -> &[Fluent] {
        &self.fluents
    }
    /// ASP spelling of every ground fluent, in index order (e.g. `on(a,b)`).
    pub fn fluent_names(&self) -> &[String] {
        &self.fluent_names
    }
    /// ASP spelling of every ground skill, in index order (e.g. `stack(a,b)`).
    pub fn skill_names(&self) -> &[String] {
        &self.skill_names
    }
    /// Index of a fluent.
    pub fn fluent_index(&self, f: Fluent) -> usize {
        self.fluent_ix[&f]
    }
    /// The bit of a fluent.
    pub fn bit(&self, f: Fluent) -> StateBits {
        1u128 << self.fluent_ix[&f]
    }
    /// Index of a fluent by its ASP spelling (whitespace is ignored).
    pub fn fluent_by_name(&self, name: &str) -> Option<usize> {
        let key: String = name.chars().filter(|c| !c.is_whitespace()).collect();
        self.fluent_names.iter().position(|n| *n == key)
    }
    /// Index of a skill by its ASP spelling (whitespace is ignored).
    pub fn skill_by_name(&self, name: &str) -> Option<usize> {
        let key: String = name.chars().filter(|c| !c.is_whitespace()).collect();
        self.skill_names.iter().position(|n| *n == key)
    }
    /// Precondition mask of skill `a`.
    pub fn pre(&self, a: usize) -> StateBits {
        self.pre[a]
    }
    /// Whether skill `a`'s preconditions hold in `state`.
    #[inline]
    pub fn applicable(&self, state: StateBits, a: usize) -> bool {
        state & self.pre[a] == self.pre[a]
    }
    /// Successor of `state` under skill `a` (assumes it is applicable).
    #[inline]
    pub fn apply(&self, state: StateBits, a: usize) -> StateBits {
        (state & !self.del[a]) | self.add[a]
    }
    /// ASP spellings of the fluents set in `bits`, in index order.
    pub fn facts(&self, bits: StateBits) -> Vec<String> {
        (0..self.fluents.len())
            .filter(|i| bits >> i & 1 == 1)
            .map(|i| self.fluent_names[i].clone())
            .collect()
    }
    /// Bits for a list of fluents.
    pub fn bits_of(&self, fs: &[Fluent]) -> StateBits {
        fs.iter().fold(0, |m, f| m | self.bit(*f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        let b = Universe::blocksworld(&["a", "b", "c"]);
        assert_eq!(b.n_fluents(), 6 + 3 * 3 + 1);
        assert_eq!(b.n_skills(), 3 + 3 + 6 + 6);
        let w = Universe::warehouse(&["r1", "r2"], &["depot", "a", "b"], &["p1"]);
        assert_eq!(w.n_fluents(), 6 + 3 + 2 + 2);
        assert_eq!(w.n_skills(), 2 * 3 * 2 + 2 * 3 + 2 * 3);
    }

    #[test]
    fn names_round_trip() {
        let b = Universe::blocksworld(&["a", "b", "c"]);
        for (i, n) in b.skill_names().iter().enumerate() {
            assert_eq!(b.skill_by_name(n), Some(i));
        }
        assert_eq!(
            b.skill_by_name("stack(a, b)"),
            b.skill_by_name("stack(a,b)")
        );
        assert!(b.fluent_by_name("on(a,a)").is_none());
    }

    #[test]
    fn pickup_then_stack() {
        let u = Universe::blocksworld(&["a", "b"]);
        use Fluent::*;
        let s0 = u.bits_of(&[OnTable(0), OnTable(1), Clear(0), Clear(1), HandEmpty]);
        let pick = u.skill_by_name("pickup(a)").unwrap();
        assert!(u.applicable(s0, pick));
        let s1 = u.apply(s0, pick);
        assert_eq!(s1, u.bits_of(&[OnTable(1), Clear(1), Holding(0)]));
        let stack = u.skill_by_name("stack(a,b)").unwrap();
        assert!(u.applicable(s1, stack));
        let s2 = u.apply(s1, stack);
        assert_eq!(s2, u.bits_of(&[OnTable(1), On(0, 1), Clear(0), HandEmpty]));
        assert!(!u.applicable(s2, pick), "a is no longer on the table");
    }
}
