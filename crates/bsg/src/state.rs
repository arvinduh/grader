//! The JSON files bsg owns under `grading/`, rebuilt every semester.
//!
//! Each module reads and writes one file; only the operations at the crate
//! root change them. People never edit these by hand, and they are never
//! committed: they name students.

pub mod batch;
pub mod grades;
pub mod manifest;
pub mod roster;
