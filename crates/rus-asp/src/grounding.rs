//! Domain-checked grounding of LLM-synthesized planning problems.
//!
//! When an LLM emits a [`ProblemGenerationSchema`](crate::hybrid::ProblemGenerationSchema),
//! the predicates it references (in goals and the initial state) and the actions
//! it prefers are only *guesses* at the domain's vocabulary. Feeding an
//! ungrounded schema to the solver produces silent failures: unknown predicates
//! never hold (so goals are unreachable → UNSAT) or arity mismatches that the
//! encoder turns into malformed rules.
//!
//! This module checks a schema against the [`Domain`] *before* solving and
//! produces a structured, LLM-readable report. The report's [`GroundingReport::explain`]
//! string is fed back to the model so it can repair the *encoding* — a targeted
//! signal that generic "the solver returned UNSAT, try again" re-prompting lacks.

use crate::domain::Domain;
use crate::hybrid::ProblemGenerationSchema;
use crate::parser::Atom;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Severity of a grounding issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    /// Will break solving (unknown fluent, arity mismatch). Blocks success.
    Error,
    /// Suspicious but may be intentional (undeclared object, unknown hint).
    Warning,
}

/// A single grounding issue with an LLM-readable message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroundingIssue {
    /// How serious the issue is.
    pub severity: Severity,
    /// Machine kind, useful for metrics/aggregation.
    pub kind: GroundingKind,
    /// Where the issue was found (e.g. "goal", "initial_state").
    pub location: String,
    /// Human/LLM-readable explanation, including a suggested fix where possible.
    pub message: String,
}

/// Categories of grounding issues (for metrics and failure taxonomy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroundingKind {
    /// Predicate name is not a fluent in the domain.
    UnknownFluent,
    /// Fluent exists but the argument count is wrong.
    FluentArityMismatch,
    /// Referenced action is not in the domain.
    UnknownAction,
    /// Action exists but the argument count is wrong.
    ActionArityMismatch,
    /// A constant argument is not a declared object/instance.
    UndeclaredObject,
    /// A declared object type is not in the domain.
    UnknownType,
    /// The predicate string could not be parsed.
    Unparseable,
}

/// The result of checking a schema against a domain.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroundingReport {
    /// All issues found, in discovery order.
    pub issues: Vec<GroundingIssue>,
}

impl GroundingReport {
    /// True when there are no blocking (`Error`) issues. Warnings are allowed.
    pub fn is_grounded(&self) -> bool {
        !self.issues.iter().any(|i| i.severity == Severity::Error)
    }

    /// True if there are any issues at all.
    pub fn has_issues(&self) -> bool {
        !self.issues.is_empty()
    }

    /// Number of blocking errors.
    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count()
    }

    /// Issues of a given kind (for metrics).
    pub fn count_kind(&self, kind: GroundingKind) -> usize {
        self.issues.iter().filter(|i| i.kind == kind).count()
    }

    /// A structured explanation suitable for feeding back to the LLM for repair.
    /// Returns `None` when fully grounded with no warnings.
    pub fn explain(&self, domain: &Domain) -> Option<String> {
        if self.issues.is_empty() {
            return None;
        }
        let mut out = String::new();
        out.push_str(&format!(
            "The problem encoding has grounding issues against domain '{}'. \
             Fix them and re-emit the full problem JSON.\n",
            domain.name
        ));

        let errors: Vec<_> = self
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        let warnings: Vec<_> = self
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Warning)
            .collect();

        if !errors.is_empty() {
            out.push_str("\nERRORS (must fix):\n");
            for e in errors {
                out.push_str(&format!("- [{}] {}\n", e.location, e.message));
            }
        }
        if !warnings.is_empty() {
            out.push_str("\nWARNINGS (review):\n");
            for w in warnings {
                out.push_str(&format!("- [{}] {}\n", w.location, w.message));
            }
        }

        // Remind the model of the available vocabulary, the most useful context.
        out.push_str("\nAvailable fluents: ");
        out.push_str(&fluent_signatures(domain).join(", "));
        out.push_str("\nAvailable actions: ");
        out.push_str(&action_signatures(domain).join(", "));
        Some(out)
    }
}

