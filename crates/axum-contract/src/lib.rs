//! Type-safe request validation and RFC 9457 Problem Details for axum.
//!
//! This crate is under construction. See the repository README for the design.
#![forbid(unsafe_code)]

mod catalog;
mod problem;

#[doc(hidden)]
pub mod __private;

pub use axum_contract_derive::Problem;
pub use catalog::{ProblemCatalog, ProblemType, problem_type_uri, set_problem_base};
pub use problem::{IntoProblem, PROBLEM_JSON_CONTENT_TYPE, ProblemDetails};
