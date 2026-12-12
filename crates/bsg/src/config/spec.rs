//! `assignments/<id>/spec.toml`: an assignment's tasks, points, criteria and
//! checks.
//!
//! The spec is what agents grade against. Locating tasks in a notebook
//! belongs to `evidence`; deciding grades to `record` and `grades`.

use std::{collections, io, path};

use regex_lite;
use schemars;
use serde;

use crate::store;

/// The parsed `spec.toml`.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spec {
  /// The assignment's title as students see it.
  pub title: String,
  /// Total points; must equal the sum of task points.
  pub total: f64,
  /// Whether 0-point warnings (such as exposed API keys) are emitted and
  /// shown.
  #[serde(default = "yes")]
  pub warnings: bool,
  /// Tasks in the order they appear in the notebook.
  #[serde(rename = "task")]
  pub tasks: Vec<Task>,
}

/// The default for `Spec::warnings`.
fn yes() -> bool {
  true
}

/// One gradable task.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Task {
  /// Label used in notes, in the assignment's own scheme (`T1.2`, `P1.3`).
  pub id: String,
  /// Short title.
  pub title: String,
  /// Points the task is worth.
  pub points: f64,
  /// Text of the markdown cell that starts the task, matched
  /// case-insensitively as a substring with whitespace collapsed.
  pub find: String,
  /// What earns the points, with partial-credit guidance.
  pub criteria: String,
  /// A short excerpt of the reference solution.
  #[serde(default)]
  pub solution: Option<String>,
  /// Checks that award full credit when all of them match.
  #[serde(default, rename = "check")]
  pub checks: Vec<Check>,
}

/// A regular expression that must match part of a task's slice, compiled
/// once when the spec is read.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(try_from = "Pattern")]
#[schemars(with = "Pattern")]
pub struct Check {
  /// Whether it matches outputs rather than code.
  target: Target,
  /// The compiled expression.
  regex: regex_lite::Regex,
}

/// What a check is matched against.
#[derive(Debug, Clone, Copy)]
enum Target {
  /// The task's code.
  Code,
  /// The task's text outputs.
  Output,
}

/// A check as written in `spec.toml`.
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
enum Pattern {
  /// A regex over the task's code.
  Code(String),
  /// A regex over the task's text outputs.
  Output(String),
}

impl TryFrom<Pattern> for Check {
  type Error = regex_lite::Error;

  fn try_from(pattern: Pattern) -> Result<Self, Self::Error> {
    let (target, text) = match pattern {
      Pattern::Code(text) => (Target::Code, text),
      Pattern::Output(text) => (Target::Output, text),
    };
    Ok(Self {
      target,
      regex: regex_lite::Regex::new(&text)?,
    })
  }
}

/// Something wrong with a spec that `bsg spec --check` reports.
#[derive(Debug, thiserror::Error)]
pub enum Problem {
  /// Task points do not add up to the total.
  #[error("task points add up to {sum}, not the total {total}")]
  Sum {
    /// The sum of task points.
    sum: f64,
    /// The declared total.
    total: f64,
  },
  /// Two tasks share an id.
  #[error("task id `{id}` is used twice")]
  Duplicate {
    /// The repeated id.
    id: String,
  },
}

impl Spec {
  /// Reads a `spec.toml`, compiling its checks.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be read or parsed, or a check is not a valid
  /// regular expression.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_toml(path)
  }

  /// The task labelled `id`.
  #[must_use]
  pub fn task(&self, id: &str) -> Option<&Task> {
    self.tasks.iter().find(|t| t.id == id)
  }

  /// Position of the task labelled `id`, for ordering notes.
  #[must_use]
  pub fn position(&self, id: &str) -> usize {
    self
      .tasks
      .iter()
      .position(|t| t.id == id)
      .unwrap_or(usize::MAX)
  }

  /// Every structural problem: point sum and duplicate ids.
  #[must_use]
  pub fn problems(&self) -> Vec<Problem> {
    let mut problems = Vec::new();
    let sum: f64 = self.tasks.iter().map(|t| t.points).sum();
    if (sum - self.total).abs() > 1e-9 {
      problems.push(Problem::Sum {
        sum,
        total: self.total,
      });
    }
    let mut seen = collections::HashSet::new();
    for task in &self.tasks {
      if !seen.insert(task.id.as_str()) {
        problems.push(Problem::Duplicate {
          id: task.id.clone(),
        });
      }
    }
    problems
  }
}

impl Task {
  /// Whether every check matches; `false` when the task has none.
  #[must_use]
  pub fn passes(&self, code: &str, output: &str) -> bool {
    !self.checks.is_empty()
      && self.checks.iter().all(|check| {
        check.regex.is_match(match check.target {
          Target::Code => code,
          Target::Output => output,
        })
      })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn spec(text: &str) -> Spec {
    toml::from_str(text).expect("test spec parses")
  }

  #[test]
  fn rejects_invalid_checks_when_read() {
    let result = toml::from_str::<Spec>(
      r#"
      title = "HW"
      total = 1
      [[task]]
      id = "T1"
      title = "a"
      points = 1
      find = "a"
      criteria = "a"
      [[task.check]]
      code = "("
      "#,
    );
    assert!(result.is_err(), "an invalid regex fails the read");
  }

  #[test]
  fn reports_sum_and_duplicates() {
    let spec = spec(
      r#"
      title = "HW"
      total = 10
      [[task]]
      id = "T1"
      title = "a"
      points = 4
      find = "a"
      criteria = "a"
      [[task]]
      id = "T1"
      title = "b"
      points = 4
      find = "b"
      criteria = "b"
      "#,
    );
    let problems = spec.problems();
    assert!(matches!(problems[0], Problem::Sum { .. }), "{problems:?}");
    assert!(
      problems
        .iter()
        .any(|p| matches!(p, Problem::Duplicate { .. })),
      "{problems:?}"
    );
  }

  #[test]
  fn passes_needs_every_check() {
    let spec = spec(
      r#"
      title = "HW"
      total = 5
      [[task]]
      id = "T1"
      title = "a"
      points = 5
      find = "a"
      criteria = "a"
      [[task.check]]
      code = "read_csv"
      [[task.check]]
      output = "Accuracy: 0\\.9"
      "#,
    );
    let task = &spec.tasks[0];
    assert!(
      task.passes("pd.read_csv(x)", "Accuracy: 0.91"),
      "both match"
    );
    assert!(
      !task.passes("pd.read_csv(x)", "Accuracy: 0.5"),
      "one misses"
    );
  }
}
