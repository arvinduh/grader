//! Writes `review/<id>/<slug>.md`: one student's open tasks, as an agent
//! grades them.
//!
//! A file holds everything a subagent needs for one student: each open task's
//! criteria, solution excerpt, rulings and reduced submission, then the record
//! lines to fill in. Deciding what is open and building evidence belong to the
//! driver; the rules for recording belong to the subagent prompt it prints.

use std::fmt::Write;
use std::{collections, fs, io};

use bsg::config::{rulings, spec};
use bsg::evidence;
use bsg::state::roster;

use crate::cli;

/// Rewrites the review files of an assignment and returns the students still
/// to grade, in Brightspace order: each file's path relative to the clone and
/// its length in characters.
///
/// Files of students with nothing open are removed, so `review/` only ever
/// holds work left to do. A file is written only when its text changed.
///
/// # Errors
///
/// Fails when a rulings file cannot be read or a review file cannot be
/// written or removed.
///
/// # Side Effects
///
/// Writes and removes files under `review/<id>/`.
pub fn refresh(
  course: &cli::Course,
  roster: &roster::Roster,
  a: &super::Active,
  members: &impl Fn(&str) -> bool,
) -> Result<Vec<(String, usize)>, cli::Error> {
  let workspace = &course.workspace;
  let rulings = [
    rulings::Rulings::read(&workspace.rulings_file(Some(&a.id)))?,
    rulings::Rulings::read(&workspace.rulings_file(None))?,
  ];
  let commons: collections::BTreeMap<&str, evidence::Common> = a
    .spec
    .tasks
    .iter()
    .map(|task| {
      let parts: Vec<&evidence::Part> = a
        .evidence
        .values()
        .filter_map(|e| e.tasks.get(&task.id))
        .collect();
      (task.id.as_str(), evidence::Common::of(&parts))
    })
    .collect();
  let dir = workspace.review(&a.id);
  let mut pending = Vec::new();
  for person in roster.ordered() {
    let slug = person.slug.as_str();
    if !a.manifest.students.contains_key(slug) {
      continue;
    }
    let path = dir.join(format!("{slug}.md"));
    let open: Vec<&spec::Task> = a
      .spec
      .tasks
      .iter()
      .filter(|t| a.grades.decision(slug, &t.id).is_none())
      .collect();
    if open.is_empty() {
      match fs::remove_file(&path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => {
          return Err(err.into());
        }
        _ => {}
      }
      continue;
    }
    if !members(slug) {
      continue;
    }
    let text = render(a, person, &open, &commons, &rulings);
    if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
      fs::create_dir_all(&dir)?;
      fs::write(&path, &text)?;
    }
    pending.push((format!("review/{}/{slug}.md", a.id), text.len()));
  }
  Ok(pending)
}

/// Renders one student's open tasks and the record lines to fill in.
fn render(
  a: &super::Active,
  person: &roster::Person,
  open: &[&spec::Task],
  commons: &collections::BTreeMap<&str, evidence::Common>,
  rulings: &[rulings::Rulings],
) -> String {
  let slug = person.slug.as_str();
  let mut out = format!(
    "# {}: {}, {} ({slug})\n`[shared]` lines are cells most of the class \
     submitted unchanged.\n",
    a.id, person.last, person.first
  );
  if let Some(entry) = a.manifest.students.get(slug)
    && !entry.comments.is_empty()
  {
    let _ = writeln!(out, "Submission comment: {}", entry.comments.join(" / "));
  }
  let found = a.evidence.get(slug);
  if let Some(found) = found
    && !found.unreadable.is_empty()
  {
    let _ = writeln!(
      out,
      "Files bsg cannot read (ask the user if they may hold the answer): {}",
      found.unreadable.join(", ")
    );
  }
  for task in open {
    let _ = writeln!(
      out,
      "\n## {}: {} ({} points)\n### Criteria\n{}",
      task.id,
      task.title,
      cli::number(task.points),
      task.criteria.trim()
    );
    if let Some(solution) = &task.solution {
      let _ =
        writeln!(out, "### Solution excerpt\n~~~~\n{}\n~~~~", solution.trim());
    }
    let applicable: Vec<&rulings::Ruling> =
      rulings.iter().flat_map(|r| r.for_task(&task.id)).collect();
    if !applicable.is_empty() {
      out.push_str("### Rulings (decide the same way)\n");
      for ruling in applicable {
        let _ =
          writeln!(out, "- {}: {}", cli::lost(ruling.points), ruling.text);
      }
    }
    out.push_str("### Submission\n");
    let part = found.and_then(|f| f.tasks.get(&task.id));
    let text = match (part, commons.get(task.id.as_str())) {
      (Some(part), Some(common)) => {
        if !part.located {
          out.push_str("(the task's heading was not found; this is a guess)\n");
        }
        common.render(part)
      }
      _ => String::new(),
    };
    if text.trim().is_empty() {
      out.push_str("(no work found for this task)\n");
    } else {
      let _ = write!(out, "~~~~\n{text}~~~~\n");
    }
  }
  out.push_str("\n## Record\n");
  for task in open {
    let _ = writeln!(
      out,
      r#"{{"assignment":"{}","student":"{slug}","task":"{}","marks":[]}}"#,
      a.id, task.id
    );
  }
  out
}
