//! Moves downloads from `inbox/` into `submissions/`, one copy per file.
//!
//! Folders and single files are renamed into place; zips are extracted.
//! Whatever an input leaves behind goes to the macOS Trash. Reading what a
//! download holds belongs to `brightspace`; names to `roster`.

use std::{env, fs, io, path};

use brightspace;
use chrono;

use crate::config::course;
use crate::state::manifest;
use crate::state::roster;
use crate::config::term;
use crate::workspace;

/// What happened to one inbox entry.
#[derive(Debug)]
pub enum Outcome {
  /// Submissions were placed.
  Placed {
    /// The assignment id.
    assignment: String,
    /// Students placed or updated.
    placed: usize,
    /// Students whose newer files were already in place.
    skipped: usize,
    /// Students whose earlier files were replaced; their grades are stale.
    replaced: Vec<String>,
  },
  /// The entry stays in the inbox.
  Left(Reason),
}

/// Why an inbox entry was left in place.
#[derive(Debug)]
pub enum Reason {
  /// A bulk download whose name matches no assignment in `course.toml`.
  UnknownName(String),
  /// A single file from a Brightspace activity `term.toml` does not map.
  UnknownActivity(u64),
  /// A single file from a student no bulk download has introduced.
  UnknownStudent(u32),
  /// A file saved from the course content area, not a submission.
  CourseContent,
  /// Nothing marks it as a Brightspace download.
  NotBrightspace,
}

/// Inbox entries to ingest, skipping hidden files and partial downloads.
///
/// # Errors
///
/// Fails when the inbox cannot be listed.
pub fn entries(
  workspace: &workspace::Workspace,
) -> io::Result<Vec<path::PathBuf>> {
  let mut entries = Vec::new();
  for entry in fs::read_dir(workspace.inbox())? {
    let path = entry?.path();
    let name = path
      .file_name()
      .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if name.starts_with('.') || name.ends_with(".download") {
      continue;
    }
    entries.push(path);
  }
  entries.sort();
  Ok(entries)
}

/// Ingests one inbox entry.
///
/// # Errors
///
/// Fails when the download cannot be read or files cannot be moved.
///
/// # Side Effects
///
/// Moves or extracts files into `submissions/`, updates the manifest and
/// roster, and moves the emptied input to the Trash.
pub fn ingest(
  workspace: &workspace::Workspace,
  course: &course::Course,
  term: &term::Term,
  roster: &mut roster::Roster,
  path: &path::Path,
) -> io::Result<Outcome> {
  let download = brightspace::read(path).map_err(io::Error::other)?;
  match download {
    brightspace::Download::Bulk(bulk) => {
      let Some(assignment) = course.by_name(&bulk.assignment) else {
        return Ok(Outcome::Left(Reason::UnknownName(bulk.assignment)));
      };
      let outcome = place_bulk(workspace, roster, &assignment.id, path, &bulk)?;
      trash(path)?;
      Ok(outcome)
    }
    brightspace::Download::Single(single) => {
      let Some(id) = term.by_activity(single.activity) else {
        return Ok(Outcome::Left(Reason::UnknownActivity(single.activity)));
      };
      let Some(person) = roster.get(single.user) else {
        return Ok(Outcome::Left(Reason::UnknownStudent(single.user)));
      };
      let slug = person.slug.clone();
      place_single(workspace, id, &slug, single.user, path)
    }
    brightspace::Download::CourseContent => {
      Ok(Outcome::Left(Reason::CourseContent))
    }
    brightspace::Download::Unknown => Ok(Outcome::Left(Reason::NotBrightspace)),
  }
}

/// Places every student of a bulk download, newest submission winning.
fn place_bulk(
  workspace: &workspace::Workspace,
  roster: &mut roster::Roster,
  assignment: &str,
  download: &path::Path,
  bulk: &brightspace::Bulk,
) -> io::Result<Outcome> {
  let manifest_file = workspace.manifest_file(assignment);
  let mut manifest = manifest::Manifest::read(&manifest_file)?;
  let root = workspace.submissions(assignment);
  let (mut placed, mut skipped, mut replaced) = (0, 0, Vec::new());
  for student in &bulk.students {
    let slug = roster
      .add(student.id, &student.first, &student.last)
      .to_owned();
    if let Some(old) = manifest.students.get(&slug) {
      if old.submitted_at >= Some(student.submitted_at) {
        skipped += 1;
        continue;
      }
      for file in &old.files {
        trash(&root.join(&file.path))?;
      }
      prune(&root.join(&slug));
      replaced.push(slug.clone());
    }
    let mut files = Vec::new();
    for file in &student.files {
      let rel = destination(&slug, &file.name, student.files.len() == 1);
      put(download, &file.location, &root.join(&rel))?;
      files.push(manifest::File {
        path: rel,
        original: file.name.clone(),
      });
    }
    manifest.students.insert(
      slug,
      manifest::Entry {
        id: student.id,
        submitted_at: Some(student.submitted_at),
        comments: student.comments.clone(),
        files,
      },
    );
    placed += 1;
  }
  manifest.write(&manifest_file)?;
  roster.write(&workspace.roster_file())?;
  Ok(Outcome::Placed {
    assignment: assignment.to_owned(),
    placed,
    skipped,
    replaced,
  })
}

