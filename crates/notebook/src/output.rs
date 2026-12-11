//! Cuts one output's text down to the few lines a grader reads.
//!
//! This module owns line limits, ANSI removal, carriage-return overwrites and
//! recognizing install cells whose output is noise. Deciding which text an
//! output shows (stream, plain text, placeholder, error) belongs to
//! `nbformat`.

use std::fmt::Write;
use std::str;

/// Lines kept from the start of a long output.
const HEAD: usize = 8;

/// Lines kept from the end of a long output.
const TAIL: usize = 2;

/// Characters kept per line before it is cut with `…`.
const WIDTH: usize = 200;

/// Source prefixes of package-install cells, whose output is dropped.
const INSTALLERS: [&str; 4] = ["!pip", "%pip", "!conda", "%conda"];

/// Reports whether a cell's source installs packages.
pub fn is_install(source: &str) -> bool {
  let source = source.trim_start();
  INSTALLERS
    .iter()
    .any(|installer| source.starts_with(installer))
}

/// Appends one output's reduced text to `out`, on a new line if `out` is not
/// empty.
///
/// Outputs longer than `HEAD + TAIL` lines keep their first `HEAD` and last
/// `TAIL` lines around a `… (N more lines)` marker. Trailing whitespace is
/// dropped, and blank outputs add nothing.
pub fn push(out: &mut String, text: &str) {
  let text = text.trim_end();
  if text.is_empty() {
    return;
  }
  if !out.is_empty() {
    out.push('\n');
  }
  let total = text.lines().count();
  let hidden = total.saturating_sub(HEAD + TAIL);
  for (index, line) in text.lines().enumerate() {
    if hidden > 0 && (HEAD..total - TAIL).contains(&index) {
      if index == HEAD {
        let _ = write!(out, "\n… ({hidden} more lines)");
      }
      continue;
    }
    if index > 0 {
      out.push('\n');
    }
    push_line(out, line);
  }
}

/// Appends one line as a terminal would show it, cut at `WIDTH` characters.
///
/// Only the text after the line's last carriage return survives, which keeps
/// the final state of a progress bar; ANSI escape sequences are removed.
fn push_line(out: &mut String, line: &str) {
  let shown = line
    .rsplit('\r')
    .find(|segment| !segment.is_empty())
    .unwrap_or_default();
  let mut chars = shown.chars();
  let mut width = 0;
  while let Some(c) = chars.next() {
    if c == '\x1b' {
      skip_escape(&mut chars);
      continue;
    }
    if width == WIDTH {
      out.push('…');
      return;
    }
    out.push(c);
    width += 1;
  }
}

/// Consumes one escape sequence whose `ESC` was just read.
///
/// Handles CSI (`ESC [` parameters, final byte `@`..`~`), OSC (`ESC ]` up to
/// `BEL` or `ESC \`) and two-character escapes.
fn skip_escape(chars: &mut str::Chars<'_>) {
  match chars.next() {
    Some('[') => {
      for c in chars.by_ref() {
        if ('@'..='~').contains(&c) {
          break;
        }
      }
    }
    Some(']') => {
      while let Some(c) = chars.next() {
        if c == '\x07' {
          break;
        }
        if c == '\x1b' {
          chars.next();
          break;
        }
      }
    }
    _ => {}
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Reduces one output on its own.
  fn reduce(text: &str) -> String {
    let mut out = String::new();
    push(&mut out, text);
    out
  }

  #[test]
  fn long_outputs_keep_head_and_tail() {
    let lines: Vec<String> = (1..=12).map(|n| format!("line {n}")).collect();
    let text = lines.join("\n");
    assert_eq!(
      reduce(&text),
      "line 1\nline 2\nline 3\nline 4\nline 5\nline 6\nline 7\nline 8\n… (2 \
       more lines)\nline 11\nline 12",
      "8 head lines, a marker and 2 tail lines"
    );
    let ten: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
    let ten = ten.join("\n");
    assert_eq!(reduce(&ten), ten, "10 lines fit untouched");
  }

  #[test]
  fn long_lines_are_cut() {
    let line = "a".repeat(250);
    let expected = format!("{}…", "a".repeat(200));
    assert_eq!(reduce(&line), expected, "cut at 200 characters");
    let exact = "é".repeat(200);
    assert_eq!(reduce(&exact), exact, "200 characters, not bytes, fit");
  }

  #[test]
  fn ansi_sequences_are_removed() {
    assert_eq!(
      reduce(
        "\x1b[1;31mError\x1b[0m: \x1b]8;;http://x\x07link\x1b]8;;\x1b\\ ok"
      ),
      "Error: link ok",
      "CSI and OSC sequences vanish"
    );
  }

  #[test]
  fn carriage_returns_keep_the_last_state() {
    assert_eq!(
      reduce(" 10%|#   |\r 50%|##  |\r100%|####|\nDone\r\n"),
      "100%|####|\nDone",
      "progress overwrites collapse; CRLF is a line ending"
    );
    assert_eq!(reduce("loss 0.1\r"), "loss 0.1", "a trailing CR keeps text");
  }

  #[test]
  fn outputs_join_with_newlines() {
    let mut out = String::new();
    push(&mut out, "first\n");
    push(&mut out, "  \n");
    push(&mut out, "second");
    assert_eq!(out, "first\nsecond", "blank outputs add nothing");
  }

  #[test]
  fn install_cells_are_recognized() {
    assert!(
      is_install("\n !pip install -q spacy"),
      "leading space is fine"
    );
    assert!(is_install("%conda install x"), "%conda installs");
    assert!(!is_install("import pip"), "other code is not an install");
  }
}
