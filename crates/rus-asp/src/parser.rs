//! Parser for Clingo solver output.
//!
//! Parses answer sets from Clingo's output format into structured data.

use crate::error::{AspError, AspResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A parsed atom from an answer set.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Atom {
    /// Predicate name.
    pub predicate: String,

    /// Arguments.
    pub arguments: Vec<String>,

    /// Whether this is a negated atom.
    pub negated: bool,
}

impl Atom {
    /// Create a new atom.
    pub fn new(predicate: impl Into<String>, arguments: Vec<String>) -> Self {
        Self {
            predicate: predicate.into(),
            arguments,
            negated: false,
        }
    }

    /// Create a negated atom.
    pub fn negated(predicate: impl Into<String>, arguments: Vec<String>) -> Self {
        Self {
            predicate: predicate.into(),
            arguments,
            negated: true,
        }
    }

    /// Parse an atom from string.
    pub fn parse(s: &str) -> AspResult<Self> {
        let s = s.trim();

        // Check for negation
        let (negated, s) = if s.starts_with('-') {
            (true, &s[1..])
        } else {
            (false, s)
        };

        // Find predicate name and arguments
        if let Some(paren_start) = s.find('(') {
            let predicate = s[..paren_start].to_string();

            // Extract arguments
            let args_str = &s[paren_start + 1..];
            let args_str = args_str.strip_suffix(')').ok_or_else(|| {
                AspError::parse_error(format!("Unbalanced parentheses in atom: {}", s))
            })?;

            let arguments = Self::parse_arguments(args_str)?;

            Ok(Self {
                predicate,
                arguments,
                negated,
            })
        } else {
            // No arguments
            Ok(Self {
                predicate: s.to_string(),
                arguments: Vec::new(),
                negated,
            })
        }
    }

    /// Parse comma-separated arguments, respecting nested parentheses.
    fn parse_arguments(s: &str) -> AspResult<Vec<String>> {
        if s.is_empty() {
            return Ok(Vec::new());
        }

        let mut args = Vec::new();
        let mut current = String::new();
        let mut depth = 0;

        for ch in s.chars() {
            match ch {
                '(' => {
                    depth += 1;
                    current.push(ch);
                }
                ')' => {
                    depth -= 1;
                    current.push(ch);
                }
                ',' if depth == 0 => {
                    args.push(current.trim().to_string());
                    current = String::new();
                }
                _ => {
                    current.push(ch);
                }
            }
        }

        if !current.is_empty() {
            args.push(current.trim().to_string());
        }

        Ok(args)
    }

    /// Check if this is an occurs atom.
    pub fn is_occurs(&self) -> bool {
        self.predicate == "occurs"
    }

    /// Check if this is a holds atom.
    pub fn is_holds(&self) -> bool {
        self.predicate == "holds"
    }

    /// Get the time step if this is a timed atom.
    pub fn time_step(&self) -> Option<u32> {
        self.arguments.last().and_then(|s| s.parse().ok())
    }

    /// Format as string.
    pub fn to_string(&self) -> String {
        if self.arguments.is_empty() {
            if self.negated {
                format!("-{}", self.predicate)
            } else {
                self.predicate.clone()
            }
        } else {
            let prefix = if self.negated { "-" } else { "" };
            format!(
                "{}{}({})",
                prefix,
                self.predicate,
                self.arguments.join(", ")
            )
        }
    }
}

/// A complete answer set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnswerSet {
    /// Answer set number.
    pub number: u32,

    /// Atoms in the answer set.
    pub atoms: Vec<Atom>,

    /// Optimization values (if any).
    pub optimization: Option<Vec<i64>>,

    /// Whether this is optimal.
    pub optimal: bool,
}

impl AnswerSet {
    /// Create a new answer set.
    pub fn new(number: u32, atoms: Vec<Atom>) -> Self {
        Self {
            number,
            atoms,
            optimization: None,
            optimal: false,
        }
    }

