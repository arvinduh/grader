//! Reads student names and submission comments from a bulk download's
//! `index.html`.
//!
//! The page is one table: a header row (`bgcolor="#AAAAAA"`) holding
//! `<b>Last, First</b>` per student, then one row (`bgcolor="white"`) per
//! submitted file. A file row's first cell holds the file name, a
//! `<b>Comments:</b>` label and the attempt's comment as paragraphs; its last
//! cell holds `<b>Submitted:</b>` and the attempt's time. Matching rows to
//! attempt folders belongs to `student`.

use std::{collections, sync};

use chrono;
use scraper;

use crate::bulk::time;

/// Selects table rows.
static TR: sync::LazyLock<scraper::Selector> =
  sync::LazyLock::new(|| scraper::Selector::parse("tr").expect("valid `tr`"));
/// Selects table cells.
static TD: sync::LazyLock<scraper::Selector> =
  sync::LazyLock::new(|| scraper::Selector::parse("td").expect("valid `td`"));
/// Selects bold text.
static B: sync::LazyLock<scraper::Selector> =
  sync::LazyLock::new(|| scraper::Selector::parse("b").expect("valid `b`"));

/// A student's name as `index.html` spells it.
#[derive(Debug)]
pub struct Name {
  /// First name.
  pub first: String,
  /// Last name.
  pub last: String,
}

/// The names and comments `index.html` lists, keyed by natural name.
pub struct Roster {
  /// Names by [`key`] of `First Last`.
  names: collections::HashMap<String, Name>,
  /// Comments by [`key`] of `First Last` and attempt time, in page order; one
  /// per file row, so an attempt's comment may repeat.
  comments: collections::HashMap<(String, chrono::NaiveDateTime), Vec<String>>,
}

impl Roster {
  /// Parses `index.html`; rows it cannot read are skipped.
  pub fn parse(html: &str) -> Self {
    let document = scraper::Html::parse_document(html);
    let mut names = collections::HashMap::new();
    let mut comments: collections::HashMap<_, Vec<String>> =
      collections::HashMap::new();
    let mut current: Option<String> = None;

    for tr in document.select(&TR) {
      let bgcolor = tr.value().attr("bgcolor").unwrap_or_default();
      if bgcolor.eq_ignore_ascii_case("#AAAAAA") {
        current = header(tr).map(|name| {
          let natural = key(&format!("{} {}", name.first, name.last));
          names.insert(natural.clone(), name);
          natural
        });
      } else if bgcolor.eq_ignore_ascii_case("white")
        && let Some(natural) = &current
        && let Some((at, Some(comment))) = file_row(tr)
      {
        comments
          .entry((natural.clone(), at))
          .or_default()
          .push(comment);
      }
    }
    Self { names, comments }
  }

  /// Looks up a student by the `First Last` of an attempt folder.
  pub fn name(&self, natural: &str) -> Option<&Name> {
    self.names.get(&key(natural))
  }

  /// Returns the comments of the attempt a student submitted at `at`.
  pub fn comments(
    &self,
    natural: &str,
    at: chrono::NaiveDateTime,
  ) -> &[String] {
    self
      .comments
      .get(&(key(natural), at))
      .map_or(&[], Vec::as_slice)
  }
}

/// Normalizes a name for matching: lowercase, whitespace runs collapsed.
fn key(name: &str) -> String {
  let mut key = String::with_capacity(name.len());
  for word in name.split_whitespace() {
    if !key.is_empty() {
      key.push(' ');
    }
    key.extend(word.chars().flat_map(char::to_lowercase));
  }
  key
}

/// Reads the `Last, First` of a student header row.
fn header(tr: scraper::ElementRef<'_>) -> Option<Name> {
  let text: String = tr.select(&B).next()?.text().collect();
  let (last, first) = text.split_once(',')?;
  Some(Name {
    first: first.trim().to_owned(),
    last: last.trim().to_owned(),
  })
}

/// Reads a file row's attempt time and comment, if it has a time.
fn file_row(
  tr: scraper::ElementRef<'_>,
) -> Option<(chrono::NaiveDateTime, Option<String>)> {
  let mut at = None;
  let mut comment = None;
  for td in tr.select(&TD) {
    let mut after_label: Option<String> = None;
    for node in td.descendants() {
      match node.value() {
        scraper::Node::Text(text) => match &mut after_label {
          Some(comment) => comment.push_str(text),
          None if text.trim() == "Comments:" => {
            after_label = Some(String::new());
          }
          None => at = at.or_else(|| time::parse(text)),
        },
        scraper::Node::Element(element)
          if matches!(element.name(), "p" | "br" | "div" | "li") =>
        {
          if let Some(comment) = &mut after_label {
            comment.push('\n');
          }
        }
        _ => {}
      }
    }
    comment = comment.or(after_label.and_then(|text| paragraphs(&text)));
  }
  Some((at?, comment))
}

/// Trims each line of a comment and drops blank ones; `None` when nothing is
/// left.
fn paragraphs(text: &str) -> Option<String> {
  let lines: Vec<&str> = text
    .lines()
    .map(str::trim)
    .filter(|line| !line.is_empty())
    .collect();
  (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Builds a file row in Brightspace's layout.
  fn row(file: &str, comment: &str, at: &str) -> String {
    format!(
      "<tr bgcolor=white><td width=80% valign=top>{file}<p \
       style='margin-top:3px;'><b>Comments:</b><br>{comment}</td><td \
       valign=top><b>Submitted:</b><br>{at}</td></tr>"
    )
  }

  /// Builds a student header row.
  fn header_row(name: &str) -> String {
    format!(
      "<tr bgcolor=#AAAAAA><td colspan=2><font \
       color=white><b>{name}</b></td></tr>"
    )
  }

  #[test]
  fn reads_names_and_comments() {
    let html = format!(
      "<html><body bgcolor=white><table>{}{}{}{}{}</table></body></html>",
      header_row("Doe,  Jane Q"),
      row(
        "hw",
        "<p>Part 1 is late,&nbsp;</p>\r\n<p>sorry!</p>",
        "Dec 4, 2026 129 PM"
      ),
      row("notes", "", "Dec 4, 2026 129 PM"),
      header_row("Roe, Max"),
      row(
        "a",
        "<p></p>\r\n<p><g0-textarea-recorder-host></\
         g0-textarea-recorder-host></p>",
        "Dec 5, 2026 1210 AM"
      ),
    );
    let roster = Roster::parse(&html);

    let jane = roster.name("jane  q DOE").expect("Jane is listed");
    assert_eq!((&*jane.first, &*jane.last), ("Jane Q", "Doe"), "name");
    let at = time::parse("Dec 4, 2026 129 PM").expect("time");
    assert_eq!(
      roster.comments("Jane Q Doe", at),
      ["Part 1 is late,\nsorry!"],
      "paragraphs become lines"
    );
    let at = time::parse("Dec 5, 2026 1210 AM").expect("time");
    assert!(roster.comments("Max Roe", at).is_empty(), "blank comment");
    assert!(roster.name("Ann Lee").is_none(), "unlisted student");
  }
}
