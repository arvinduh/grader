//! `course.toml`: the course's name, late policy and ordered assignments.
//!
//! It is committed and outlives every semester. Per-assignment grading
//! detail lives in `spec`; per-semester facts in `term`.

use std::{io, path};

use schemars;
use serde;

use crate::config::duration;
use crate::store;

/// The parsed `course.toml`.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Course {
  /// Display name, e.g. "TAC 459".
  pub name: String,
  /// How late submissions cost late passes and points.
  pub late: Late,
  /// Every assignment, in the order they are given.
  #[serde(rename = "assignment")]
  pub assignments: Vec<Assignment>,
}

/// The late policy every student is held to.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Late {
  /// Lateness up to this costs nothing; it applies at the deadline only.
  pub grace: duration::Duration,
  /// Lateness one late pass covers; a pass is spent whole.
  pub pass: duration::Duration,
  /// Late passes each student has for the term.
  pub passes: u32,
  /// Fraction of the total lost per `pass` period no pass covers.
  pub penalty: f64,
  /// Cap on the fraction lost to lateness.
  pub max_penalty: f64,
}

/// One assignment of the course.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
  /// Short id used for folders and commands: lowercase, zero-padded, like
  /// `hw03` or `exam01`.
  pub id: String,
  /// Brightspace names this assignment goes by, matched case-insensitively.
  pub names: Vec<String>,
  /// Whether late passes and penalties apply.
  #[serde(default = "yes")]
  pub late: bool,
}

/// The default for `Assignment::late`.
fn yes() -> bool {
  true
}

impl Course {
  /// Reads `course.toml`.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_toml(path)
  }

  /// The assignment with `id`.
  #[must_use]
  pub fn get(&self, id: &str) -> Option<&Assignment> {
    self.assignments.iter().find(|a| a.id == id)
  }

  /// The assignment Brightspace calls `name`, ignoring case and spacing.
  #[must_use]
  pub fn by_name(&self, name: &str) -> Option<&Assignment> {
    let wanted = fold(name);
    self
      .assignments
      .iter()
      .find(|a| a.id == wanted || a.names.iter().any(|n| fold(n) == wanted))
  }
}

/// Lowercases and collapses whitespace for name comparison.
fn fold(text: &str) -> String {
  text
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase()
}
