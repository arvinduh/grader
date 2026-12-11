//! `grading/<assignment>/batches.json`: tasks handed to the agent and not yet
//! answered.
//!
//! A batch is one task for several students. Choosing what goes in it is the
//! CLI's job; `record` closes batches as answers arrive.

use std::{io, path};

use serde;

use crate::store;

/// Open batches of one assignment.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Batches {
  /// Batches still waiting on the agent.
  pub open: Vec<Batch>,
}

/// One task handed out for several students.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Batch {
  /// The task id.
  pub task: String,
  /// Student slugs still waiting for an answer.
  pub students: Vec<String>,
}

impl Batches {
  /// Reads open batches, or none.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_json(path)
  }

  /// Writes open batches.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be written.
  pub fn write(&self, path: &path::Path) -> io::Result<()> {
    store::write_json(path, self)
  }

  /// Whether `task` for `student` is waiting in an open batch.
  #[must_use]
  pub fn holds(&self, student: &str, task: &str) -> bool {
    self
      .open
      .iter()
      .any(|b| b.task == task && b.students.iter().any(|s| s == student))
  }

  /// Removes `student` from the batch for `task`, dropping emptied batches.
  pub fn close(&mut self, student: &str, task: &str) {
    for batch in &mut self.open {
      if batch.task == task {
        batch.students.retain(|s| s != student);
      }
    }
    self.open.retain(|b| !b.students.is_empty());
  }
}
