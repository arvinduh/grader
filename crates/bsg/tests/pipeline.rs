//! Runs one assignment through the whole library on a synthetic course:
//! ingest, evidence and checks, record, summary and spec verification.
//!
//! Only the public API is used, the way the `bsg` binary composes it. The
//! fixture mimics Brightspace's real bulk-download layout; no student data.

use std::fmt::Write;
use std::{fs, path};

use bsg::config::{course, spec, term};
use bsg::state::{grades, manifest, roster};
use bsg::{author, evidence, ingest, record, summary, workspace};

/// A course clone in a temporary folder, plus a Trash folder beside it.
struct Fixture {
  /// Keeps the folder alive.
  _dir: tempfile::TempDir,
  /// The clone.
  workspace: workspace::Workspace,
  /// Stands in for `~/.Trash`.
  bin: path::PathBuf,
}

const COURSE: &str = r#"
name = "Test"
[late]
grace = "1h"
pass = "3d"
passes = 2
penalty = 0.25
max_penalty = 1.0
[[assignment]]
id = "hw1"
names = ["Assignment 1"]
"#;

const SPEC: &str = r#"
title = "Homework 1"
total = 10
[[task]]
id = "T1"
title = "Part 1"
points = 5
find = "Part 1"
criteria = "Prints a greeting."
[[task.check]]
code = 'print\('
[[task]]
id = "T2"
title = "Part 2"
points = 5
find = "Part 2"
criteria = "Assigns a variable."
"#;

