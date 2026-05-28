//! Lift LLM-emitted ASP denial bodies into a `WarehouseConfig` patch
//! (Paper 2 §3.5).
//!
//! Phase D in the Paper 2 expansion plan is *not* a general ASP-in-Rust
//! interpreter — that is genuinely future work. Instead this module recognises
//! a small, well-defined **template set** that covers the safety-rule shapes
//! the paper's worked example actually uses:
//!
//! | Template            | Example ASP                                   |
//! |---------------------|-----------------------------------------------|
//! | forbidden cell      | `:- holds(at((X,Y)), T).`                     |
//! | min battery         | `:- holds(battery(B), T), B < N.`             |
//! | forbidden carry pair| `:- holds(carrying(P1), T), holds(carrying(P2), T).` |
//!
//! Constraints that don't match a template return
//! [`UnsupportedTemplate`] — this is *deliberately* noisy so the paper's
//! honest-limitations note is the visible failure mode rather than silent
//! drop.
//!
//! The matcher is intentionally a regex/scan, not a parser. The synthesizer
//! ([`rus_neuroplan::SafetyConstraintSynthesizer`]) is prompted to produce
//! exactly these template shapes, and the validator
//! ([`rus_asp::Domain::validate_constraint_expression`]) catches vocabulary
//! drift upstream.

use crate::warehouse::WarehouseConfig;
use regex::Regex;
use std::collections::HashSet;

/// Differences a recognised NL-derived rule contributes to a base
/// `WarehouseConfig`. The caller combines several patches into one config and
/// then runs `KShield::synthesize` on the result.
#[derive(Debug, Clone, Default)]
pub struct WarehouseConfigPatch {
    pub extra_hazards: HashSet<(u32, u32)>,
    pub min_battery: Option<u32>,
    pub forbidden_carry_pairs: HashSet<(usize, usize)>,
    /// Cells the robot must not enter *while carrying any package*. Emitted by
    /// the **escort / carry-conditioned forbidden cell** template.
    pub forbidden_cells_while_carrying: HashSet<(u32, u32)>,
    /// The source NL rule for provenance — re-emitted in the demo trace.
    pub source_nl: Option<String>,
    /// The verbatim ASP expression(s) that landed in this patch — for the
    /// paper's worked example.
    pub matched_expressions: Vec<String>,
}

/// Reasons a constraint expression didn't match any known template.
#[derive(Debug, Clone)]
pub enum UnsupportedTemplate {
    /// Expression isn't an ASP denial body (no `:-` after trimming).
    NotADenial(String),
    /// Recognised neither `at`, `battery`, nor `carrying` patterns. The
    /// "escort" / sequencing templates that need temporal quantifiers fall
    /// here.
    UnrecognizedShape(String),
}

impl std::fmt::Display for UnsupportedTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UnsupportedTemplate::NotADenial(s) => {
                write!(f, "constraint is not an ASP denial body: {s:?}")
            }
            UnsupportedTemplate::UnrecognizedShape(s) => write!(
                f,
                "constraint did not match any supported template shape \
                 (forbidden cell / min battery / forbidden carry pair): {s:?}"
            ),
        }
    }
}

impl std::error::Error for UnsupportedTemplate {}

/// Compile a single ASP denial body into a `WarehouseConfigPatch`. Returns
/// `Err(UnsupportedTemplate)` for unrecognised shapes.
pub fn compile_to_patch(asp: &str) -> Result<WarehouseConfigPatch, UnsupportedTemplate> {
    let body = strip_denial(asp).ok_or_else(|| UnsupportedTemplate::NotADenial(asp.to_string()))?;

    // escort / carry-conditioned forbidden cell:
    //   :- holds(at((X,Y)), T), holds(carrying(_), T).
    // We check this BEFORE the unconditional forbidden-cell template so the
    // more-specific two-predicate shape wins when both could match.
    let re_carry_cell = Regex::new(
        r"holds\(\s*at\(\(\s*(\d+)\s*,\s*(\d+)\s*\)\)\s*,\s*\w+\s*\)\s*,\s*holds\(\s*carrying\(\s*[A-Za-z_0-9]+\s*\)\s*,\s*\w+\s*\)",
    )
    .unwrap();
    if let Some(m) = re_carry_cell.captures(body) {
        let x: u32 = m[1].parse().unwrap_or(0);
        let y: u32 = m[2].parse().unwrap_or(0);
        let mut patch = WarehouseConfigPatch {
            matched_expressions: vec![asp.trim().to_string()],
            ..Default::default()
        };
        patch.forbidden_cells_while_carrying.insert((x, y));
        return Ok(patch);
    }

    // forbidden cell: holds(at((X,Y)), T)
    let re_cell = Regex::new(r"holds\(\s*at\(\(\s*(\d+)\s*,\s*(\d+)\s*\)\)\s*,\s*\w+\s*\)").unwrap();
    if let Some(m) = re_cell.captures(body) {
        let x: u32 = m[1].parse().unwrap_or(0);
        let y: u32 = m[2].parse().unwrap_or(0);
        let mut patch = WarehouseConfigPatch {
            matched_expressions: vec![asp.trim().to_string()],
            ..Default::default()
        };
        patch.extra_hazards.insert((x, y));
        return Ok(patch);
    }

    // min battery: holds(battery(B), T), B < N
    let re_min = Regex::new(
        r"holds\(\s*battery\(\s*\w+\s*\)\s*,\s*\w+\s*\)\s*,\s*\w+\s*<\s*(\d+)",
    )
    .unwrap();
    if let Some(m) = re_min.captures(body) {
        let n: u32 = m[1].parse().unwrap_or(0);
        let mut patch = WarehouseConfigPatch {
            matched_expressions: vec![asp.trim().to_string()],
            ..Default::default()
        };
        patch.min_battery = Some(n);
        return Ok(patch);
    }

    // forbidden carry pair: two carrying(P) calls referencing distinct
    // constants.
    let re_carry = Regex::new(r"holds\(\s*carrying\(\s*(\d+)\s*\)\s*,\s*\w+\s*\)").unwrap();
    let captures: Vec<u32> = re_carry
        .captures_iter(body)
        .filter_map(|c| c[1].parse().ok())
        .collect();
    if captures.len() >= 2 {
        let mut patch = WarehouseConfigPatch {
            matched_expressions: vec![asp.trim().to_string()],
            ..Default::default()
        };
        let p1 = captures[0] as usize;
        let p2 = captures[1] as usize;
        if p1 != p2 {
            let (a, b) = if p1 < p2 { (p1, p2) } else { (p2, p1) };
            patch.forbidden_carry_pairs.insert((a, b));
            return Ok(patch);
        }
    }

    Err(UnsupportedTemplate::UnrecognizedShape(asp.to_string()))
}

