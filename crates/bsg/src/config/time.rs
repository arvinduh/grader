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
#[derive(Debug)]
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
      "description": "A local date-time without offset, like 2026-12-05T23:59:00.",
      "anyOf": [
        {
          "type": "string",
          "format": "partial-date-time"
        },
        {
          "type": "object",
          "properties": {
            "$__toml_private_datetime": {
              "type": "string"
            }
          },
          "required": ["$__toml_private_datetime"],
          "additionalProperties": false
        }
      ]
    })
  }
}

#[cfg(test)]
mod tests {
  use serde_json;

  use super::*;

  #[test]
  fn schema_accepts_string_and_toml_datetime() {
    let schema = schemars::schema_for!(Local);
    let json = serde_json::to_value(&schema).expect("schema serializes");
    let variants = json["anyOf"].as_array().expect("anyOf array");
    assert_eq!(variants.len(), 2, "string and toml datetime variants");
    assert_eq!(variants[0]["type"], "string");
    assert_eq!(variants[0]["format"], "partial-date-time");
    assert_eq!(variants[1]["type"], "object");
    assert_eq!(
      variants[1]["properties"]["$__toml_private_datetime"]["type"],
      "string"
    );
    assert_eq!(variants[1]["required"][0], "$__toml_private_datetime");
    assert_eq!(variants[1]["additionalProperties"], false);

    let parsed: toml::Value =
      toml::from_str("due = 2026-12-07T23:59:00\n").expect("toml parses");
    let serialized = serde_json::to_value(&parsed).expect("json serializes");
    assert_eq!(
      serialized["due"]["$__toml_private_datetime"],
      "2026-12-07T23:59:00"
    );
  }
}
