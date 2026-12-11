//! `bsg` with no command: does every mechanical step, then prints what the
//! agent does next.
//!
//! Each run files new downloads, refreshes evidence and checks, and prints, in
//! order: questions only the user can answer, escalations waiting on the
//! user, and one step of work: a spec to write, a batch to grade, or a table
//! to post. Rerunning without recording reprints the same batch.

use std::fmt::Write;
use std::{collections, env, fs, path};

use bsg::config::{rulings, spec, term};
use bsg::state::{batch, grades, manifest, roster};
use bsg::{evidence, ingest, workspace};

use crate::cli;

/// Characters of student work in one batch, about 5k tokens; with the
/// task's criteria the whole output stays under the ~30k characters agent
/// harnesses show from one command.
const BUDGET: usize = 20_000;

/// Characters of one student's slice before the rest is cut.
const SLICE: usize = 24_000;

/// How to answer a batch, printed after it.
const RECORD: &str = r#"## Record
Grade leniently within reason. Pipe one JSON line per student into `bsg record`:

bsg record <<'EOF'
{"student":"<slug>","task":"<task>","marks":[]}
{"student":"<slug>","task":"<task>","marks":[{"points":-5,"item":"<rubric item, e.g. T2.2>","text":"<what the student reads>"}]}
{"student":"<slug>","task":"<task>","marks":[{"points":0,"text":"<a warning: style, exposed secrets>"}]}
{"student":"<slug>","task":"<task>","ask":"<question for the user, with the code that raises it>"}
EOF

- `marks: []` is full credit. Points are 0 or negative, in steps of 0.5.
- `item` is optional; it labels the note, e.g. `-5: (T2.2) …`.
- Ask only when the criteria and rulings do not settle it. Then tell the user
  in chat right away, quoting the student's code, and keep grading.
- Then run `bsg` again."#;

/// One assignment with submissions and a valid spec.
struct Active {
  /// The assignment id.
  id: String,
  /// Its spec.
  spec: spec::Spec,
  /// Who submitted.
  manifest: manifest::Manifest,
  /// Decisions so far.
  grades: grades::Grades,
  /// Each submission's evidence, by slug.
  evidence: collections::BTreeMap<String, evidence::Evidence>,
}

/// Runs the driver.
///
/// # Errors
///
/// Fails when a file cannot be read or written, or the group is unknown.
pub fn run(
  course: &cli::Course,
  group: Option<&str>,
) -> Result<String, cli::Error> {
  let workspace = &course.workspace;
  workspace.prepare()?;
  let term = term::Term::read(&workspace.term_file())?;
  let mut roster = roster::Roster::read(&workspace.roster_file())?;
  let mut out = String::new();
  let mut questions = Vec::new();

  file_inbox(course, &term, &mut roster, &mut out, &mut questions)?;

  let mut active = Vec::new();
  let mut spec_steps = Vec::new();
  for assignment in &course.course.assignments {
    let id = assignment.id.as_str();
    if !workspace.manifest_file(id).exists() {
      continue;
    }
    let manifest = manifest::Manifest::read(&workspace.manifest_file(id))?;
    let timed = manifest.students.values().any(|e| e.submitted_at.is_some());
    if assignment.late && timed && !term.due.contains_key(id) {
      questions.push(format!(
        "When was {id} due? Add it to term.toml under [due] as `{id} = \
         2026-12-04T23:59` (local time)."
      ));
    }
    match prepare(workspace, id, manifest)? {
      Ok(prepared) => active.push(prepared),
      Err(step) => spec_steps.push((id, step)),
    }
  }

  let members = cli::members(&term, &roster, group)?;
  if !questions.is_empty() {
    out.push_str("## Ask the user\n");
    for question in &questions {
      let _ = writeln!(out, "- {question}");
    }
    out.push('\n');
  }
  escalations(&active, &members, &mut out);

  for a in &active {
    if let Some(text) = batch(workspace, &roster, a, &members)? {
      for (id, _) in &spec_steps {
        let _ = writeln!(out, "(After this batch: {id} needs a spec.)");
      }
      out.push_str(&text);
      return Ok(out);
    }
  }
  if let Some((_, step)) = spec_steps.first() {
    out.push_str(step);
    return Ok(out);
  }
  if active.is_empty() {
    out.push_str(
      "## Nothing to grade\nAsk the user to drop Brightspace downloads (bulk \
       zips or folders, or single files) into inbox/, then run `bsg` again.\n",
    );
  } else {
    out.push_str("## Done\n");
    for a in &active {
      let _ = writeln!(
        out,
        "- {}: every task is decided or waiting on the user. Once the user \
         has answered, run `bsg show {}` and post its output unchanged.",
        a.id, a.id
      );
    }
  }
  Ok(out)
}