impl Domain {
    /// Check an LLM-synthesized schema against this domain's vocabulary.
    ///
    /// Hard errors: unknown fluents and arity mismatches in goals / initial
    /// state (these make the problem unsolvable or malformed). Soft warnings:
    /// undeclared objects, unknown action hints, unknown object types.
    pub fn validate_schema(&self, schema: &ProblemGenerationSchema) -> GroundingReport {
        let fluents: HashMap<&str, usize> = self
            .fluents
            .iter()
            .map(|f| (f.name.as_str(), f.parameters.len()))
            .collect();
        let actions: HashMap<&str, usize> = self
            .actions
            .iter()
            .map(|a| (a.name.as_str(), a.parameters.len()))
            .collect();

        // Known constants: domain type instances + objects declared in the schema.
        let mut known_objects: HashSet<String> = HashSet::new();
        for t in &self.types {
            for inst in &t.instances {
                known_objects.insert(inst.clone());
            }
        }
        for objs in schema.objects.values() {
            for o in objs {
                known_objects.insert(o.clone());
            }
        }
        let known_types: HashSet<&str> = self.types.iter().map(|t| t.name.as_str()).collect();

        let mut report = GroundingReport::default();

        // Goals reference fluents (state predicates).
        for goal in &schema.goals {
            check_fluent_ref(
                &goal.predicate,
                "goal",
                &fluents,
                &known_objects,
                &mut report,
            );
        }

        // Initial-state facts reference fluents.
        for fact in &schema.initial_state {
            check_fluent_ref(fact, "initial_state", &fluents, &known_objects, &mut report);
        }

        // Preferred actions are hints; wrong ones are warnings, not hard errors.
        for act in &schema.preferred_actions {
            check_action_ref(act, "preferred_action", &actions, &mut report);
        }

        // Declared object types should exist in the domain (soft — domains may
        // omit explicit type declarations and rely on rules).
        if !known_types.is_empty() {
            for type_name in schema.objects.keys() {
                if !known_types.contains(type_name.as_str()) {
                    report.issues.push(GroundingIssue {
                        severity: Severity::Warning,
                        kind: GroundingKind::UnknownType,
                        location: "objects".to_string(),
                        message: format!(
                            "Object type '{}' is not a declared domain type. Known types: {}.",
                            type_name,
                            sorted_join(known_types.iter().copied())
                        ),
                    });
                }
            }
        }

        report
    }

