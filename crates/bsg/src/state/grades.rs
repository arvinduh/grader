//! `grading/<assignment>/grades.json`: each task's decision for each student.
//!
//! Decisions come from checks, the agent or the TA; validating new ones is
//! `record`'s job and turning them into a grade is `summary`'s.

use std::{collections, io, path};

use serde;

use crate::store;

/// Decisions for one assignment, by student slug.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Grades {
  /// Each student's sheet, keyed by slug.
  pub students: collections::BTreeMap<String, Sheet>,
}

/// One student's decisions and warnings.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Sheet {
  /// Decision per task id.
  #[serde(default)]
  pub tasks: collections::BTreeMap<String, Decision>,
  /// Zero-point notes attached to tasks already decided by someone else.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub warnings: Vec<Warning>,
}

/// Where a task stands for one student.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Decision {
  /// Graded; `marks` holds deductions and warnings.
  Decided {
    /// Who decided.
    by: By,
    /// Deductions (negative) and warnings (zero).
    marks: Vec<Mark>,
  },
  /// The agent asked the TA; undecided until the TA answers.
  Asked {
    /// The agent's question.
    question: String,
  },
}

/// Who decided a task.
#[derive(
  Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum By {
  /// The spec's checks all matched: full credit.
  Check,
  /// The grading agent.
  Agent,
  /// The TA, through the agent.
  User,
}

/// One line of a student's notes.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mark {
  /// Points lost: negative, or zero for a warning.
  pub points: f64,
  /// The rubric item it concerns, such as `T2.2`; the task id when absent.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub item: Option<String>,
  /// What the student reads.
  pub text: String,
}

/// A zero-point note on a task.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Warning {
  /// The task it concerns.
  pub task: String,
  /// The rubric item it concerns, such as `T2.2`; the task id when absent.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub item: Option<String>,
  /// What the student reads.
  pub text: String,
}

impl Grades {
  /// Reads grades, or none.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_json(path)
  }

  /// Writes grades.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be written.
  pub fn write(&self, path: &path::Path) -> io::Result<()> {
    store::write_json(path, self)
  }

  /// The decision on `task` for `student`.
  #[must_use]
  pub fn decision(&self, student: &str, task: &str) -> Option<&Decision> {
    self.students.get(student)?.tasks.get(task)
  }

  /// Adds a warning unless the student already has it.
  pub fn warn(&mut self, student: &str, warning: Warning) {
    let sheet = self.students.entry(student.to_owned()).or_default();
    if !sheet.warnings.contains(&warning) {
      sheet.warnings.push(warning);
    }
  }
}