/// Files every inbox entry; single files from students no bulk download had
/// introduced yet are tried again once the rest are filed.
fn file_inbox(
  course: &cli::Course,
  term: &term::Term,
  roster: &mut roster::Roster,
  out: &mut String,
  questions: &mut Vec<String>,
) -> Result<(), cli::Error> {
  let workspace = &course.workspace;
  let mut pending = ingest::entries(workspace)?;
  let home = env::var_os("HOME").ok_or(cli::Error::NoHome)?;
  let bin = path::Path::new(&home).join(".Trash");
  let mut left: collections::BTreeMap<String, Vec<String>> =
    collections::BTreeMap::new();
  // Downloads, students placed and students unchanged, per assignment.
  let mut filed: collections::BTreeMap<String, (usize, usize, usize)> =
    collections::BTreeMap::new();
  for attempt in 0..2 {
    let mut retry = Vec::new();
    for entry in pending {
      let name = entry
        .strip_prefix(workspace.root())
        .unwrap_or(&entry)
        .display()
        .to_string();
      match ingest::ingest(
        workspace,
        &course.course,
        term,
        roster,
        &entry,
        &bin,
      )? {
        ingest::Outcome::Placed {
          assignment,
          placed,
          skipped,
          replaced,
        } => {
          let tally = filed.entry(assignment.clone()).or_default();
          tally.0 += 1;
          tally.1 += placed;
          tally.2 += skipped;
          if !replaced.is_empty() {
            forget(workspace, &assignment, &replaced)?;
            let _ = writeln!(
              out,
              "Newer submissions replaced older ones for {}; their grades \
               were cleared.",
              replaced.join(", ")
            );
          }
        }
        ingest::Outcome::Left(ingest::Reason::UnknownStudent(_))
          if attempt == 0 =>
        {
          retry.push(entry);
        }
        ingest::Outcome::Left(reason) => {
          left.entry(question(&reason)).or_default().push(name);
        }
      }
    }
    pending = retry;
  }
  for (assignment, (downloads, placed, skipped)) in filed {
    let _ = writeln!(
      out,
      "Filed {downloads} download(s) into submissions/{assignment}/: {placed} \
       new, {skipped} unchanged."
    );
  }
  for (question, names) in left {
    questions.push(format!("{}: {question}", entries(&names)));
  }
  Ok(())
}

/// Drops the decisions of students whose submission was replaced.
fn forget(
  workspace: &workspace::Workspace,
  assignment: &str,
  students: &[String],
) -> Result<(), cli::Error> {
  let path = workspace.grades_file(assignment);
  let mut grades = grades::Grades::read(&path)?;
  for slug in students {
    grades.students.remove(slug);
  }
  grades.write(&path)?;
  Ok(())
}

/// Says what the user must decide about inbox entries bsg could not file.
fn question(reason: &ingest::Reason) -> String {
  match reason {
    ingest::Reason::UnknownName(title) => format!(
      "a bulk download of \"{title}\", which matches no assignment. Which \
       assignment is it? Add the title to that assignment's `names` in \
       course.toml."
    ),
    ingest::Reason::UnknownActivity(activity) => format!(
      "from Brightspace activity {activity}. Which assignment is it? Add it \
       to term.toml under [activity] as `<id> = {activity}`."
    ),
    ingest::Reason::UnknownStudent(user) => format!(
      "from user {user}, who is in no bulk download yet. Drop any bulk \
       download that includes them into inbox/ first."
    ),
    ingest::Reason::CourseContent => "saved from the course content, not from \
                                      a submission. May it be deleted?"
      .to_owned(),
    ingest::Reason::NotBrightspace => {
      "not a Brightspace download. What is it?".to_owned()
    }
  }
}

/// Names the inbox entries sharing one question: the entry itself, or a
/// count with the first as an example.
fn entries(names: &[String]) -> String {
  match names {
    [one] => one.clone(),
    [first, ..] => format!("{} entries (such as {first})", names.len()),
    [] => String::new(),
  }
}