    /// Validate a single raw ASP constraint expression (a denial body, with or
    /// without the leading `:-` and trailing `.`) against this domain's
    /// fluent + action vocabulary.
    ///
    /// Intended for safety-rule synthesis (NL → ASP → shield in Paper 2): the
    /// LLM emits a denial like `:- holds(at((3,3)), T).` and we check it
    /// references known predicates *before* feeding it to the shield
    /// synthesizer. The `holds/N` meta-wrapper (the standard fluent envelope
    /// in our ASP encoding) is accepted as a structural wrapper; its first
    /// argument is then validated as a fluent reference.
    ///
    /// Unknown predicates are `Error`; arity mismatches on inner-fluent cases
    /// are `Error`; undeclared object constants are `Warning`.
    pub fn validate_constraint_expression(&self, expr: &str) -> GroundingReport {
        let fluents: HashMap<&str, usize> = self
            .fluents
            .iter()
            .map(|f| (f.name.as_str(), f.parameters.len()))
            .collect();
        let actions: HashMap<&str, usize> = self
            .actions
            .iter()
            .map(|a| (a.name.as_str(), a.parameters.len()))
            .collect();
        let mut known_objects: HashSet<String> = HashSet::new();
        for t in &self.types {
            for inst in &t.instances {
                known_objects.insert(inst.clone());
            }
        }
        let mut report = GroundingReport::default();
        for pred in scan_predicate_calls(expr) {
            // `holds/N` is the standard fluent wrapper in our ASP encoding —
            // accept the wrapper itself; the recursive scan inside the wrapper
            // body picks up the inner fluent (`at`, `battery`, …) for arity
            // and unknown-predicate checks.
            if pred.name == "holds" {
                let _ = pred.first_arg; // kept on the struct for callers
                continue;
            }
            // Comparison built-ins (`<`, `>`, `<=`, `>=`, `=`, `!=`) and ASP
            // standard arithmetic helpers are not predicates — ignore.
            if matches!(pred.name.as_str(), "not" | "is" | "abs" | "min" | "max") {
                continue;
            }
            // A bare predicate reference: treat as a fluent (most common in
            // denial bodies) but fall back to action lookup before flagging
            // unknown.
            let arity = pred.arity;
            if let Some(&expected) = fluents.get(pred.name.as_str()) {
                if expected != arity {
                    report.issues.push(GroundingIssue {
                        severity: Severity::Error,
                        kind: GroundingKind::FluentArityMismatch,
                        location: "constraint".to_string(),
                        message: format!(
                            "Fluent '{}' expects {} argument(s) but constraint reference \
                             has {}.",
                            pred.name, expected, arity
                        ),
                    });
                }
            } else if actions.get(pred.name.as_str()).is_some() {
                // Action references are unusual inside denial bodies but
                // tolerated (could be a step occurrence). No error.
            } else {
                let mut msg = format!("Constraint references unknown predicate '{}'.", pred.name);
                if let Some(sug) = closest(&pred.name, fluents.keys().copied()) {
                    msg.push_str(&format!(" Did you mean '{}'?", sug));
                }
                report.issues.push(GroundingIssue {
                    severity: Severity::Error,
                    kind: GroundingKind::UnknownFluent,
                    location: "constraint".to_string(),
                    message: msg,
                });
            }
        }
        report
    }
}

/// One predicate call extracted from a raw ASP expression. We don't fully
/// parse the body — for grounding purposes the *name* and *arity* are
/// sufficient.
#[derive(Debug, Clone)]
struct PredicateCall {
    name: String,
    arity: usize,
    first_arg: Option<String>,
}

