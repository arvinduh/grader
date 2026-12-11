//! `bsg show`: the grade table a TA types into Brightspace, an overview of
//! every assignment, or one student's decisions.
//!
//! Rows and grades come from `bsg::summary`; this only formats them as
//! Markdown.

use std::fmt::Write;
use std::process;

use bsg::config::{spec, term};
use bsg::state::{grades, manifest, roster};
use bsg::{evidence, summary};

use crate::cli;

/// Arguments for `bsg show`.
#[derive(clap::Args)]
pub struct Args {
  /// The assignment; every assignment's progress when omitted.
  assignment: Option<String>,
  /// A student's slug, to show their decisions and files.
  student: Option<String>,
  /// Open the student's files with macOS `open`.
  #[arg(long, requires = "student")]
  open: bool,
  /// Only this TA group's students (a name from term.toml [groups]).
  #[arg(short, long)]
  group: Option<String>,
  /// Print the student's whole slice of this task, uncut.
  #[arg(long, requires = "student")]
  task: Option<String>,
}

impl Args {
  /// Prints the overview, the table or one student.
  ///
  /// # Errors
  ///
  /// Fails when a file cannot be read, or an assignment, student or group is
  /// unknown.
  pub fn run(self, course: &cli::Course) -> Result<String, cli::Error> {
    let workspace = &course.workspace;
    let term = term::Term::read(&workspace.term_file())?;
    let roster = roster::Roster::read(&workspace.roster_file())?;
    let members = cli::members(&term, &roster, self.group.as_deref())?;
    let Some(id) = self.assignment else {
      return overview(course, &members);
    };
    if course.course.get(&id).is_none() {
      return Err(cli::Error::UnknownAssignment(id));
    }
    let spec = spec::Spec::read(&workspace.spec_file(&id))?;
    let manifest = manifest::Manifest::read(&workspace.manifest_file(&id))?;
    let grades = grades::Grades::read(&workspace.grades_file(&id))?;
    if let Some(slug) = self.student {
      if let Some(task) = self.task {
        return slice(course, &id, &slug, &task);
      }
      return student(course, &id, &spec, &manifest, &grades, &slug, self.open);
    }
    let charges = summary::charges(workspace, &course.course, &term, &id)?;
    let rows = summary::rows(&roster, &spec, &manifest, &grades, &charges);
    Ok(table(&rows, &members))
  }
}

/// One line per assignment with submissions: how far grading has come.
fn overview(
  course: &cli::Course,
  members: &impl Fn(&str) -> bool,
) -> Result<String, cli::Error> {
  let workspace = &course.workspace;
  let mut out = String::new();
  for assignment in &course.course.assignments {
    let id = &assignment.id;
    if !workspace.manifest_file(id).exists() {
      continue;
    }
    let manifest = manifest::Manifest::read(&workspace.manifest_file(id))?;
    let Ok(spec) = spec::Spec::read(&workspace.spec_file(id)) else {
      let _ = writeln!(
        out,
        "- {id}: {} submitted; no spec yet",
        manifest.students.len()
      );
      continue;
    };
    let grades = grades::Grades::read(&workspace.grades_file(id))?;
    let (mut done, mut asked, mut pending) = (0, 0, 0);
    for slug in manifest.students.keys().filter(|s| members(s)) {
      let decisions: Vec<Option<&grades::Decision>> = spec
        .tasks
        .iter()
        .map(|t| grades.decision(slug, &t.id))
        .collect();
      if decisions.iter().any(Option::is_none) {
        pending += 1;
      } else if decisions
        .iter()
        .any(|d| matches!(d, Some(grades::Decision::Asked { .. })))
      {
        asked += 1;
      } else {
        done += 1;
      }
    }
    let _ = writeln!(
      out,
      "- {id}: {done} graded, {pending} pending, {asked} waiting on the user"
    );
  }
  if out.is_empty() {
    out.push_str("No submissions yet: drop Brightspace downloads into inbox/.");
  }
  Ok(out)
}

