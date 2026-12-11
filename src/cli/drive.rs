//! `bsg` with no command: does every mechanical step, then prints what the
//! agent does next.
//!
//! Each run files new downloads, refreshes evidence, checks and review files,
//! and prints, in order: questions only the user can answer, escalations
//! waiting on the user, the students left to grade in groups for subagents,
//! specs to write, or tables to post.

mod review;

use std::fmt::Write;
use std::{collections, env, fs, path};

use bsg::config::{spec, term};
use bsg::state::{grades, manifest, roster};
use bsg::{evidence, ingest, workspace};

use crate::cli;

/// Characters of review files one subagent grades, about 30k tokens: several
/// students in one fresh context, read in one turn and recorded in one call.
/// A student whose file is larger still gets a subagent of their own.
const GROUP: usize = 120_000;

/// Subagents the main agent runs at once.
const PARALLEL: usize = 4;

/// The prompt each subagent gets, followed by its group's files.
const SUBAGENT: &str = r#"You grade students for a TA. Grade leniently within reason.
1. Read each review file listed below whole, in parts if your file tool asks.
   Never open .ipynb files or anything in inbox/, submissions/ or grading/.
2. For every line under a file's `## Record`, decide:
   - full credit: keep `"marks":[]`;
   - deductions: `"marks":[{"points":-5,"item":"T1.2","text":"<what the student reads>"}]`;
   - warnings (style, exposed secrets): `"points":0` marks.
   Points are 0 or negative in steps of 0.5, and never exceed the task's
   points. Decide like the rulings in the file.
3. When the criteria and rulings do not settle a case, replace `"marks":[...]`
   with `"ask":"<question, quoting the student's code>"`.
4. Save every line for every student in one command:
   bsg record <<'EOF'
   <the lines>
   EOF
   If it reports invalid lines, nothing was saved: fix them and rerun it all.
5. Reply with only your questions (assignment, student, task, question, the
   code it is about), or "done"."#;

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
  /// Each submission's evidence, by slug, read by the review writer.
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

  let mut groups = Vec::new();
  for a in &active {
    let pending = review::refresh(course, &roster, a, &members)?;
    let mut group: Vec<&str> = Vec::new();
    let mut size = 0;
    for (path, chars) in &pending {
      if !group.is_empty() && size + chars > GROUP {
        groups.push(format!("- {}", group.join(" ")));
        group.clear();
        size = 0;
      }
      group.push(path);
      size += chars;
    }
    if !group.is_empty() {
      groups.push(format!("- {}", group.join(" ")));
    }
  }
  if !groups.is_empty() {
    let _ = write!(
      out,
      "## Grade
Start one subagent per line below, up to {PARALLEL} at a time. Give each the \
       prompt between the ~~~~ lines, then its line's files. Relay their \
       questions to the user as they arrive. When every subagent has \
       finished, run `bsg` again.\n~~~~\n{SUBAGENT}\n~~~~\n{}\n",
      groups.join("\n")
    );
    for (id, _) in &spec_steps {
      let _ = writeln!(out, "(Afterwards, {id} needs a spec.)");
    }
    return Ok(out);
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
