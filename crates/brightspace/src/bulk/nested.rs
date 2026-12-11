//! Unpacks a zip a student uploaded into the files of their attempt.
//!
//! Only one level is unpacked: a zip inside a student's zip stays a file.
//! Finding student zips belongs to `archive` and `folder`.

use std::io;

use zip;

use crate::bulk::entry;

/// Lists the files inside the student zip at `location`, named as files of
/// the attempt.
///
/// `name` is the zip's path inside the attempt; its files land in the same
/// folder. A wrapper folder every file shares is dropped. The zip itself is
/// kept as a plain file when it cannot be read or holds no files.
pub fn files<R: io::Read + io::Seek>(
  reader: R,
  name: String,
  location: crate::Location,
) -> Vec<crate::File> {
  match expand(reader, &name, &location) {
    Ok(files) if !files.is_empty() => files,
    _ => vec![crate::File { name, location }],
  }
}

/// Lists a zip's files other than junk, renamed into the attempt.
fn expand<R: io::Read + io::Seek>(
  reader: R,
  name: &str,
  outer: &crate::Location,
) -> zip::result::ZipResult<Vec<crate::File>> {
  let mut zip = zip::ZipArchive::new(reader)?;
  let mut found: Vec<(String, String)> = Vec::new();
  for index in 0..zip.len() {
    let inner = zip.by_index_raw(index)?;
    if inner.is_dir() {
      continue;
    }
    let enclosed = inner.enclosed_name();
    if let Some(parts) = enclosed.as_deref().and_then(entry::split)
      && !entry::is_junk(&parts)
    {
      found.push((parts.join("/"), inner.name().to_owned()));
    }
  }

  let wrapper = found.first().and_then(|(path, _)| {
    let prefix = &path[..=path.find('/')?];
    let shared = found.iter().all(|(path, _)| path.starts_with(prefix));
    shared.then_some(prefix.len())
  });
  let strip = wrapper.unwrap_or(0);
  let dir = name.rfind('/').map_or("", |i| &name[..=i]);

  Ok(
    found
      .into_iter()
      .map(|(path, inner)| crate::File {
        name: format!("{dir}{}", &path[strip..]),
        location: crate::Location::Inner {
          outer: Box::new(outer.clone()),
          inner,
        },
      })
      .collect(),
  )
}
