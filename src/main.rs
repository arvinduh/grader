//! The `bsg` binary: parses arguments and owns the single stdout/stderr and
//! exit-code boundary. Commands live in `cli`; everything they compose lives
//! in the `bsg` library.

#![deny(clippy::print_stdout, clippy::print_stderr)]

mod cli;

use std::process;

fn main() -> process::ExitCode {
  match <cli::Cli as clap::Parser>::parse().run() {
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
  let mut source = std::error::Error::source(err);
  while let Some(cause) = source {
    eprintln!("  caused by: {cause}");
    source = cause.source();
  }
  process::ExitCode::FAILURE
}
