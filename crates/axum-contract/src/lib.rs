//! Type-safe request validation and RFC 9457 Problem Details for axum.
//!
//! This crate is under construction. See the repository README for the design.
#![forbid(unsafe_code)]

mod problem;

pub use problem::{IntoProblem, PROBLEM_JSON_CONTENT_TYPE, ProblemDetails};
