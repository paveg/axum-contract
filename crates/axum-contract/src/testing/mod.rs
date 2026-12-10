//! Contract tests: boundary values from the contract's schemas, sent through the app.
//!
//! For each operation, [`ContractTest`] sends a valid sample you give, then the sample changed
//! in one place at a time: each number, string and list at the edge of its rule and just past
//! it, each required member left out, a member the schema does not list, a value of the wrong
//! type. It checks that
//!
//! - the sample is accepted (2xx);
//! - a value past a rule is refused with a problem type the operation declares, with the status
//!   the catalog gives it, and a `validation-failed` problem locates the error;
//! - a value on the edge is not refused as invalid (a schema that allows 50 characters while
//!   the validator counts 50 bytes shows up here);
//! - every other answer is a problem the operation declares.
//!
//! ```
//! # #[cfg(feature = "garde")] {
//! use axum::Json;
//! use axum_contract::garde::Valid;
//! use axum_contract::testing::{ContractTest, Sample};
//! use axum_contract::{ContractRouter, routing::post};
//! use schemars::JsonSchema;
//! use serde::Deserialize;
//! use serde_json::json;
//!
//! #[derive(Deserialize, JsonSchema, garde::Validate)]
//! struct CreateUser {
//!     #[garde(length(chars, min = 1, max = 50))]
//!     name: String,
//! }
//!
//! async fn create_user(Valid(Json(_user)): Valid<Json<CreateUser>>) -> Json<String> {
//!     Json("ok".to_owned())
//! }
//!
//! # tokio::runtime::Runtime::new().unwrap().block_on(async {
//! let (router, contract) = ContractRouter::new()
//!     .route("/users", post(create_user))
//!     .split()
//!     .unwrap();
//! ContractTest::new(router, contract)
//!     .sample("POST /users", Sample::new().body(json!({ "name": "Ann" })))
//!     .run()
//!     .await
//!     .unwrap();
//! # });
//! # }
//! ```

mod cases;

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use axum::Router;
use axum::body::Body as HttpBody;
use axum::http::{Method, Request, header};
use http_body_util::BodyExt;
use serde_json::{Map, Value};
use tower::ServiceExt;

pub use cases::{Case, Expect, Wire, cases};

use crate::{Contract, Location, Operation, PROBLEM_JSON_CONTENT_TYPE, problem_type_uri};

const FORM: &str = "application/x-www-form-urlencoded";

/// A valid request for one operation: its body, query and path parameters, as JSON.
#[derive(Debug, Clone, Default)]
pub struct Sample {
    body: Option<Value>,
    query: Option<Value>,
    path: Option<Value>,
}

impl Sample {
    /// A sample with no inputs.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The body, as JSON (a form body as an object of its fields).
    #[must_use]
    pub fn body(mut self, body: Value) -> Self {
        self.body = Some(body);
        self
    }

    /// The query parameters, as an object.
    #[must_use]
    pub fn query(mut self, query: Value) -> Self {
        self.query = Some(query);
        self
    }

    /// The path parameters, as an object.
    #[must_use]
    pub fn path(mut self, path: Value) -> Self {
        self.path = Some(path);
        self
    }
}

/// Sends boundary values through an app and checks its answers against its contract.
#[derive(Debug)]
pub struct ContractTest {
    router: Router,
    contract: Contract,
    samples: BTreeMap<String, Sample>,
}

/// What a passing run checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// The operations with inputs that were checked.
    pub operations: usize,
    /// The requests sent, samples included.
    pub requests: usize,
}

/// One answer that breaks the contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Such as `POST /users`.
    pub operation: String,
    /// What was sent, such as `body #/name: 51 characters (maxLength 50)`.
    pub case: String,
    /// What was wrong with the answer.
    pub problem: String,
}

/// Every [`Failure`] of a run.
#[derive(Clone, PartialEq, Eq)]
pub struct Failures(pub Vec<Failure>);

impl fmt::Display for Failures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} contract test(s) failed:", self.0.len())?;
        for failure in &self.0 {
            writeln!(
                f,
                "- {}: {}: {}",
                failure.operation, failure.case, failure.problem
            )?;
        }
        Ok(())
    }
}

// `unwrap()` prints this: the readable list, not the struct.
impl fmt::Debug for Failures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for Failures {}

impl ContractTest {
    /// A test of `router` (with its state applied) against `contract`, both from
    /// [`ContractRouter::split`](crate::ContractRouter::split).
    #[must_use]
    pub fn new(router: Router, contract: Contract) -> Self {
        Self {
            router,
            contract,
            samples: BTreeMap::new(),
        }
    }

    /// The valid request for `operation`, written `METHOD /path` as in the contract, such as
    /// `POST /users/{id}`. Every operation with a body, path parameters or a required query
    /// parameter needs one.
    #[must_use]
    pub fn sample(mut self, operation: &str, sample: Sample) -> Self {
        self.samples.insert(operation.to_owned(), sample);
        self
    }

