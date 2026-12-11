//! `term.toml`: facts about one semester that no download carries.
//!
//! Due dates, Brightspace activity ids for single-file downloads, TA groups
//! and per-student exceptions. It is hand-edited and never committed; the
//! course itself lives in `course`.

use std::{collections, fs, io, path};

use schemars;
use serde;

use crate::store;
use crate::config::time;

/// The skeleton written into a new clone.
pub const SKELETON: &str = "\
#:schema https://raw.githubusercontent.com/arvinduh/grader/main/schemas/term.schema.json
# This semester only; never committed. bsg asks for what it needs.

# Due date of each assignment, local time: hw10 = 2026-12-05T23:59:00
[due]

# Brightspace activity id of assignments whose files were saved one at a
# time: exam02 = 7275930
[activity]

# Optional TA split by last name, inclusive: G1 = \"Abe..Lund\"
[groups]

# Per-student exceptions:
# [[exception]]
# student = \"doe_jane\"
# assignment = \"hw10\"
# due = 2026-12-08T23:59:00   # an extension, or: excused = true
# note = \"medical\"
";

/// The parsed `term.toml`.
#[derive(Debug, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Term {
  /// Due date of each assignment, by assignment id.
  #[serde(default)]
  pub due: collections::BTreeMap<String, time::Local>,
  /// Brightspace activity id of assignments downloaded one file at a time.
  #[serde(default)]
  pub activity: collections::BTreeMap<String, u64>,
  /// TA groups as inclusive last-name ranges, like `Abe..Lund`.
  #[serde(default)]
  pub groups: collections::BTreeMap<String, String>,
  /// Extensions and excusals.
  #[serde(default, rename = "exception")]
  pub exceptions: Vec<Exception>,
}

/// An extension or excusal for one student on one assignment.
#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exception {
  /// The student's slug, like `doe_jane`.
  pub student: String,
  /// The assignment id.
  pub assignment: String,
  /// A later due date for this student.
  #[serde(default)]
  pub due: Option<time::Local>,
  /// No lateness counts at all.
  #[serde(default)]
  pub excused: bool,
  /// Why, for the record.
  #[serde(default)]
  pub note: Option<String>,
}

impl Term {
  /// Reads `term.toml`, or an empty term when it does not exist yet.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    match fs::metadata(path) {
      Ok(_) => store::read_toml(path),
      Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
      Err(err) => Err(err),
    }
  }

  /// The assignment whose Brightspace activity id is `activity`.
  #[must_use]
  pub fn by_activity(&self, activity: u64) -> Option<&str> {
    self
      .activity
      .iter()
      .find(|(_, id)| **id == activity)
      .map(|(assignment, _)| assignment.as_str())
  }

  /// The exception for `student` on `assignment`.
  #[must_use]
  pub fn exception(
    &self,
    student: &str,
    assignment: &str,
  ) -> Option<&Exception> {
    self
      .exceptions
      .iter()
      .find(|e| e.student == student && e.assignment == assignment)
  }

  /// Whether `last` falls in group `name`; `None` when there is no such
  /// group.
  #[must_use]
  pub fn in_group(&self, name: &str, last: &str) -> Option<bool> {
    let range = self.groups.get(name)?;
    let (start, end) = range.split_once("..")?;
    let (start, end) = (start.trim().to_lowercase(), end.trim().to_lowercase());
    let last = last.trim().to_lowercase();
    Some(last >= start && (last <= end || last.starts_with(&end)))
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn skeleton_parses_empty() {
    let term: Term = toml::from_str(SKELETON).expect("skeleton parses");
    assert!(term.due.is_empty(), "skeleton has no due dates");
  }

  #[test]
  fn parses_dates_and_groups() {
    let term: Term = toml::from_str(
      "[due]\nhw10 = 2026-12-05T23:59:00\n[groups]\nG1 = \"Abe..Lund\"\n",
    )
    .expect("term parses");
    assert_eq!(term.due["hw10"].0.to_string(), "2026-12-05 23:59:00");
    assert_eq!(term.in_group("G1", "Lund"), Some(true));
    assert_eq!(term.in_group("G1", "Lundgren"), Some(true));
    assert_eq!(term.in_group("G1", "Moore"), Some(false));
    assert_eq!(term.in_group("G9", "Moore"), None);
  }
}