/// Builds a notebook from `(markdown, source, output)` cells.
fn notebook(cells: &[(bool, &str, &str)]) -> String {
  let cells: Vec<String> = cells
    .iter()
    .map(|(markdown, source, output)| {
      if *markdown {
        format!(r#"{{"cell_type":"markdown","source":{source:?}}}"#)
      } else {
        format!(
          r#"{{"cell_type":"code","source":{source:?},"outputs":[{{"output_type":"stream","name":"stdout","text":{output:?}}}]}}"#
        )
      }
    })
    .collect();
  format!(r#"{{"cells":[{}]}}"#, cells.join(","))
}

/// One student's rows in a bulk download's `index.html`.
struct Listed<'a> {
  /// Last name.
  last: &'a str,
  /// First name.
  first: &'a str,
  /// File names with Brightspace's submission time for each.
  files: &'a [(&'a str, &'a str)],
}

/// Writes `index.html` for the listed students.
fn index(students: &[Listed<'_>]) -> String {
  let mut html = String::from(
    "\u{feff}<html><body bgcolor=white><table><tr><td bgcolor=black><table \
     bgcolor=white>",
  );
  for Listed { last, first, files } in students {
    let _ = write!(
      html,
      "<tr bgcolor=#AAAAAA><td colspan=2><font color=white><b>{last}, \
       {first}</b></td></tr>"
    );
    for (file, time) in *files {
      let _ = write!(
        html,
        "<tr bgcolor=white><td width=80% valign=top>{file}<p \
         style='margin-top:3px;'><b>Comments:</b><br></td><td \
         valign=top><b>Submitted:</b><br>{time}</td></tr>"
      );
    }
  }
  html.push_str("</table></td></tr></table></body></html>");
  html
}

/// Writes `files` under `root`, creating folders.
fn write(root: &path::Path, files: &[(&str, &str)]) {
  for (name, text) in files {
    let path = root.join(name);
    fs::create_dir_all(path.parent().expect("files have parents"))
      .expect("folders are created");
    fs::write(path, text).expect("files are written");
  }
}

/// A course with one assignment, its spec and starter, and a due date.
fn fixture() -> Fixture {
  let dir = tempfile::tempdir().expect("temp folder");
  let root = dir.path().join("course");
  let starter = notebook(&[
    (true, "# Part 1", ""),
    (false, "# your code here", ""),
    (true, "# Part 2", ""),
  ]);
  write(
    &root,
    &[
      ("course.toml", COURSE),
      ("assignments/hw1/spec.toml", SPEC),
      ("assignments/hw1/source/starter.ipynb", &starter),
    ],
  );
  let workspace = workspace::Workspace::find(&root).expect("course.toml found");
  workspace.prepare().expect("workspace prepared");
  fs::write(workspace.term_file(), "[due]\nhw1 = 2026-12-01T23:59\n")
    .expect("term written");
  Fixture {
    workspace,
    bin: dir.path().join("Trash"),
    _dir: dir,
  }
}

/// Drops a bulk download named like Brightspace's into `inbox/`.
fn drop_bulk(fixture: &Fixture, files: &[(&str, &str)]) -> path::PathBuf {
  let download = fixture
    .workspace
    .inbox()
    .join("Assignment 1 Download Dec 10, 2026 1140 PM");
  write(&download, files);
  download
}

/// Ingests one download.
fn ingest_one(
  fixture: &Fixture,
  roster: &mut roster::Roster,
  path: &path::Path,
) -> ingest::Outcome {
  let workspace = &fixture.workspace;
  let course = course::Course::read(&workspace.course_file()).expect("course");
  let term = term::Term::read(&workspace.term_file()).expect("term");
  ingest::ingest(workspace, &course, &term, roster, path, &fixture.bin)
    .expect("ingest succeeds")
}

/// Files Jane (on time, with a leaked key) and Max (two files, nested).
fn first_download(fixture: &Fixture, roster: &mut roster::Roster) {
  let jane = notebook(&[
    (true, "# Part 1", ""),
    (false, "print(\"hi\")", "hi"),
    (true, "# Part 2", ""),
    (false, "key = \"sk-proj-ABCDEFGHIJKLMNOPQRSTUVWX\"", ""),
  ]);
  let max = notebook(&[
    (true, "# Part 1", ""),
    (false, "pass", ""),
    (true, "# Part 2", ""),
    (false, "y = 2", ""),
  ]);
  let html = index(&[
    Listed {
      last: "Doe",
      first: "Jane",
      files: &[("hw.ipynb", "Dec 1, 2026 905 AM")],
    },
    Listed {
      last: "Roe",
      first: "Max",
      files: &[
        ("hw.ipynb", "Dec 5, 2026 1229 AM"),
        ("data.txt", "Dec 5, 2026 1229 AM"),
      ],
    },
  ]);
  let download = drop_bulk(
    fixture,
    &[
      ("index.html", &html),
      ("101-900 - Jane Doe - Dec 1, 2026 905 AM/hw.ipynb", &jane),
      ("202-900 - Max Roe - Dec 5, 2026 1229 AM/hw.ipynb", &max),
      (
        "202-900 - Max Roe - Dec 5, 2026 1229 AM/extra/data.txt",
        "1,2",
      ),
    ],
  );
  let outcome = ingest_one(fixture, roster, &download);
  assert!(
    matches!(outcome, ingest::Outcome::Placed { placed: 2, .. }),
    "both students placed: {outcome:?}"
  );
  assert!(!download.exists(), "the emptied download went to the Trash");
}

#[test]
fn ingest_places_moves_and_replaces() {
  let fixture = fixture();
  let mut roster = roster::Roster::default();
  first_download(&fixture, &mut roster);
  let submissions = fixture.workspace.submissions("hw1");
  assert!(
    submissions.join("doe_jane.ipynb").is_file(),
    "one file: <slug>.<ext>"
  );
  assert!(
    submissions.join("roe_max/extra/data.txt").is_file(),
    "several files: <slug>/ with nested folders"
  );

  // A newer download with one file replaces Max's folder entirely.
  let newer = notebook(&[(true, "# Part 1", ""), (false, "print(1)", "1")]);
  let html = index(&[Listed {
    last: "Roe",
    first: "Max",
    files: &[("hw.ipynb", "Dec 7, 2026 1200 PM")],
  }]);
  let download = drop_bulk(
    &fixture,
    &[
      ("index.html", &html),
      ("202-900 - Max Roe - Dec 7, 2026 1200 PM/hw.ipynb", &newer),
    ],
  );
  let outcome = ingest_one(&fixture, &mut roster, &download);
  let ingest::Outcome::Placed { replaced, .. } = outcome else {
    panic!("the newer download is placed: {outcome:?}");
  };
  assert_eq!(replaced, ["roe_max"], "Max's older submission is replaced");
  assert!(
    !submissions.join("roe_max").exists(),
    "the nested folder is gone"
  );
  assert!(
    submissions.join("roe_max.ipynb").is_file(),
    "the new file is placed"
  );

  // Both downloads had the same name; the Trash keeps both.
  let trashed = fs::read_dir(&fixture.bin).expect("Trash exists").count();
  assert!(trashed >= 3, "two downloads and the old folder: {trashed}");
}

/// Builds every student's evidence, runs the checks and saves the grades.
fn judge_all(workspace: &workspace::Workspace) -> grades::Grades {
  let spec_text = fs::read_to_string(workspace.spec_file("hw1")).expect("spec");
  let spec =
    spec::Spec::read(&workspace.spec_file("hw1")).expect("spec parses");
  let reference =
    evidence::Reference::load(&workspace.source("hw1")).expect("reference");
  let manifest = manifest::Manifest::read(&workspace.manifest_file("hw1"))
    .expect("manifest");
  let mut grades = grades::Grades::default();
  for (slug, entry) in &manifest.students {
    let files: Vec<path::PathBuf> = entry
      .files
      .iter()
      .map(|f| workspace.submissions("hw1").join(&f.path))
      .collect();
    let cache = workspace.evidence_dir("hw1").join(format!("{slug}.json"));
    let found = evidence::cached(&cache, &spec, &spec_text, &reference, &files)
      .expect("evidence builds");
    let again = evidence::cached(&cache, &spec, &spec_text, &reference, &files)
      .expect("evidence is cached");
    assert_eq!(
      found.tasks.len(),
      again.tasks.len(),
      "the cache round-trips"
    );
    evidence::judge(&spec, &found, &mut grades, slug);
  }
  grades
    .write(&workspace.grades_file("hw1"))
    .expect("grades written");
  grades
}

#[test]
fn evidence_and_checks() {
  let fixture = fixture();
  first_download(&fixture, &mut roster::Roster::default());
  let grades = judge_all(&fixture.workspace);
  assert!(
    matches!(
      grades.decision("doe_jane", "T1"),
      Some(grades::Decision::Decided {
        by: grades::By::Check,
        ..
      })
    ),
    "Jane's print() passes the check"
  );
  assert!(
    grades.decision("roe_max", "T1").is_none(),
    "Max's `pass` does not"
  );
  assert_eq!(
    grades.students["doe_jane"].warnings.len(),
    1,
    "the leaked key warns once"
  );
}

#[test]
fn record_then_summary() {
  let fixture = fixture();
  let workspace = &fixture.workspace;
  first_download(&fixture, &mut roster::Roster::default());
  judge_all(workspace);
  let course = course::Course::read(&workspace.course_file()).expect("course");
  let spec =
    spec::Spec::read(&workspace.spec_file("hw1")).expect("spec parses");
  let manifest = manifest::Manifest::read(&workspace.manifest_file("hw1"))
    .expect("manifest");
  // One bad line rejects the whole input.
  let bad = concat!(
    r#"{"assignment":"hw1","student":"roe_max","task":"T1","marks":[{"points":-2,"text":"x"}]}"#,
    "\n",
    r#"{"assignment":"hw1","student":"doe_jane","task":"T2","marks":[{"points":3,"text":"x"}]}"#,
  );
  assert!(
    matches!(
      record::record(workspace, &course, bad),
      Err(record::Error::Invalid(_))
    ),
    "a positive mark is invalid"
  );
  let ruling_with_name = r#"{"assignment":"hw1","student":"roe_max","task":"T2","marks":[],"by":"user","ruling":"Max did fine"}"#;
  assert!(
    record::record(workspace, &course, ruling_with_name).is_err(),
    "a ruling naming a student is rejected"
  );
  assert!(
    grades::Grades::read(&workspace.grades_file("hw1"))
      .expect("grades")
      .decision("roe_max", "T1")
      .is_none(),
    "nothing was saved"
  );

  let good = concat!(
    r#"{"assignment":"hw1","student":"roe_max","task":"T1","marks":[{"points":-2,"item":"T1.1","text":"No greeting"}]}"#,
    "\n",
    r#"{"assignment":"hw1","student":"doe_jane","task":"T2","marks":[]}"#,
    "\n",
    r#"{"assignment":"hw1","student":"roe_max","task":"T2","ask":"Is y = 2 enough?"}"#,
  );
  let outcome =
    record::record(workspace, &course, good).expect("valid input saves");
  assert_eq!(
    (outcome.decided, outcome.asked),
    (2, 1),
    "two decided, one asked"
  );
  let answer = r#"{"assignment":"hw1","student":"roe_max","task":"T2","marks":[],"by":"user","ruling":"Any assignment counts."}"#;
  record::record(workspace, &course, answer).expect("the user's answer saves");
  let rulings = fs::read_to_string(workspace.rulings_file(Some("hw1")))
    .expect("rulings written");
  assert!(rulings.contains("Any assignment counts."), "{rulings}");

  // Max submitted 3 days 30 minutes late: grace applies only at the
  // deadline, so that is two passes. Jane was on time.
  let term = term::Term::read(&workspace.term_file()).expect("term");
  let charges =
    summary::charges(workspace, &course, &term, "hw1").expect("charges");
  assert_eq!(
    charges["roe_max"].passes, 2,
    "3 days 30 minutes late is two passes"
  );
  assert_eq!(charges["doe_jane"].passes, 0, "on time");
  let grades =
    grades::Grades::read(&workspace.grades_file("hw1")).expect("grades");
  let listed = roster::Roster::read(&workspace.roster_file()).expect("roster");
  let table = summary::rows(&listed, &spec, &manifest, &grades, &charges, true);
  let names: Vec<&str> = table.iter().map(|r| r.person.last.as_str()).collect();
  assert_eq!(names, ["Doe", "Roe"], "Brightspace order");
  assert!(
    matches!(table[0].grade, summary::Grade::Score(s) if (s - 10.0).abs() < 1e-9),
    "Jane 10"
  );
  assert!(
    matches!(table[0].notes.as_slice(), [n] if n.points == 0.0),
    "Jane has one secret warning: {:?}",
    table[0].notes
  );
  assert!(
    matches!(table[1].grade, summary::Grade::Score(s) if (s - 8.0).abs() < 1e-9),
    "Max 8"
  );
  let labels: Vec<&str> =
    table[1].notes.iter().map(|n| n.label.as_str()).collect();
  assert_eq!(labels, ["T1.1", "Late"], "deductions, then lateness");

  // Corrupt state aborts a record instead of blaming the spec.
  fs::write(workspace.grades_file("hw1"), "{").expect("corrupt grades");
  assert!(
    matches!(
      record::record(workspace, &course, good),
      Err(record::Error::Io(_))
    ),
    "corrupt grades.json is an I/O error"
  );
}

#[test]
fn warnings_can_be_suppressed() {
  let fixture = fixture();
  let workspace = &fixture.workspace;
  first_download(&fixture, &mut roster::Roster::default());
  let grades = judge_all(workspace);
  let course = course::Course::read(&workspace.course_file()).expect("course");
  let spec =
    spec::Spec::read(&workspace.spec_file("hw1")).expect("spec parses");
  let manifest = manifest::Manifest::read(&workspace.manifest_file("hw1"))
    .expect("manifest");
  let term = term::Term::read(&workspace.term_file()).expect("term");
  let charges =
    summary::charges(workspace, &course, &term, "hw1").expect("charges");
  let listed = roster::Roster::read(&workspace.roster_file()).expect("roster");

  let with_warnings =
    summary::rows(&listed, &spec, &manifest, &grades, &charges, true);
  assert!(
    matches!(with_warnings[0].notes.as_slice(), [n] if n.points == 0.0),
    "Jane has one secret warning: {:?}",
    with_warnings[0].notes
  );

  let quiet =
    summary::rows(&listed, &spec, &manifest, &grades, &charges, false);
  assert!(
    quiet[0].notes.is_empty(),
    "--no-warnings omits Jane's 0-point warning: {:?}",
    quiet[0].notes
  );

  let no_warnings_text = format!(
    "warnings = false\n{}",
    fs::read_to_string(workspace.spec_file("hw1")).expect("spec")
  );
  let no_warnings_spec = toml_spec(&no_warnings_text);
  let mut silent_grades = grades::Grades::default();
  let jane_files = vec![workspace.submissions("hw1").join("doe_jane.ipynb")];
  let cache = workspace.evidence_dir("hw1").join("doe_jane.json");
  let jane_ev = evidence::cached(
    &cache,
    &no_warnings_spec,
    &no_warnings_text,
    &evidence::Reference::load(&workspace.source("hw1")).expect("reference"),
    &jane_files,
  )
  .expect("evidence");
  evidence::judge(&no_warnings_spec, &jane_ev, &mut silent_grades, "doe_jane");
  assert!(
    silent_grades.students["doe_jane"].warnings.is_empty(),
    "warnings = false suppresses secret warnings during judge"
  );
  let spec_quiet = summary::rows(
    &listed,
    &no_warnings_spec,
    &manifest,
    &grades,
    &charges,
    true,
  );
  assert!(
    spec_quiet[0].notes.is_empty(),
    "warnings = false in spec omits existing 0-point warnings in summary"
  );
}

#[test]
fn spec_verification_and_shared_prompts() {
  let fixture = fixture();
  let workspace = &fixture.workspace;
  let unlocated = SPEC.replace("find = \"Part 2\"", "find = \"Part 9\"");
  let spec: spec::Spec = toml_spec(&unlocated);
  let findings =
    author::verify(&spec, &workspace.source("hw1")).expect("verify runs");
  assert!(
    findings.iter().any(
      |f| matches!(f, author::Finding::Unlocated { task } if task == "T2")
    ),
    "{findings:?}"
  );

  let mut roster = roster::Roster::default();
  first_download(&fixture, &mut roster);
  let submissions = workspace.submissions("hw1");
  let shared = author::shared_prose(&[
    vec![submissions.join("doe_jane.ipynb")],
    vec![
      submissions.join("roe_max/hw.ipynb"),
      submissions.join("roe_max/extra/data.txt"),
    ],
  ])
  .expect("prompts recovered");
  assert_eq!(
    shared,
    ["# Part 1", "# Part 2"],
    "headings both students kept"
  );
}

/// Parses a spec from text through a temporary file, as `Spec::read` does.
fn toml_spec(text: &str) -> spec::Spec {
  let dir = tempfile::tempdir().expect("temp folder");
  let path = dir.path().join("spec.toml");
  fs::write(&path, text).expect("spec written");
  spec::Spec::read(&path).expect("spec parses")
}

#[test]
fn record_keeps_settled_tasks() {
  let fixture = fixture();
  let workspace = &fixture.workspace;
  first_download(&fixture, &mut roster::Roster::default());
  judge_all(workspace);
  let course = course::Course::read(&workspace.course_file()).expect("course");
  let no_assignment = r#"{"student":"roe_max","task":"T1","marks":[]}"#;
  assert!(
    record::record(workspace, &course, no_assignment).is_err(),
    "every line names its assignment"
  );
  let overrule = r#"{"assignment":"hw1","student":"doe_jane","task":"T1","marks":[{"points":-1,"text":"x"}]}"#;
  assert!(
    record::record(workspace, &course, overrule).is_err(),
    "an agent never overrides a check"
  );
  let warning = r#"{"assignment":"hw1","student":"doe_jane","task":"T1","marks":[{"points":0,"text":"Name variables clearly"}]}"#;
  let outcome =
    record::record(workspace, &course, warning).expect("warnings may land");
  assert_eq!(outcome.warned, 1, "a warning on a settled task");
  let user = r#"{"assignment":"hw1","student":"doe_jane","task":"T1","marks":[{"points":-1,"text":"x"}],"by":"user"}"#;
  record::record(workspace, &course, user).expect("the user may overrule");
}
