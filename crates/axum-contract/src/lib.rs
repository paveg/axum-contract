//! Type-safe request validation and RFC 9457 Problem Details for axum.
//!
//! See the README (shown here when built with the `garde` feature, as on docs.rs).
// The README is the crate documentation, so its examples run as doctests.
#![cfg_attr(feature = "garde", doc = include_str!("../README.md"))]
#![forbid(unsafe_code)]

// Lets `#[derive(Problem)]`, which writes `::axum_contract::...`, run inside this crate.
extern crate self as axum_contract;

// The guide (docs/guide.md) on docs.rs, with its examples run as doctests like the README's.
#[cfg(all(feature = "garde", any(doc, doctest)))]
#[doc = include_str!("../guide.md")]
pub mod _guide {}

#[doc(hidden)]
pub mod __private;
mod builtin;
mod catalog;
mod contract;
#[cfg(any(feature = "garde", feature = "validator"))]
mod extract;
#[cfg(feature = "garde")]
pub mod garde;
mod openapi;
mod problem;
mod router;
#[cfg(any(feature = "garde", feature = "validator"))]
mod shape;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(any(feature = "garde", feature = "validator"))]
mod valid;
#[cfg(feature = "validator")]
pub mod validator;

pub use axum_contract_derive::Problem;
pub use builtin::{BuiltIn, FieldError, Location};
pub use catalog::{ProblemCatalog, ProblemType, problem_type_uri, set_problem_base};
pub use contract::{
    Body, ConflictingProblem, Contract, ContractInput, ContractOutput, Operation, OperationSpec,
    ProblemEntry,
};
#[cfg(feature = "utoipa")]
pub use openapi::UtoipaExportError;
pub use problem::{IntoProblem, PROBLEM_JSON_CONTENT_TYPE, ProblemDetails};
pub use router::{ContractHandler, ContractMethodRouter, ContractRouter, routing};
