//! Masks API keys in text and records which kinds it masked.
//!
//! This module owns the key patterns and their replacement text. Which cell
//! or task a leak belongs to, and the warning it earns, belong to callers.

use std::sync;

/// A kind of API key, recognized by a literal prefix and a body pattern.
struct Secret {
  /// The provider name shown in the mask, such as `OpenAI`.
  kind: &'static str,
  /// The literal text every key of this kind starts with.
  prefix: &'static str,
  /// The regex for the rest of the key; must not capture.
  body: &'static str,
}

/// Every masked kind, in match priority: Anthropic keys also match the
/// `OpenAI` pattern, so they come first.
const SECRETS: [Secret; 6] = [
  Secret {
    kind: "Anthropic",
    prefix: "sk-ant-",
    body: "[A-Za-z0-9_-]{20,}",
  },
  Secret {
    kind: "OpenAI",
    prefix: "sk-",
    body: "(?:proj-)?[A-Za-z0-9_-]{20,}",
  },
  Secret {
    kind: "Hugging Face",
    prefix: "hf_",
    body: "[A-Za-z0-9]{30,}",
  },
  Secret {
    kind: "Google",
    prefix: "AIza",
    body: "[0-9A-Za-z_-]{35}",
  },
  Secret {
    kind: "GitHub",
    prefix: "ghp_",
    body: "[A-Za-z0-9]{36}",
  },
  Secret {
    kind: "AWS",
    prefix: "AKIA",
    body: "[0-9A-Z]{16}",
  },
];

/// One alternation over `SECRETS`; capture group `i + 1` is `SECRETS[i]`.
///
/// Each key must start at a word boundary, so text such as
/// `disk-usage-monitoring-dashboard` is not taken for an `OpenAI` key.
static PATTERN: sync::LazyLock<regex_lite::Regex> = sync::LazyLock::new(|| {
  let alternatives: Vec<String> = SECRETS
    .iter()
    .map(|secret| format!(r"\b({}{})", secret.prefix, secret.body))
    .collect();
  regex_lite::Regex::new(&alternatives.join("|"))
    .expect("secret patterns are valid regexes")
});

/// Replaces every key in `text` with `[redacted <kind> key]`.
///
/// Appends each masked kind to `kinds` unless it is already listed. Text
/// without any key prefix is returned without running the regex.
pub fn mask(text: String, kinds: &mut Vec<&'static str>) -> String {
  if !SECRETS.iter().any(|secret| text.contains(secret.prefix)) {
    return text;
  }
  let mut masked = String::new();
  let mut copied = 0;
  for captures in PATTERN.captures_iter(&text) {
    let found = captures
      .iter()
      .skip(1)
      .zip(&SECRETS)
      .find_map(|(group, secret)| group.map(|key| (key, secret.kind)));
    let Some((key, kind)) = found else {
      continue;
    };
    masked.push_str(&text[copied..key.start()]);
    masked.push_str("[redacted ");
    masked.push_str(kind);
    masked.push_str(" key]");
    copied = key.end();
    if !kinds.contains(&kind) {
      kinds.push(kind);
    }
  }
  if copied == 0 {
    return text;
  }
  masked.push_str(&text[copied..]);
  masked
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Masks `text` and returns the result with the kinds found.
  fn run(text: &str) -> (String, Vec<&'static str>) {
    let mut kinds = Vec::new();
    let masked = mask(text.to_owned(), &mut kinds);
    (masked, kinds)
  }

  #[test]
  fn every_kind_is_masked() {
    let cases = [
      ("sk-ant-api03-abcdefghijklmnopqrstuv", "Anthropic"),
      ("sk-abcdefghijklmnopqrstuvwxyz", "OpenAI"),
      ("sk-proj-abcdefghij-KLMNOPQRST_uvwxyz", "OpenAI"),
      ("hf_abcdefghijklmnopqrstuvwxyz012345", "Hugging Face"),
      ("AIzaSyA1234567890abcdefghijklmnopqrstuv", "Google"),
      ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "GitHub"),
      ("AKIAIOSFODNN7EXAMPLE", "AWS"),
    ];
    for (key, kind) in cases {
      let (masked, kinds) = run(&format!("key = \"{key}\"\n"));
      assert_eq!(
        masked,
        format!("key = \"[redacted {kind} key]\"\n"),
        "{key} is a {kind} key"
      );
      assert_eq!(kinds, [kind], "{kind} is recorded once");
    }
  }

  #[test]
  fn kinds_are_listed_once_in_order() {
    let (masked, kinds) = run(
      "a=AKIAIOSFODNN7EXAMPLE b=sk-abcdefghijklmnopqrstuvwxyz \
       c=AKIAIOSFODNN7EXAMPLF",
    );
    assert_eq!(
      masked,
      "a=[redacted AWS key] b=[redacted OpenAI key] c=[redacted AWS key]",
      "every key is masked"
    );
    assert_eq!(kinds, ["AWS", "OpenAI"], "kinds are deduplicated");
  }

  #[test]
  fn lookalikes_are_kept() {
    for text in [
      "disk-usage-monitoring-dashboard-2024",
      "sk-short",
      "AKIA-not-a-key",
      "plain text",
    ] {
      let (masked, kinds) = run(text);
      assert_eq!(masked, text, "{text} is not a key");
      assert!(kinds.is_empty(), "{text} records nothing");
    }
  }
}
