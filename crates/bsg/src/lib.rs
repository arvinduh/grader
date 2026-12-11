//! Grades Brightspace notebook submissions with an agent in the loop.
//!
//! Reading Brightspace downloads belongs to the `brightspace` crate and
//! reducing notebooks to the `notebook` crate; this crate decides where files
//! go, what an agent sees, and how grades are computed. It never prints: the
//! `bsg-cli` binary owns every word a person or agent reads.
//!
//! # Layout
//!
//! - [`workspace`] names every path in a course clone.
//! - [`config`] reads the TOML files people edit: the course, each assignment's
//!   spec and rulings, and the semester's `term.toml`.
//! - [`state`] holds the JSON files bsg owns under `grading/`: the roster,
//!   manifests, grades and open batches.
//!
//! The operations below compose them, in the order a semester uses them:
//!
//! 1. [`ingest`] moves downloads from `inbox/` into `submissions/`.
//! 2. [`evidence`] slices each submission by task, drops the assignment's own
//!    cells, and gives full credit where the spec's checks pass.
//! 3. [`record`] validates the agent's and the TA's decisions and saves them.
//! 4. [`summary`] turns decisions and late passes into one row per student.
//!
//! [`author`] helps write an assignment's spec and verifies it against the
//! assignment's own notebooks.

#![deny(clippy::print_stdout, clippy::print_stderr)]

pub mod author;
pub mod config;
pub mod evidence;
pub mod ingest;
pub mod record;
pub mod state;
mod store;
pub mod summary;
pub mod workspace;
