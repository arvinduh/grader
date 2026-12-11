//! Parses the timestamps Brightspace prints in folder names and `index.html`.
//!
//! Brightspace writes clock times without a colon (`Dec 4, 2026 129 PM`,
//! `1210 AM`). Download names carry a date too, but nothing here reads it.

use chrono;

/// Parses a Brightspace timestamp such as `Sep 26, 2026 1210 AM`.
///
/// Returns `None` when the text is not in that layout.
pub fn parse(text: &str) -> Option<chrono::NaiveDateTime> {
  let (rest, meridiem) = text.trim().rsplit_once(' ')?;
  let (date, clock) = rest.rsplit_once(' ')?;
  let split = clock.len().checked_sub(2)?;
  let (hour, minute) = (clock.get(..split)?, clock.get(split..)?);
  chrono::NaiveDateTime::parse_from_str(
    &format!("{date} {hour}:{minute} {meridiem}"),
    "%b %d, %Y %I:%M %p",
  )
  .ok()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_colonless_clock() {
    let cases = [
      ("Dec 4, 2026 129 PM", "2026-12-04 13:29:00"),
      ("Sep 26, 2026 1210 AM", "2026-09-26 00:10:00"),
      ("Nov 30, 2026 1159 PM", "2026-11-30 23:59:00"),
      (" Jan 1, 2027 407 AM ", "2027-01-01 04:07:00"),
    ];
    for (text, want) in cases {
      let got = parse(text).map(|at| at.to_string());
      assert_eq!(got.as_deref(), Some(want), "parsing `{text}`");
    }
  }

  #[test]
  fn rejects_other_text() {
    for text in ["", "Submitted:", "Dec 4, 2026", "Dec 4, 2026 1:29 PM", "hw"] {
      assert!(parse(text).is_none(), "`{text}` is not a timestamp");
    }
  }
}
