//! The `bsg` binary: parses arguments and owns the single stdout/stderr and
//! exit-code boundary. Commands live in `cli`; everything they compose lives
//! in the `bsg` library.

#![deny(clippy::print_stdout, clippy::print_stderr)]

mod cli;

use std::error::Error;
use std::process;

use clap::Parser;

fn main() -> process::ExitCode {
  match cli::Cli::parse().run() {
    Ok(text) => emit(&text),
    Err(err) => emit_error(&err),
  }
}

/// Prints a command's output.
#[expect(clippy::print_stdout, reason = "single binary output boundary")]
fn emit(text: &str) -> process::ExitCode {
  if !text.is_empty() {
    println!("{}", text.trim_end());
  }
  process::ExitCode::SUCCESS
}

/// Prints an error and its causes to stderr.
#[expect(clippy::print_stderr, reason = "single binary output boundary")]
fn emit_error(err: &cli::Error) -> process::ExitCode {
  eprintln!("bsg: {err}");
  let mut source = err.source();
  while let Some(cause) = source {
    eprintln!("  caused by: {cause}");
    source = cause.source();
  }
  process::ExitCode::FAILURE
}