/// Reads an assignment's spec, refreshes evidence and runs checks; returns
/// the step to print instead when the spec is missing or invalid.
fn prepare(
  workspace: &workspace::Workspace,
  id: &str,
  manifest: manifest::Manifest,
) -> Result<Result<Active, String>, cli::Error> {
  let spec_file = workspace.spec_file(id);
  let Ok(spec_text) = fs::read_to_string(&spec_file) else {
    return Ok(Err(format!(
      "## Write a spec\n{id} has submissions but no \
       assignments/{id}/spec.toml. Run `bsg spec {id}`, write the spec it \
       describes, check it with `bsg spec {id} --check`, then run `bsg` \
       again.\n"
    )));
  };
  let spec = match spec::Spec::read(&spec_file) {
    Ok(spec) if spec.problems().is_empty() => spec,
    Ok(_) | Err(_) => {
      return Ok(Err(format!(
        "## Fix the spec\nassignments/{id}/spec.toml is invalid. Run `bsg \
         spec {id} --check`, fix what it reports, then run `bsg` again.\n"
      )));
    }
  };
  let reference = evidence::Reference::load(&workspace.source(id))?;
  let grades_file = workspace.grades_file(id);
  let mut grades = grades::Grades::read(&grades_file)?;
  let root = workspace.submissions(id);
  let mut all = collections::BTreeMap::new();
  for (slug, entry) in &manifest.students {
    let mut files: Vec<path::PathBuf> =
      entry.files.iter().map(|f| root.join(&f.path)).collect();
    files.sort();
    let cache = workspace.evidence_dir(id).join(format!("{slug}.json"));
    let found =
      evidence::cached(&cache, &spec, &spec_text, &reference, &files)?;
    evidence::judge(&spec, &found, &mut grades, slug);
    all.insert(slug.clone(), found);
  }
  grades.write(&grades_file)?;
  Ok(Ok(Active {
    id: id.to_owned(),
    spec,
    manifest,
    grades,
    evidence: all,
  }))
}

/// Lists questions the agent asked that the user has not answered.
fn escalations(
  active: &[Active],
  members: &impl Fn(&str) -> bool,
  out: &mut String,
) {
  let mut lines = Vec::new();
  for a in active {
    for (slug, sheet) in &a.grades.students {
      if !members(slug) {
        continue;
      }
      for (task, decision) in &sheet.tasks {
        if let grades::Decision::Asked { question } = decision {
          lines.push(format!("- {} {task} {slug}: {question}", a.id));
        }
      }
    }
  }
  if lines.is_empty() {
    return;
  }
  out.push_str(
    "## Waiting on the user\nIf you have not asked these in chat yet, ask now \
     and quote the student's code. Record each answer as a line with \
     `\"by\":\"user\"` and marks; add `\"ruling\":\"<the rule, naming no \
     student>\"` when it should decide similar cases.\n",
  );
  for line in lines {
    out.push_str(&line);
    out.push('\n');
  }
  out.push('\n');
}

/// Prints the open batch of an assignment, or opens the next one; `None`
/// when every task is decided or asked.
fn batch(
  workspace: &workspace::Workspace,
  roster: &roster::Roster,
  a: &Active,
  members: &impl Fn(&str) -> bool,
) -> Result<Option<String>, cli::Error> {
  let batches_file = workspace.batches_file(&a.id);
  let mut batches = batch::Batches::read(&batches_file)?;
  // Students decided since the batch opened, such as by a user line, leave it.
  for open in &mut batches.open {
    open
      .students
      .retain(|s| a.grades.decision(s, &open.task).is_none());
  }
  batches.open.retain(|b| !b.students.is_empty());

  if batches.open.is_empty() {
    let Some(next) = next_batch(roster, a, members) else {
      batches.write(&batches_file)?;
      return Ok(None);
    };
    batches.open.push(next);
  }
  batches.write(&batches_file)?;
  let open = &batches.open[0];
  let rulings = [
    rulings::Rulings::read(&workspace.rulings_file(Some(&a.id)))?,
    rulings::Rulings::read(&workspace.rulings_file(None))?,
  ];
  Ok(Some(render(a, open, &rulings, members)))
}

