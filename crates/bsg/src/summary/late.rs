//! Late passes and penalties for one student across the term.
//!
//! Pure arithmetic over submission and due times; gathering those from
//! manifests and `term.toml` is `summary`'s job.

use std::collections;

use chrono;

use crate::config::course;
use crate::config::duration;

/// One late-pass-eligible submission.
#[derive(Debug)]
pub struct Submission<'a> {
  /// The assignment id.
  pub assignment: &'a str,
  /// The due date that applies to this student.
  pub due: chrono::NaiveDateTime,
  /// When the student submitted.
  pub submitted: chrono::NaiveDateTime,
  /// Lateness is ignored entirely.
  pub excused: bool,
}

/// What one submission's lateness cost.
#[derive(Debug, Clone, Copy)]
pub struct Charge {
  /// How late it was; zero when on time.
  pub lateness: duration::Duration,
  /// Late passes spent on it.
  pub passes: u32,
  /// Late passes left afterwards.
  pub remaining: u32,
  /// Fraction of the total lost because no pass covered it.
  pub penalty: f64,
}

/// Charges a student's submissions in due-date order.
///
/// Lateness up to `grace` is free; beyond it, each started `pass` period
/// spends one pass. Periods no pass covers cost `penalty` each, capped at
/// `max_penalty`.
#[must_use]
pub fn charge<'a>(
  policy: &course::Late,
  submissions: &mut [Submission<'a>],
) -> collections::BTreeMap<&'a str, Charge> {
  submissions.sort_by_key(|s| s.due);
  let mut remaining = policy.passes;
  let mut charges = collections::BTreeMap::new();
  for submission in submissions.iter() {
    let minutes = (submission.submitted - submission.due).num_minutes().max(0);
    let periods = if submission.excused || minutes <= policy.grace.minutes() {
      0
    } else {
      u32::try_from(div_ceil(minutes, policy.pass.minutes().max(1)))
        .unwrap_or(u32::MAX)
    };
    let passes = periods.min(remaining);
    remaining -= passes;
    let uncovered = f64::from(periods - passes);
    charges.insert(
      submission.assignment,
      Charge {
        lateness: duration::Duration::from_minutes(if submission.excused {
          0
        } else {
          minutes
        }),
        passes,
        remaining,
        penalty: (uncovered * policy.penalty).min(policy.max_penalty),
      },
    );
  }
  charges
}

/// Integer division rounding up, for positive operands.
fn div_ceil(numerator: i64, denominator: i64) -> i64 {
  (numerator + denominator - 1) / denominator
}

#[cfg(test)]
mod tests {
  use super::*;

  fn policy() -> course::Late {
    toml::from_str(
      "grace = \"1h\"\npass = \"3d\"\npasses = 2\npenalty = 0.25\nmax_penalty \
       = 1.0\n",
    )
    .expect("policy parses")
  }

  fn at(text: &str) -> chrono::NaiveDateTime {
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
      .expect("test time parses")
  }

  fn charges(late: &[(&'static str, &str)]) -> Vec<(u32, u32, f64)> {
    let mut subs: Vec<Submission<'static>> = late
      .iter()
      .enumerate()
      .map(|(i, (id, submitted))| Submission {
        assignment: id,
        due: at(&format!("2026-0{}-01 23:59", i + 1)),
        submitted: at(submitted),
        excused: false,
      })
      .collect();
    let charges = charge(&policy(), &mut subs);
    late
      .iter()
      .map(|(id, _)| {
        let c = charges[id];
        (c.passes, c.remaining, c.penalty)
      })
      .collect()
  }

  #[test]
  fn grace_only_at_the_deadline() {
    assert_eq!(charges(&[("a", "2026-01-02 00:59")]), [(0, 2, 0.0)]);
    assert_eq!(charges(&[("a", "2026-01-02 01:00")]), [(1, 1, 0.0)]);
    // 3 days 30 minutes late: two passes, no grace at the 3-day boundary.
    assert_eq!(charges(&[("a", "2026-01-05 00:29")]), [(2, 0, 0.0)]);
  }

  #[test]
  fn penalty_after_passes_run_out() {
    let got = charges(&[("a", "2026-01-04 00:00"), ("b", "2026-02-07 23:59")]);
    // a: 1 pass. b: 6 days late = 2 periods, 1 pass left, 1 period uncovered.
    assert_eq!(got, [(1, 1, 0.0), (1, 0, 0.25)]);
  }
}
