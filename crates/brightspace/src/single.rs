//! Identifies a single file saved from Brightspace by where macOS says it came
//! from.
//!
//! Safari records a download's URL and its referrer in the
//! `com.apple.metadata:kMDItemWhereFroms` attribute, and the time in
//! `com.apple.metadata:kMDItemDownloadedDate`; both hold binary property
//! lists. Bulk downloads belong to `archive` and `folder`.

use std::{io, path, str};

use base64;
use chrono;
use plist;
use xattr;

/// The attribute listing a download's URL, then its referrer.
const WHERE_FROMS: &str = "com.apple.metadata:kMDItemWhereFroms";
/// The attribute holding a download's time as a one-date array.
const DOWNLOADED: &str = "com.apple.metadata:kMDItemDownloadedDate";

/// Decodes URL-safe base64 with or without padding; standard base64 is mapped
/// onto this alphabet first.
const BASE64: base64::engine::GeneralPurpose =
  base64::engine::GeneralPurpose::new(
    &base64::alphabet::URL_SAFE,
    base64::engine::GeneralPurposeConfig::new()
      .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent)
      .with_decode_allow_trailing_bits(true),
  );

/// Identifies the file at `path` from its download attributes.
///
/// # Errors
///
/// Fails when the attributes cannot be read or are not property lists.
pub fn read(path: &path::Path) -> Result<crate::Download, crate::Error> {
  let Some(froms) = attribute(path, WHERE_FROMS)? else {
    return Ok(crate::Download::Unknown);
  };
  let urls: Vec<String> = froms
    .into_iter()
    .filter_map(plist::Value::into_string)
    .collect();
  match identify(&urls) {
    crate::Download::Single(mut single) => {
      single.downloaded = attribute(path, DOWNLOADED)?
        .and_then(|dates| dates.first().and_then(plist::Value::as_date))
        .map(|date| {
          let at = std::time::SystemTime::from(date);
          chrono::DateTime::<chrono::Local>::from(at).naive_local()
        });
      Ok(crate::Download::Single(single))
    }
    other => Ok(other),
  }
}

/// Reads an attribute holding a property-list array; `None` when the file
/// has no such attribute or it holds something other than an array.
fn attribute(
  path: &path::Path,
  name: &'static str,
) -> Result<Option<Vec<plist::Value>>, crate::Error> {
  let bytes = xattr::get(path, name).map_err(|source| crate::Error::Io {
    path: path.to_owned(),
    source,
  })?;
  let Some(bytes) = bytes else {
    return Ok(None);
  };
  let value =
    plist::Value::from_reader(io::Cursor::new(bytes)).map_err(|source| {
      crate::Error::Plist {
        path: path.to_owned(),
        attribute: name,
        source,
      }
    })?;
  Ok(value.into_array())
}

/// Identifies a download from its URLs, download URL first.
///
/// A first URL under `/content/enforced/` is course content. A first URL to
/// `viewFile` with a referrer naming an activity and a user is a submission;
/// `downloaded` is left empty.
fn identify(urls: &[String]) -> crate::Download {
  let Some(first) = urls.first() else {
    return crate::Download::Unknown;
  };
  if first.contains("/content/enforced/") {
    return crate::Download::CourseContent;
  }
  if !first.contains("/viewFile") {
    return crate::Download::Unknown;
  }
  urls
    .iter()
    .find_map(|url| {
      Some(crate::Single {
        user: user(url)?,
        activity: activity(url)?,
        downloaded: None,
      })
    })
    .map_or(crate::Download::Unknown, crate::Download::Single)
}

/// Reads the activity id from `/activities/iterator/<id>` in a URL.
fn activity(url: &str) -> Option<u64> {
  let (_, rest) = url.split_once("/activities/iterator/")?;
  leading_number(rest)
}

/// Reads the user id from the `currentActorActivityUsage` query parameter,
/// whose base64 value decodes to text ending in `user_<id>`.
fn user(url: &str) -> Option<u32> {
  let (_, query) = url.split_once('?')?;
  let query = query.split('#').next()?;
  let value = query
    .split('&')
    .find_map(|pair| pair.strip_prefix("currentActorActivityUsage="))?;
  let value: String = percent_decode(value)?
    .chars()
    .map(|c| match c {
      '+' => '-',
      '/' => '_',
      c => c,
    })
    .collect();
  let decoded = base64::Engine::decode(&BASE64, value).ok()?;
  let decoded = String::from_utf8_lossy(&decoded);
  let (_, id) = decoded.rsplit_once("user_")?;
  leading_number(id)
}

/// Parses the run of ASCII digits that starts `text`.
fn leading_number<T: str::FromStr>(text: &str) -> Option<T> {
  let end = text
    .find(|c: char| !c.is_ascii_digit())
    .unwrap_or(text.len());
  text[..end].parse().ok()
}

