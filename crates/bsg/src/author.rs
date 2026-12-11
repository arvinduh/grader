//! Helps an agent write `spec.toml` and verifies it against the assignment's
//! own notebooks.
//!
//! Reading the spec file is `config::spec`'s job and grading with it is
//! `evidence`'s; this module only compares a spec with `source/` and, when an
//! assignment has no source, recovers its prompts from submissions.

use std::{collections, fs, io, path};

use notebook;

use crate::config::spec;
use crate::evidence;

/// Something wrong with a spec.
#[derive(Debug, thiserror::Error)]
pub enum Finding {
  /// The spec contradicts itself.
  #[error(transparent)]
  Spec(#[from] spec::Problem),
  /// A task's `find` is in neither the starter nor the solution.
  #[error("task {task}: `find` is in neither starter.ipynb nor solution.ipynb")]
  Unlocated {
    /// The task id.
    task: String,
  },
  /// The solution fails one of a task's checks, so the checks are wrong.
  #[error("task {task}: solution.ipynb fails its checks")]
  SolutionFails {
    /// The task id.
    task: String,
  },
}

/// Checks a spec on its own and against `source/`'s starter and solution.
///
/// # Errors
///
/// Fails when a reference notebook exists but cannot be read.
pub fn verify(
  spec: &spec::Spec,
  source: &path::Path,
) -> io::Result<Vec<Finding>> {
  let mut findings: Vec<Finding> =
    spec.problems().into_iter().map(Finding::from).collect();
  let anchors: Vec<&str> = spec.tasks.iter().map(|t| t.find.as_str()).collect();
  let starter = evidence::notebook_at(&source.join("starter.ipynb"))?;
  let solution = evidence::notebook_at(&source.join("solution.ipynb"))?;
  if starter.is_none() && solution.is_none() {
    return Ok(findings);
  }
  let slices = |nb: &Option<notebook::Notebook>| {
    nb.as_ref().map(|n| notebook::slice(n.cells(), &anchors))
  };
  let (starter_slices, solution_slices) = (slices(&starter), slices(&solution));
  for (index, task) in spec.tasks.iter().enumerate() {
    let located = |s: &Option<Vec<notebook::Slice>>| {
      s.as_ref().is_some_and(|s| s[index].located)
    };
    if !located(&starter_slices) && !located(&solution_slices) {
      findings.push(Finding::Unlocated {
        task: task.id.clone(),
      });
    }
    if let (Some(nb), Some(slices)) = (&solution, &solution_slices)
      && !task.checks.is_empty()
    {
      let cells = nb.cells()[slices[index].cells.clone()].iter();
      let part = evidence::Part::of(true, cells);
      if !task.passes(&part.code(), &part.output()) {
        findings.push(Finding::SolutionFails {
          task: task.id.clone(),
        });
      }
    }
  }
  Ok(findings)
}

/// What an agent reads to write a spec: the assignment's own files.
#[derive(Debug)]
pub struct Guide {
  /// Every file in `source/`, by name.
  pub files: Vec<String>,
  /// The first line of each markdown cell of `starter.ipynb`.
  pub headings: Vec<String>,
  /// `solution.ipynb`, reduced the way batches show submissions.
  pub solution: Option<String>,
}

/// Reads `source/` into a [`Guide`]; empty when there is no `source/`.
///
/// # Errors
///
/// Fails when the folder or a reference notebook cannot be read.
pub fn guide(source: &path::Path) -> io::Result<Guide> {
  let mut files = Vec::new();
  if source.is_dir() {
    for entry in fs::read_dir(source)? {
      let path = entry?.path();
      if path.is_file()
        && let Some(name) = path.file_name()
      {
        files.push(name.to_string_lossy().into_owned());
      }
    }
  }
  files.sort();
  let headings = evidence::notebook_at(&source.join("starter.ipynb"))?
    .map_or_else(Vec::new, |nb| {
      nb.cells()
        .iter()
        .filter(|c| matches!(c.kind, notebook::Kind::Markdown))
        .filter_map(|c| c.source.lines().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().to_owned())
        .collect()
    });
  let solution =
    evidence::notebook_at(&source.join("solution.ipynb"))?.map(|nb| {
      evidence::Common::default()
        .render(&evidence::Part::of(true, nb.cells().iter()))
    });
  Ok(Guide {
    files,
    headings,
    solution,
  })
}

/// Returns the markdown cells most submissions share, in the order the first
/// submission holding each shows them: the assignment's prompts, recovered
/// when there is no `source/`. Files that are not notebooks are skipped.
///
/// # Errors
///
/// Fails when a submitted file cannot be read.
pub fn shared_prose(
  submissions: &[Vec<path::PathBuf>],
) -> io::Result<Vec<String>> {
  let mut order: Vec<(String, String)> = Vec::new();
  let mut ordered = collections::HashSet::new();
  let mut groups = Vec::new();
  for files in submissions {
    let mut keys = collections::HashSet::new();
    for file in files {
      let nb = match evidence::notebook_at(file) {
        Ok(Some(nb)) => nb,
        Ok(None) => continue,
        Err(err) if err.kind() == io::ErrorKind::InvalidData => continue,
        Err(err) => return Err(err),
      };
      for cell in nb.cells() {
        if !matches!(cell.kind, notebook::Kind::Markdown) {
          continue;
        }
        let key = notebook::normalize(&cell.source);
        if !key.is_empty()
          && keys.insert(key.clone())
          && ordered.insert(key.clone())
        {
          order.push((key, cell.source.trim().to_owned()));
        }
      }
    }
    groups.push(keys);
  }
  let common = evidence::shared(groups, submissions.len().div_ceil(2).max(2));
  Ok(
    order
      .into_iter()
      .filter(|(key, _)| common.contains(key))
      .map(|(_, text)| text)
      .collect(),
  )
}