    /// Sends every sample and every case, and lists each answer that breaks the contract.
    ///
    /// # Errors
    ///
    /// [`Failures`] lists them, with a missing or unknown sample as a failure too.
    pub async fn run(mut self) -> Result<Summary, Failures> {
        let mut failures = Vec::new();
        let mut summary = Summary {
            operations: 0,
            requests: 0,
        };
        let operations = std::mem::take(&mut self.contract.operations);
        for operation in &operations {
            let name = format!("{} {}", operation.method, operation.path);
            let sample = self.samples.remove(&name);
            if !has_inputs(operation) {
                continue;
            }
            let default = || default_sample(operation, &self.contract.schemas);
            let Some(sample) = sample.or_else(default) else {
                failures.push(Failure {
                    operation: name,
                    case: "sample".to_owned(),
                    problem: "no sample: add `.sample(\"METHOD /path\", Sample::new()...)` with a valid request".to_owned(),
                });
                continue;
            };
            summary.operations += 1;
            self.operation(operation, &name, &sample, &mut summary, &mut failures)
                .await;
        }
        for name in self.samples.into_keys() {
            failures.push(Failure {
                operation: name,
                case: "sample".to_owned(),
                problem: "no such operation in the contract".to_owned(),
            });
        }
        if failures.is_empty() {
            Ok(summary)
        } else {
            Err(Failures(failures))
        }
    }

    async fn operation(
        &self,
        operation: &Operation,
        name: &str,
        sample: &Sample,
        summary: &mut Summary,
        failures: &mut Vec<Failure>,
    ) {
        let empty = Value::Object(Map::new());
        let inputs = Inputs {
            body: sample.body.as_ref(),
            query: sample.query.as_ref().unwrap_or(&empty),
            path: sample.path.as_ref().unwrap_or(&empty),
        };
        summary.requests += 1;
        let answer = self.send(operation, &inputs).await;
        if !answer.status.is_success() {
            failures.push(Failure {
                operation: name.to_owned(),
                case: "sample".to_owned(),
                problem: format!(
                    "the sample was answered with {}: {}",
                    answer.status, answer.body
                ),
            });
            return;
        }
        let schemas = &self.contract.schemas;
        let mut all = Vec::new();
        if let (Some(body), Some(value)) = (&operation.body, inputs.body) {
            let wire = match body.content_type.as_str() {
                "application/json" => Some(Wire::Json),
                FORM => Some(Wire::Text),
                _ => None,
            };
            if let Some(wire) = wire {
                for case in cases(&body.schema, schemas, value, wire) {
                    all.push((Input::Body, case));
                }
            }
        }
        if let Some(schema) = &operation.query {
            for case in cases(schema, schemas, inputs.query, Wire::Text) {
                all.push((Input::Query, case));
            }
        }
        if let Some(schema) = &operation.path_params {
            for case in cases(schema, schemas, inputs.path, Wire::Text) {
                // A path segment is never missing or empty: its route would not match.
                let empty = case.input.as_object().is_some_and(|params| {
                    params.len() < inputs.path.as_object().map_or(0, Map::len)
                        || params.values().any(|v| v == "")
                });
                if !empty {
                    all.push((Input::Path, case));
                }
            }
        }
        for (input, case) in all {
            let mut changed = inputs;
            match input {
                Input::Body => changed.body = Some(&case.input),
                Input::Query => changed.query = &case.input,
                Input::Path => changed.path = &case.input,
            }
            summary.requests += 1;
            let answer = self.send(operation, &changed).await;
            if let Some(problem) = self.judge(operation, &answer, &case) {
                failures.push(Failure {
                    operation: name.to_owned(),
                    case: format!(
                        "{} {}: {}",
                        input.name(),
                        location(&case.location),
                        case.what
                    ),
                    problem,
                });
            }
        }
    }

