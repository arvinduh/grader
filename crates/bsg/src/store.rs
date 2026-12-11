//! Reads and writes the TOML and JSON files bsg keeps.
//!
//! Every parse failure becomes an `io::Error` of kind `InvalidData` naming
//! the file, so callers report one error type. What the files contain belongs
//! to the modules that define their types.

use std::{fs, io, path};

use serde;
use serde_json;
use toml;

/// Reads a TOML file into `T`.
///
/// # Errors
///
/// Fails when the file cannot be read or does not parse as `T`.
pub fn read_toml<T: serde::de::DeserializeOwned>(
  path: &path::Path,
) -> io::Result<T> {
  let text = fs::read_to_string(path)?;
  toml::from_str(&text).map_err(|err| invalid(path, &err))
}

/// Reads a JSON file into `T`, or returns `T::default()` when it is missing.
///
/// # Errors
///
/// Fails when the file exists but cannot be read or parsed.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(
  path: &path::Path,
) -> io::Result<T> {
  match fs::read(path) {
    Ok(bytes) => {
      serde_json::from_slice(&bytes).map_err(|err| invalid(path, &err))
    }
    Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(T::default()),
    Err(err) => Err(err),
  }
}

/// Writes `value` as pretty JSON, replacing the file atomically.
///
/// # Errors
///
/// Fails when the parent folder cannot be created or the file written.
pub fn write_json<T: serde::Serialize>(
  path: &path::Path,
  value: &T,
) -> io::Result<()> {
  let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
  write_atomic(path, &bytes)
}

/// Writes `value` as TOML, replacing the file atomically.
///
/// # Errors
///
/// Fails when the value cannot be serialized or the file written.
pub fn write_toml<T: serde::Serialize>(
  path: &path::Path,
  value: &T,
) -> io::Result<()> {
  let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
  write_atomic(path, text.as_bytes())
}

/// Writes `bytes` beside `path` and renames over it, so a crash never leaves
/// a half-written file.
fn write_atomic(path: &path::Path, bytes: &[u8]) -> io::Result<()> {
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent)?;
  }
  let mut temp = path.as_os_str().to_owned();
  temp.push(".tmp");
  fs::write(&temp, bytes)?;
  fs::rename(&temp, path)
}

/// Wraps a parse error with the file it came from.
fn invalid(path: &path::Path, err: &dyn std::fmt::Display) -> io::Error {
  io::Error::new(
    io::ErrorKind::InvalidData,
    format!("{}: {err}", path.display()),
  )
}
