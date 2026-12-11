//! Validates and saves decisions sent to `bsg record`, all or nothing.
//!
//! Input is JSON Lines, one object per student per task. Agents may only
//! decide tasks handed to them in a batch; the TA may decide anything and
//! leave a ruling. What the agent is shown is the CLI's job; how decisions
//! become a grade is `summary`'s.

use std::{collections, fmt, io};

use serde;
use serde_json;

use crate::config::{course, rulings, spec};
use crate::state::{batch, grades, manifest, roster};
use crate::workspace;

/// One input line.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
  /// The assignment; found from open batches and questions when omitted.
  #[serde(default)]
  assignment: Option<String>,
  /// The student's slug.
  student: String,
  /// The task id.
  task: String,
  /// Deductions and warnings; empty for full credit.
  #[serde(default)]
  marks: Option<Vec<grades::Mark>>,
  /// A question for the TA instead of a decision.
  #[serde(default)]
  ask: Option<String>,
  /// Who decided.
  #[serde(default = "agent")]
  by: grades::By,
  /// A precedent to keep, from the TA's answer.
  #[serde(default)]
  ruling: Option<String>,
  /// Where the ruling goes.
  #[serde(default)]
  scope: Scope,
}

/// Where a ruling is kept.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
  /// The assignment's `rulings.toml`.
  #[default]
  Assignment,
  /// The course-wide `rulings.toml`.
  Course,
}

/// The default for `Line::by`.
fn agent() -> grades::By {
  grades::By::Agent
}

/// What a successful record changed.
#[derive(Debug, Default)]
pub struct Outcome {
  /// Tasks decided.
  pub decided: usize,
  /// Questions for the TA.
  pub asked: usize,
  /// Warnings added to already-decided tasks.
  pub warned: usize,
  /// Rulings kept.
  pub rulings: usize,
}

/// Why `record` saved nothing.
#[derive(Debug, thiserror::Error)]
pub enum Error {
  /// A file could not be read or written.
  #[error(transparent)]
  Io(#[from] io::Error),
  /// Some lines were invalid.
  #[error("nothing saved:\n{}", Lines(.0))]
  Invalid(Vec<Invalid>),
}

/// One rejected line.
#[derive(Debug)]
pub struct Invalid {
  /// 1-based line number.
  pub line: usize,
  /// What is wrong with it.
  pub problem: Problem,
}

/// What is wrong with a line.
#[derive(Debug, thiserror::Error)]
pub enum Problem {
  /// Not a valid record object.
  #[error("not a record object: {0}")]
  Json(serde_json::Error),
  /// The assignment id is not in `course.toml`.
  #[error("no assignment `{0}` in course.toml")]
  UnknownAssignment(String),
  /// The assignment has no submissions to grade.
  #[error("assignment `{0}` has no submissions")]
  NoSubmissions(String),
  /// The assignment has no spec.
  #[error("assignment `{0}` has no spec.toml")]
  MissingSpec(String),
  /// The assignment's spec does not parse.
  #[error(
    "assignment `{0}` has an invalid spec.toml; run `bsg spec {0} --check`"
  )]
  InvalidSpec(String),
  /// No open batch or question holds this student and task.
  #[error(
    "no open batch or question holds this student and task; add \"assignment\""
  )]
  NoAssignment,
  /// The spec has no such task.
  #[error("no task `{0}` in the spec")]
  UnknownTask(String),
  /// The student did not submit this assignment.
  #[error("no submission from `{0}`")]
  UnknownStudent(String),
  /// Both or neither of `marks` and `ask`.
  #[error("give exactly one of \"marks\" or \"ask\"")]
  MarksOrAsk,
  /// A mark gives points instead of taking them.
  #[error("points must be zero or negative, not {0}")]
  Positive(f64),
  /// A mark is not a multiple of half a point.
  #[error("points must be a multiple of 0.5, not {0}")]
  Step(f64),
  /// A mark has no text.
  #[error("every mark needs text")]
  EmptyText,
  /// Deductions exceed the task's points.
  #[error("deductions total {taken}, more than the task's {points}")]
  TooMuch {
    /// Points the marks take.
    taken: f64,
    /// Points the task is worth.
    points: f64,
  },
  /// An agent decided a task it was not handed.
  #[error(
    "this task was not handed out in a batch; only warnings (0 points) or \
     \"by\":\"user\" may target it"
  )]
  NotHandedOut,
  /// The TA answers rather than asks.
  #[error("\"ask\" is for the agent; record the user's answer with marks")]
  UserAsks,
  /// Only the TA's answers become rulings.
  #[error("only \"by\":\"user\" lines may carry a ruling")]
  RulingNeedsUser,
  /// A ruling would put a student's identity in the repo.
  #[error("the ruling names a student; describe the situation instead")]
  RulingNames,
}