    /// Get all occurs atoms (actions).
    pub fn actions(&self) -> Vec<&Atom> {
        self.atoms.iter().filter(|a| a.is_occurs()).collect()
    }

    /// Get actions sorted by time step.
    pub fn actions_by_time(&self) -> Vec<&Atom> {
        let mut actions = self.actions();
        actions.sort_by_key(|a| a.time_step().unwrap_or(0));
        actions
    }

    /// Get all holds atoms (state).
    pub fn state_atoms(&self) -> Vec<&Atom> {
        self.atoms.iter().filter(|a| a.is_holds()).collect()
    }

    /// Get state at a specific time step.
    pub fn state_at(&self, step: u32) -> Vec<&Atom> {
        self.atoms
            .iter()
            .filter(|a| a.is_holds() && a.time_step() == Some(step))
            .collect()
    }

    /// Get atoms by predicate.
    pub fn by_predicate(&self, predicate: &str) -> Vec<&Atom> {
        self.atoms
            .iter()
            .filter(|a| a.predicate == predicate)
            .collect()
    }

    /// Check if an atom is in the answer set.
    pub fn contains(&self, predicate: &str, args: &[&str]) -> bool {
        self.atoms.iter().any(|a| {
            a.predicate == predicate
                && a.arguments.len() == args.len()
                && a.arguments.iter().zip(args.iter()).all(|(a, b)| a == *b)
        })
    }

    /// Get plan length (max time step in occurs atoms).
    pub fn plan_length(&self) -> u32 {
        self.actions()
            .iter()
            .filter_map(|a| a.time_step())
            .max()
            .unwrap_or(0)
    }
}

/// Parser for Clingo output.
pub struct AnswerSetParser {
    /// Whether to parse optimization values.
    parse_optimization: bool,

    /// Whether to parse all atoms or just occurs/holds.
    parse_all_atoms: bool,
}

impl AnswerSetParser {
    /// Create a new parser.
    pub fn new() -> Self {
        Self {
            parse_optimization: true,
            parse_all_atoms: false,
        }
    }

    /// Parse optimization values.
    pub fn with_optimization(mut self, parse: bool) -> Self {
        self.parse_optimization = parse;
        self
    }

    /// Parse all atoms (not just occurs/holds).
    pub fn with_all_atoms(mut self, parse: bool) -> Self {
        self.parse_all_atoms = parse;
        self
    }

    /// Parse Clingo output.
    pub fn parse(&self, output: &str) -> AspResult<ParseResult> {
        let mut answer_sets = Vec::new();
        let mut satisfiable = None;
        let mut models_found = 0;
        let mut optimum_found = false;

        let lines: Vec<&str> = output.lines().collect();
        let mut i = 0;

        while i < lines.len() {
            let line = lines[i].trim();

            // Check for answer set
            if line.starts_with("Answer:") {
                let number = self.parse_answer_number(line)?;
                i += 1;

                if i < lines.len() {
                    let atoms_line = lines[i];
                    let atoms = self.parse_atoms_line(atoms_line)?;
                    let mut answer_set = AnswerSet::new(number, atoms);

                    // Check for optimization on next line
                    i += 1;
                    if i < lines.len() && lines[i].starts_with("Optimization:") {
                        if self.parse_optimization {
                            answer_set.optimization = Some(self.parse_optimization_line(lines[i])?);
                        }
                        i += 1;
                    }

                    answer_sets.push(answer_set);
                    models_found += 1;
                }
            } else if line.starts_with("SATISFIABLE") {
                satisfiable = Some(true);
                i += 1;
            } else if line.starts_with("UNSATISFIABLE") {
                satisfiable = Some(false);
                i += 1;
            } else if line.starts_with("OPTIMUM FOUND") {
                optimum_found = true;
                // Mark the last answer set as optimal
                if let Some(last) = answer_sets.last_mut() {
                    last.optimal = true;
                }
                i += 1;
            } else {
                i += 1;
            }
        }

        Ok(ParseResult {
            answer_sets,
            satisfiable,
            models_found,
            optimum_found,
        })
    }