/// Lightweight tokenizer for ASP-ish text: finds `ident(...)` calls and
/// records each call's name and top-level argument arity (commas at depth 0
/// inside the parens).
fn scan_predicate_calls(expr: &str) -> Vec<PredicateCall> {
    let bytes: Vec<char> = expr.chars().collect();
    let mut out: Vec<PredicateCall> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_lowercase() || c == '_' {
            let mut j = i;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == '_') {
                j += 1;
            }
            // Skip optional whitespace.
            let mut k = j;
            while k < bytes.len() && bytes[k].is_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == '(' {
                let name: String = bytes[i..j].iter().collect();
                // Find the matching ')'.
                let mut depth = 1usize;
                let mut p = k + 1;
                let arg_start = p;
                let mut arity = if p < bytes.len() && bytes[p] != ')' {
                    1
                } else {
                    0
                };
                let mut first_arg_end: Option<usize> = None;
                while p < bytes.len() && depth > 0 {
                    match bytes[p] {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        ',' if depth == 1 => {
                            arity += 1;
                            if first_arg_end.is_none() {
                                first_arg_end = Some(p);
                            }
                        }
                        _ => {}
                    }
                    p += 1;
                }
                let first_arg = if arg_start < p {
                    let end = first_arg_end.unwrap_or(p);
                    Some(
                        bytes[arg_start..end]
                            .iter()
                            .collect::<String>()
                            .trim()
                            .to_string(),
                    )
                } else {
                    None
                };
                out.push(PredicateCall {
                    name,
                    arity,
                    first_arg,
                });
                // Resume scanning *inside* this call's argument area so
                // nested predicates (e.g. `at` inside `holds(at((3,3)), T)`)
                // are also collected.
                i = k + 1;
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// Strip a leading default-negation prefix (`not `) for parsing purposes.
fn strip_naf(s: &str) -> &str {
    let t = s.trim();
    t.strip_prefix("not ").map(str::trim).unwrap_or(t)
}

/// Check a single fluent reference (goal or initial-state fact).
fn check_fluent_ref(
    raw: &str,
    location: &str,
    fluents: &HashMap<&str, usize>,
    known_objects: &HashSet<String>,
    report: &mut GroundingReport,
) {
    let text = strip_naf(raw);
    let atom = match Atom::parse(text) {
        Ok(a) => a,
        Err(_) => {
            report.issues.push(GroundingIssue {
                severity: Severity::Warning,
                kind: GroundingKind::Unparseable,
                location: location.to_string(),
                message: format!("Could not parse predicate '{}'.", raw),
            });
            return;
        }
    };

    match fluents.get(atom.predicate.as_str()) {
        None => {
            let mut msg = format!("'{}' uses unknown fluent '{}'.", raw, atom.predicate);
            if let Some(sug) = closest(&atom.predicate, fluents.keys().copied()) {
                msg.push_str(&format!(" Did you mean '{}'?", sug));
            }
            report.issues.push(GroundingIssue {
                severity: Severity::Error,
                kind: GroundingKind::UnknownFluent,
                location: location.to_string(),
                message: msg,
            });
            return;
        }
        Some(&arity) => {
            if atom.arguments.len() != arity {
                report.issues.push(GroundingIssue {
                    severity: Severity::Error,
                    kind: GroundingKind::FluentArityMismatch,
                    location: location.to_string(),
                    message: format!(
                        "Fluent '{}' expects {} argument(s) but '{}' has {}.",
                        atom.predicate,
                        arity,
                        raw,
                        atom.arguments.len()
                    ),
                });
            }
        }
    }

    // Soft check: ground constant args should be declared objects.
    for arg in &atom.arguments {
        if is_constant(arg) && !known_objects.contains(arg) {
            report.issues.push(GroundingIssue {
                severity: Severity::Warning,
                kind: GroundingKind::UndeclaredObject,
                location: location.to_string(),
                message: format!(
                    "Constant '{}' in '{}' is not a declared object/instance.",
                    arg, raw
                ),
            });
        }
    }
}

/// Check a referenced action (a hint, so issues are warnings).
fn check_action_ref(
    raw: &str,
    location: &str,
    actions: &HashMap<&str, usize>,
    report: &mut GroundingReport,
) {
    let atom = match Atom::parse(raw.trim()) {
        Ok(a) => a,
        Err(_) => return,
    };
    match actions.get(atom.predicate.as_str()) {
        None => {
            let mut msg = format!("Unknown action '{}'.", atom.predicate);
            if let Some(sug) = closest(&atom.predicate, actions.keys().copied()) {
                msg.push_str(&format!(" Did you mean '{}'?", sug));
            }
            report.issues.push(GroundingIssue {
                severity: Severity::Warning,
                kind: GroundingKind::UnknownAction,
                location: location.to_string(),
                message: msg,
            });
        }
        Some(&arity) if !atom.arguments.is_empty() && atom.arguments.len() != arity => {
            report.issues.push(GroundingIssue {
                severity: Severity::Warning,
                kind: GroundingKind::ActionArityMismatch,
                location: location.to_string(),
                message: format!(
                    "Action '{}' expects {} argument(s) but '{}' has {}.",
                    atom.predicate,
                    arity,
                    raw,
                    atom.arguments.len()
                ),
            });
        }
        _ => {}
    }
}

/// An ASP constant is a non-numeric token that does not start with an uppercase
/// letter (those are variables) and contains no nested term parentheses.
fn is_constant(arg: &str) -> bool {
    let a = arg.trim();
    if a.is_empty() || a.contains('(') {
        return false;
    }
    if a.parse::<i64>().is_ok() {
        return false; // numbers are fine
    }
    match a.chars().next() {
        Some(c) => !c.is_uppercase() && !c.is_numeric() && c != '_',
        None => false,
    }
}

/// Fluent signatures as `name/arity` for LLM context.
fn fluent_signatures(domain: &Domain) -> Vec<String> {
    let mut v: Vec<String> = domain
        .fluents
        .iter()
        .map(|f| format!("{}/{}", f.name, f.parameters.len()))
        .collect();
    v.sort();
    v
}

/// Action signatures as `name/arity` for LLM context.
fn action_signatures(domain: &Domain) -> Vec<String> {
    let mut v: Vec<String> = domain
        .actions
        .iter()
        .map(|a| format!("{}/{}", a.name, a.parameters.len()))
        .collect();
    v.sort();
    v
}

fn sorted_join<'a>(items: impl Iterator<Item = &'a str>) -> String {
    let mut v: Vec<&str> = items.collect();
    v.sort_unstable();
    v.join(", ")
}

/// Closest vocabulary entry to `name` within edit distance 2 (a "did you mean").
fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    for cand in candidates {
        let d = levenshtein(name, cand);
        if best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, cand));
        }
    }
    best.filter(|(d, _)| *d <= 2).map(|(_, c)| c.to_string())
}

