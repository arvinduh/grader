//! Deserializes nbformat 4 JSON into reduced cells in one pass.
//!
//! Only each cell's type, its source and the text parts of its outputs are
//! materialized; images, widget state, metadata and tracebacks are scanned
//! past without allocating. Cutting output text down belongs to `output`,
//! masking secrets to `secret`.

use std::{borrow, fmt};

use serde::de;

use crate::parse::output;

/// Parses notebook JSON into cells with reduced outputs and masked secrets.
pub fn cells(bytes: &[u8]) -> Result<Vec<crate::Cell>, serde_json::Error> {
  let document: Document = serde_json::from_slice(bytes)?;
  Ok(document.cells.into_iter().map(RawCell::reduce).collect())
}

/// The top level of a notebook; every field but `cells` is skipped.
#[derive(serde::Deserialize)]
struct Document {
  /// Cells in notebook order.
  cells: Vec<RawCell>,
}

/// A cell's `cell_type`.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum CellType {
  /// Prose.
  Markdown,
  /// Code with outputs.
  Code,
  /// Unrendered text, graded as prose.
  Raw,
}

/// A cell as stored, before its outputs are reduced.
#[derive(serde::Deserialize)]
struct RawCell {
  /// Whether the cell is markdown, code or raw.
  cell_type: CellType,
  /// The cell's source text.
  source: Text,
  /// Outputs; absent on markdown and raw cells.
  #[serde(default)]
  outputs: Vec<Output>,
}

impl RawCell {
  /// Reduces the outputs to text and builds the masked cell.
  fn reduce(self) -> crate::Cell {
    let kind = match self.cell_type {
      CellType::Markdown | CellType::Raw => crate::Kind::Markdown,
      CellType::Code => crate::Kind::Code,
    };
    let mut reduced = String::new();
    if !output::is_install(&self.source.0) {
      for shown in self.outputs.iter().filter_map(Output::text) {
        output::push(&mut reduced, &shown);
      }
    }
    crate::Cell::new(kind, self.source.0, reduced)
  }
}

/// One output; which fields are present says what kind it is.
///
/// Reading fields instead of dispatching on `output_type` keeps serde from
/// buffering the whole output (images included) to find the tag.
#[derive(serde::Deserialize)]
struct Output {
  /// Text of a `stream` output.
  text: Option<Text>,
  /// MIME bundle of an `execute_result` or `display_data` output.
  data: Option<Data>,
  /// Exception name of an `error` output.
  ename: Option<String>,
  /// Exception message of an `error` output.
  evalue: Option<String>,
}

impl Output {
  /// Returns the text this output shows, or `None` when it shows no text.
  fn text(&self) -> Option<borrow::Cow<'_, str>> {
    if let Some(text) = &self.text {
      return Some(borrow::Cow::Borrowed(&text.0));
    }
    if let Some(data) = &self.data {
      return data.text().map(borrow::Cow::Borrowed);
    }
    let name = self.ename.as_deref()?;
    let value = self.evalue.as_deref().unwrap_or_default();
    Some(borrow::Cow::Owned(format!("Error: {name}: {value}")))
  }
}

/// The parts of a MIME bundle a grader reads.
#[derive(Default)]
struct Data {
  /// The `text/plain` representation, if any.
  plain: Option<Text>,
  /// Whether any `image/*` representation is present.
  image: bool,
  /// Whether a `text/html` representation is present.
  html: bool,
}

impl Data {
  /// Returns `[image]` for figures (whose plain text is only a repr such as
  /// `<Figure size 640x480>`), else plain text, else `[html]`.
  fn text(&self) -> Option<&str> {
    if self.image {
      Some("[image]")
    } else if let Some(plain) = &self.plain {
      Some(&plain.0)
    } else if self.html {
      Some("[html]")
    } else {
      None
    }
  }
}

