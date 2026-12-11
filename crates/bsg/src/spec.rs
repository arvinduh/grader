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
  /// Tasks in the order they appear in the notebook.
  #[serde(rename = "task")]
  pub tasks: Vec<Task>,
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

/// A regular expression that must match part of a task's slice.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Check {
  /// Matches the task's code.
  Code(String),
  /// Matches the task's text outputs.
  Output(String),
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
  /// A check is not a valid regular expression.
  #[error("task `{task}` has an invalid check: {source}")]
  Regex {
    /// The task holding the check.
    task: String,
    /// Why it does not compile.
    source: regex_lite::Error,
  },
}

impl Spec {
  /// Reads a `spec.toml`.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be read or parsed.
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

  /// Every structural problem: point sum, duplicate ids, bad regexes.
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
      for check in &task.checks {
        if let Err(source) = regex_lite::Regex::new(check.pattern()) {
          problems.push(Problem::Regex {
            task: task.id.clone(),
            source,
          });
        }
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
        let text = match check {
          Check::Code(_) => code,
          Check::Output(_) => output,
        };
        regex_lite::Regex::new(check.pattern()).is_ok_and(|r| r.is_match(text))
      })
  }
}

impl Check {
  /// The regular expression.
  #[must_use]
  pub fn pattern(&self) -> &str {
    match self {
      Self::Code(pattern) | Self::Output(pattern) => pattern,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn spec(text: &str) -> Spec {
    toml::from_str(text).expect("test spec parses")
  }

  #[test]
  fn reports_sum_duplicates_and_regex() {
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
      [[task.check]]
      code = "("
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
    assert!(
      problems.iter().any(|p| matches!(p, Problem::Regex { .. })),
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
