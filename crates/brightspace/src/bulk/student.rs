//! Merges a bulk download's attempts into one submission per student.
//!
//! Picks each file's latest version, takes names from `index.html` and gathers
//! comments. Walking the download belongs to `archive` and `folder`; parsing
//! `index.html` belongs to `index`.

use std::collections;

use chrono;

use crate::bulk::attempt;
use crate::bulk::entry;
use crate::bulk::index;

/// Orders versions of one file: later attempts win, then higher copy numbers,
/// then later positions in the listing.
type Rank = (chrono::NaiveDateTime, u32, usize, usize);

/// Builds every student with at least one file, sorted by id.
pub fn collect(listing: attempt::Listing) -> Vec<crate::Student> {
  let roster = index::Roster::parse(&listing.html);
  let mut by_id: collections::BTreeMap<u32, Vec<attempt::Attempt>> =
    collections::BTreeMap::new();
  for attempt in listing.attempts {
    if !attempt.files.is_empty() {
      by_id.entry(attempt.id).or_default().push(attempt);
    }
  }
  by_id
    .into_iter()
    .filter_map(|(id, attempts)| student(id, attempts, &roster))
    .collect()
}

/// Merges one student's attempts; `None` when there are none.
fn student(
  id: u32,
  mut attempts: Vec<attempt::Attempt>,
  roster: &index::Roster,
) -> Option<crate::Student> {
  attempts.sort_by_key(|attempt| attempt.submitted_at);
  let latest = attempts.last()?;
  let submitted_at = latest.submitted_at;
  let (first, last) = match roster.name(&latest.name) {
    Some(name) => (name.first.clone(), name.last.clone()),
    None => split_name(&latest.name),
  };

  let mut comments: Vec<String> = Vec::new();
  for attempt in &attempts {
    for comment in roster.comments(&attempt.name, attempt.submitted_at) {
      if !comments.contains(comment) {
        comments.push(comment.clone());
      }
    }
  }

  Some(crate::Student {
    id,
    first,
    last,
    submitted_at,
    comments,
    files: latest_files(attempts),
  })
}

/// Splits a folder's `First Last` on its last space, for a student
/// `index.html` does not list.
fn split_name(name: &str) -> (String, String) {
  match name.rsplit_once(' ') {
    Some((first, last)) => (first.trim().to_owned(), last.to_owned()),
    None => (String::new(), name.to_owned()),
  }
}

/// Keeps the latest version of each file across attempts sorted oldest first.
///
/// Versions are the same file when their names match case-insensitively once
/// copy suffixes like ` (2)` are dropped.
fn latest_files(attempts: Vec<attempt::Attempt>) -> Vec<crate::File> {
  let mut kept: collections::BTreeMap<String, (Rank, crate::File)> =
    collections::BTreeMap::new();
  for (a, attempt) in attempts.into_iter().enumerate() {
    for (f, file) in attempt.files.into_iter().enumerate() {
      let (name, copy) = entry::strip_copy(&file.name);
      let rank = (attempt.submitted_at, copy, a, f);
      let file = crate::File {
        name,
        location: file.location,
      };
      match kept.entry(file.name.to_lowercase()) {
        collections::btree_map::Entry::Vacant(slot) => {
          slot.insert((rank, file));
        }
        collections::btree_map::Entry::Occupied(mut slot) => {
          if rank > slot.get().0 {
            slot.insert((rank, file));
          }
        }
      }
    }
  }
  kept.into_values().map(|(_, file)| file).collect()
}
