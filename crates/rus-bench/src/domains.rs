//! Domain registry. Domains are authored as raw expert ASP (proper variables)
//! with structured `fluents`/`actions`/`types` populated for grounding checks
//! and LLM vocabulary. See [`rus_asp::Domain`].

use rus_asp::{Action, Domain, Fluent, TypeDef};

/// Look up a domain by name.
pub fn domain_by_name(name: &str) -> Option<Domain> {
    match name {
        "blocksworld" => Some(blocksworld()),
        "warehouse" => Some(warehouse()),
        _ => None,
    }
}

/// All registered domain names.
pub fn domain_names() -> Vec<&'static str> {
    vec!["blocksworld", "warehouse"]
}

const BLOCKS_RULES: &str = r#"
% Blocks-world action rules (object-quantified).
action(pickup(X)) :- block(X).
action(putdown(X)) :- block(X).
action(stack(X,Y)) :- block(X), block(Y), X != Y.
action(unstack(X,Y)) :- block(X), block(Y), X != Y.

% one action per step
:- occurs(A, T), occurs(B, T), A != B.

:- occurs(pickup(X), T), not holds(clear(X), T).
:- occurs(pickup(X), T), not holds(ontable(X), T).
:- occurs(pickup(X), T), not holds(handempty, T).
holds(holding(X), T+1) :- occurs(pickup(X), T).
-holds(ontable(X), T+1) :- occurs(pickup(X), T).
-holds(clear(X), T+1) :- occurs(pickup(X), T).
-holds(handempty, T+1) :- occurs(pickup(X), T).

:- occurs(putdown(X), T), not holds(holding(X), T).
holds(ontable(X), T+1) :- occurs(putdown(X), T).
holds(clear(X), T+1) :- occurs(putdown(X), T).
holds(handempty, T+1) :- occurs(putdown(X), T).
-holds(holding(X), T+1) :- occurs(putdown(X), T).

:- occurs(stack(X,Y), T), not holds(holding(X), T).
:- occurs(stack(X,Y), T), not holds(clear(Y), T).
holds(on(X,Y), T+1) :- occurs(stack(X,Y), T).
holds(clear(X), T+1) :- occurs(stack(X,Y), T).
holds(handempty, T+1) :- occurs(stack(X,Y), T).
-holds(holding(X), T+1) :- occurs(stack(X,Y), T).
-holds(clear(Y), T+1) :- occurs(stack(X,Y), T).

:- occurs(unstack(X,Y), T), not holds(on(X,Y), T).
:- occurs(unstack(X,Y), T), not holds(clear(X), T).
:- occurs(unstack(X,Y), T), not holds(handempty, T).
holds(holding(X), T+1) :- occurs(unstack(X,Y), T).
holds(clear(Y), T+1) :- occurs(unstack(X,Y), T).
-holds(on(X,Y), T+1) :- occurs(unstack(X,Y), T).
-holds(clear(X), T+1) :- occurs(unstack(X,Y), T).
-holds(handempty, T+1) :- occurs(unstack(X,Y), T).
"#;

const WAREHOUSE_RULES: &str = r#"
% Multi-robot warehouse: robots (capacity 1) carry packages between locations.
% Robots may act concurrently, but each robot takes at most one action per step.
actor(move(R,X,Y), R)   :- robot(R), location(X), location(Y), X != Y.
actor(load(R,P,X), R)   :- robot(R), package(P), location(X).
actor(unload(R,P,X), R) :- robot(R), package(P), location(X).
action(A) :- actor(A, _).
:- occurs(A1,T), occurs(A2,T), actor(A1,R), actor(A2,R), A1 < A2.

:- occurs(move(R,X,Y), T), not holds(at(R,X), T).
holds(at(R,Y), T+1)  :- occurs(move(R,X,Y), T).
-holds(at(R,X), T+1) :- occurs(move(R,X,Y), T).

:- occurs(load(R,P,X), T), not holds(at(R,X), T).
:- occurs(load(R,P,X), T), not holds(pkgat(P,X), T).
:- occurs(load(R,P,X), T), not holds(free(R), T).
holds(carrying(R,P), T+1) :- occurs(load(R,P,X), T).
-holds(pkgat(P,X), T+1)   :- occurs(load(R,P,X), T).
-holds(free(R), T+1)      :- occurs(load(R,P,X), T).

