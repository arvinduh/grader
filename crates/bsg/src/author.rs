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
  let starter_slices = starter
    .as_ref()
    .map(|n| notebook::slice(n.cells(), &anchors));
  let solution_slices = solution
    .as_ref()
    .map(|n| notebook::slice(n.cells(), &anchors));
  for (index, task) in spec.tasks.iter().enumerate() {
    let located = |slices: &Option<Vec<notebook::Slice>>| {
      slices.as_ref().is_some_and(|s| s[index].located)
    };
    if !located(&starter_slices) && !located(&solution_slices) {
      findings.push(Finding::Unlocated {
        task: task.id.clone(),
      });
    }
    if let (Some(nb), Some(slices)) = (&solution, &solution_slices)
      && !task.checks.is_empty()
    {
      let cells = &nb.cells()[slices[index].cells.clone()];
      let (code, output) = code_and_output(cells);
      if !task.passes(&code, &output) {
        findings.push(Finding::SolutionFails {
          task: task.id.clone(),
        });
      }
    }
  }
  Ok(findings)
}

/// Joins the code and the outputs of a slice's code cells.
fn code_and_output(cells: &[notebook::Cell]) -> (String, String) {
  let code: Vec<&str> = cells
    .iter()
    .filter(|c| matches!(c.kind, notebook::Kind::Code))
    .map(|c| c.source.as_str())
    .collect();
  let output: Vec<&str> = cells
    .iter()
    .filter(|c| matches!(c.kind, notebook::Kind::Code))
    .map(|c| c.output.as_str())
    .collect();
  (code.join("\n\n"), output.join("\n\n"))
}

/// One file of `source/`, reduced like evidence when bsg can read it.
#[derive(Debug)]
pub struct Source {
  /// The file name.
  pub name: String,
  /// Its cells rendered as `[md]`/`[code]`/`[out]`; `None` for PDFs, data
  /// and other files bsg cannot read.
  pub text: Option<String>,
}

/// Lists `source/` with each readable file reduced.
///
/// # Errors
///
/// Fails when the folder or a file cannot be read.
pub fn sources(source: &path::Path) -> io::Result<Vec<Source>> {
  let mut files = Vec::new();
  if !source.is_dir() {
    return Ok(files);
  }
  for entry in fs::read_dir(source)? {
    let path = entry?.path();
    if !path.is_file() {
      continue;
    }
    files.push(Source {
      name: path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
      text: evidence::render_file(&path)?,
    });
  }
  files.sort_by(|a, b| a.name.cmp(&b.name));
  Ok(files)
}

/// Returns the markdown cells most submissions share, in the order the first
/// submission holding each shows them: the assignment's prompts, recovered
/// when there is no `source/`.
///
/// # Errors
///
/// Fails when a submitted notebook cannot be read.
pub fn shared_prose(
  submissions: &[Vec<path::PathBuf>],
) -> io::Result<Vec<String>> {
  let mut counts: collections::HashMap<String, usize> =
    collections::HashMap::new();
  let mut order: Vec<(String, String)> = Vec::new();
  for files in submissions {
    let mut seen = collections::HashSet::new();
    for file in files {
      let Some(nb) = evidence::notebook_at(file).ok().flatten() else {
        continue;
      };
      for cell in nb.cells() {
        if !matches!(cell.kind, notebook::Kind::Markdown) {
          continue;
        }
        let key = notebook::normalize(&cell.source);
        if key.is_empty() || !seen.insert(key.clone()) {
          continue;
        }
        let count = counts.entry(key.clone()).or_default();
        if *count == 0 {
          order.push((key, cell.source.trim().to_owned()));
        }
        *count += 1;
      }
    }
  }
  let least = submissions.len().div_ceil(2).max(2);
  Ok(
    order
      .into_iter()
      .filter(|(key, _)| counts[key] >= least)
      .map(|(_, text)| text)
      .collect(),
  )
}