/// Places one file saved from a student's submission page beside any they
/// already have, dropping exact duplicates.
fn place_single(
  workspace: &workspace::Workspace,
  assignment: &str,
  slug: &str,
  user: u32,
  path: &path::Path,
) -> io::Result<Outcome> {
  let manifest_file = workspace.manifest_file(assignment);
  let mut manifest = manifest::Manifest::read(&manifest_file)?;
  let root = workspace.submissions(assignment);
  let name = path
    .file_name()
    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
  let entry = manifest.students.entry(slug.to_owned()).or_insert_with(|| {
    manifest::Entry {
      id: user,
      submitted_at: None,
      comments: Vec::new(),
      files: Vec::new(),
    }
  });

  let bytes = fs::read(path)?;
  for file in &entry.files {
    if fs::read(root.join(&file.path)).is_ok_and(|b| b == bytes) {
      trash(path)?;
      return Ok(Outcome::Placed {
        assignment: assignment.to_owned(),
        placed: 0,
        skipped: 1,
        replaced: Vec::new(),
      });
    }
  }
  // A second file turns `<slug>.<ext>` into a `<slug>/` folder.
  if let [only] = entry.files.as_mut_slice()
    && !only.path.contains('/')
  {
    let rel = format!("{slug}/{}", only.original);
    put_file(&root.join(&only.path), &root.join(&rel))?;
    only.path = rel;
  }
  let alone = entry.files.is_empty();
  let mut rel = destination(slug, &name, alone);
  let mut copy = 2;
  while root.join(&rel).exists() {
    rel = destination(slug, &format!("{copy} {name}"), false);
    copy += 1;
  }
  put_file(path, &root.join(&rel))?;
  entry.files.push(manifest::File {
    path: rel,
    original: name,
  });
  manifest.write(&manifest_file)?;
  Ok(Outcome::Placed {
    assignment: assignment.to_owned(),
    placed: 1,
    skipped: 0,
    replaced: Vec::new(),
  })
}

/// Where a file goes: `<slug>.<ext>` when it is the only one, else
/// `<slug>/<name>`.
fn destination(slug: &str, name: &str, alone: bool) -> String {
  if alone {
    match path::Path::new(name).extension() {
      Some(ext) => format!("{slug}.{}", ext.to_string_lossy()),
      None => slug.to_owned(),
    }
  } else {
    format!("{slug}/{name}")
  }
}

/// Puts a download's file at `dest`: renamed when it is on disk, extracted
/// when it is in a zip.
fn put(
  download: &path::Path,
  location: &brightspace::Location,
  dest: &path::Path,
) -> io::Result<()> {
  if let brightspace::Location::File(source) = location {
    return put_file(source, dest);
  }
  if let Some(parent) = dest.parent() {
    fs::create_dir_all(parent)?;
  }
  fs::write(dest, brightspace::bytes(download, location)?)
}

/// Renames `source` to `dest`, copying when they are on different volumes.
fn put_file(source: &path::Path, dest: &path::Path) -> io::Result<()> {
  if let Some(parent) = dest.parent() {
    fs::create_dir_all(parent)?;
  }
  if fs::rename(source, dest).is_err() {
    fs::copy(source, dest)?;
    fs::remove_file(source)?;
  }
  Ok(())
}

/// Removes `dir` if it is now empty.
fn prune(dir: &path::Path) {
  if fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()) {
    let _ = fs::remove_dir(dir);
  }
}

/// Moves `path` to the user's Trash, renaming it if the name is taken.
///
/// # Errors
///
/// Fails when there is no home folder or the move fails.
pub fn trash(path: &path::Path) -> io::Result<()> {
  if !path.exists() {
    return Ok(());
  }
  let home = env::var_os("HOME").ok_or_else(|| {
    io::Error::new(io::ErrorKind::NotFound, "HOME is not set")
  })?;
  let bin = path::Path::new(&home).join(".Trash");
  fs::create_dir_all(&bin)?;
  let name = path
    .file_name()
    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
  let mut dest = bin.join(&name);
  if dest.exists() {
    let stamp = chrono::Local::now().format("%H.%M.%S");
    dest = bin.join(format!("{name} {stamp}"));
  }
  fs::rename(path, dest)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn names_destinations() {
    assert_eq!(destination("doe_jane", "hw1.ipynb", true), "doe_jane.ipynb");
    assert_eq!(destination("doe_jane", "a/b.py", false), "doe_jane/a/b.py");
    assert_eq!(destination("doe_jane", "README", true), "doe_jane");
  }
}
