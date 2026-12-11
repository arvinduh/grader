//! `grading/<assignment>/evidence/<slug>.json`: each task's slice of a
//! submission, without the assignment's own cells.
//!
//! Built once per submission and rebuilt only when its files or the spec
//! change. Parsing and slicing notebooks belongs to the `notebook` crate.
//! Evidence keeps every cell the student may have written; [`Common`] later
//! collapses cells most of the class shares, when rendering for the agent.

use std::hash::Hasher;
use std::{collections, fs, hash, io, path};

use notebook;
use serde;

use crate::config::spec;
use crate::state::grades;
use crate::store;

/// One submission's evidence.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Evidence {
  /// Identifies the files and spec it was built from.
  fingerprint: String,
  /// Each task's slice, by task id.
  pub tasks: collections::BTreeMap<String, Part>,
  /// Submitted files bsg cannot read, by name.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub unreadable: Vec<String>,
}

/// One task's slice of a submission.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Part {
  /// Whether the task's heading was found; when not, `cells` is a guess.
  pub located: bool,
  /// The cells not copied from the starter or the solution's prose.
  pub cells: Vec<Cell>,
  /// Kinds of secrets masked in the slice, such as `OpenAI`.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub secrets: Vec<String>,
}

/// One reduced cell, secrets already masked.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Cell {
  /// Code rather than prose.
  pub code: bool,
  /// The cell's source.
  pub source: String,
  /// The cell's reduced text output; empty for prose and silent code.
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub output: String,
}

impl Evidence {
  /// Reads cached evidence, or none when it was never built.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_json(path)
  }
}

impl Part {
  /// The slice's code, one cell per paragraph, for checks.
  #[must_use]
  pub fn code(&self) -> String {
    self.join(|c| c.code.then_some(c.source.as_str()))
  }

  /// The slice's outputs, one cell per paragraph, for checks.
  #[must_use]
  pub fn output(&self) -> String {
    self.join(|c| c.code.then_some(c.output.as_str()))
  }

  /// Joins one field of the matching cells with blank lines.
  fn join<'a>(&'a self, field: impl Fn(&'a Cell) -> Option<&'a str>) -> String {
    let parts: Vec<&str> = self.cells.iter().filter_map(field).collect();
    parts.join("\n\n")
  }
}

/// The assignment's own cells, which are never the student's work.
#[derive(Debug)]
pub struct Reference {
  /// Starter cells and solution markdown.
  boilerplate: notebook::Boilerplate,
  /// Identifies the reference files, so evidence is rebuilt when they change.
  print: String,
}

impl Reference {
  /// Loads `starter.ipynb` and `solution.ipynb` from an assignment's
  /// `source/`; either may be missing.
  ///
  /// # Errors
  ///
  /// Fails when a file exists but cannot be read or parsed.
  pub fn load(source: &path::Path) -> io::Result<Self> {
    let paths = [source.join("starter.ipynb"), source.join("solution.ipynb")];
    let starter = notebook_at(&paths[0])?;
    let solution = notebook_at(&paths[1])?;
    let present: Vec<path::PathBuf> =
      paths.into_iter().filter(|p| p.is_file()).collect();
    Ok(Self {
      boilerplate: notebook::Boilerplate::new(
        starter.as_ref(),
        solution.as_ref(),
      ),
      print: fingerprint("", &present)?,
    })
  }
}

/// Reads a notebook when the file exists.
///
/// # Errors
///
/// Fails when the file exists but cannot be read or parsed.
pub fn notebook_at(
  path: &path::Path,
) -> io::Result<Option<notebook::Notebook>> {
  match fs::read(path) {
    Ok(bytes) => notebook::Notebook::parse(&bytes)
      .map(Some)
      .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err)),
    Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
    Err(err) => Err(err),
  }
}

/// Reads a submitted file as cells: notebooks parsed, source files as one
/// code cell, text files as one prose cell; `None` for anything else, and
/// for notebooks that are not valid JSON.
fn cells_of(path: &path::Path) -> io::Result<Option<notebook::Notebook>> {
  let ext = path
    .extension()
    .map_or_else(String::new, |e| e.to_string_lossy().to_lowercase());
  Ok(match ext.as_str() {
    "ipynb" => notebook::Notebook::parse(&fs::read(path)?).ok(),
    "py" | "r" | "sql" | "js" | "ts" | "java" | "c" | "cpp" => {
      Some(notebook::Notebook::from_code(&fs::read_to_string(path)?))
    }
    "md" | "txt" => Some(notebook::Notebook::from_markdown(
      &fs::read_to_string(path)?,
    )),
    _ => None,
  })
}

