//! Type-safe request validation and RFC 9457 Problem Details for axum.
//!
//! This crate is under construction. See the repository README for the design.
#![forbid(unsafe_code)]

// Lets `#[derive(Problem)]`, which writes `::axum_contract::...`, run inside this crate.
extern crate self as axum_contract;

#[doc(hidden)]
pub mod __private;
mod builtin;
mod catalog;
#[cfg(any(feature = "garde", feature = "validator"))]
mod extract;
#[cfg(feature = "garde")]
pub mod garde;
mod problem;
#[cfg(any(feature = "garde", feature = "validator"))]
mod valid;
#[cfg(feature = "validator")]
pub mod validator;

pub use axum_contract_derive::Problem;
pub use builtin::{BuiltIn, FieldError, Location};
pub use catalog::{ProblemCatalog, ProblemType, problem_type_uri, set_problem_base};
pub use problem::{IntoProblem, PROBLEM_JSON_CONTENT_TYPE, ProblemDetails};