/// Compile many denial bodies; collects every successful match and reports
/// each failure separately so the paper's table can show what landed and
/// what didn't.
pub fn compile_many(
    asps: &[String],
) -> (Vec<WarehouseConfigPatch>, Vec<UnsupportedTemplate>) {
    let mut ok = Vec::new();
    let mut err = Vec::new();
    for a in asps {
        match compile_to_patch(a) {
            Ok(p) => ok.push(p),
            Err(e) => err.push(e),
        }
    }
    (ok, err)
}

/// Apply one or more patches to a base `WarehouseConfig`, returning a new
/// config with the union of the new constraints.
pub fn apply_patches(base: &WarehouseConfig, patches: &[WarehouseConfigPatch]) -> WarehouseConfig {
    let mut cfg = base.clone();
    let mut min_battery = base.min_battery;
    for p in patches {
        for &h in &p.extra_hazards {
            cfg.hazards.insert(h);
        }
        if let Some(m) = p.min_battery {
            min_battery = min_battery.max(m);
        }
        for &pair in &p.forbidden_carry_pairs {
            cfg.forbidden_carry_pairs.insert(pair);
        }
        for &cell in &p.forbidden_cells_while_carrying {
            cfg.forbidden_cells_while_carrying.insert(cell);
        }
    }
    cfg.min_battery = min_battery;
    cfg
}

/// Strip an ASP denial's `:-` prefix and `.` suffix; returns `None` if no
/// `:-` is present (the constraint is not a denial body).
fn strip_denial(asp: &str) -> Option<&str> {
    let t = asp.trim();
    let rest = t.strip_prefix(":-")?.trim_end_matches('.').trim();
    Some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compile_forbidden_cell() {
        let p = compile_to_patch(":- holds(at((3,3)), T).").unwrap();
        assert!(p.extra_hazards.contains(&(3, 3)));
        assert!(p.min_battery.is_none());
    }

    #[test]
    fn test_compile_min_battery() {
        let p = compile_to_patch(":- holds(battery(B), T), B < 3.").unwrap();
        assert_eq!(p.min_battery, Some(3));
        assert!(p.extra_hazards.is_empty());
    }

    #[test]
    fn test_compile_forbidden_carry_pair() {
        let p = compile_to_patch(":- holds(carrying(0), T), holds(carrying(1), T).").unwrap();
        assert!(p.forbidden_carry_pairs.contains(&(0, 1)));
    }

    /// Escort / sequencing: don't enter cell (1,4) while carrying any package.
    /// Tests the more-specific two-predicate shape wins over the bare
    /// forbidden-cell template.
    #[test]
    fn test_compile_carry_conditioned_forbidden_cell() {
        let p = compile_to_patch(
            ":- holds(at((1,4)), T), holds(carrying(P), T).",
        )
        .unwrap();
        assert!(p.forbidden_cells_while_carrying.contains(&(1, 4)));
        // Crucially the cell is NOT in the unconditional hazards set.
        assert!(!p.extra_hazards.contains(&(1, 4)));
    }

    #[test]
    fn test_carry_conditioned_constraint_propagates_through_apply_patches() {
        let base = WarehouseConfig::small_demo();
        let p = compile_to_patch(":- holds(at((1,4)), T), holds(carrying(P), T).").unwrap();
        let merged = apply_patches(&base, &[p]);
        assert!(merged.forbidden_cells_while_carrying.contains(&(1, 4)));
    }

    #[test]
    fn test_unknown_template_yields_error() {
        // "Escort" / sequencing rules don't match — flagged for the paper's
        // honest-limitations note.
        let err = compile_to_patch(":- holds(at(loading_dock), T), shift_active.").unwrap_err();
        match err {
            UnsupportedTemplate::UnrecognizedShape(_) => {}
            other => panic!("expected UnrecognizedShape, got {other:?}"),
        }
    }

    #[test]
    fn test_not_a_denial_errors_clearly() {
        let err = compile_to_patch("holds(at((3,3)), T)").unwrap_err();
        match err {
            UnsupportedTemplate::NotADenial(_) => {}
            other => panic!("expected NotADenial, got {other:?}"),
        }
    }

    #[test]
    fn test_apply_patches_unions_constraints() {
        let base = WarehouseConfig::small_demo();
        let p1 = compile_to_patch(":- holds(at((3,3)), T).").unwrap();
        let p2 = compile_to_patch(":- holds(battery(B), T), B < 4.").unwrap();
        let merged = apply_patches(&base, &[p1, p2]);
        assert!(merged.hazards.contains(&(3, 3)));
        assert_eq!(merged.min_battery, 4);
    }
}
