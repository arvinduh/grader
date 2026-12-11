//! The model behind `bsg`: a course, one semester's workspace, and the
//! grading state that agents and TAs build up in it.
//!
//! Reading Brightspace downloads belongs to `brightspace` and reducing
//! notebooks to `notebook`; this crate decides where files go, what an agent
//! sees, and how grades are computed. It never prints: the `bsg-cli` binary
//! owns every word a person or agent reads.

pub mod batch;
pub mod course;
pub mod duration;
pub mod evidence;
pub mod grades;
pub mod ingest;
pub mod late;
pub mod manifest;
pub mod record;
pub mod roster;
pub mod rulings;
pub mod spec;
pub mod store;
pub mod summary;
pub mod term;
pub mod time;
pub mod workspace;