    /// Parse answer number from an `Answer:` line.
    ///
    /// Handles both native clingo (`Answer: 1`) and pyclingo, which appends a
    /// timing suffix (`Answer: 1 (Time: 0.008s)`).
    fn parse_answer_number(&self, line: &str) -> AspResult<u32> {
        line.split(':')
            .nth(1)
            .and_then(|s| s.trim().split_whitespace().next())
            .and_then(|tok| tok.parse().ok())
            .ok_or_else(|| AspError::parse_error(format!("Invalid answer number: {}", line)))
    }

    /// Parse atoms from a line.
    fn parse_atoms_line(&self, line: &str) -> AspResult<Vec<Atom>> {
        let mut atoms = Vec::new();

        for token in self.tokenize_atoms(line) {
            let atom = Atom::parse(token)?;

            if self.parse_all_atoms || atom.is_occurs() || atom.is_holds() {
                atoms.push(atom);
            }
        }

        Ok(atoms)
    }

    /// Tokenize atoms from a line (space-separated, but respecting parentheses).
    fn tokenize_atoms<'a>(&self, line: &'a str) -> Vec<&'a str> {
        let mut tokens = Vec::new();
        let mut start = 0;
        let mut depth = 0;
        let bytes = line.as_bytes();

        for (i, &ch) in bytes.iter().enumerate() {
            match ch {
                b'(' => depth += 1,
                b')' => depth -= 1,
                b' ' | b'\t' if depth == 0 => {
                    let token = line[start..i].trim();
                    if !token.is_empty() {
                        tokens.push(token);
                    }
                    start = i + 1;
                }
                _ => {}
            }
        }

        // Don't forget the last token
        let token = line[start..].trim();
        if !token.is_empty() {
            tokens.push(token);
        }

        tokens
    }

    /// Parse optimization line.
    fn parse_optimization_line(&self, line: &str) -> AspResult<Vec<i64>> {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() >= 2 {
            parts[1]
                .split_whitespace()
                .map(|s| {
                    s.parse().map_err(|_| {
                        AspError::parse_error(format!("Invalid optimization value: {}", s))
                    })
                })
                .collect()
        } else {
            Ok(Vec::new())
        }
    }
}

impl Default for AnswerSetParser {
    fn default() -> Self {
        Self::new()
    }
}

/// Result of parsing Clingo output.
#[derive(Debug, Clone)]
pub struct ParseResult {
    /// Parsed answer sets.
    pub answer_sets: Vec<AnswerSet>,

    /// Whether the problem was satisfiable.
    pub satisfiable: Option<bool>,

    /// Number of models found.
    pub models_found: u32,

    /// Whether an optimum was found.
    pub optimum_found: bool,
}

impl ParseResult {
    /// Check if the problem was satisfiable.
    ///
    /// Clingo prints `OPTIMUM FOUND` (not `SATISFIABLE`) for optimization
    /// problems, and under a `--time-limit` interruption it may report a model
    /// without a terminal status line. Any of these — an explicit `SATISFIABLE`,
    /// a found optimum, or at least one answer set — means the problem is
    /// satisfiable.
    pub fn is_satisfiable(&self) -> bool {
        self.satisfiable == Some(true) || self.optimum_found || !self.answer_sets.is_empty()
    }

    /// Check if the problem was unsatisfiable.
    pub fn is_unsatisfiable(&self) -> bool {
        self.satisfiable == Some(false)
    }

    /// Get the best (first optimal, or first) answer set.
    pub fn best(&self) -> Option<&AnswerSet> {
        // First try to find an optimal answer
        self.answer_sets.iter().find(|a| a.optimal).or_else(|| {
            // Otherwise return the last one (typically best for optimization)
            self.answer_sets.last()
        })
    }

