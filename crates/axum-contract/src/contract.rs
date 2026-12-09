//! The contract: every operation, the schemas it uses and the problem types it can answer with.

use std::collections::{BTreeMap, BTreeSet};

use axum::extract::{Json, State};
use axum::http::{Method, StatusCode};
use schemars::{JsonSchema, SchemaGenerator};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::catalog::{ProblemCatalog, ProblemType, problem_type_uri};

/// The contract of an application, built by [`ContractRouter`](crate::ContractRouter).
///
/// Serialize it as `contract.json` to feed OpenAPI, type and schema generators. The output
/// is deterministic: operations are sorted by path and method, problems by `type`. It reads
/// back with `serde_json::from_str`, so a saved `contract.json` can be compared with a new one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contract {
    /// Every routed operation.
    pub operations: Vec<Operation>,
    /// Every problem type any operation can answer with.
    pub problems: Vec<ProblemEntry>,
    /// Named schemas, referenced as `#/components/schemas/<name>`.
    pub schemas: BTreeMap<String, Value>,
}

/// One method on one path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    /// The HTTP method, upper case.
    pub method: String,
    /// The axum path, such as `/users/{id}`.
    pub path: String,
    /// The request body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
    /// The schema of the query parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<Value>,
    /// The schema of the path parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_params: Option<Value>,
    /// The success response body.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<Body>,
    /// The `type` of every problem this operation can answer with, sorted.
    pub problems: Vec<String>,
}

/// A body: its media type and schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Body {
    /// Such as `application/json`.
    pub content_type: String,
    /// The JSON Schema of the body.
    pub schema: Value,
}

/// One problem type and the schema of its response body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemEntry {
    /// The resolved `type` URI.
    #[serde(rename = "type")]
    pub type_uri: String,
    /// The `title`.
    pub title: String,
    /// The HTTP status.
    pub status: u16,
    /// The schema of the response body.
    pub schema: Value,
}

/// What a handler's extractors and return type tell about one operation. Filled by
/// [`ContractInput`] and [`ContractOutput`] implementations.
#[derive(Debug, Default)]
pub struct OperationSpec {
    pub(crate) method: Method,
    pub(crate) body: Option<Body>,
    pub(crate) query: Option<Value>,
    pub(crate) path_params: Option<Value>,
    pub(crate) response: Option<Body>,
    pub(crate) problems: Vec<(ProblemType, Value)>,
}

impl OperationSpec {
    /// The method this operation answers.
    #[must_use]
    pub fn method(&self) -> &Method {
        &self.method
    }

    /// Records the request body.
    pub fn set_body(&mut self, content_type: &str, schema: Value) {
        self.body = Some(Body {
            content_type: content_type.to_owned(),
            schema,
        });
    }

    /// Records the query parameters.
    pub fn set_query(&mut self, schema: Value) {
        self.query = Some(schema);
    }

    /// Records the path parameters.
    pub fn set_path_params(&mut self, schema: Value) {
        self.path_params = Some(schema);
    }

    /// Records the success response body.
    pub fn set_response(&mut self, content_type: &str, schema: Value) {
        self.response = Some(Body {
            content_type: content_type.to_owned(),
            schema,
        });
    }

    /// Records the problem types of `E` whose `type` is in `only` (all of them when `None`).
    pub fn add_problems<E: ProblemCatalog + JsonSchema>(
        &mut self,
        generator: &mut SchemaGenerator,
        only: Option<&[&str]>,
    ) {
        let schema = E::json_schema(generator).to_value();
        let branches = schema
            .get("oneOf")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (problem, branch) in E::PROBLEM_TYPES.iter().zip(branches) {
            if only.is_none_or(|only| only.contains(&problem.type_ref)) {
                self.problems.push((*problem, branch));
            }
        }
    }
}

/// An extractor whose effect on the contract is known. Implement it, usually with the default
/// (empty) body, for your own extractors.
///
/// axum's own `Json`, `Query`, `Path` and `Form` do not implement it: their rejections are plain
/// text that no contract describes. Use [`Valid`](crate::garde::Valid) around them.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not say what it adds to the contract",
    note = "wrap axum's Json, Query, Path and Form in `Valid`, so failures are problems the contract lists",
    note = "for an extractor of your own, add `impl ContractInput for {Self} {{}}`",
    note = "or add the route with `route_untracked`"
)]
pub trait ContractInput {
    /// Records what this extractor reads.
    fn describe(_spec: &mut OperationSpec, _generator: &mut SchemaGenerator) {}
}

/// A handler return type whose effect on the contract is known. `#[derive(Problem)]`
/// implements it for error enums.
///
/// [`ProblemDetails`](crate::ProblemDetails) does not implement it: its `type` is only known at
/// run time. Return a `#[derive(Problem)]` enum instead.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not say what it adds to the contract",
    note = "return Json<T>, String, StatusCode, (StatusCode, T) or Result<T, E> with a #[derive(Problem)] error",
    note = "a ProblemDetails built at run time cannot be listed: derive Problem on an error enum",
    note = "or add the route with `route_untracked`"
)]
pub trait ContractOutput {
    /// Records what this response sends.
    fn describe(_spec: &mut OperationSpec, _generator: &mut SchemaGenerator) {}
}