:- occurs(unload(R,P,X), T), not holds(at(R,X), T).
:- occurs(unload(R,P,X), T), not holds(carrying(R,P), T).
holds(pkgat(P,X), T+1)     :- occurs(unload(R,P,X), T).
holds(free(R), T+1)        :- occurs(unload(R,P,X), T).
-holds(carrying(R,P), T+1) :- occurs(unload(R,P,X), T).
% NOTE: objective is makespan only (set by the encoder). An idle robot may take
% spurious moves that don't extend makespan, so action-count is not minimized;
% compare plan quality by makespan, not raw action count. Adding a count term
% slows the anytime solve materially, so it is intentionally omitted.
"#;

/// Multi-robot warehouse logistics: the expressive-constraint regime (capacity,
/// coordination, multi-agent concurrency) where LLM-direct planners degrade.
pub fn warehouse() -> Domain {
    Domain::new("warehouse")
        .with_description(
            "Multi-robot warehouse. Robots move between locations and carry packages \
             (each robot carries at most one package at a time). Robots can act in parallel.",
        )
        .with_type(TypeDef::new("robot"))
        .with_type(TypeDef::new("location"))
        .with_type(TypeDef::new("package"))
        .with_fluent(
            Fluent::new("at")
                .with_parameter("r", "robot")
                .with_parameter("l", "location")
                .with_description("robot r is at location l"),
        )
        .with_fluent(
            Fluent::new("pkgat")
                .with_parameter("p", "package")
                .with_parameter("l", "location")
                .with_description("package p is at location l"),
        )
        .with_fluent(
            Fluent::new("carrying")
                .with_parameter("r", "robot")
                .with_parameter("p", "package")
                .with_description("robot r is carrying package p"),
        )
        .with_fluent(
            Fluent::new("free")
                .with_parameter("r", "robot")
                .with_description("robot r is carrying nothing"),
        )
        .with_action(
            Action::new("move")
                .with_parameter("r", "robot")
                .with_parameter("x", "location")
                .with_parameter("y", "location")
                .with_description("robot r moves from location x to location y"),
        )
        .with_action(
            Action::new("load")
                .with_parameter("r", "robot")
                .with_parameter("p", "package")
                .with_parameter("x", "location")
                .with_description("robot r (free) picks up package p at its location x"),
        )
        .with_action(
            Action::new("unload")
                .with_parameter("r", "robot")
                .with_parameter("p", "package")
                .with_parameter("x", "location")
                .with_description("robot r drops package p at location x"),
        )
        .with_raw_asp(WAREHOUSE_RULES)
}

/// The classic blocks world: a one-armed robot stacking blocks on a table.
pub fn blocksworld() -> Domain {
    Domain::new("blocksworld")
        .with_description("Blocks world: a one-armed robot stacks and unstacks blocks on a table.")
        .with_type(TypeDef::new("block"))
        .with_fluent(
            Fluent::new("on")
                .with_parameter("x", "block")
                .with_parameter("y", "block")
                .with_description("block x is directly on block y"),
        )
        .with_fluent(
            Fluent::new("ontable")
                .with_parameter("x", "block")
                .with_description("block x is on the table"),
        )
        .with_fluent(
            Fluent::new("clear")
                .with_parameter("x", "block")
                .with_description("nothing is on block x"),
        )
        .with_fluent(
            Fluent::new("holding")
                .with_parameter("x", "block")
                .with_description("the arm is holding block x"),
        )
        .with_fluent(Fluent::new("handempty").with_description("the arm holds nothing"))
        .with_action(
            Action::new("pickup")
                .with_parameter("x", "block")
                .with_description("pick a clear block up off the table (arm must be empty)"),
        )
        .with_action(
            Action::new("putdown")
                .with_parameter("x", "block")
                .with_description("put the held block down on the table"),
        )
        .with_action(
            Action::new("stack")
                .with_parameter("x", "block")
                .with_parameter("y", "block")
                .with_description("place the held block x onto clear block y"),
        )
        .with_action(
            Action::new("unstack")
                .with_parameter("x", "block")
                .with_parameter("y", "block")
                .with_description("pick block x up off block y (x must be clear)"),
        )
        .with_raw_asp(BLOCKS_RULES)
}