/// Formats the grade table in Brightspace order.
fn table(rows: &[summary::Row<'_>], members: &impl Fn(&str) -> bool) -> String {
  let mut out = String::from(
    "| Student (Last, First) | Grade | Notes |\n| --- | ---: | --- |\n",
  );
  for row in rows.iter().filter(|r| members(&r.person.slug)) {
    let (grade, mut notes) = match &row.grade {
      summary::Grade::Score(score) => (cli::number(*score), Vec::new()),
      summary::Grade::Missing => {
        ("0".to_owned(), vec!["No submission".to_owned()])
      }
      summary::Grade::Pending(tasks) => (
        "—".to_owned(),
        vec![format!("Pending: {}", tasks.join(", "))],
      ),
    };
    for note in &row.notes {
      notes.push(line(note.points, &note.label, &note.text));
    }
    let notes: Vec<String> = notes.iter().map(|n| cell(n)).collect();
    let _ = writeln!(
      out,
      "| {}, {} | {grade} | {} |",
      cell(&row.person.last),
      cell(&row.person.first),
      notes.join("<br>")
    );
  }
  out
}

/// Formats one note: `-5: (T2.2) text`.
fn line(points: f64, label: &str, text: &str) -> String {
  format!("{}: ({label}) {text}", cli::lost(points))
}

/// Escapes text for one Markdown table cell.
fn cell(text: &str) -> String {
  text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

/// Prints a student's whole slice of one task, as batches show it.
fn slice(
  course: &cli::Course,
  id: &str,
  slug: &str,
  task: &str,
) -> Result<String, cli::Error> {
  let path = course
    .workspace
    .evidence_dir(id)
    .join(format!("{slug}.json"));
  let found = evidence::Evidence::read(&path)?;
  let part = found
    .tasks
    .get(task)
    .ok_or_else(|| cli::Error::UnknownStudent(format!("{slug} ({task})")))?;
  Ok(format!(
    "~~~~\n{}~~~~",
    evidence::Common::default().render(part)
  ))
}

/// Shows one student's files and decisions, and opens the files if asked.
fn student(
  course: &cli::Course,
  id: &str,
  spec: &spec::Spec,
  manifest: &manifest::Manifest,
  grades: &grades::Grades,
  slug: &str,
  open: bool,
) -> Result<String, cli::Error> {
  let entry = manifest
    .students
    .get(slug)
    .ok_or_else(|| cli::Error::UnknownStudent(slug.to_owned()))?;
  let root = course.workspace.submissions(id);
  let mut out = format!("## {slug}: {id}\n");
  if let Some(at) = entry.submitted_at {
    let _ = writeln!(out, "Submitted {}", at.format("%Y-%m-%d %H:%M"));
  }
  for comment in &entry.comments {
    let _ = writeln!(out, "Comment: {comment}");
  }
  for file in &entry.files {
    let path = root.join(&file.path);
    let _ =
      writeln!(out, "File: {} (sent as {})", path.display(), file.original);
    if open && !process::Command::new("open").arg(&path).status()?.success() {
      return Err(cli::Error::Open(path));
    }
  }
  for task in &spec.tasks {
    let decision = match grades.decision(slug, &task.id) {
      None => "undecided".to_owned(),
      Some(grades::Decision::Asked { question }) => {
        format!("asked: {question}")
      }
      Some(grades::Decision::Decided { by, marks }) if marks.is_empty() => {
        format!("full credit ({by:?})")
      }
      Some(grades::Decision::Decided { by, marks }) => {
        let marks: Vec<String> = marks
          .iter()
          .map(|m| {
            line(m.points, m.item.as_deref().unwrap_or(&task.id), &m.text)
          })
          .collect();
        format!("{} ({by:?})", marks.join("; "))
      }
    };
    let _ = writeln!(out, "- {}: {decision}", task.id);
  }
  for warning in grades.students.get(slug).map_or(&[][..], |s| &s.warnings) {
    let label = warning.item.as_deref().unwrap_or(&warning.task);
    let _ = writeln!(out, "- warning: {}", line(0.0, label, &warning.text));
  }
  Ok(out)
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Builds a person named `last, first`.
  fn person(first: &str, last: &str) -> roster::Person {
    roster::Person {
      first: first.to_owned(),
      last: last.to_owned(),
      slug: format!("{}_{}", last.to_lowercase(), first.to_lowercase()),
    }
  }

  #[test]
  fn table_has_three_columns_with_notes_joined() {
    let (jane, max, ann) = (
      person("Jane", "Doe"),
      person("Max", "Roe"),
      person("Ann", "Lee"),
    );
    let rows = [
      summary::Row {
        person: &jane,
        grade: summary::Grade::Score(8.5),
        notes: vec![
          summary::Note {
            points: -1.5,
            label: "T2.2".to_owned(),
            text: "Uses `a|b`\nwrongly".to_owned(),
          },
          summary::Note {
            points: 0.0,
            label: "T1".to_owned(),
            text: "Please do not expose your API key".to_owned(),
          },
        ],
      },
      summary::Row {
        person: &max,
        grade: summary::Grade::Missing,
        notes: Vec::new(),
      },
      summary::Row {
        person: &ann,
        grade: summary::Grade::Pending(vec!["T1".to_owned()]),
        notes: Vec::new(),
      },
    ];
    let everyone = |_: &str| true;
    assert_eq!(
      table(&rows, &everyone),
      "| Student (Last, First) | Grade | Notes |\n| --- | ---: | --- |\n| \
       Doe, Jane | 8.5 | -1.5: (T2.2) Uses `a\\|b` wrongly<br>-0: (T1) Please \
       do not expose your API key |\n| Roe, Max | 0 | No submission |\n| Lee, \
       Ann | — | Pending: T1 |\n",
      "one row per student, notes in column 3"
    );
    let only_max = |slug: &str| slug == "roe_max";
    assert_eq!(
      table(&rows, &only_max).lines().count(),
      3,
      "a group filters rows"
    );
  }
}
