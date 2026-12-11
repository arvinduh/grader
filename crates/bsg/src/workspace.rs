//! Where everything lives in a course clone.
//!
//! The clone's root is the folder holding `course.toml`. Committed course
//! files sit beside ignored semester files; this module only names paths and
//! creates the semester folders. What each file holds belongs to its module.

use std::{fs, io, path};

use crate::config::term;

/// A course clone, found by its `course.toml`.
#[derive(Debug)]
pub struct Workspace {
  /// The folder holding `course.toml`.
  root: path::PathBuf,
}

impl Workspace {
  /// Finds the clone holding `start`, walking up to the first folder with a
  /// `course.toml`.
  #[must_use]
  pub fn find(start: &path::Path) -> Option<Self> {
    start
      .ancestors()
      .find(|dir| dir.join("course.toml").is_file())
      .map(|root| Self {
        root: root.to_owned(),
      })
  }

  /// The clone's root folder.
  #[must_use]
  pub fn root(&self) -> &path::Path {
    &self.root
  }

  /// `course.toml`.
  #[must_use]
  pub fn course_file(&self) -> path::PathBuf {
    self.root.join("course.toml")
  }

  /// `term.toml`.
  #[must_use]
  pub fn term_file(&self) -> path::PathBuf {
    self.root.join("term.toml")
  }

  /// `inbox/`, where TAs drop downloads.
  #[must_use]
  pub fn inbox(&self) -> path::PathBuf {
    self.root.join("inbox")
  }

  /// `submissions/<assignment>/`, the human view of submissions.
  #[must_use]
  pub fn submissions(&self, assignment: &str) -> path::PathBuf {
    self.root.join("submissions").join(assignment)
  }

  /// `grading/roster.json`.
  #[must_use]
  pub fn roster_file(&self) -> path::PathBuf {
    self.root.join("grading").join("roster.json")
  }

  /// `grading/<assignment>/`.
  #[must_use]
  pub fn grading(&self, assignment: &str) -> path::PathBuf {
    self.root.join("grading").join(assignment)
  }

  /// `grading/<assignment>/manifest.json`.
  #[must_use]
  pub fn manifest_file(&self, assignment: &str) -> path::PathBuf {
    self.grading(assignment).join("manifest.json")
  }

  /// `grading/<assignment>/evidence/`.
  #[must_use]
  pub fn evidence_dir(&self, assignment: &str) -> path::PathBuf {
    self.grading(assignment).join("evidence")
  }

  /// `grading/<assignment>/grades.json`.
  #[must_use]
  pub fn grades_file(&self, assignment: &str) -> path::PathBuf {
    self.grading(assignment).join("grades.json")
  }

  /// `grading/<assignment>/batches.json`.
  #[must_use]
  pub fn batches_file(&self, assignment: &str) -> path::PathBuf {
    self.grading(assignment).join("batches.json")
  }

  /// `assignments/<assignment>/`.
  #[must_use]
  pub fn assignment(&self, assignment: &str) -> path::PathBuf {
    self.root.join("assignments").join(assignment)
  }

  /// `assignments/<assignment>/spec.toml`.
  #[must_use]
  pub fn spec_file(&self, assignment: &str) -> path::PathBuf {
    self.assignment(assignment).join("spec.toml")
  }

  /// `assignments/<assignment>/source/`.
  #[must_use]
  pub fn source(&self, assignment: &str) -> path::PathBuf {
    self.assignment(assignment).join("source")
  }

  /// The rulings file for `assignment`, or the course-wide one for `None`.
  #[must_use]
  pub fn rulings_file(&self, assignment: Option<&str>) -> path::PathBuf {
    match assignment {
      Some(id) => self.assignment(id).join("rulings.toml"),
      None => self.root.join("rulings.toml"),
    }
  }

  /// Creates `inbox/` and a skeleton `term.toml` when missing; `true` when
  /// anything was created.
  ///
  /// # Errors
  ///
  /// Fails when a folder or file cannot be created.
  pub fn prepare(&self) -> io::Result<bool> {
    let mut created = false;
    if !self.inbox().is_dir() {
      fs::create_dir_all(self.inbox())?;
      created = true;
    }
    if !self.term_file().exists() {
      fs::write(self.term_file(), term::SKELETON)?;
      created = true;
    }
    Ok(created)
  }
}
