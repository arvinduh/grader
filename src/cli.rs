//! Routes `bsg` to its commands and finds the course clone they act on.
//!
//! Each command lives in its own file and returns the text to print; `main`
//! prints it. With no command, `bsg` runs the driver.

mod drive;
mod record;
mod schema;
mod show;
mod spec;
mod update;

use std::{env, io};

use bsg::config::{course, term};
use bsg::state::roster;
use bsg::workspace;

/// Grades Brightspace notebook submissions with a coding agent.
///
/// Run `bsg` with no command in a course clone: it files downloads from
/// inbox/, prepares evidence, and prints the next step for the agent.
#[derive(clap::Parser)]
#[command(name = "bsg", version, styles = STYLES)]
pub struct Cli {
  /// Only this TA group's students (a name from term.toml [groups]).
  #[arg(short, long)]
  group: Option<String>,
  /// What to do; the driver when omitted.
  #[command(subcommand)]
  command: Option<Command>,
}

/// Subcommands; the agent uses all but `update`.
#[derive(clap::Subcommand)]
enum Command {
  /// Save decisions: JSON Lines on stdin, all or nothing.
  Record(record::Args),
  /// Print an assignment's grade table, or one student's decisions.
  Show(show::Args),
  /// Print what is needed to write a spec, or check one.
  Spec(spec::Args),
  /// Install the latest release.
  Update(update::Args),
  /// Write JSON schemas for the TOML files.
  #[command(hide = true)]
  Schema(schema::Args),
}

/// Cargo-style colors for `--help`.
const STYLES: clap::builder::Styles = clap::builder::Styles::styled()
  .header(clap::builder::styling::AnsiColor::Green.on_default().bold())
  .usage(clap::builder::styling::AnsiColor::Green.on_default().bold())
  .literal(clap::builder::styling::AnsiColor::Cyan.on_default().bold())
  .placeholder(clap::builder::styling::AnsiColor::Cyan.on_default());

/// Why a command failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
  /// A file could not be read or written.
  #[error(transparent)]
  Io(#[from] io::Error),
  /// The current folder is not inside a course clone.
  #[error(
    "no course.toml here or in any parent folder; run bsg in a course clone"
  )]
  NotACourse,
  /// An assignment id is not in `course.toml`.
  #[error("no assignment `{0}` in course.toml")]
  UnknownAssignment(String),
  /// A student slug is not in the roster.
  #[error("no student `{0}` in grading/roster.json")]
  UnknownStudent(String),
  /// A group name is not in `term.toml`.
  #[error("no group `{0}` in term.toml [groups]")]
  UnknownGroup(String),
  /// `HOME` is unset, so there is no Trash to move emptied downloads to.
  #[error("HOME is not set")]
  NoHome,
  /// macOS `open` could not open a file.
  #[error("`open` failed on {}", .0.display())]
  Open(std::path::PathBuf),
  /// `bsg record` rejected its input.
  #[error(transparent)]
  Record(#[from] bsg::record::Error),
  /// `bsg spec --check` found problems.
  #[error("the spec has problems:\n{0}")]
  Spec(String),
  /// `bsg update` failed.
  #[error(transparent)]
  Update(#[from] self_update::errors::Error),
}

/// A course clone with its course file read.
struct Course {
  /// Paths in the clone.
  workspace: workspace::Workspace,
  /// `course.toml`.
  course: course::Course,
}

impl Cli {
  /// Runs the chosen command and returns what to print.
  ///
  /// # Errors
  ///
  /// Fails when the command fails.
  pub fn run(self) -> Result<String, Error> {
    match self.command {
      None => drive::run(&open()?, self.group.as_deref()),
      Some(Command::Record(args)) => args.run(&open()?),
      Some(Command::Show(args)) => args.run(&open()?),
      Some(Command::Spec(args)) => args.run(&open()?),
      Some(Command::Update(args)) => args.run(),
      Some(Command::Schema(args)) => args.run(),
    }
  }
}

/// Finds the clone holding the current folder and reads its course file.
fn open() -> Result<Course, Error> {
  let workspace = workspace::Workspace::find(&env::current_dir()?)
    .ok_or(Error::NotACourse)?;
  let course = course::Course::read(&workspace.course_file())?;
  Ok(Course { workspace, course })
}

/// Returns a test for whether a student is in `group`; everyone passes
/// without one.
fn members<'a>(
  term: &'a term::Term,
  roster: &'a roster::Roster,
  group: Option<&'a str>,
) -> Result<impl Fn(&str) -> bool + 'a, Error> {
  if let Some(name) = group
    && !term.groups.contains_key(name)
  {
    return Err(Error::UnknownGroup(name.to_owned()));
  }
  Ok(move |slug: &str| match group {
    None => true,
    Some(name) => roster
      .by_slug(slug)
      .and_then(|p| term.in_group(name, &p.last))
      .unwrap_or(false),
  })
}

/// Formats a number without a trailing `.0`: `95`, `92.5`.
fn number(value: f64) -> String {
  if value.fract() == 0.0 {
    format!("{:.0}", value.abs() * value.signum())
  } else {
    format!("{value}")
  }
}

/// Formats points lost as a note prefix: `-5`, `-2.5`, and `-0` for warnings.
fn lost(points: f64) -> String {
  format!("-{}", number(points.abs()))
}