    async fn send(&self, operation: &Operation, inputs: &Inputs<'_>) -> Answer {
        let mut uri = fill_path(&operation.path, inputs.path);
        let query = encode(inputs.query);
        if !query.is_empty() {
            uri.push('?');
            uri.push_str(&query);
        }
        let method = Method::from_bytes(operation.method.as_bytes()).unwrap_or(Method::GET);
        let mut request = Request::builder().method(method).uri(uri);
        let body = match (&operation.body, inputs.body) {
            (Some(body), Some(value)) => {
                request = request.header(header::CONTENT_TYPE, &body.content_type);
                HttpBody::from(match (body.content_type.as_str(), value) {
                    (FORM, _) => encode(value),
                    // A text or binary body is sent as the string given.
                    (other, Value::String(text)) if other != "application/json" => text.clone(),
                    _ => value.to_string(),
                })
            }
            _ => HttpBody::empty(),
        };
        let Ok(request) = request.body(body) else {
            return Answer::broken("the request could not be built");
        };
        let Ok(response) = self.router.clone().oneshot(request).await;
        let status = response.status();
        let problem = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with(PROBLEM_JSON_CONTENT_TYPE));
        let bytes = response
            .into_body()
            .collect()
            .await
            .map(http_body_util::Collected::to_bytes)
            .unwrap_or_default();
        Answer {
            status,
            problem,
            body: serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned())),
        }
    }

    /// What is wrong with `answer` to `case`, if anything.
    fn judge(&self, operation: &Operation, answer: &Answer, case: &Case) -> Option<String> {
        let status = answer.status;
        match case.expect {
            Expect::Accept if status.is_success() => return None,
            Expect::Reject if status.is_success() => {
                return Some(format!("accepted with {status}; the schema refuses it"));
            }
            _ => {}
        }
        if !answer.problem {
            return Some(format!(
                "{status} is not an {PROBLEM_JSON_CONTENT_TYPE} answer: {}",
                answer.body
            ));
        }
        let type_uri = answer
            .body
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("about:blank");
        if !operation.problems.iter().any(|p| p == type_uri) {
            return Some(format!(
                "{status} {type_uri} is not a problem type this operation declares"
            ));
        }
        let declared = self
            .contract
            .problems
            .iter()
            .find(|p| p.type_uri == type_uri);
        if let Some(entry) = declared
            && entry.status != status.as_u16()
        {
            return Some(format!(
                "{type_uri} came with {status}; the catalog says {}",
                entry.status
            ));
        }
        let invalid = [
            problem_type_uri("validation-failed"),
            problem_type_uri("malformed-request"),
        ];
        match case.expect {
            Expect::Accept if invalid.iter().any(|t| t == type_uri) => Some(format!(
                "refused as {type_uri}, but the schema allows it: {}",
                answer.body
            )),
            Expect::Reject if !status.is_client_error() => Some(format!(
                "{status} {type_uri}; a value the schema refuses is a client error"
            )),
            Expect::Reject if type_uri == invalid[0] && !locates(&answer.body, &case.location) => {
                Some(format!(
                    "no error in `errors` points at {}: {}",
                    location(&case.location),
                    answer.body
                ))
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Inputs<'a> {
    body: Option<&'a Value>,
    query: &'a Value,
    path: &'a Value,
}

#[derive(Clone, Copy)]
enum Input {
    Body,
    Query,
    Path,
}

impl Input {
    fn name(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Query => "query",
            Self::Path => "path",
        }
    }
}

struct Answer {
    status: axum::http::StatusCode,
    problem: bool,
    body: Value,
}

impl Answer {
    fn broken(message: &str) -> Self {
        Self {
            status: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            problem: false,
            body: Value::String(message.to_owned()),
        }
    }
}

fn has_inputs(operation: &Operation) -> bool {
    operation.body.is_some() || operation.query.is_some() || operation.path_params.is_some()
}

/// An empty query stands in for a missing sample when no query parameter is required and
/// there is no body or path.
fn default_sample(operation: &Operation, schemas: &BTreeMap<String, Value>) -> Option<Sample> {
    let named = |schema: &Value| {
        let name = schema
            .get("$ref")?
            .as_str()?
            .strip_prefix("#/components/schemas/")?;
        schemas.get(name)
    };
    let required = operation
        .query
        .as_ref()
        .map(|q| named(q).unwrap_or(q))
        .and_then(|q| q.get("required"))
        .and_then(Value::as_array)
        .is_some_and(|r| !r.is_empty());
    (operation.body.is_none() && operation.path_params.is_none() && !required).then(Sample::new)
}

/// Whether some entry of a `validation-failed` body's `errors` is at `at` or holds it.
fn locates(body: &Value, at: &Location) -> bool {
    let Some(errors) = body.get("errors").and_then(Value::as_array) else {
        return false;
    };
    errors.iter().any(|error| {
        let pointer = error.get("pointer").and_then(Value::as_str);
        let parameter = error.get("parameter").and_then(Value::as_str);
        match at {
            Location::Pointer(p) => {
                pointer.is_some_and(|q| q == p || p.starts_with(&format!("{q}/")))
            }
            Location::Parameter(p) => match (pointer, parameter) {
                (None, None) => true,
                (_, Some(q)) => q == p || p.starts_with(&format!("{q}.")),
                (Some(_), None) => false,
            },
            Location::Parameters => pointer.is_none(),
        }
    })
}

fn location(at: &Location) -> String {
    match at {
        Location::Pointer(p) | Location::Parameter(p) => p.clone(),
        Location::Parameters => "(all)".to_owned(),
    }
}

/// A flat object as `application/x-www-form-urlencoded`. Lists and objects are not sent.
fn encode(value: &Value) -> String {
    let mut out = form_urlencoded::Serializer::new(String::new());
    if let Value::Object(object) = value {
        for (key, value) in object {
            match value {
                Value::String(text) => {
                    out.append_pair(key, text);
                }
                Value::Number(_) | Value::Bool(_) => {
                    out.append_pair(key, &value.to_string());
                }
                _ => {}
            }
        }
    }
    out.finish()
}

/// `path` with each `{name}` and `{*name}` replaced by that parameter, percent-encoded.
fn fill_path(path: &str, params: &Value) -> String {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        out.push_str(&rest[..open]);
        let name = rest[open + 1..open + close].trim_start_matches('*');
        let value = match params.get(name) {
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        // Every byte percent-encoded: the router decodes them all the same.
        for byte in value.bytes() {
            let _ = write!(out, "%{byte:02X}");
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}