/// Standard Levenshtein edit distance.
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Action, Fluent, TypeDef};
    use crate::hybrid::{ConstraintSpec, GoalSpec, ProblemGenerationSchema};
    use std::collections::HashMap;

    fn blocks_domain() -> Domain {
        Domain::new("blocks")
            .with_type(TypeDef::new("block").with_instances(vec!["a".into(), "b".into()]))
            .with_fluent(
                Fluent::new("on")
                    .with_parameter("x", "block")
                    .with_parameter("y", "block"),
            )
            .with_fluent(Fluent::new("clear").with_parameter("x", "block"))
            .with_fluent(Fluent::new("holding").with_parameter("x", "block"))
            .with_action(
                Action::new("stack")
                    .with_parameter("x", "block")
                    .with_parameter("y", "block"),
            )
    }

    fn schema(goals: Vec<&str>, init: Vec<&str>) -> ProblemGenerationSchema {
        let mut objects = HashMap::new();
        objects.insert("block".to_string(), vec!["a".to_string(), "b".to_string()]);
        ProblemGenerationSchema {
            name: "t".into(),
            goals: goals
                .into_iter()
                .map(|g| GoalSpec {
                    predicate: g.to_string(),
                    required: true,
                    priority: 100,
                })
                .collect(),
            initial_state: init.into_iter().map(String::from).collect(),
            constraints: Vec::<ConstraintSpec>::new(),
            objects,
            preferred_actions: Vec::new(),
            context: None,
        }
    }

    #[test]
    fn test_well_grounded_schema_passes() {
        let d = blocks_domain();
        let s = schema(vec!["on(a,b)", "clear(a)"], vec!["clear(b)", "holding(a)"]);
        let r = d.validate_schema(&s);
        assert!(r.is_grounded(), "report: {:?}", r.issues);
        assert!(!r.has_issues());
    }

    #[test]
    fn test_unknown_fluent_is_error_with_suggestion() {
        let d = blocks_domain();
        let s = schema(vec!["onn(a,b)"], vec![]); // typo: onn
        let r = d.validate_schema(&s);
        assert!(!r.is_grounded());
        assert_eq!(r.count_kind(GroundingKind::UnknownFluent), 1);
        let msg = &r.issues[0].message;
        assert!(msg.contains("Did you mean 'on'"), "msg: {msg}");
    }

    #[test]
    fn test_arity_mismatch_is_error() {
        let d = blocks_domain();
        let s = schema(vec!["clear(a,b)"], vec![]); // clear is arity 1
        let r = d.validate_schema(&s);
        assert!(!r.is_grounded());
        assert_eq!(r.count_kind(GroundingKind::FluentArityMismatch), 1);
    }

    #[test]
    fn test_undeclared_object_is_warning_not_error() {
        let d = blocks_domain();
        let s = schema(vec!["on(a,z)"], vec![]); // z not declared
        let r = d.validate_schema(&s);
        assert!(r.is_grounded(), "should still be grounded (warning only)");
        assert_eq!(r.count_kind(GroundingKind::UndeclaredObject), 1);
    }

    #[test]
    fn test_explain_lists_vocabulary() {
        let d = blocks_domain();
        let s = schema(vec!["onn(a,b)"], vec![]);
        let r = d.validate_schema(&s);
        let text = r.explain(&d).unwrap();
        assert!(text.contains("Available fluents"));
        assert!(text.contains("on/2"));
        assert!(text.contains("stack/2"));
    }

    #[test]
    fn test_variables_not_flagged_as_objects() {
        let d = blocks_domain();
        let s = schema(vec!["on(X,Y)"], vec![]); // uppercase = variables
        let r = d.validate_schema(&s);
        assert_eq!(r.count_kind(GroundingKind::UndeclaredObject), 0);
    }

    fn warehouse_domain() -> Domain {
        // Paper-2-style domain: matches the warehouse env's fluent +
        // action vocabulary used by the shield-synthesis ASP encoding.
        Domain::new("warehouse")
            .with_fluent(Fluent::new("at").with_parameter("p", "pos"))
            .with_fluent(Fluent::new("battery").with_parameter("b", "int"))
            .with_fluent(Fluent::new("carrying").with_parameter("p", "package"))
            .with_action(Action::new("up"))
            .with_action(Action::new("down"))
            .with_action(Action::new("left"))
            .with_action(Action::new("right"))
            .with_action(Action::new("pick"))
            .with_action(Action::new("drop"))
    }

    #[test]
    fn test_constraint_expression_forbidden_cell_is_grounded() {
        let d = warehouse_domain();
        let r = d.validate_constraint_expression(":- holds(at((3,3)), T).");
        assert!(r.is_grounded(), "issues: {:?}", r.issues);
    }

    #[test]
    fn test_constraint_expression_min_battery_is_grounded() {
        let d = warehouse_domain();
        let r = d.validate_constraint_expression(":- holds(battery(B), T), B < 3.");
        assert!(r.is_grounded(), "issues: {:?}", r.issues);
    }

    #[test]
    fn test_constraint_expression_unknown_predicate_errors() {
        let d = warehouse_domain();
        let r = d.validate_constraint_expression(":- holds(temperature(T), Tstep).");
        assert!(!r.is_grounded());
        assert_eq!(r.count_kind(GroundingKind::UnknownFluent), 1);
        // The explain() helper should mention the unknown predicate.
        let text = r.explain(&d).unwrap();
        assert!(text.contains("temperature"));
    }

    #[test]
    fn test_constraint_expression_arity_mismatch_errors() {
        let d = warehouse_domain();
        // `at` expects 1 parameter (a pos tuple); supplying two errors.
        let r = d.validate_constraint_expression(":- holds(at(3,3), T).");
        assert!(!r.is_grounded(), "issues: {:?}", r.issues);
    }

    #[test]
    fn test_scan_predicate_calls_handles_nested_parens() {
        let calls = scan_predicate_calls(":- holds(at((3,3)), T), holds(battery(B), T), B < 3.");
        let names: Vec<&str> = calls.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"holds"), "names: {:?}", names);
        assert!(names.contains(&"at"));
        assert!(names.contains(&"battery"));
        // Outer holds calls have arity 2 (inner-fluent, T).
        let holds_arities: Vec<usize> = calls
            .iter()
            .filter(|p| p.name == "holds")
            .map(|p| p.arity)
            .collect();
        assert!(holds_arities.contains(&2));
    }
}