/// Renders a whole file the way evidence shows it, for writing specs; `None`
/// when bsg cannot read the file.
///
/// # Errors
///
/// Fails when the file cannot be read.
pub fn render_file(path: &path::Path) -> io::Result<Option<String>> {
  let Some(nb) = cells_of(path)? else {
    return Ok(None);
  };
  let part = Part {
    located: true,
    cells: nb
      .into_cells()
      .into_iter()
      .map(|cell| Cell {
        code: matches!(cell.kind, notebook::Kind::Code),
        source: cell.source,
        output: cell.output,
      })
      .collect(),
    secrets: Vec::new(),
  };
  Ok(Some(Common::default().render(&part)))
}

/// Identifies bsg's version, a spec and a set of files by size and
/// modification time, so stale evidence is rebuilt without reading file
/// contents.
fn fingerprint(spec_text: &str, files: &[path::PathBuf]) -> io::Result<String> {
  let mut hasher = hash::DefaultHasher::new();
  // A new bsg may slice or reduce differently.
  hasher.write(env!("CARGO_PKG_VERSION").as_bytes());
  hasher.write(spec_text.as_bytes());
  for file in files {
    let meta = fs::metadata(file)?;
    hasher.write(file.as_os_str().as_encoded_bytes());
    hasher.write_u64(meta.len());
    if let Ok(modified) = meta.modified() {
      hasher.write(format!("{modified:?}").as_bytes());
    }
  }
  Ok(format!("{:016x}", hasher.finish()))
}

/// Builds evidence from a submission's files, read in the order given as one
/// notebook.
fn build(
  spec: &spec::Spec,
  reference: &Reference,
  files: &[path::PathBuf],
  fingerprint: String,
) -> io::Result<Evidence> {
  let mut cells = Vec::new();
  let mut unreadable = Vec::new();
  for file in files {
    match cells_of(file)? {
      Some(nb) => cells.extend(nb.into_cells()),
      None => unreadable.push(
        file
          .file_name()
          .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
      ),
    }
  }
  let anchors: Vec<&str> = spec.tasks.iter().map(|t| t.find.as_str()).collect();
  let slices = notebook::slice(&cells, &anchors);
  let mut tasks = collections::BTreeMap::new();
  for (task, slice) in spec.tasks.iter().zip(slices) {
    let mut part = Part {
      located: slice.located,
      ..Part::default()
    };
    for cell in &cells[slice.cells] {
      if reference.boilerplate.contains(cell) {
        continue;
      }
      for kind in &cell.secrets {
        if !part.secrets.iter().any(|k| k == kind) {
          part.secrets.push((*kind).to_owned());
        }
      }
      part.cells.push(Cell {
        code: matches!(cell.kind, notebook::Kind::Code),
        source: cell.source.clone(),
        output: cell.output.clone(),
      });
    }
    tasks.insert(task.id.clone(), part);
  }
  Ok(Evidence {
    fingerprint,
    tasks,
    unreadable,
  })
}

/// Returns a submission's evidence from the cache at `cache`, rebuilding it
/// when the spec, the reference notebooks or the submitted files changed.
///
/// # Errors
///
/// Fails when a file cannot be read or the cache cannot be written.
///
/// # Side Effects
///
/// Writes `cache` when the evidence is rebuilt.
pub fn cached(
  cache: &path::Path,
  spec: &spec::Spec,
  spec_text: &str,
  reference: &Reference,
  files: &[path::PathBuf],
) -> io::Result<Evidence> {
  let print = fingerprint(&format!("{spec_text}{}", reference.print), files)?;
  let old: Evidence = store::read_json(cache).unwrap_or_default();
  if old.fingerprint == print {
    return Ok(old);
  }
  let evidence = build(spec, reference, files, print)?;
  store::write_json(cache, &evidence)?;
  Ok(evidence)
}

