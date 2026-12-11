//! `bsg schema`: writes JSON schemas for the TOML files people edit.
//!
//! Run from the bsg repository; editors find the schemas through the
//! `#:schema` line at the top of each file, and CI fails when they are stale.

use std::{fs, path};

use bsg::config::{course, spec, term};
use schemars;
use serde_json;

use crate::cli;

/// Arguments for `bsg schema`.
#[derive(clap::Args)]
pub struct Args {
  /// Where to write the schemas.
  #[arg(default_value = "schemas")]
  dir: path::PathBuf,
}

impl Args {
  /// Writes `course`, `spec` and `term` schemas into the folder.
  ///
  /// # Errors
  ///
  /// Fails when the folder or a file cannot be written.
  pub fn run(self) -> Result<String, cli::Error> {
    fs::create_dir_all(&self.dir)?;
    let schemas = [
      ("course", schemars::schema_for!(course::Course)),
      ("spec", schemars::schema_for!(spec::Spec)),
      ("term", schemars::schema_for!(term::Term)),
    ];
    for (name, schema) in schemas {
      let mut text =
        serde_json::to_string_pretty(&schema).map_err(std::io::Error::other)?;
      text.push('\n');
      fs::write(self.dir.join(format!("{name}.schema.json")), text)?;
    }
    Ok(format!("wrote 3 schemas to {}", self.dir.display()))
  }
}
