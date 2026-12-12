//! Turns decisions and lateness into the grade table a TA types into
//! Brightspace.
//!
//! Returns rows of data; formatting them as Markdown is the CLI's job.
//! Decisions come from `grades`, late passes from `late`.

use std::{collections, io};

mod late;

use crate::config::{course, spec, term};
use crate::state::{grades, manifest, roster};
use crate::workspace;

/// A student's grade, or why there is none yet.
#[derive(Debug)]
pub enum Grade {
  /// Every task is decided.
  Score(f64),
  /// Tasks still undecided; asked ones are marked `(asked)`.
  Pending(Vec<String>),
  /// The student submitted nothing.
  Missing,
}

/// One row of the table.
#[derive(Debug)]
pub struct Row<'a> {
  /// The student.
  pub person: &'a roster::Person,
  /// Their grade.
  pub grade: Grade,
  /// Notes in order: deductions, warnings, then lateness.
  pub notes: Vec<Note>,
}

/// One line of notes, printed as `<points>: (<label>) <text>`.
#[derive(Debug)]
pub struct Note {
  /// Points lost; zero for a warning.
  pub points: f64,
  /// A rubric item or task id, such as `T2.2`, or `Late`.
  pub label: String,
  /// What the student reads.
  pub text: String,
}

/// Builds one row per roster student, in Brightspace's order.
///
/// Includes 0-point warnings only when both `spec.warnings` and
/// `show_warnings` are true; late-pass notes are always shown.
#[must_use]
pub fn rows<'a>(
  roster: &'a roster::Roster,
  spec: &spec::Spec,
  manifest: &manifest::Manifest,
  grades: &grades::Grades,
  charges: &collections::BTreeMap<String, late::Charge>,
  show_warnings: bool,
) -> Vec<Row<'a>> {
  let warnings = spec.warnings && show_warnings;
  roster
    .ordered()
    .into_iter()
    .map(|person| {
      let slug = person.slug.as_str();
      if !manifest.students.contains_key(slug) {
        return Row {
          person,
          grade: Grade::Missing,
          notes: Vec::new(),
        };
      }
      row(
        person,
        spec,
        grades.students.get(slug),
        charges.get(slug),
        warnings,
      )
    })
    .collect()
}

/// Builds the row of a student who submitted.
fn row<'a>(
  person: &'a roster::Person,
  spec: &spec::Spec,
  sheet: Option<&grades::Sheet>,
  charge: Option<&late::Charge>,
  show_warnings: bool,
) -> Row<'a> {
  let mut pending = Vec::new();
  let mut deductions = Vec::new();
  let mut warnings = Vec::new();
  for task in &spec.tasks {
    match sheet.and_then(|s| s.tasks.get(&task.id)) {
      None => pending.push(task.id.clone()),
      Some(grades::Decision::Asked { .. }) => {
        pending.push(format!("{} (asked)", task.id));
      }
      Some(grades::Decision::Decided { marks, .. }) => {
        for mark in marks {
          let note = Note {
            points: mark.points,
            label: mark.item.clone().unwrap_or_else(|| task.id.clone()),
            text: mark.text.clone(),
          };
          if mark.points < 0.0 {
            deductions.push(note);
          } else {
            warnings.push(note);
          }
        }
      }
    }
  }
  if let Some(sheet) = sheet {
    let mut extra: Vec<&grades::Warning> = sheet.warnings.iter().collect();
    extra.sort_by_key(|w| spec.position(&w.task));
    warnings.extend(extra.into_iter().map(|w| Note {
      points: 0.0,
      label: w.item.clone().unwrap_or_else(|| w.task.clone()),
      text: w.text.clone(),
    }));
  }
  let mut notes = deductions;
  if show_warnings {
    notes.append(&mut warnings);
  }
  let mut penalty = 0.0;
  if let Some(charge) = charge {
    if charge.passes > 0 {
      notes.push(Note {
        points: 0.0,
        label: "Late".to_owned(),
        text: format!(
          "Used {} late pass{}; {} remaining",
          charge.passes,
          if charge.passes == 1 { "" } else { "es" },
          charge.remaining
        ),
      });
    }
    if charge.penalty > 0.0 {
      penalty = charge.penalty * spec.total;
      notes.push(Note {
        points: -penalty,
        label: "Late".to_owned(),
        text: format!("{} late with no late passes left", charge.lateness),
      });
    }
  }
  let grade = if pending.is_empty() {
    let lost: f64 = notes.iter().map(|n| n.points).sum();
    Grade::Score((spec.total + lost).max(0.0))
  } else {
    Grade::Pending(pending)
  };
  debug_assert!(penalty >= 0.0, "penalties only take points");
  Row {
    person,
    grade,
    notes,
  }
}

/// Late-pass charges on `assignment`, by student slug, counting every
/// earlier late-eligible assignment with a due date.
///
/// # Errors
///
/// Fails when a manifest cannot be read.
pub fn charges(
  workspace: &workspace::Workspace,
  course: &course::Course,
  term: &term::Term,
  assignment: &str,
) -> io::Result<collections::BTreeMap<String, late::Charge>> {
  let mut manifests = Vec::new();
  for a in course.assignments.iter().filter(|a| a.late) {
    if let Some(due) = term.due.get(&a.id) {
      let path = workspace.manifest_file(&a.id);
      if path.exists() {
        manifests.push((
          a.id.as_str(),
          due.0,
          manifest::Manifest::read(&path)?,
        ));
      }
    }
  }
  let mut by_student: collections::BTreeMap<&str, Vec<late::Submission<'_>>> =
    collections::BTreeMap::new();
  for (id, due, manifest) in &manifests {
    for (slug, entry) in &manifest.students {
      let Some(submitted) = entry.submitted_at else {
        continue;
      };
      let exception = term.exception(slug, id);
      by_student.entry(slug).or_default().push(late::Submission {
        assignment: id,
        due: exception.and_then(|e| e.due.as_ref()).map_or(*due, |d| d.0),
        submitted,
        excused: exception.is_some_and(|e| e.excused),
      });
    }
  }
  let mut charges = collections::BTreeMap::new();
  for (slug, mut submissions) in by_student {
    let all = late::charge(&course.late, &mut submissions);
    if let Some(charge) = all.get(assignment) {
      charges.insert(slug.to_owned(), *charge);
    }
  }
  Ok(charges)
}
