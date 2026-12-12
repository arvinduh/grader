//! `bsg spec`: prints what an agent needs to write an assignment's spec, or
//! checks one.
//!
//! Comparing a spec with the assignment's notebooks belongs to
//! `bsg::author`; this only formats the result.

use std::fmt::Write;
use std::path;

use bsg::author;
use bsg::config::spec;
use bsg::state::manifest;

use crate::cli;

/// The spec format, printed for agents writing one.
const FORMAT: &str = r#"## Format
```toml
#:schema https://raw.githubusercontent.com/arvinduh/grader/main/schemas/spec.schema.json
title = "Homework 10: LLM applications"
total = 100                 # task points must add up to this
# warnings = false          # optional; default true; false omits 0-point warnings

[[task]]
id = "T1"                   # the label notes use: -5: (T1.2) …
title = "Task 1: Named entity recognition"
points = 40
find = "Named Entity Recognition"  # text of the markdown heading that starts the task
criteria = """
The rubric for this task, item by item (T1.1 10 pts: …; T1.2 …), with how to
give partial credit. Graders read only this, the solution and the rulings.
"""
solution = '''
the solution's key lines, 5–30 lines
'''

[[task.check]]               # optional; all must match for automatic full credit
code = 'pipeline\(\s*"ner"'  # regex over the student's code in this task
[[task.check]]
output = 'PERSON'            # regex over the task's outputs
```
- One task per heading the notebooks share; rubric items go in `criteria`.
- `find` must appear in the starter or solution, in task order.
- Add checks only when matching them means the whole task is done; tasks
  with written answers get none.
- Run `bsg spec <id> --check` until it passes."#;

/// Arguments for `bsg spec`.
#[derive(clap::Args)]
pub struct Args {
  /// The assignment id.
  assignment: String,
  /// Validate the spec instead of describing how to write it.
  #[arg(long)]
  check: bool,
}

impl Args {
  /// Prints the authoring guide, or checks the spec.
  ///
  /// # Errors
  ///
  /// Fails when the assignment is unknown, a file cannot be read, or the
  /// check finds problems.
  pub fn run(self, course: &cli::Course) -> Result<String, cli::Error> {
    let id = self.assignment;
    if course.course.get(&id).is_none() {
      return Err(cli::Error::UnknownAssignment(id));
    }
    let workspace = &course.workspace;
    if self.check {
      let spec = spec::Spec::read(&workspace.spec_file(&id))?;
      let findings = author::verify(&spec, &workspace.source(&id))?;
      if findings.is_empty() {
        return Ok(format!(
          "{id}: spec ok, {} tasks, {} points",
          spec.tasks.len(),
          cli::number(spec.total)
        ));
      }
      let list: Vec<String> =
        findings.iter().map(|f| format!("- {f}")).collect();
      return Err(cli::Error::Spec(list.join("\n")));
    }
    guide(course, &id)
  }
}

/// Prints the format and the assignment's own materials.
fn guide(course: &cli::Course, id: &str) -> Result<String, cli::Error> {
  let workspace = &course.workspace;
  let mut out = format!(
    "# Write assignments/{id}/spec.toml\nRead the materials below, then write \
     the spec. Never open .ipynb files yourself.\n\n{FORMAT}\n\n"
  );
  let guide = author::guide(&workspace.source(id))?;
  if guide.files.is_empty() {
    let manifest = manifest::Manifest::read(&workspace.manifest_file(id))?;
    let root = workspace.submissions(id);
    let files: Vec<Vec<path::PathBuf>> = manifest
      .students
      .values()
      .map(|e| e.files.iter().map(|f| root.join(&f.path)).collect())
      .collect();
    out.push_str(
      "## Prompts shared by most submissions\nThere is no source/ folder, so \
       these are the markdown cells most students kept from the assignment. \
       Ask the user for the rubric if they have one.\n\n",
    );
    let shared = author::shared_prose(&files)?;
    if shared.is_empty() {
      out.push_str(
        "Submissions share no prompt text, so the assignment is probably \
         open-ended. Ask the user for its prompt and rubric and save them in \
         source/. A spec with one task and `find = \"\"` grades each whole \
         notebook.\n",
      );
    }
    for prose in shared {
      let _ = writeln!(out, "~~~~\n{prose}\n~~~~");
    }
    return Ok(out);
  }
  let _ = writeln!(
    out,
    "## source/\n{}\nRead the PDFs and other documents yourself; they usually \
     hold the rubric. Never open the notebooks.\n",
    guide.files.join(", ")
  );
  if !guide.headings.is_empty() {
    out.push_str("## Starter headings (anchor tasks on these)\n");
    for heading in &guide.headings {
      let _ = writeln!(out, "- {heading}");
    }
    out.push('\n');
  }
  if let Some(solution) = guide.solution {
    let _ = writeln!(out, "## solution.ipynb\n~~~~\n{solution}~~~~");
  }
  Ok(out)
}
