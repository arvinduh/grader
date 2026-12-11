//! Splits a notebook's cells into one range per task anchor.
//!
//! This module owns locating anchors in markdown cells and turning their
//! positions into ranges. Where anchors come from (a spec's `find` text) and
//! what is done with each range belong to callers.

use std::ops;

use crate::{Cell, Kind};

/// The cells that belong to one anchor.
#[derive(Debug)]
pub struct Slice {
  /// Indices of the anchor's cells in the notebook.
  pub cells: ops::Range<usize>,
  /// Whether the anchor itself was found; an unlocated anchor's range is a
  /// guess covering its neighbours' region.
  pub located: bool,
}

/// Locates each anchor and returns one slice per anchor, in anchor order.
///
/// An anchor matches a markdown cell whose first non-empty line (its
/// heading) contains it, whitespace collapsed and ignoring case, so prose
/// that merely mentions a part never anchors it; `|` separates alternatives,
/// any of which matches. Anchors are searched in order from the cell
/// after the previous located anchor, then anywhere in the notebook among
/// cells no other anchor holds. A located anchor owns the cells from its own
/// up to the next located anchor by position. An unlocated anchor gets the
/// range between the anchors located before and after it in anchor order (the
/// notebook's start and end when there are none), or the whole notebook when
/// that range is empty. When no anchor is located, every slice is the whole
/// notebook. Cells before the first located anchor belong to no located slice.
#[must_use]
pub fn slice(cells: &[Cell], anchors: &[&str]) -> Vec<Slice> {
  let starts = locate(cells, anchors);
  let whole = 0..cells.len();
  let mut positions: Vec<usize> = starts.iter().flatten().copied().collect();
  if positions.is_empty() {
    return anchors
      .iter()
      .map(|_| Slice {
        cells: whole.clone(),
        located: false,
      })
      .collect();
  }
  positions.sort_unstable();
  let end_of = |start: usize| {
    let next = positions.partition_point(|&position| position <= start);
    positions.get(next).copied().unwrap_or(cells.len())
  };
  starts
    .iter()
    .enumerate()
    .map(|(index, start)| {
      if let Some(start) = start {
        return Slice {
          cells: *start..end_of(*start),
          located: true,
        };
      }
      let before = starts[..index].iter().rev().find_map(|start| *start);
      let after = starts[index + 1..].iter().find_map(|start| *start);
      let from = before.unwrap_or(0);
      let to = after.unwrap_or(cells.len());
      let between = from.min(to)..from.max(to);
      Slice {
        cells: if between.is_empty() {
          whole.clone()
        } else {
          between
        },
        located: false,
      }
    })
    .collect()
}

