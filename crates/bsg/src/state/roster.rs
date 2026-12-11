//! `grading/roster.json`: every student seen in this semester's downloads.
//!
//! It is the one place names live; manifests and grades refer to students by
//! slug. Downloads are read by `brightspace`; this module only names people.

use std::{collections, io, path};

use serde;

use crate::store;

/// Students by Brightspace user id.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Roster {
  /// Each student, keyed by user id.
  students: collections::BTreeMap<u32, Person>,
}

/// One student's name and slug.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Person {
  /// First name as Brightspace prints it.
  pub first: String,
  /// Last name as Brightspace prints it.
  pub last: String,
  /// `last_first`, unique within the roster.
  pub slug: String,
}

impl Roster {
  /// Reads the roster, or an empty one.
  ///
  /// # Errors
  ///
  /// Fails when the file exists but cannot be read or parsed.
  pub fn read(path: &path::Path) -> io::Result<Self> {
    store::read_json(path)
  }

  /// Writes the roster.
  ///
  /// # Errors
  ///
  /// Fails when the file cannot be written.
  pub fn write(&self, path: &path::Path) -> io::Result<()> {
    store::write_json(path, self)
  }

  /// Adds a student unless known, and returns their slug.
  pub fn add(&mut self, id: u32, first: &str, last: &str) -> &str {
    if !self.students.contains_key(&id) {
      let base = slug(first, last);
      let base = if base.is_empty() {
        id.to_string()
      } else {
        base
      };
      let taken = self.students.values().any(|p| p.slug == base);
      let slug = if taken { format!("{base}_{id}") } else { base };
      self.students.insert(
        id,
        Person {
          first: first.to_owned(),
          last: last.to_owned(),
          slug,
        },
      );
    }
    &self.students[&id].slug
  }

  /// The student with user id `id`.
  #[must_use]
  pub fn get(&self, id: u32) -> Option<&Person> {
    self.students.get(&id)
  }

  /// The student whose slug is `slug`.
  #[must_use]
  pub fn by_slug(&self, slug: &str) -> Option<&Person> {
    self.students.values().find(|p| p.slug == slug)
  }

  /// Every student in Brightspace's order: last name, then first name.
  #[must_use]
  pub fn ordered(&self) -> Vec<&Person> {
    let mut people: Vec<&Person> = self.students.values().collect();
    people.sort_by_key(|p| (p.last.to_lowercase(), p.first.to_lowercase()));
    people
  }

  /// Whether `text` names any student: an id, a slug, a full name, or a
  /// first or last name of three or more letters as a whole word.
  #[must_use]
  pub fn mentions(&self, text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: collections::HashSet<&str> = lower
      .split(|c: char| !c.is_alphanumeric() && c != '_')
      .filter(|w| !w.is_empty())
      .collect();
    self.students.iter().any(|(id, p)| {
      let (first, last) = (p.first.to_lowercase(), p.last.to_lowercase());
      words.contains(id.to_string().as_str())
        || words.contains(p.slug.as_str())
        || lower.contains(&format!("{first} {last}"))
        || [first.as_str(), last.as_str()]
          .iter()
          .any(|name| name.chars().count() >= 3 && words.contains(name))
    })
  }
}

/// Builds `last_first` from lowercase ASCII letters and digits.
#[must_use]
pub fn slug(first: &str, last: &str) -> String {
  let mut slug = String::new();
  for c in last.chars().chain(['_']).chain(first.chars()) {
    if c.is_ascii_alphanumeric() {
      slug.push(c.to_ascii_lowercase());
    } else if !slug.is_empty() && !slug.ends_with('_') {
      slug.push('_');
    }
  }
  slug.trim_end_matches('_').to_owned()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn slugs_and_collisions() {
    let mut roster = Roster::default();
    assert_eq!(roster.add(1, "Jane Q.", "Doe-Ray"), "doe_ray_jane_q");
    assert_eq!(roster.add(2, "Jane Q", "Doe Ray"), "doe_ray_jane_q_2");
    assert_eq!(roster.add(1, "ignored", "ignored"), "doe_ray_jane_q");
  }

  #[test]
  fn orders_by_last_then_first() {
    let mut roster = Roster::default();
    roster.add(1, "Zed", "Adams");
    roster.add(2, "Amy", "Baker");
    roster.add(3, "Abe", "Adams");
    let slugs: Vec<&str> =
      roster.ordered().iter().map(|p| p.slug.as_str()).collect();
    assert_eq!(slugs, ["adams_abe", "adams_zed", "baker_amy"]);
  }

  #[test]
  fn mentions_names_not_common_words() {
    let mut roster = Roster::default();
    roster.add(42, "Ann", "Do");
    assert!(roster.mentions("Asked Ann about it"), "first name");
    assert!(roster.mentions("student 42 forgot"), "id");
    assert!(roster.mentions("see do_ann"), "slug");
    assert!(
      !roster.mentions("Students who do this get full credit"),
      "short"
    );
  }
}
