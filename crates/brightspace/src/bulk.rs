//! Reads a bulk download: the zip Brightspace builds for "Download all", or
//! the folder Safari leaves after unzipping it.
//!
//! The two containers are listed by [`folder`] and [`archive`] into the same
//! attempts; [`index`] reads names, times and comments from `index.html`;
//! [`student`] keeps each student's latest attempt. Single files saved from a
//! submission page belong to `single`.

mod archive;
mod attempt;
mod entry;
mod folder;
mod index;
mod nested;
mod student;
mod time;

use std::{ffi, path};

/// Reads `path` as a bulk folder; `None` when it is not one.
///
/// # Errors
///
/// Fails when a file cannot be read or a folder is not an attempt.
pub fn from_folder(
  path: &path::Path,
) -> Result<Option<crate::Bulk>, crate::Error> {
  let Some(assignment) = path.file_name().and_then(assignment) else {
    return Ok(None);
  };
  Ok(folder::list(path)?.map(|listing| bulk(assignment, listing)))
}

/// Reads `path` as a bulk zip; `None` when it is not one.
///
/// # Errors
///
/// Fails when the zip is corrupt or an entry cannot be read.
pub fn from_zip(
  path: &path::Path,
) -> Result<Option<crate::Bulk>, crate::Error> {
  if !entry::is_zip(path) {
    return Ok(None);
  }
  let Some(assignment) = path.file_stem().and_then(assignment) else {
    return Ok(None);
  };
  Ok(archive::list(path)?.map(|listing| bulk(assignment, listing)))
}

/// Returns the assignment part of a bulk download's name: the text before
/// ` Download `, when there is any.
fn assignment(name: &ffi::OsStr) -> Option<String> {
  let (assignment, _) = name.to_str()?.rsplit_once(" Download ")?;
  let assignment = assignment.trim();
  (!assignment.is_empty()).then(|| assignment.to_owned())
}

/// Builds the bulk download of `assignment` from its listing.
fn bulk(assignment: String, listing: attempt::Listing) -> crate::Bulk {
  crate::Bulk {
    assignment,
    students: student::collect(listing),
  }
}
