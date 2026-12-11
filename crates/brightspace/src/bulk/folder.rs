//! Lists the attempts of a bulk download that Safari unzipped into a folder.
//!
//! Walks attempt folders on disk, skipping junk and symlinks, and opens
//! student zips to read what they hold. The same layout inside a zip belongs to
//! `archive`.

use std::{fs, io, path};

use crate::bulk::attempt;
use crate::bulk::entry;
use crate::bulk::nested;

/// Lists the bulk folder at `root`, or returns `None` when it has no
/// `index.html`.
///
/// # Errors
///
/// Fails when a file or folder cannot be read, or when a folder at the root is
/// not an attempt.
pub fn list(
  root: &path::Path,
) -> Result<Option<attempt::Listing>, crate::Error> {
  let index = root.join("index.html");
  let html = match fs::read(&index) {
    Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
    Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
    Err(source) => return Err(io_error(&index, source)),
  };

  let mut attempts = Vec::new();
  for (name, path, kind) in children(root)? {
    if !kind.is_dir() || entry::is_junk(&[&name]) {
      continue;
    }
    let mut attempt = attempt::Attempt::from_folder(&name)?;
    walk(&path, "", &mut attempt.files)?;
    attempts.push(attempt);
  }
  Ok(Some(attempt::Listing { html, attempts }))
}

/// Adds the files under `dir` to `files`, naming each `prefix` plus its path
/// below `dir`.
fn walk(
  dir: &path::Path,
  prefix: &str,
  files: &mut Vec<crate::File>,
) -> Result<(), crate::Error> {
  for (name, path, kind) in children(dir)? {
    if entry::is_junk(&[&name]) || kind.is_symlink() {
      continue;
    }
    let name = format!("{prefix}{name}");
    if kind.is_dir() {
      walk(&path, &format!("{name}/"), files)?;
    } else if entry::is_zip(&name) {
      let file = fs::File::open(&path).map_err(|err| io_error(&path, err))?;
      let location = crate::Location::File(path);
      files.extend(nested::files(io::BufReader::new(file), name, location));
    } else {
      files.push(crate::File {
        name,
        location: crate::Location::File(path),
      });
    }
  }
  Ok(())
}

/// Lists a folder's children by name, sorted so results do not depend on the
/// file system's order.
fn children(
  dir: &path::Path,
) -> Result<Vec<(String, path::PathBuf, fs::FileType)>, crate::Error> {
  let read = |result: io::Result<fs::DirEntry>| {
    let child = result?;
    let name = child.file_name().to_string_lossy().into_owned();
    Ok((name, child.path(), child.file_type()?))
  };
  let mut children = fs::read_dir(dir)
    .and_then(|entries| entries.map(read).collect::<io::Result<Vec<_>>>())
    .map_err(|err| io_error(dir, err))?;
  children.sort_unstable_by(|a, b| a.0.cmp(&b.0));
  Ok(children)
}

/// Wraps an I/O failure with the path it happened at.
fn io_error(path: &path::Path, source: io::Error) -> crate::Error {
  crate::Error::Io {
    path: path.to_owned(),
    source,
  }
}