    /// Get all answer sets.
    pub fn all(&self) -> &[AnswerSet] {
        &self.answer_sets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_atom_parse_simple() {
        let atom = Atom::parse("occurs(move, 1)").unwrap();
        assert_eq!(atom.predicate, "occurs");
        assert_eq!(atom.arguments, vec!["move", "1"]);
        assert!(!atom.negated);
    }

    #[test]
    fn test_atom_parse_no_args() {
        let atom = Atom::parse("done").unwrap();
        assert_eq!(atom.predicate, "done");
        assert!(atom.arguments.is_empty());
    }

    #[test]
    fn test_atom_parse_negated() {
        let atom = Atom::parse("-holds(at(robot, home), 0)").unwrap();
        assert!(atom.negated);
        assert_eq!(atom.predicate, "holds");
    }

    #[test]
    fn test_atom_parse_nested() {
        let atom = Atom::parse("holds(at(robot, kitchen), 5)").unwrap();
        assert_eq!(atom.predicate, "holds");
        assert_eq!(atom.arguments, vec!["at(robot, kitchen)", "5"]);
    }

    #[test]
    fn test_answer_set_actions() {
        let atoms = vec![
            Atom::new("occurs", vec!["move".into(), "0".into()]),
            Atom::new("occurs", vec!["pick".into(), "1".into()]),
            Atom::new("holds", vec!["at(robot, a)".into(), "0".into()]),
        ];

        let answer_set = AnswerSet::new(1, atoms);
        assert_eq!(answer_set.actions().len(), 2);
        assert_eq!(answer_set.state_atoms().len(), 1);
        assert_eq!(answer_set.plan_length(), 1);
    }

    #[test]
    fn test_actions_by_time() {
        let atoms = vec![
            Atom::new("occurs", vec!["b".into(), "2".into()]),
            Atom::new("occurs", vec!["a".into(), "0".into()]),
            Atom::new("occurs", vec!["c".into(), "1".into()]),
        ];

        let answer_set = AnswerSet::new(1, atoms);
        let ordered = answer_set.actions_by_time();

        assert_eq!(ordered[0].arguments[0], "a");
        assert_eq!(ordered[1].arguments[0], "c");
        assert_eq!(ordered[2].arguments[0], "b");
    }

    #[test]
    fn test_parse_clingo_output() {
        let output = r#"
clingo version 5.6.2
Reading from test.lp
Solving...
Answer: 1
occurs(move(kitchen),0) occurs(pick(cup),1) holds(at(robot,kitchen),1)
Optimization: 2
OPTIMUM FOUND

Models       : 1
  Optimum    : yes
Optimization : 2
Calls        : 1
"#;

        let parser = AnswerSetParser::new();
        let result = parser.parse(output).unwrap();

        assert_eq!(result.models_found, 1);
        assert!(result.optimum_found);

        let answer = result.best().unwrap();
        assert!(answer.optimal);
        assert_eq!(answer.optimization, Some(vec![2]));
        assert_eq!(answer.actions().len(), 2);
    }

    #[test]
    fn test_parse_unsatisfiable() {
        let output = r#"
clingo version 5.6.2
Solving...
UNSATISFIABLE
"#;

        let parser = AnswerSetParser::new();
        let result = parser.parse(output).unwrap();

        assert!(result.is_unsatisfiable());
        assert!(result.answer_sets.is_empty());
    }

    #[test]
    fn test_parse_multiple_answers() {
        let output = r#"
Answer: 1
occurs(a,0)
Answer: 2
occurs(b,0)
Answer: 3
occurs(c,0)
SATISFIABLE
"#;

        let parser = AnswerSetParser::new();
        let result = parser.parse(output).unwrap();

        assert_eq!(result.models_found, 3);
        assert!(result.is_satisfiable());
    }
}