impl<'de> de::Deserialize<'de> for Data {
  fn deserialize<D: de::Deserializer<'de>>(
    deserializer: D,
  ) -> Result<Data, D::Error> {
    deserializer.deserialize_map(DataVisitor)
  }
}

/// Reads a MIME bundle, skipping every payload but `text/plain`.
struct DataVisitor;

impl<'de> de::Visitor<'de> for DataVisitor {
  type Value = Data;

  fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
    formatter.write_str("a MIME bundle")
  }

  fn visit_map<A: de::MapAccess<'de>>(
    self,
    mut map: A,
  ) -> Result<Data, A::Error> {
    let mut data = Data::default();
    while let Some(mime) = map.next_key::<Mime>()? {
      match mime {
        Mime::Plain => data.plain = Some(map.next_value()?),
        Mime::Image => data.image = true,
        Mime::Html => data.html = true,
        Mime::Other => {}
      }
      if !matches!(mime, Mime::Plain) {
        map.next_value::<de::IgnoredAny>()?;
      }
    }
    Ok(data)
  }
}

/// The MIME types a grader distinguishes.
enum Mime {
  /// `text/plain`.
  Plain,
  /// `text/html`.
  Html,
  /// Any `image/*`.
  Image,
  /// Anything else, such as widget views or JSON.
  Other,
}

impl<'de> de::Deserialize<'de> for Mime {
  fn deserialize<D: de::Deserializer<'de>>(
    deserializer: D,
  ) -> Result<Mime, D::Error> {
    deserializer.deserialize_str(MimeVisitor)
  }
}

/// Classifies a MIME key without allocating it.
struct MimeVisitor;

impl de::Visitor<'_> for MimeVisitor {
  type Value = Mime;

  fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
    formatter.write_str("a MIME type")
  }

  fn visit_str<E: de::Error>(self, mime: &str) -> Result<Mime, E> {
    Ok(match mime {
      "text/plain" => Mime::Plain,
      "text/html" => Mime::Html,
      _ if mime.starts_with("image/") => Mime::Image,
      _ => Mime::Other,
    })
  }
}

/// Multiline text that nbformat stores as one string or a list of lines.
struct Text(String);

impl<'de> de::Deserialize<'de> for Text {
  fn deserialize<D: de::Deserializer<'de>>(
    deserializer: D,
  ) -> Result<Text, D::Error> {
    deserializer.deserialize_any(TextVisitor)
  }
}

/// Reads a string, or concatenates a list of strings into one.
struct TextVisitor;

impl<'de> de::Visitor<'de> for TextVisitor {
  type Value = Text;

  fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
    formatter.write_str("a string or a list of strings")
  }

  fn visit_str<E: de::Error>(self, text: &str) -> Result<Text, E> {
    Ok(Text(text.to_owned()))
  }

  fn visit_string<E: de::Error>(self, text: String) -> Result<Text, E> {
    Ok(Text(text))
  }

  fn visit_seq<A: de::SeqAccess<'de>>(
    self,
    mut lines: A,
  ) -> Result<Text, A::Error> {
    let mut text = String::new();
    while lines.next_element_seed(Append(&mut text))?.is_some() {}
    Ok(Text(text))
  }
}

/// Appends one string element to a buffer without allocating it separately.
struct Append<'a>(&'a mut String);

impl<'de> de::DeserializeSeed<'de> for Append<'_> {
  type Value = ();

  fn deserialize<D: de::Deserializer<'de>>(
    self,
    deserializer: D,
  ) -> Result<(), D::Error> {
    deserializer.deserialize_str(self)
  }
}

impl de::Visitor<'_> for Append<'_> {
  type Value = ();

  fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
    formatter.write_str("a string")
  }

  fn visit_str<E: de::Error>(self, line: &str) -> Result<(), E> {
    self.0.push_str(line);
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Parses `json` and returns its cells, failing the test on bad JSON.
  fn parse(json: &str) -> Vec<crate::Cell> {
    cells(json.as_bytes()).expect("test notebook is valid")
  }

  #[test]
  fn sources_may_be_strings_or_lists() {
    let cells = parse(
      r##"{"nbformat": 4, "metadata": {"widgets": {"state": {}}}, "cells": [
        {"cell_type": "markdown", "metadata": {}, "source": ["# Part 1\n", "Load data"]},
        {"cell_type": "code", "source": "x = 1", "outputs": [], "execution_count": 1},
        {"cell_type": "raw", "source": []}
      ]}"##,
    );
    assert_eq!(cells.len(), 3, "every cell is kept");
    assert_eq!(cells[0].source, "# Part 1\nLoad data", "lines are joined");
    assert!(
      matches!(cells[1].kind, crate::Kind::Code),
      "code stays code"
    );
    assert_eq!(cells[1].source, "x = 1", "a string source is kept");
    assert!(
      matches!(cells[2].kind, crate::Kind::Markdown),
      "raw counts as markdown"
    );
    assert_eq!(cells[2].source, "", "an empty list is empty text");
  }

  #[test]
  fn outputs_keep_text_only() {
    let cells = parse(
      r#"{"cells": [{"cell_type": "code", "source": "run()", "outputs": [
        {"output_type": "stream", "name": "stdout", "text": ["epoch 1\n", "epoch 2\n"]},
        {"output_type": "execute_result", "execution_count": 3, "metadata": {},
         "data": {"text/html": "<table/>", "text/plain": ["   a\n", "0  1"]}},
        {"output_type": "display_data", "metadata": {},
         "data": {"image/png": "iVBORw0KGgo=", "application/json": {"a": [1]}}},
        {"output_type": "display_data", "data": {"text/html": ["<b>hi</b>"]}},
        {"output_type": "display_data", "data": {"application/vnd.jupyter.widget-view+json": {}}},
        {"output_type": "error", "ename": "ValueError", "evalue": "bad shape",
         "traceback": ["\u001b[0;31mValueError\u001b[0m", "long trace"]}
      ]}]}"#,
    );
    assert_eq!(
      cells[0].output,
      "epoch 1\nepoch 2\n   a\n0  1\n[image]\n[html]\nError: ValueError: bad \
       shape",
      "stream text, text/plain over HTML, placeholders, error without trace"
    );
  }

  #[test]
  fn install_cells_drop_their_output() {
    let cells = parse(
      r#"{"cells": [
        {"cell_type": "code", "source": "  %pip install spacy", "outputs": [
          {"output_type": "stream", "name": "stdout", "text": "Collecting spacy"}]},
        {"cell_type": "code", "source": "!conda install x", "outputs": [
          {"output_type": "stream", "name": "stdout", "text": "Solving"}]},
        {"cell_type": "code", "source": "print('pip')", "outputs": [
          {"output_type": "stream", "name": "stdout", "text": "pip"}]}
      ]}"#,
    );
    assert_eq!(cells[0].output, "", "%pip output is dropped");
    assert_eq!(cells[1].output, "", "!conda output is dropped");
    assert_eq!(cells[2].output, "pip", "other cells keep their output");
  }

  #[test]
  fn secrets_in_outputs_are_masked() {
    let cells = parse(
      r#"{"cells": [{"cell_type": "code", "source": "print(token)", "outputs": [
        {"output_type": "stream", "name": "stdout",
         "text": "ghp_abcdefghijklmnopqrstuvwxyz0123456789"}]}]}"#,
    );
    assert_eq!(cells[0].output, "[redacted GitHub key]", "output is masked");
    assert_eq!(cells[0].secrets, ["GitHub"], "the kind is recorded");
  }

  #[test]
  fn malformed_notebooks_are_errors() {
    assert!(cells(b"{\"cells\": [{}]}").is_err(), "a cell needs a type");
    assert!(cells(b"not json").is_err(), "invalid JSON fails");
    assert!(
      cells(br#"{"worksheets": []}"#).is_err(),
      "nbformat 3 has no top-level cells"
    );
  }
}
