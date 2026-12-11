//! Lengths of time written in config as `<integer><m|h|d>`, like `1h`.
//!
//! Only the late policy uses them; deadlines and submission times are
//! `time::Local` instead.

use std::{borrow, fmt};

use schemars;
use serde;

/// A whole number of minutes, written as minutes, hours or days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duration {
  /// The length in minutes.
  minutes: i64,
}

impl Duration {
  /// Builds a duration of `minutes`.
  #[must_use]
  pub fn from_minutes(minutes: i64) -> Self {
    Self { minutes }
  }

  /// The length in minutes.
  #[must_use]
  pub fn minutes(self) -> i64 {
    self.minutes
  }

  /// Parses `30m`, `1h` or `3d`; `None` for anything else.
  #[must_use]
  pub fn parse(text: &str) -> Option<Self> {
    let split = text.len().checked_sub(1)?;
    let (number, unit) = text.split_at(split);
    let count: i64 = number.parse().ok()?;
    let scale = match unit {
      "m" => 1,
      "h" => 60,
      "d" => 24 * 60,
      _ => return None,
    };
    Some(Self {
      minutes: count.checked_mul(scale)?,
    })
  }
}

impl fmt::Display for Duration {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (days, rest) = (self.minutes / (24 * 60), self.minutes % (24 * 60));
    let (hours, minutes) = (rest / 60, rest % 60);
    let mut parts = Vec::new();
    if days > 0 {
      parts.push(format!("{days}d"));
    }
    if hours > 0 {
      parts.push(format!("{hours}h"));
    }
    if minutes > 0 || parts.is_empty() {
      parts.push(format!("{minutes}m"));
    }
    f.write_str(&parts.join(" "))
  }
}

impl<'de> serde::Deserialize<'de> for Duration {
  fn deserialize<D: serde::Deserializer<'de>>(
    deserializer: D,
  ) -> Result<Self, D::Error> {
    let text = <String as serde::Deserialize>::deserialize(deserializer)?;
    Self::parse(&text).ok_or_else(|| {
      <D::Error as serde::de::Error>::custom(format!(
        "`{text}` is not a duration like `30m`, `1h` or `3d`"
      ))
    })
  }
}

impl schemars::JsonSchema for Duration {
  fn schema_name() -> borrow::Cow<'static, str> {
    "Duration".into()
  }

  fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
      "type": "string",
      "pattern": "^[0-9]+[mhd]$",
      "description": "A whole number of minutes (m), hours (h) or days (d)."
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_units() {
    assert_eq!(Duration::parse("90m"), Some(Duration::from_minutes(90)));
    assert_eq!(Duration::parse("1h"), Some(Duration::from_minutes(60)));
    assert_eq!(Duration::parse("3d"), Some(Duration::from_minutes(4320)));
    assert_eq!(Duration::parse("3"), None, "a unit is required");
    assert_eq!(Duration::parse("h"), None, "a number is required");
  }

  #[test]
  fn displays_largest_units() {
    assert_eq!(Duration::from_minutes(4350).to_string(), "3d 30m");
    assert_eq!(Duration::from_minutes(61).to_string(), "1h 1m");
  }
}
