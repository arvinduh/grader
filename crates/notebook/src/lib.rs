//! Reduces a student's notebook to the smallest text an LLM grader needs.
//!
//! This crate owns parsing notebooks (nbformat 4 JSON, `.py` and `.md`
//! files), reducing outputs to short text, masking secrets, recognizing
//! assignment boilerplate and slicing cells by task anchor. Reading files,
//! building evidence and grading belong to the `bsg` binary.

#![deny(clippy::print_stdout, clippy::print_stderr)]

mod boilerplate;
mod parse;
mod slicing;

pub use boilerplate::Boilerplate;
pub use slicing::{Slice, slice};

/// A notebook reduced to its cells' sources and text outputs.
#[derive(Debug)]
pub struct Notebook {
  /// Cells in notebook order.
  cells: Vec<Cell>,
}

impl Notebook {
  /// Parses nbformat 4 JSON, keeping only what a grader reads.
  ///
  /// Sources and text outputs may be stored as one string or a list of
  /// lines. Images, widget state, metadata and tracebacks are skipped without
  /// being kept in memory.
  ///
  /// # Errors
  ///
  /// Fails when `bytes` is not JSON or lacks the nbformat 4 `cells` layout.
  pub fn parse(bytes: &[u8]) -> Result<Notebook, serde_json::Error> {
    Ok(Notebook {
      cells: parse::nbformat::cells(bytes)?,
    })
  }

  /// Wraps a Python file as a notebook with one code cell.
  #[must_use]
  pub fn from_code(text: &str) -> Notebook {
    Notebook::single(Kind::Code, text)
  }

  /// Wraps a Markdown or plain-text file as a notebook with one markdown cell.
  #[must_use]
  pub fn from_markdown(text: &str) -> Notebook {
    Notebook::single(Kind::Markdown, text)
  }

  /// Returns the cells in notebook order.
  #[must_use]
  pub fn cells(&self) -> &[Cell] {
    &self.cells
  }

  /// Takes the cells, so several files can be sliced as one notebook.
  #[must_use]
  pub fn into_cells(self) -> Vec<Cell> {
    self.cells
  }

  /// Builds a notebook holding one cell of `kind` with no output.
  fn single(kind: Kind, text: &str) -> Notebook {
    Notebook {
      cells: vec![Cell::new(kind, text.to_owned(), String::new())],
    }
  }
}

/// What a cell holds: prose or code.
#[derive(Debug)]
pub enum Kind {
  /// Prose; raw cells count as markdown.
  Markdown,
  /// Code, possibly with outputs.
  Code,
}

/// One cell, reduced and with secrets masked.
#[derive(Debug)]
pub struct Cell {
  /// Whether the cell is prose or code.
  pub kind: Kind,
  /// The cell's source with secrets masked.
  pub source: String,
  /// The cell's reduced text outputs joined by newlines, with secrets masked;
  /// empty when there are none.
  pub output: String,
  /// Kinds of secrets masked in this cell, such as `"OpenAI"`, each listed
  /// once in order of first appearance.
  pub secrets: Vec<&'static str>,
}

impl Cell {
  /// Builds a cell, masking secrets in its source and output.
  fn new(kind: Kind, source: String, output: String) -> Cell {
    let mut secrets = Vec::new();
    let source = parse::secret::mask(source, &mut secrets);
    let output = parse::secret::mask(output, &mut secrets);
    Cell {
      kind,
      source,
      output,
      secrets,
    }
  }
}

/// Collapses whitespace runs to one space and trims.
#[must_use]
pub fn normalize(text: &str) -> String {
  let mut normalized = String::with_capacity(text.len());
  for word in text.split_whitespace() {
    if !normalized.is_empty() {
      normalized.push(' ');
    }
    normalized.push_str(word);
  }
  normalized
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn normalize_collapses_and_trims() {
    assert_eq!(
      normalize("  # Part 1\n\n\tLoad   data \n"),
      "# Part 1 Load data",
      "runs of any whitespace collapse to one space"
    );
    assert_eq!(normalize(" \n\t "), "", "blank text normalizes to empty");
  }

  #[test]
  fn from_code_masks_its_single_cell() {
    let notebook = Notebook::from_code(
      "key = 'sk-proj-abcdefghijklmnopqrstuvwxyz0123'\nprint(key)\n",
    );
    let [cell] = notebook.cells() else {
      panic!("a .py file is one cell, got {:?}", notebook.cells());
    };
    assert!(matches!(cell.kind, Kind::Code), "a .py file is a code cell");
    assert_eq!(
      cell.source, "key = '[redacted OpenAI key]'\nprint(key)\n",
      "the key is masked in place"
    );
    assert_eq!(cell.secrets, ["OpenAI"], "the masked kind is recorded");
    assert!(cell.output.is_empty(), "a file has no outputs");
  }

  #[test]
  fn from_markdown_is_one_markdown_cell() {
    let notebook = Notebook::from_markdown("# Answers\nThe model overfits.");
    let [cell] = notebook.cells() else {
      panic!("a .md file is one cell, got {:?}", notebook.cells());
    };
    assert!(
      matches!(cell.kind, Kind::Markdown),
      "a .md file is markdown"
    );
    assert_eq!(
      cell.source, "# Answers\nThe model overfits.",
      "kept verbatim"
    );
    assert!(cell.secrets.is_empty(), "nothing to mask");
  }
}