/// Picks the first task with undecided students and fills a batch with them,
/// in Brightspace order, up to the budget.
fn next_batch(
  roster: &roster::Roster,
  a: &Active,
  members: &impl Fn(&str) -> bool,
) -> Option<batch::Batch> {
  let order: Vec<&str> = roster
    .ordered()
    .into_iter()
    .map(|p| p.slug.as_str())
    .filter(|s| a.manifest.students.contains_key(*s) && members(s))
    .collect();
  for task in &a.spec.tasks {
    let mut students = Vec::new();
    let mut size = 0;
    for slug in &order {
      if a.grades.decision(slug, &task.id).is_some() {
        continue;
      }
      let part = a.evidence.get(*slug).and_then(|e| e.tasks.get(&task.id));
      let chars = part.map_or(0, |p| {
        p.cells
          .iter()
          .map(|c| c.source.len() + c.output.len())
          .sum()
      });
      if !students.is_empty() && size + chars.min(SLICE) > BUDGET {
        break;
      }
      size += chars.min(SLICE);
      students.push((*slug).to_owned());
    }
    if !students.is_empty() {
      return Some(batch::Batch {
        task: task.id.clone(),
        students,
      });
    }
  }
  None
}

/// Renders a batch: the task, its rulings, each student's slice, and how to
/// record answers.
fn render(
  a: &Active,
  open: &batch::Batch,
  rulings: &[rulings::Rulings],
  members: &impl Fn(&str) -> bool,
) -> String {
  let Some(task) = a.spec.task(&open.task) else {
    return format!(
      "## Fix the spec\nTask {} is gone from the spec.\n",
      open.task
    );
  };
  let parts: Vec<&evidence::Part> = a
    .evidence
    .values()
    .filter_map(|e| e.tasks.get(&task.id))
    .collect();
  let common = evidence::Common::of(&parts);
  let left = a
    .manifest
    .students
    .keys()
    .filter(|s| members(s) && a.grades.decision(s, &task.id).is_none())
    .count();

  let mut out = String::new();
  let _ = writeln!(
    out,
    "# Grade {} {}: {} ({} points)\n{} students in this batch, {left} \
     undecided for this task in all (your group only, with -g).\n",
    a.id,
    task.id,
    task.title,
    cli::number(task.points),
    open.students.len()
  );
  let _ = writeln!(out, "## Criteria\n{}\n", task.criteria.trim());
  if let Some(solution) = &task.solution {
    let _ = writeln!(
      out,
      "## Solution excerpt\n~~~~\n{}\n~~~~\n",
      solution.trim()
    );
  }
  let applicable: Vec<&rulings::Ruling> =
    rulings.iter().flat_map(|r| r.for_task(&task.id)).collect();
  if !applicable.is_empty() {
    out.push_str("## Rulings (decide the same way)\n");
    for ruling in applicable {
      let _ = writeln!(out, "- {}: {}", cli::lost(ruling.points), ruling.text);
    }
    out.push('\n');
  }
  out.push_str(
    "## Submissions\n`[shared]` lines are cells most of the class submitted \
     unchanged.\n\n",
  );
  for slug in &open.students {
    student(&mut out, a, &common, slug, &task.id);
  }
  out.push_str(&RECORD.replace("<task>", &task.id));
  out.push('\n');
  out
}

/// Renders one student's slice of a task.
fn student(
  out: &mut String,
  a: &Active,
  common: &evidence::Common,
  slug: &str,
  task: &str,
) {
  let _ = writeln!(out, "### {slug}");
  if let Some(entry) = a.manifest.students.get(slug)
    && !entry.comments.is_empty()
  {
    let _ = writeln!(out, "Submission comment: {}", entry.comments.join(" / "));
  }
  let Some(evidence) = a.evidence.get(slug) else {
    out.push_str("(no evidence)\n\n");
    return;
  };
  if !evidence.unreadable.is_empty() {
    let _ = writeln!(
      out,
      "Files bsg cannot read (ask the user if they may hold the answer): {}",
      evidence.unreadable.join(", ")
    );
  }
  let Some(part) = evidence.tasks.get(task) else {
    out.push_str("(no work found for this task)\n\n");
    return;
  };
  if !part.located {
    out.push_str("(the task's heading was not found; this is a guess)\n");
  }
  let text = common.render(part);
  if text.trim().is_empty() {
    out.push_str("(no work found for this task)\n\n");
    return;
  }
  out.push_str("~~~~\n");
  if text.len() > SLICE {
    let mut cut = SLICE;
    while !text.is_char_boundary(cut) {
      cut -= 1;
    }
    out.push_str(&text[..cut]);
    let _ = writeln!(
      out,
      "\n[… {} more characters cut; `bsg show {} {slug} --task {task}` prints \
       the whole slice]",
      text.len() - cut,
      a.id
    );
  } else {
    out.push_str(&text);
  }
  out.push_str("~~~~\n\n");
}