/// Decodes `%XX` escapes; `None` for a malformed escape or non-UTF-8 result.
fn percent_decode(text: &str) -> Option<String> {
  let bytes = text.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while let Some(&byte) = bytes.get(i) {
    if byte == b'%' {
      out.push(u8::from_str_radix(text.get(i + 1..i + 3)?, 16).ok()?);
      i += 3;
    } else {
      out.push(byte);
      i += 1;
    }
  }
  String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A made-up download URL for a submitted file.
  const VIEW_FILE: &str = "https://lms.example.edu/d2l/common/viewFile.d2lfile/Database/QUJD/hw%20(1).ipynb?ou=100";

  /// Builds a made-up referrer whose usage parameter is `usage`.
  fn referrer(usage: &str) -> String {
    format!(
      "https://lms.example.edu/d2l/le/activities/iterator/5550001?selectedItem=mostRecent&ou=100&currentActorActivityUsage={usage}"
    )
  }

  /// Identifies a download from borrowed URLs.
  fn identify_strs(urls: &[&str]) -> crate::Download {
    let urls: Vec<String> = urls.iter().map(|&url| url.to_owned()).collect();
    identify(&urls)
  }

  /// Unwraps a submission, panicking with the actual download otherwise.
  fn single(download: crate::Download) -> crate::Single {
    match download {
      crate::Download::Single(single) => single,
      other => panic!("expected a submission, got {other:?}"),
    }
  }

  #[test]
  fn identifies_submission() {
    let usage = base64::Engine::encode(
      &base64::engine::general_purpose::URL_SAFE_NO_PAD,
      "MTAwLjIwMA.100.user_4242",
    );
    let found = single(identify_strs(&[VIEW_FILE, &referrer(&usage)]));
    assert_eq!((found.user, found.activity), (4242, 5_550_001), "ids");
  }

  #[test]
  fn decodes_padded_standard_base64() {
    // Encodes to `+//+` and ends in `=` padding in standard base64.
    let usage = base64::Engine::encode(
      &base64::engine::general_purpose::STANDARD,
      b"\xfb\xff\xfe.user_77",
    );
    assert!(usage.starts_with("+//+") && usage.ends_with('='), "{usage}");
    let escaped = usage
      .replace('+', "%2B")
      .replace('/', "%2F")
      .replace('=', "%3D");
    for usage in [usage, escaped] {
      let found = single(identify_strs(&[VIEW_FILE, &referrer(&usage)]));
      assert_eq!(found.user, 77, "user from `{usage}`");
    }
  }

  #[test]
  fn identifies_course_content_first() {
    let usage = base64::Engine::encode(
      &base64::engine::general_purpose::URL_SAFE_NO_PAD,
      "x.user_4242",
    );
    let content = "https://lms.example.edu/content/enforced/100-200/hw.ipynb";
    assert!(
      matches!(
        identify_strs(&[content, &referrer(&usage)]),
        crate::Download::CourseContent
      ),
      "course content wins over a referrer"
    );
  }

  #[test]
  fn other_urls_are_unknown() {
    let cases: [&[&str]; 4] = [
      &[],
      &["https://example.com/file.ipynb"],
      &[VIEW_FILE],
      &[
        VIEW_FILE,
        "https://lms.example.edu/d2l/le/activities/iterator/1",
      ],
    ];
    for urls in cases {
      assert!(
        matches!(identify_strs(urls), crate::Download::Unknown),
        "{urls:?}"
      );
    }
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn reads_attributes() {
    let usage = base64::Engine::encode(
      &base64::engine::general_purpose::URL_SAFE_NO_PAD,
      "x.user_31",
    );
    let froms = plist::Value::Array(vec![
      plist::Value::String(VIEW_FILE.to_owned()),
      plist::Value::String(referrer(&usage)),
    ]);
    let at = std::time::SystemTime::UNIX_EPOCH
      + std::time::Duration::from_secs(1_800_000_007);
    let dates = plist::Value::Array(vec![plist::Value::Date(at.into())]);

    let file = tempfile::NamedTempFile::new().expect("tempfile");
    for (name, value) in [(WHERE_FROMS, froms), (DOWNLOADED, dates)] {
      let mut bytes = Vec::new();
      value.to_writer_binary(&mut bytes).expect("encode plist");
      xattr::set(file.path(), name, &bytes).expect("set xattr");
    }

    let Ok(crate::Download::Single(found)) = crate::read(file.path()) else {
      panic!("expected a submission");
    };
    assert_eq!((found.user, found.activity), (31, 5_550_001), "ids");
    let want = chrono::DateTime::<chrono::Local>::from(at).naive_local();
    assert_eq!(found.downloaded, Some(want), "download time");
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn malformed_attribute_fails() {
    let file = tempfile::NamedTempFile::new().expect("tempfile");
    xattr::set(file.path(), WHERE_FROMS, b"not a plist").expect("set xattr");
    assert!(
      matches!(crate::read(file.path()), Err(crate::Error::Plist { .. })),
      "malformed plist"
    );
  }
}