/// Formats rejected lines one per line.
struct Lines<'a>(&'a [Invalid]);

impl fmt::Display for Lines<'_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    for invalid in self.0 {
      writeln!(f, "line {}: {}", invalid.line, invalid.problem)?;
    }
    Ok(())
  }
}

/// One assignment's state while lines are applied.
struct State {
  /// The assignment's spec.
  spec: spec::Spec,
  /// Who submitted.
  manifest: manifest::Manifest,
  /// Decisions so far.
  grades: grades::Grades,
  /// Open batches.
  batches: batch::Batches,
  /// New rulings for this assignment.
  rulings: Vec<rulings::Ruling>,
}

/// Validates every line of `input`, then saves them all, or nothing.
///
/// # Errors
///
/// Fails without saving when any line is invalid, or a file cannot be read
/// or written.
pub fn record(
  workspace: &workspace::Workspace,
  course: &course::Course,
  input: &str,
) -> Result<Outcome, Error> {
  let roster = roster::Roster::read(&workspace.roster_file())?;
  let mut states = load(workspace, course)?;
  let mut course_rulings = Vec::new();
  let mut outcome = Outcome::default();
  let mut invalid = Vec::new();

  for (index, text) in input.lines().enumerate() {
    if text.trim().is_empty() {
      continue;
    }
    let result = apply(
      course,
      &roster,
      &mut states,
      &mut course_rulings,
      &mut outcome,
      text,
    );
    if let Err(problem) = result {
      invalid.push(Invalid {
        line: index + 1,
        problem,
      });
    }
  }
  if !invalid.is_empty() {
    return Err(Error::Invalid(invalid));
  }

  for (id, state) in states.iter().filter_map(|(id, s)| match s {
    Slot::Ready(state) => Some((id, state)),
    Slot::Missing | Slot::Invalid => None,
  }) {
    state.grades.write(&workspace.grades_file(id))?;
    state.batches.write(&workspace.batches_file(id))?;
    keep(&workspace.rulings_file(Some(id)), &state.rulings)?;
  }
  keep(&workspace.rulings_file(None), &course_rulings)?;
  Ok(outcome)
}

/// Appends new rulings to a rulings file.
fn keep(path: &std::path::Path, new: &[rulings::Ruling]) -> io::Result<()> {
  if new.is_empty() {
    return Ok(());
  }
  let mut file = rulings::Rulings::read(path)?;
  file.rulings.extend(new.iter().map(|r| rulings::Ruling {
    task: r.task.clone(),
    points: r.points,
    text: r.text.clone(),
  }));
  file.write(path)
}

/// Validates one line and applies it to the in-memory state.
fn apply(
  course: &course::Course,
  roster: &roster::Roster,
  states: &mut collections::BTreeMap<String, Slot>,
  course_rulings: &mut Vec<rulings::Ruling>,
  outcome: &mut Outcome,
  text: &str,
) -> Result<(), Problem> {
  let line: Line = serde_json::from_str(text).map_err(Problem::Json)?;
  let id = match &line.assignment {
    Some(id) => {
      course
        .get(id)
        .ok_or_else(|| Problem::UnknownAssignment(id.clone()))?;
      id.clone()
    }
    None => find_assignment(states, &line)?,
  };
  let state = match states.get_mut(&id) {
    Some(Slot::Ready(state)) => state,
    Some(Slot::Missing) => return Err(Problem::MissingSpec(id)),
    Some(Slot::Invalid) => return Err(Problem::InvalidSpec(id)),
    None => return Err(Problem::NoSubmissions(id)),
  };
  let task = state
    .spec
    .task(&line.task)
    .ok_or_else(|| Problem::UnknownTask(line.task.clone()))?;
  if !state.manifest.students.contains_key(&line.student) {
    return Err(Problem::UnknownStudent(line.student.clone()));
  }
  if line.ruling.is_some() && line.by != grades::By::User {
    return Err(Problem::RulingNeedsUser);
  }
  if let Some(ruling) = &line.ruling
    && roster.mentions(ruling)
  {
    return Err(Problem::RulingNames);
  }
  let held = state.batches.holds(&line.student, &line.task);

  match (&line.marks, &line.ask) {
    (Some(marks), None) => {
      validate(marks, task.points)?;
      decide(state, course_rulings, outcome, &line, marks, held)
    }
    (None, Some(question)) => {
      if line.by == grades::By::User {
        return Err(Problem::UserAsks);
      }
      if !held {
        return Err(Problem::NotHandedOut);
      }
      let sheet = state
        .grades
        .students
        .entry(line.student.clone())
        .or_default();
      sheet.tasks.insert(
        line.task.clone(),
        grades::Decision::Asked {
          question: question.clone(),
        },
      );
      state.batches.close(&line.student, &line.task);
      outcome.asked += 1;
      Ok(())
    }
    _ => Err(Problem::MarksOrAsk),
  }
}