/// Returns the cell index each anchor starts at, or `None` when not found.
///
/// No two anchors share a cell. An empty anchor is never located.
fn locate(cells: &[Cell], anchors: &[&str]) -> Vec<Option<usize>> {
  let prose: Vec<Option<String>> = cells
    .iter()
    .map(|cell| {
      matches!(cell.kind, Kind::Markdown).then(|| {
        let heading = cell.source.lines().find(|l| !l.trim().is_empty());
        crate::normalize(heading.unwrap_or_default()).to_lowercase()
      })
    })
    .collect();
  let mut used = vec![false; cells.len()];
  let mut cursor = 0;
  let mut starts = Vec::with_capacity(anchors.len());
  for anchor in anchors {
    let needles: Vec<String> = anchor
      .split('|')
      .map(|alternative| crate::normalize(alternative).to_lowercase())
      .filter(|needle| !needle.is_empty())
      .collect();
    let matches = |index: &usize| {
      !used[*index]
        && prose[*index].as_deref().is_some_and(|text| {
          needles.iter().any(|needle| text.contains(needle.as_str()))
        })
    };
    let found = if needles.is_empty() {
      None
    } else {
      (cursor..cells.len())
        .find(matches)
        .or_else(|| (0..cursor).find(matches))
    };
    if let Some(index) = found {
      used[index] = true;
      cursor = index + 1;
    }
    starts.push(found);
  }
  starts
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::Notebook;

  /// Builds a notebook from `(is_markdown, source)` pairs.
  fn notebook(cells: &[(bool, &str)]) -> Notebook {
    let cells: Vec<String> = cells
      .iter()
      .map(|(markdown, source)| {
        let kind = if *markdown { "markdown" } else { "code" };
        format!(r#"{{"cell_type": "{kind}", "source": {source:?}}}"#)
      })
      .collect();
    let json = format!(r#"{{"cells": [{}]}}"#, cells.join(","));
    Notebook::parse(json.as_bytes()).expect("test notebook is valid")
  }

  /// Slices `cells` and returns `(range, located)` pairs for comparison.
  fn ranges(
    cells: &[(bool, &str)],
    anchors: &[&str],
  ) -> Vec<(ops::Range<usize>, bool)> {
    slice(notebook(cells).cells(), anchors)
      .into_iter()
      .map(|slice| (slice.cells, slice.located))
      .collect()
  }

  #[test]
  fn anchors_own_cells_up_to_the_next() {
    let cells = [
      (true, "# Homework 10"),
      (true, "## Part 1:  NAMED   entity recognition\nSome prose."),
      (false, "ents = nlp(text)"),
      (true, "## Part 2: Retrieval"),
      (false, "tfidf.fit(docs)"),
      (false, "print(scores)"),
    ];
    assert_eq!(
      ranges(&cells, &["Named Entity Recognition", "part 2"]),
      [(1..3, true), (3..6, true)],
      "matching ignores case and whitespace; cell 0 belongs to no slice"
    );
  }

  #[test]
  fn repeated_headings_match_in_order() {
    let cells = [
      (true, "# Part 1"),
      (true, "### Dataset and Preprocessing"),
      (false, "df = load()"),
      (true, "# Part 2"),
      (true, "### Dataset and Preprocessing"),
      (false, "df2 = load()"),
    ];
    let anchors = [
      "Part 1",
      "Dataset and Preprocessing",
      "Part 2",
      "Dataset and Preprocessing",
    ];
    assert_eq!(
      ranges(&cells, &anchors),
      [(0..1, true), (1..3, true), (3..4, true), (4..6, true)],
      "the cursor sends the second anchor to the second heading"
    );
  }

  #[test]
  fn out_of_order_anchors_fall_back_to_unused_cells() {
    let cells = [
      (true, "# Task B"),
      (false, "b()"),
      (true, "# Task A"),
      (false, "a()"),
    ];
    assert_eq!(
      ranges(&cells, &["Task A", "Task B"]),
      [(2..4, true), (0..2, true)],
      "Task B is found behind the cursor"
    );
    assert_eq!(
      ranges(&cells, &["Task A", "Task A"]),
      [(2..4, true), (2..4, false)],
      "a cell is never claimed twice; the repeat shares the last region"
    );
  }

  #[test]
  fn code_cells_never_anchor() {
    let cells = [(false, "# Task 1"), (true, "Task 1 notes")];
    assert_eq!(
      ranges(&cells, &["Task 1"]),
      [(1..2, true)],
      "only markdown cells are searched"
    );
  }

  #[test]
  fn unlocated_anchors_share_their_neighbours_region() {
    let cells = [
      (true, "# Intro"),
      (true, "# Task 1"),
      (false, "one()"),
      (false, "two()"),
      (true, "# Task 3"),
      (false, "three()"),
    ];
    assert_eq!(
      ranges(&cells, &["Task 1", "Task 2", "Task 3", "Task 4"]),
      [(1..4, true), (1..4, false), (4..6, true), (4..6, false)],
      "Task 2 spans Task 1 to Task 3; Task 4 runs to the end"
    );
    assert_eq!(
      ranges(&cells, &["Task 0", "Task 1"]),
      [(0..1, false), (1..6, true)],
      "an unlocated first anchor starts at the notebook's start"
    );
  }

  #[test]
  fn nothing_located_gives_the_whole_notebook() {
    let cells = [(true, "# Intro"), (false, "x = 1")];
    assert_eq!(
      ranges(&cells, &["Task 1", "", "Task 2"]),
      [(0..2, false), (0..2, false), (0..2, false)],
      "every slice is the whole notebook"
    );
  }

  #[test]
  fn an_empty_neighbour_region_widens_to_the_whole_notebook() {
    let cells = [(true, "# Task 1"), (false, "x = 1")];
    assert_eq!(
      ranges(&cells, &["Task 0", "Task 1"]),
      [(0..2, false), (0..2, true)],
      "no unlocated anchor gets an empty range"
    );
  }

  #[test]
  fn alternatives_match_either_heading() {
    let cells = [
      (true, "## Part 1"),
      (false, "a"),
      (true, "# Information Retrieval"),
      (false, "b"),
    ];
    let anchors =
      ["Named Entity Recognition | Part 1", "Information Retrieval"];
    assert_eq!(
      ranges(&cells, &anchors),
      [(0..2, true), (2..4, true)],
      "the second alternative locates the first task"
    );
  }

  #[test]
  fn prose_mentioning_a_part_never_anchors_it() {
    let cells = [
      (true, "# Part 3: Prompt Engineering"),
      (
        true,
        "## Instructions\nMerge your Part 1 notebook into this one.",
      ),
      (false, "chat(prompt)"),
      (true, "## Part 1: NER"),
      (false, "nlp(text)"),
    ];
    assert_eq!(
      ranges(&cells, &["Part 1", "Part 3"]),
      [(3..5, true), (0..3, true)],
      "out-of-order parts still slice by their headings"
    );
  }
}
