//! Reads one Brightspace download and reports what it holds.
//!
//! A download is a bulk zip, the folder Safari leaves after unzipping one, or a
//! single file saved from a submission page. This crate never writes, moves or
//! deletes anything: placing files, naming students and deciding what to keep
//! belong to the `bsg` binary.

#![deny(clippy::print_stdout, clippy::print_stderr)]

mod archive;
mod attempt;
mod entry;
mod folder;
mod index;
mod nested;
mod single;
mod student;
mod time;

use std::{ffi, fs, io, path};

use chrono;
use plist;
use thiserror;
use zip;

/// What one download holds.
#[derive(Debug)]
pub enum Download {
  /// A bulk download of one assignment, as a zip or an unzipped folder.
  Bulk(Bulk),
  /// A file saved from one student's submission page.
  Single(Single),
  /// A file saved from the course content area, not a submission.
  CourseContent,
  /// Nothing identifies the path as a Brightspace download.
  Unknown,
}

/// Every student in a bulk download, reduced to their latest files.
#[derive(Debug)]
pub struct Bulk {
  /// The download's name before ` Download `, such as `Assignment 10`.
  pub assignment: String,
  /// The students with at least one file, sorted by id.
  pub students: Vec<Student>,
}

/// One student's submission, merged across all of their attempts.
#[derive(Debug)]
pub struct Student {
  /// The Brightspace user id: the attempt folder's prefix before `-`.
  pub id: u32,
  /// First name, from `index.html` when it lists the student.
  pub first: String,
  /// Last name, from `index.html` when it lists the student.
  pub last: String,
  /// When the latest attempt was submitted, in Brightspace's local time.
  pub submitted_at: chrono::NaiveDateTime,
  /// Non-empty comments from every attempt, oldest first, without repeats.
  pub comments: Vec<String>,
  /// The latest version of each file, sorted by name; never empty.
  pub files: Vec<File>,
}

/// One submitted file.
#[derive(Debug)]
pub struct File {
  /// The clean path inside the submission, `/`-separated, with browser copy
  /// suffixes like ` (1)` removed.
  pub name: String,
  /// Where the file's bytes are; pass it to [`bytes`].
  pub location: Location,
}

/// Where a file's bytes are inside a download.
#[derive(Clone, Debug)]
pub enum Location {
  /// A file on disk: inside a bulk folder, or the single file itself.
  File(path::PathBuf),
  /// An entry of the bulk zip, by its name in the archive.
  Entry(String),
  /// An entry of a student-uploaded zip found at `outer`.
  Inner {
    /// Where the student's zip is.
    outer: Box<Location>,
    /// The entry's name inside the student's zip.
    inner: String,
  },
}

/// A file saved from one student's submission page.
#[derive(Debug)]
pub struct Single {
  /// The Brightspace user id, from `user_<id>` in the decoded referrer.
  pub user: u32,
  /// The activity id, from `/activities/iterator/<id>` in the referrer.
  pub activity: u64,
  /// When macOS recorded the download, in local time, if it did.
  pub downloaded: Option<chrono::NaiveDateTime>,
}

/// Why a download could not be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
  /// A file or folder of the download could not be read.
  #[error("cannot read `{}`", path.display())]
  Io {
    /// The path that failed.
    path: path::PathBuf,
    /// The underlying failure.
    source: io::Error,
  },
  /// The bulk zip is corrupt or uses an unsupported feature.
  #[error("cannot read zip `{}`", path.display())]
  Zip {
    /// The bulk zip.
    path: path::PathBuf,
    /// The underlying failure.
    source: zip::result::ZipError,
  },
  /// A bulk download holds a folder not named
  /// `<uid>-<fid> - <First Last> - <Mon D, YYYY HMM AM>`.
  #[error("`{folder}` is not a Brightspace attempt folder")]
  Folder {
    /// The folder's name.
    folder: String,
  },
  /// A macOS metadata attribute holds something other than the expected
  /// property list.
  #[error("cannot parse `{attribute}` on `{}`", path.display())]
  Plist {
    /// The file carrying the attribute.
    path: path::PathBuf,
    /// The attribute's name.
    attribute: &'static str,
    /// The underlying failure.
    source: plist::Error,
  },
}

