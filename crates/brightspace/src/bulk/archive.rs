//! Lists the attempts of a bulk download that is still a zip.
//!
//! Reads names only, except for `index.html` and student zips, which are
//! inflated to read what they hold. The same layout on disk belongs to
//! `folder`.

use std::{collections, fs, io, path};

use zip;

use crate::bulk::attempt;
use crate::bulk::entry;
use crate::bulk::nested;

/// Lists the bulk zip at `path`, or returns `None` when it has no
/// `index.html` at its root.
///
/// # Errors
///
/// Fails when the zip cannot be opened or read, or holds a folder that is not
/// an attempt.
pub fn list(
  path: &path::Path,
) -> Result<Option<attempt::Listing>, crate::Error> {
  let zip_error = |source| crate::Error::Zip {
    path: path.to_owned(),
    source,
  };
  let file = fs::File::open(path).map_err(|source| crate::Error::Io {
    path: path.to_owned(),
    source,
  })?;
  let mut zip =
    zip::ZipArchive::new(io::BufReader::new(file)).map_err(zip_error)?;

  let html = match zip.by_name("index.html") {
    Ok(mut index) => {
      let mut bytes = Vec::new();
      io::Read::read_to_end(&mut index, &mut bytes)
        .map_err(|source| zip_error(source.into()))?;
      String::from_utf8_lossy(&bytes).into_owned()
    }
    Err(zip::result::ZipError::FileNotFound) => return Ok(None),
    Err(source) => return Err(zip_error(source)),
  };

  let mut attempts: collections::BTreeMap<String, attempt::Attempt> =
    collections::BTreeMap::new();
  for index in 0..zip.len() {
    let (folder, name, entry_name) = {
      let file = zip.by_index_raw(index).map_err(zip_error)?;
      let enclosed = file.enclosed_name();
      let Some(parts) = enclosed.as_deref().and_then(entry::split) else {
        continue;
      };
      if file.is_dir() || entry::is_junk(&parts) {
        continue;
      }
      let [folder, rest @ ..] = parts.as_slice() else {
        continue;
      };
      if rest.is_empty() {
        continue;
      }
      ((*folder).to_owned(), rest.join("/"), file.name().to_owned())
    };

    let attempt = match attempts.entry(folder) {
      collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
      collections::btree_map::Entry::Vacant(slot) => {
        let attempt = attempt::Attempt::from_folder(slot.key())?;
        slot.insert(attempt)
      }
    };
    let location = crate::Location::Entry(entry_name);
    if entry::is_zip(&name) {
      let mut bytes = Vec::new();
      let mut file = zip.by_index(index).map_err(zip_error)?;
      io::Read::read_to_end(&mut file, &mut bytes)
        .map_err(|source| zip_error(source.into()))?;
      attempt.files.extend(nested::files(
        io::Cursor::new(bytes),
        name,
        location,
      ));
    } else {
      attempt.files.push(crate::File { name, location });
    }
  }

  Ok(Some(attempt::Listing {
    html,
    attempts: attempts.into_values().collect(),
  }))
}
