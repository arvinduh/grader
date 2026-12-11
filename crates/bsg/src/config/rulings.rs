//! `rulings.toml`: the TA's answers to past escalations, kept as precedent.
//!
//! Committed to the course repo, so they must never identify a student;
//! `record` checks that before appending. Batches show the rulings for their
//! task so the next grader decides the same way.

use std::{io, path};

use serde;

use crate::store;

/// Rulings of one assignment, or of the whole course.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Rulings {
  /// Rulings in the order they were made.
  #[serde(default, rename = "ruling")]
  pub rulings: Vec<Ruling>,
}

/// One precedent.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Ruling {
  /// The task it applies to; absent for course-wide rulings.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub task: Option<String>,
  /// Points deducted under this ruling; 0 for full credit.
  pub points: f64,
  /// The situation and the decision, without naming anyone.
  pub text: String,
}

impl Rulings {
  /// Reads rulings, or none when the file does not exist.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    if path.exists() {
      store::read_toml(path)
    } else {
      Ok(Self::default())
    }
  }

  /// Writes rulings.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be written.
  pub fn write(&self, path: &path::Path) -> io::Result<()> {
    store::write_toml(path, self)
  }

  /// Rulings that apply to `task`, including untargeted ones.
  pub fn for_task<'a>(
    &'a self,
    task: &'a str,
  ) -> impl Iterator<Item = &'a Ruling> {
    self
      .rulings
      .iter()
      .filter(move |r| r.task.as_deref().is_none_or(|t| t == task))
  }
}