/// Reads the download at `path`: a bulk zip, a bulk folder (Safari unzipped
/// the zip), or a single file.
///
/// A folder or `.zip` is a bulk download when its name holds ` Download ` and
/// it has `index.html` at its root. Any other file is identified by the macOS
/// `kMDItemWhereFroms` attribute Safari records on downloads.
///
/// # Errors
///
/// Fails when the path or a file of a bulk download cannot be read, when the
/// bulk zip is corrupt, when a bulk download holds a folder that is not an
/// attempt, or when a metadata attribute is malformed.
pub fn read(path: &path::Path) -> Result<Download, Error> {
  let metadata = fs::metadata(path).map_err(|source| Error::Io {
    path: path.to_owned(),
    source,
  })?;
  if metadata.is_dir() {
    let assignment = path.file_name().and_then(assignment);
    return match assignment {
      Some(assignment) => Ok(
        folder::list(path)?
          .map_or(Download::Unknown, |listing| bulk(assignment, listing)),
      ),
      None => Ok(Download::Unknown),
    };
  }
  if entry::is_zip(path)
    && let Some(assignment) = path.file_stem().and_then(assignment)
    && let Some(listing) = archive::list(path)?
  {
    return Ok(bulk(assignment, listing));
  }
  single::read(path)
}

/// Reads the bytes of the file at `location`.
///
/// `download` is the path that was passed to [`read`]. Each call opens the
/// download again, and a [`Location::Inner`] inflates its student zip again,
/// so callers reading many files pay one archive open per file.
///
/// # Errors
///
/// Fails when the file or zip entry is missing or unreadable.
pub fn bytes(
  download: &path::Path,
  location: &Location,
) -> io::Result<Vec<u8>> {
  match location {
    Location::File(path) => fs::read(path),
    Location::Entry(name) => {
      let file = io::BufReader::new(fs::File::open(download)?);
      read_entry(&mut zip::ZipArchive::new(file)?, name)
    }
    Location::Inner { outer, inner } => {
      let outer = io::Cursor::new(bytes(download, outer)?);
      read_entry(&mut zip::ZipArchive::new(outer)?, inner)
    }
  }
}

/// Reads one entry of an open zip into memory.
fn read_entry<R: io::Read + io::Seek>(
  zip: &mut zip::ZipArchive<R>,
  name: &str,
) -> io::Result<Vec<u8>> {
  let mut entry = zip.by_name(name)?;
  let mut bytes = Vec::new();
  io::Read::read_to_end(&mut entry, &mut bytes)?;
  Ok(bytes)
}

/// Returns the assignment part of a bulk download's name: the text before
/// ` Download `, when there is any.
fn assignment(name: &ffi::OsStr) -> Option<String> {
  let (assignment, _) = name.to_str()?.rsplit_once(" Download ")?;
  let assignment = assignment.trim();
  (!assignment.is_empty()).then(|| assignment.to_owned())
}

/// Builds the bulk download of `assignment` from its listing.
fn bulk(assignment: String, listing: attempt::Listing) -> Download {
  Download::Bulk(Bulk {
    assignment,
    students: student::collect(listing),
  })
}

#[cfg(test)]
mod tests {
  use std::io::Write;

  use super::*;

  /// Index of a synthetic bulk download in Brightspace's real layout: one
  /// header row per student, one row per submitted file.
  const INDEX: &str =
    "\u{feff}<html><body bgcolor=white><table><tr><td bgcolor=black><table \
     bgcolor=white><tr bgcolor=#AAAAAA><td colspan=2><font \
     color=white><b>Doe, Jane</b></td></tr><tr bgcolor=white><td width=80% \
     valign=top>hw<p style='margin-top:3px;'><b>Comments:</b><br></td><td \
     valign=top><b>Submitted:</b><br>Dec 1, 2026 905 AM</td></tr><tr \
     bgcolor=white><td width=80% valign=top>hw<p \
     style='margin-top:3px;'><b>Comments:</b><br><p>Fixed part 2.</p></td><td \
     valign=top><b>Submitted:</b><br>Dec 2, 2026 1210 PM</td></tr><tr \
     bgcolor=white><td width=80% valign=top>notes<p \
     style='margin-top:3px;'><b>Comments:</b><br><p>Fixed part 2.</p></td><td \
     valign=top><b>Submitted:</b><br>Dec 2, 2026 1210 \
     PM</td></tr></table></td></tr></table></body></html>";

