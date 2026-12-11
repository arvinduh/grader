//! Turns notebook bytes into reduced cells with secrets masked.
//!
//! [`nbformat`] streams the JSON, [`output`] cuts outputs to the text a grader
//! reads, and [`secret`] masks API keys. What is done with the cells, such as
//! recognizing boilerplate and slicing by task, belongs to the crate root.

pub mod nbformat;
pub mod output;
pub mod secret;