/// Applies validated marks: a decision, or warnings on a task someone else
/// decided, plus any ruling.
fn decide(
  state: &mut State,
  course_rulings: &mut Vec<rulings::Ruling>,
  outcome: &mut Outcome,
  line: &Line,
  marks: &[grades::Mark],
  held: bool,
) -> Result<(), Problem> {
  let warnings_only = marks.iter().all(|m| m.points == 0.0);
  if line.by == grades::By::User || held {
    let sheet = state
      .grades
      .students
      .entry(line.student.clone())
      .or_default();
    sheet.tasks.insert(
      line.task.clone(),
      grades::Decision::Decided {
        by: line.by,
        marks: marks.to_vec(),
      },
    );
    state.batches.close(&line.student, &line.task);
    outcome.decided += 1;
  } else if warnings_only && !marks.is_empty() {
    for mark in marks {
      state.grades.warn(
        &line.student,
        grades::Warning {
          task: line.task.clone(),
          item: mark.item.clone(),
          text: mark.text.clone(),
        },
      );
    }
    outcome.warned += 1;
  } else {
    return Err(Problem::NotHandedOut);
  }
  if let Some(text) = &line.ruling {
    let ruling = rulings::Ruling {
      task: match line.scope {
        Scope::Assignment => Some(line.task.clone()),
        Scope::Course => None,
      },
      points: marks.iter().map(|m| m.points).sum(),
      text: text.clone(),
    };
    match line.scope {
      Scope::Assignment => state.rulings.push(ruling),
      Scope::Course => course_rulings.push(ruling),
    }
    outcome.rulings += 1;
  }
  Ok(())
}

/// Checks marks' signs, steps, text and total against the task's points.
fn validate(marks: &[grades::Mark], points: f64) -> Result<(), Problem> {
  for mark in marks {
    if mark.points > 0.0 {
      return Err(Problem::Positive(mark.points));
    }
    if (mark.points * 2.0).fract() != 0.0 {
      return Err(Problem::Step(mark.points));
    }
    if mark.text.trim().is_empty() {
      return Err(Problem::EmptyText);
    }
  }
  let taken: f64 = -marks.iter().map(|m| m.points).sum::<f64>();
  if taken > points + 1e-9 {
    return Err(Problem::TooMuch { taken, points });
  }
  Ok(())
}

/// Finds the assignment whose open batch or question holds the line's
/// student and task.
fn find_assignment(
  states: &collections::BTreeMap<String, Slot>,
  line: &Line,
) -> Result<String, Problem> {
  states
    .iter()
    .find(|(_, slot)| {
      let Slot::Ready(state) = slot else {
        return false;
      };
      let asked = matches!(
        state.grades.decision(&line.student, &line.task),
        Some(grades::Decision::Asked { .. })
      );
      asked || state.batches.holds(&line.student, &line.task)
    })
    .map(|(id, _)| id.clone())
    .ok_or(Problem::NoAssignment)
}

/// One assignment with submissions, as loaded for a record.
enum Slot {
  /// Ready to take decisions.
  Ready(State),
  /// It has no spec.
  Missing,
  /// Its spec does not parse.
  Invalid,
}

/// Loads every assignment that has submissions.
///
/// A missing or invalid spec only rejects the lines that need it; any other
/// unreadable file aborts the record, since it means corrupt state.
fn load(
  workspace: &workspace::Workspace,
  course: &course::Course,
) -> io::Result<collections::BTreeMap<String, Slot>> {
  let mut slots = collections::BTreeMap::new();
  for assignment in &course.assignments {
    let id = assignment.id.as_str();
    let manifest_file = workspace.manifest_file(id);
    if !manifest_file.exists() {
      continue;
    }
    let spec_file = workspace.spec_file(id);
    let slot = if !spec_file.exists() {
      Slot::Missing
    } else if let Ok(spec) = spec::Spec::read(&spec_file) {
      Slot::Ready(State {
        spec,
        manifest: manifest::Manifest::read(&manifest_file)?,
        grades: grades::Grades::read(&workspace.grades_file(id))?,
        batches: batch::Batches::read(&workspace.batches_file(id))?,
        rulings: Vec::new(),
      })
    } else {
      Slot::Invalid
    };
    slots.insert(id.to_owned(), slot);
  }
  Ok(slots)
}
