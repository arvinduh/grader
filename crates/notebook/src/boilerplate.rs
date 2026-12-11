//! Recognizes cells that come with the assignment rather than from the
//! student.
//!
//! This module owns comparing cells against the starter and solution by
//! whitespace-collapsed source. Choosing which notebooks are the starter and
//! the solution belongs to callers.

use std::collections;

/// Cells that are part of the assignment, not the student's work.
#[derive(Debug)]
pub struct Boilerplate {
  /// Normalized sources of the assignment's cells; never empty strings.
  sources: collections::HashSet<String>,
}

impl Boilerplate {
  /// Collects every cell of the starter, plus the markdown cells of the
  /// solution.
  ///
  /// Solution code is left out: a student who writes the same code did the
  /// work.
  #[must_use]
  pub fn new(
    starter: Option<&crate::Notebook>,
    solution: Option<&crate::Notebook>,
  ) -> Boilerplate {
    let starter_cells = starter.map_or(&[][..], crate::Notebook::cells);
    let solution_prose = solution
      .map_or(&[][..], crate::Notebook::cells)
      .iter()
      .filter(|cell| matches!(cell.kind, crate::Kind::Markdown));
    let sources = starter_cells
      .iter()
      .chain(solution_prose)
      .map(|cell| crate::normalize(&cell.source))
      .filter(|source| !source.is_empty())
      .collect();
    Boilerplate { sources }
  }

  /// Reports whether `cell` matches an assignment cell after whitespace is
  /// collapsed; empty cells always count.
  #[must_use]
  pub fn contains(&self, cell: &crate::Cell) -> bool {
    let source = crate::normalize(&cell.source);
    source.is_empty() || self.sources.contains(&source)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// The cells of a synthetic notebook, failing the test on bad JSON.
  fn notebook(json: &str) -> crate::Notebook {
    crate::Notebook::parse(json.as_bytes()).expect("test notebook is valid")
  }

  #[test]
  fn starter_cells_and_solution_prose_are_boilerplate() {
    let starter = notebook(
      r##"{"cells": [
        {"cell_type": "markdown", "source": "# Part 1\nLoad the data."},
        {"cell_type": "code", "source": "import pandas as pd", "outputs": []}
      ]}"##,
    );
    let solution = notebook(
      r###"{"cells": [
        {"cell_type": "markdown", "source": "## Part 2\nTrain a model."},
        {"cell_type": "code", "source": "model.fit(X, y)", "outputs": []}
      ]}"###,
    );
    let student = notebook(
      r###"{"cells": [
        {"cell_type": "markdown", "source": "# Part 1\n  Load the   data.\n"},
        {"cell_type": "code", "source": "import pandas as pd\n", "outputs": []},
        {"cell_type": "markdown", "source": "## Part 2 Train a model."},
        {"cell_type": "code", "source": "model.fit(X, y)", "outputs": []},
        {"cell_type": "code", "source": "  \n", "outputs": []},
        {"cell_type": "markdown", "source": "My answer: 42"}
      ]}"###,
    );
    let boilerplate = Boilerplate::new(Some(&starter), Some(&solution));
    let flags: Vec<bool> = student
      .cells()
      .iter()
      .map(|cell| boilerplate.contains(cell))
      .collect();
    assert_eq!(
      flags,
      [true, true, true, false, true, false],
      "starter cells, solution prose and empty cells are boilerplate; \
       solution code and new work are not"
    );
  }

  #[test]
  fn nothing_is_boilerplate_without_an_assignment() {
    let boilerplate = Boilerplate::new(None, None);
    let notebook = crate::Notebook::from_markdown("# Part 1");
    assert!(
      !boilerplate.contains(&notebook.cells()[0]),
      "with no starter or solution only empty cells count"
    );
  }
}