/// Gives full credit where every check passes and warns once per kind of
/// exposed key, on the first task showing it; returns how many tasks it
/// decided.
///
/// Only undecided, located tasks are judged, so a check never overrides the
/// agent or the TA and never guesses from a slice it could not find.
pub fn judge(
  spec: &spec::Spec,
  evidence: &Evidence,
  grades: &mut grades::Grades,
  student: &str,
) -> usize {
  let mut warned: Vec<&str> = Vec::new();
  for task in &spec.tasks {
    let Some(part) = evidence.tasks.get(&task.id) else {
      continue;
    };
    for kind in &part.secrets {
      if warned.contains(&kind.as_str()) {
        continue;
      }
      warned.push(kind);
      grades.warn(
        student,
        grades::Warning {
          task: task.id.clone(),
          text: format!(
            "Please do not expose your API key ({kind}); revoke it and load \
             keys from an environment variable"
          ),
        },
      );
    }
  }
  let mut decided = 0;
  for task in &spec.tasks {
    let Some(part) = evidence.tasks.get(&task.id) else {
      continue;
    };
    let undecided = grades.decision(student, &task.id).is_none();
    if undecided && part.located && task.passes(&part.code(), &part.output()) {
      grades
        .students
        .entry(student.to_owned())
        .or_default()
        .tasks
        .insert(
          task.id.clone(),
          grades::Decision::Decided {
            by: grades::By::Check,
            marks: Vec::new(),
          },
        );
      decided += 1;
    }
  }
  decided
}

/// Cells that most of the class submitted unchanged for one task, such as
/// prompt text copied from an assignment with no starter.
#[derive(Debug, Default)]
pub struct Common {
  /// Whitespace-collapsed source and output of each shared cell.
  cells: collections::HashSet<(String, String)>,
}

impl Common {
  /// Collects cells found in at least half of `parts`, and in at least three.
  #[must_use]
  pub fn of(parts: &[&Part]) -> Self {
    let mut counts: collections::HashMap<(String, String), usize> =
      collections::HashMap::new();
    for part in parts {
      let unique: collections::HashSet<(String, String)> =
        part.cells.iter().map(key).collect();
      for cell in unique {
        *counts.entry(cell).or_default() += 1;
      }
    }
    let least = parts.len().div_ceil(2).max(3);
    Self {
      cells: counts
        .into_iter()
        .filter(|(_, n)| *n >= least)
        .map(|(cell, _)| cell)
        .collect(),
    }
  }

  /// Renders a part compactly: `[md]` prose, `[code]` source, `[out]`
  /// output, and one `[shared]` line for each cell most of the class has.
  #[must_use]
  pub fn render(&self, part: &Part) -> String {
    let mut text = String::new();
    for cell in &part.cells {
      if self.cells.contains(&key(cell)) {
        let first = cell.source.trim().lines().next().unwrap_or_default();
        let first: String = first.chars().take(80).collect();
        text.push_str("[shared] ");
        text.push_str(&first);
        text.push('\n');
      } else if cell.code {
        text.push_str("[code]\n");
        text.push_str(cell.source.trim_end());
        text.push('\n');
        if !cell.output.trim().is_empty() {
          text.push_str("[out]\n");
          text.push_str(cell.output.trim_end());
          text.push('\n');
        }
      } else {
        text.push_str("[md] ");
        text.push_str(cell.source.trim());
        text.push('\n');
      }
    }
    text
  }
}

/// A cell's identity for [`Common`]: whitespace-collapsed source and output.
fn key(cell: &Cell) -> (String, String) {
  (
    notebook::normalize(&cell.source),
    notebook::normalize(&cell.output),
  )
}

#[cfg(test)]
mod tests {
  use super::*;

  fn part(sources: &[&str]) -> Part {
    Part {
      located: true,
      cells: sources
        .iter()
        .map(|s| Cell {
          code: true,
          source: (*s).to_owned(),
          output: String::new(),
        })
        .collect(),
      secrets: Vec::new(),
    }
  }

  #[test]
  fn collapses_cells_most_of_the_class_shares() {
    let parts = [
      part(&["import os", "x = 1"]),
      part(&["import  os", "x = 2"]),
      part(&["import os", "x = 3"]),
      part(&["y = 4"]),
    ];
    let refs: Vec<&Part> = parts.iter().collect();
    let common = Common::of(&refs);
    assert_eq!(
      common.render(&parts[0]),
      "[shared] import os\n[code]\nx = 1\n",
      "shared cell collapses, own cell stays"
    );
  }
}
