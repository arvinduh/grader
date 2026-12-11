//! Local date-times written in `term.toml` as TOML datetimes.
//!
//! Brightspace prints local times to the minute, so deadlines are local too.
//! Durations belong to `duration`.

use std::borrow;

use chrono;
use schemars;
use serde;
use toml;

/// A local date-time such as `2026-12-05T23:59:00`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Local(pub chrono::NaiveDateTime);

impl<'de> serde::Deserialize<'de> for Local {
  fn deserialize<D: serde::Deserializer<'de>>(
    deserializer: D,
  ) -> Result<Self, D::Error> {
    let value =
      <toml::value::Datetime as serde::Deserialize>::deserialize(deserializer)?;
    let text = value.to_string();
    [
      "%Y-%m-%dT%H:%M:%S",
      "%Y-%m-%dT%H:%M:%S%.f",
      "%Y-%m-%dT%H:%M",
    ]
    .iter()
    .find_map(|layout| {
      chrono::NaiveDateTime::parse_from_str(&text, layout).ok()
    })
    .map(Self)
    .ok_or_else(|| {
      <D::Error as serde::de::Error>::custom(format!(
        "`{text}` is not a local date-time like 2026-12-05T23:59:00"
      ))
    })
  }
}

impl schemars::JsonSchema for Local {
  fn schema_name() -> borrow::Cow<'static, str> {
    "LocalDateTime".into()
  }

  fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
      "type": "string",
      "format": "partial-date-time",
      "description": "A local date-time without offset, like 2026-12-05T23:59:00."
    })
  }
}