  /// Files of the synthetic bulk download, relative to its root.
  fn layout() -> Vec<(&'static str, Vec<u8>)> {
    vec![
      ("index.html", INDEX.into()),
      (".DS_Store", b"junk".to_vec()),
      (
        "101-900 - Jane Doe - Dec 1, 2026 905 AM/hw.ipynb",
        b"v1".to_vec(),
      ),
      (
        "101-900 - Jane Doe - Dec 1, 2026 905 AM/old.py",
        b"old".to_vec(),
      ),
      (
        "101-900 - Jane Doe - Dec 2, 2026 1210 PM/hw (1).ipynb",
        b"v2".to_vec(),
      ),
      (
        "101-900 - Jane Doe - Dec 2, 2026 1210 PM/hw (2).ipynb",
        b"v3".to_vec(),
      ),
      (
        "101-900 - Jane Doe - Dec 2, 2026 1210 PM/notes.zip",
        student_zip(),
      ),
      (
        "101-900 - Jane Doe - Dec 2, 2026 1210 PM/._hw.ipynb",
        b"x".to_vec(),
      ),
      (
        "202-900 - Max Van Roe - Nov 30, 2026 1159 PM/a.py",
        b"a".to_vec(),
      ),
      (
        "202-900 - Max Van Roe - Nov 30, 2026 1159 PM/.ipynb_checkpoints/a.py",
        b"x".to_vec(),
      ),
      (
        "303-900 - Only Junk - Nov 30, 2026 100 PM/Thumbs.db",
        b"x".to_vec(),
      ),
    ]
  }

  /// A student zip with a wrapper folder and macOS junk.
  fn student_zip() -> Vec<u8> {
    zip_of(&[
      ("notes/a.md", b"inner a"),
      ("notes/sub/b.txt", b"inner b"),
      ("__MACOSX/notes/._a.md", b"x"),
    ])
  }

  /// Builds an in-memory zip holding `files`.
  fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
      zip
        .start_file(*name, zip::write::SimpleFileOptions::default())
        .expect("start entry");
      zip.write_all(bytes).expect("write entry");
    }
    zip.finish().expect("finish zip").into_inner()
  }

  /// Checks the synthetic bulk download read from `download`.
  fn check_bulk(download: &path::Path) {
    let Download::Bulk(bulk) = read(download).expect("read bulk") else {
      panic!("expected a bulk download");
    };
    assert_eq!(bulk.assignment, "HW 3", "assignment name");
    let ids: Vec<u32> = bulk.students.iter().map(|s| s.id).collect();
    assert_eq!(ids, [101, 202], "students with files, sorted by id");

    let jane = &bulk.students[0];
    assert_eq!((&*jane.first, &*jane.last), ("Jane", "Doe"), "index name");
    assert_eq!(
      jane.submitted_at.to_string(),
      "2026-12-02 12:10:00",
      "latest attempt"
    );
    assert_eq!(jane.comments, ["Fixed part 2."], "deduplicated comments");
    let names: Vec<&str> = jane.files.iter().map(|f| &*f.name).collect();
    assert_eq!(
      names,
      ["a.md", "hw.ipynb", "old.py", "sub/b.txt"],
      "latest files, student zip unpacked without its wrapper folder"
    );
    let read =
      |i: usize| bytes(download, &jane.files[i].location).expect("bytes");
    assert_eq!(read(0), b"inner a", "file inside the student zip");
    assert_eq!(read(1), b"v3", "highest copy of the latest attempt");
    assert_eq!(read(2), b"old", "file only in an older attempt");

    let max = &bulk.students[1];
    assert_eq!((&*max.first, &*max.last), ("Max Van", "Roe"), "folder name");
    assert!(max.comments.is_empty(), "no comments");
    assert_eq!(max.files.len(), 1, "checkpoint dropped");
  }

  #[test]
  fn reads_bulk_folder() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("HW 3 Download Dec 3, 2026 800 AM");
    for (name, bytes) in layout() {
      let path = root.join(name);
      fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
      fs::write(path, bytes).expect("write");
    }
    check_bulk(&root);
  }

  #[test]
  fn reads_bulk_zip() {
    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("HW 3 Download Dec 3, 2026.zip");
    let layout = layout();
    let files: Vec<(&str, &[u8])> = layout
      .iter()
      .map(|(name, bytes)| (*name, &bytes[..]))
      .collect();
    fs::write(&path, zip_of(&files)).expect("write zip");
    check_bulk(&path);
  }

  #[test]
  fn rejects_bad_attempt_folder() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("HW 3 Download Dec 3, 2026 800 AM");
    fs::create_dir_all(root.join("not an attempt")).expect("mkdir");
    fs::write(root.join("index.html"), INDEX).expect("write index");
    assert!(
      matches!(read(&root), Err(Error::Folder { folder }) if folder == "not an attempt"),
      "unrecognized folder"
    );
  }

  #[test]
  fn folder_without_index_is_unknown() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("HW 3 Download Dec 3, 2026 800 AM");
    fs::create_dir(&root).expect("mkdir");
    assert!(
      matches!(read(&root), Ok(Download::Unknown)),
      "no index.html"
    );
  }

  #[test]
  fn plain_file_is_unknown() {
    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("notes.txt");
    fs::write(&path, "hi").expect("write");
    assert!(matches!(read(&path), Ok(Download::Unknown)), "no xattr");
  }
}
