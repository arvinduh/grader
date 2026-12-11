//! The TOML files people write: course, specs, rulings and the term.
//!
//! Each file has a module that reads it and nothing else; how the files are
//! used belongs to the operations at the crate root. Everything here but
//! `term.toml` is committed to the course repository.

pub mod course;
pub mod duration;
pub mod rulings;
pub mod spec;
pub mod term;
pub mod time;