// Extractors that read no client input that could be rejected. `String` and `Bytes` read the
// body and reject with plain text (413, invalid UTF-8), so they are left out.
macro_rules! opaque_input {
    ($($ty:ty),* $(,)?) => { $(impl ContractInput for $ty {})* };
}

opaque_input!(
    axum::http::HeaderMap,
    axum::http::Method,
    axum::http::Uri,
    axum::http::Version,
    axum::http::request::Parts,
    axum::extract::Request,
    axum::extract::MatchedPath,
    axum::extract::RawQuery,
    axum::extract::RawPathParams,
);

impl<S> ContractInput for State<S> {}
impl<T> ContractInput for axum::Extension<T> {}
impl<T: ContractInput> ContractInput for Option<T> {
    fn describe(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
        <T as ContractInput>::describe(spec, generator);
    }
}

const JSON: &str = "application/json";

macro_rules! opaque_output {
    ($($ty:ty),* $(,)?) => { $(impl ContractOutput for $ty {})* };
}

opaque_output!(
    (),
    StatusCode,
    axum::response::Response,
    axum::response::Redirect,
    axum::http::HeaderMap,
);

impl ContractOutput for String {
    fn describe(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
        spec.set_response("text/plain", generator.subschema_for::<String>().to_value());
    }
}

impl ContractOutput for &'static str {
    fn describe(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
        <String as ContractOutput>::describe(spec, generator);
    }
}

impl<T: JsonSchema> ContractOutput for Json<T> {
    fn describe(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
        spec.set_response(JSON, generator.subschema_for::<T>().to_value());
    }
}

impl<T: ContractOutput> ContractOutput for (StatusCode, T) {
    fn describe(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
        <T as ContractOutput>::describe(spec, generator);
    }
}

/// The error must be a problem enum (`#[derive(Problem)]`), so that it adds problem types and
/// never replaces the success body.
impl<T: ContractOutput, E: ProblemCatalog + JsonSchema> ContractOutput for Result<T, E> {
    fn describe(spec: &mut OperationSpec, generator: &mut SchemaGenerator) {
        <T as ContractOutput>::describe(spec, generator);
        spec.add_problems::<E>(generator, None);
    }
}

/// Two declarations of one `type` URI whose responses differ: in status, title, or members
/// (including whether a 5xx exposes them). Clients could not tell from the contract which one
/// they got.
#[derive(Debug, Clone, PartialEq)]
pub struct ConflictingProblem {
    /// The first declaration.
    pub first: Box<ProblemEntry>,
    /// The conflicting one.
    pub second: Box<ProblemEntry>,
}

impl std::fmt::Display for ConflictingProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (a, b) = (&self.first, &self.second);
        if (a.status, &a.title) == (b.status, &b.title) {
            write!(
                f,
                "problem type {} is declared twice with different members",
                a.type_uri
            )
        } else {
            write!(
                f,
                "problem type {} is declared as {} {:?} and as {} {:?}",
                a.type_uri, a.status, a.title, b.status, b.title
            )
        }
    }
}

impl std::error::Error for ConflictingProblem {}

/// Assembles a [`Contract`] from recorded operations, sorted by path and method.
pub(crate) fn assemble(
    operations: Vec<(String, OperationSpec)>,
    mut generator: SchemaGenerator,
) -> Result<Contract, ConflictingProblem> {
    let mut problems: BTreeMap<String, ProblemEntry> = BTreeMap::new();
    let mut out = Vec::with_capacity(operations.len());
    for (path, spec) in operations {
        let mut types = BTreeSet::new();
        for (problem, schema) in spec.problems {
            let type_uri = problem_type_uri(problem.type_ref);
            let entry = ProblemEntry {
                type_uri: type_uri.clone(),
                title: problem.title.to_owned(),
                status: problem.status,
                schema,
            };
            if let Some(existing) = problems.get(&type_uri) {
                if *existing != entry {
                    return Err(ConflictingProblem {
                        first: Box::new(existing.clone()),
                        second: Box::new(entry),
                    });
                }
            } else {
                problems.insert(type_uri.clone(), entry);
            }
            types.insert(type_uri);
        }
        out.push(Operation {
            method: spec.method.as_str().to_owned(),
            path,
            body: spec.body,
            query: spec.query,
            path_params: spec.path_params,
            response: spec.response,
            problems: types.into_iter().collect(),
        });
    }
    let schemas: Map<String, Value> = generator.take_definitions(true);
    Ok(Contract {
        operations: out,
        problems: problems.into_values().collect(),
        schemas: schemas.into_iter().collect(),
    })
}
