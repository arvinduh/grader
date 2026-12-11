//! `bsg record`: saves decisions from stdin, all or nothing.
//!
//! Validation and saving belong to `bsg::record`; this only reads stdin and
//! reports the outcome.

use std::io;
use std::io::Read;

use crate::cli;

/// Arguments for `bsg record`; the input is JSON Lines on stdin.
#[derive(clap::Args)]
pub struct Args {}

impl Args {
  /// Reads stdin and saves every line, or none.
  ///
  /// # Errors
  ///
  /// Fails when stdin cannot be read or any line is invalid.
  #[expect(
    clippy::unused_self,
    reason = "every command runs as `Args::run(self)`"
  )]
  pub fn run(self, course: &cli::Course) -> Result<String, cli::Error> {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input)?;
    let outcome =
      bsg::record::record(&course.workspace, &course.course, &input)?;
    Ok(format!(
      "Saved {} decisions, {} questions, {} warnings, {} rulings. Run `bsg` \
       for the next step.",
      outcome.decided, outcome.asked, outcome.warned, outcome.rulings
    ))
  }
}
