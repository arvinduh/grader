//! Classifies the relative paths of submitted files.
//!
//! Decides which paths are OS or editor junk, which name a zip, and how a
//! browser copy suffix like ` (1)` comes off a name. Walking zips and folders
//! belongs to `archive`, `folder` and `nested`.

use std::path;

/// Splits a sanitized relative path into UTF-8 components.
///
/// Returns `None` for a path with a non-UTF-8, root or parent component.
pub fn split(path: &path::Path) -> Option<Vec<&str>> {
  path
    .components()
    .filter(|part| *part != path::Component::CurDir)
    .map(|part| match part {
      path::Component::Normal(part) => part.to_str(),
      _ => None,
    })
    .collect()
}

/// Reports whether a path, given as its components, is OS, editor or tooling
/// debris not worth grading.
///
/// Covers hidden files and folders (`.DS_Store`, `._*`, `.ipynb_checkpoints/`),
/// `__MACOSX/`, `__pycache__/`, Office lock files (`~$*`), `Thumbs.db` and
/// `desktop.ini`.
pub fn is_junk<S: AsRef<str>>(parts: &[S]) -> bool {
  let hidden = parts.iter().map(AsRef::as_ref).any(|part| {
    part.starts_with('.')
      || part.starts_with("~$")
      || matches!(part, "__MACOSX" | "__pycache__")
  });
  let windows = parts.last().map(AsRef::as_ref).is_some_and(|name| {
    name.eq_ignore_ascii_case("thumbs.db")
      || name.eq_ignore_ascii_case("desktop.ini")
  });
  hidden || windows
}

/// Reports whether a path names a `.zip` file, ignoring case.
pub fn is_zip<P: AsRef<path::Path>>(path: P) -> bool {
  path
    .as_ref()
    .extension()
    .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

/// Splits a browser copy suffix off the file name of a `/`-separated path.
///
/// Returns the path without the suffix and the copy number, `0` when there is
/// no suffix: `hw (2).ipynb` gives `("hw.ipynb", 2)`.
pub fn strip_copy(path: &str) -> (String, u32) {
  let name_start = path.rfind('/').map_or(0, |i| i + 1);
  let ext_start = path[name_start..]
    .rfind('.')
    .filter(|&i| i > 0)
    .map_or(path.len(), |i| name_start + i);
  let (base, ext) = path.split_at(ext_start);
  let stripped = base
    .strip_suffix(')')
    .and_then(|base| base.rsplit_once('('))
    .and_then(|(head, digits)| {
      let head = head.trim_end();
      if head.len() <= name_start || !digits.bytes().all(|b| b.is_ascii_digit())
      {
        return None;
      }
      Some((head, digits.parse().ok()?))
    });
  match stripped {
    Some((head, copy)) => (format!("{head}{ext}"), copy),
    None => (path.to_owned(), 0),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn strips_copy_suffix() {
    let cases = [
      ("hw (2).ipynb", "hw.ipynb", 2),
      ("dir/hw(1).py", "dir/hw.py", 1),
      ("Assignment_11 (1).ipynb", "Assignment_11.ipynb", 1),
      ("hw.ipynb", "hw.ipynb", 0),
      ("(1).ipynb", "(1).ipynb", 0),
      ("hw (v2).ipynb", "hw (v2).ipynb", 0),
      ("hw ().ipynb", "hw ().ipynb", 0),
      ("Makefile (3)", "Makefile", 3),
      ("a (1)/b.py", "a (1)/b.py", 0),
    ];
    for (path, want, copy) in cases {
      assert_eq!(strip_copy(path), (want.to_owned(), copy), "`{path}`");
    }
  }

  #[test]
  fn spots_junk() {
    for path in [
      ".DS_Store",
      "__MACOSX/hw/._a.py",
      "._hw.ipynb",
      "hw/.ipynb_checkpoints/a.ipynb",
      "src/__pycache__/a.pyc",
      "~$report.docx",
      "pics/Thumbs.db",
      "desktop.ini",
    ] {
      let parts: Vec<&str> = path.split('/').collect();
      assert!(is_junk(&parts), "`{path}` is junk");
    }
    for path in ["hw.ipynb", "src/a.py", "data/train.csv"] {
      let parts: Vec<&str> = path.split('/').collect();
      assert!(!is_junk(&parts), "`{path}` is kept");
    }
  }

  #[test]
  fn spots_zip() {
    assert!(is_zip("a/b.ZIP"), "upper-case extension");
    assert!(!is_zip("a.zip.txt"), "other extension");
  }
}
