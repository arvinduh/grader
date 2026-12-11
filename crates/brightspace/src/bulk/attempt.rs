//! Holds what one bulk download lists before attempts are merged per student.
//!
//! Parses attempt folder names. Walking a zip or a folder belongs to `archive`
//! and `folder`; merging attempts into students belongs to `student`.

use chrono;

use crate::bulk::time;

/// The raw contents of a bulk download.
pub struct Listing {
  /// The text of `index.html`.
  pub html: String,
  /// Every attempt folder, sorted by folder name.
  pub attempts: Vec<Attempt>,
}

/// One attempt folder: everything a student uploaded at one time.
pub struct Attempt {
  /// The Brightspace user id.
  pub id: u32,
  /// The student's `First Last` as the folder spells it.
  pub name: String,
  /// When the attempt was submitted, in Brightspace's local time.
  pub submitted_at: chrono::NaiveDateTime,
  /// The attempt's files, junk dropped and student zips unpacked; names may
  /// still carry copy suffixes.
  pub files: Vec<crate::File>,
}

impl Attempt {
  /// Parses a folder named `<uid>-<fid> - <First Last> - <Mon D, YYYY HMM AM>`
  /// into an attempt with no files yet.
  ///
  /// # Errors
  ///
  /// Fails with [`crate::Error::Folder`] when the name is in another layout.
  pub fn from_folder(folder: &str) -> Result<Self, crate::Error> {
    let parse = || {
      let (ids, rest) = folder.split_once(" - ")?;
      let (name, at) = rest.rsplit_once(" - ")?;
      let (id, _) = ids.split_once('-')?;
      Some(Self {
        id: id.parse().ok()?,
        name: name.trim().to_owned(),
        submitted_at: time::parse(at)?,
        files: Vec::new(),
      })
    };
    parse().ok_or_else(|| crate::Error::Folder {
      folder: folder.to_owned(),
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_folder_name() {
    let attempt = Attempt::from_folder("15-613 - Ann Lee - Dec 4, 2026 129 PM")
      .expect("valid folder");
    assert_eq!(attempt.id, 15, "user id");
    assert_eq!(attempt.name, "Ann Lee", "name");
    assert_eq!(
      attempt.submitted_at.to_string(),
      "2026-12-04 13:29:00",
      "time"
    );
  }

  #[test]
  fn rejects_other_folders() {
    for folder in [
      "hw",
      "x-613 - Ann Lee - Dec 4, 2026 129 PM",
      "15-613 - Ann Lee - yesterday",
      "15 - Ann Lee - Dec 4, 2026 129 PM",
    ] {
      assert!(Attempt::from_folder(folder).is_err(), "`{folder}`");
    }
  }
}
