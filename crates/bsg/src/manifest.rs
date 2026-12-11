//! `grading/<assignment>/manifest.json`: who submitted what, and when.
//!
//! The one record of where each student's files came from. Placing files is
//! `ingest`'s job; names live in `roster`.

use std::{collections, io, path};

use chrono;
use serde;

use crate::store;

/// One assignment's submissions, by student slug.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
  /// Each submitting student, keyed by slug.
  pub students: collections::BTreeMap<String, Entry>,
}

/// One student's submission.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Entry {
  /// Brightspace user id.
  pub id: u32,
  /// When Brightspace recorded the submission; `None` for files saved one at
  /// a time, which carry no submission time.
  #[serde(default)]
  pub submitted_at: Option<chrono::NaiveDateTime>,
  /// The student's submission comments, oldest first.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub comments: Vec<String>,
  /// Files, relative to `submissions/<assignment>/`.
  pub files: Vec<File>,
}

/// One placed file.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct File {
  /// Path relative to `submissions/<assignment>/`.
  pub path: String,
  /// The name the student gave it.
  pub original: String,
}

impl Manifest {
  /// Reads a manifest, or an empty one.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_json(path)
  }

  /// Writes the manifest.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be written.
  pub fn write(&self, path: &path::Path) -> io::Result<()> {
    store::write_json(path, self)
  }
}
