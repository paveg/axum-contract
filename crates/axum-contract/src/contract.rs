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
/// back with `serde_json::from_str`, so a saved `contract.json` can be compared with a new one;
/// floats (an `f32` default, say) read back exactly with `serde_json`'s `float_roundtrip` feature,
/// which `axum-contract-codegen` turns on.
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
    pub(crate) query: Vec<Value>,
    pub(crate) path_params: Vec<Value>,
    pub(crate) response: Option<Body>,
    pub(crate) problems: Vec<PendingProblems>,
}

/// Problem types recorded by [`OperationSpec::add_problems`], whose schemas are generated
/// later, with the generator for what the server sends.
#[derive(Debug)]
pub(crate) struct PendingProblems {
    types: &'static [ProblemType],
    schema: fn(&mut SchemaGenerator) -> schemars::Schema,
    only: Option<Vec<String>>,
}

impl PendingProblems {
    /// Each recorded problem type with its schema.
    pub(crate) fn resolve(&self, generator: &mut SchemaGenerator) -> Vec<(ProblemType, Value)> {
        let schema = (self.schema)(generator).to_value();
        let branches = schema
            .get("oneOf")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.types
            .iter()
            .zip(branches)
            .filter(|(problem, _)| {
                self.only
                    .as_ref()
                    .is_none_or(|only| only.iter().any(|t| t == problem.type_ref))
            })
            .map(|(problem, branch)| (*problem, branch))
            .collect()
    }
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

    /// Records query parameters. Two extractors that both read the query (`Valid<Query<A>>` and
    /// `Valid<Query<B>>`) each add theirs: the contract lists the keys of both.
    pub fn set_query(&mut self, schema: Value) {
        self.query.push(schema);
    }

    /// Records path parameters. Like [`set_query`](Self::set_query), each extractor adds its own.
    pub fn set_path_params(&mut self, schema: Value) {
        self.path_params.push(schema);
    }

    /// Records the success response body.
    pub fn set_response(&mut self, content_type: &str, schema: Value) {
        self.response = Some(Body {
            content_type: content_type.to_owned(),
            schema,
        });
    }

    /// Records the problem types of `E` whose `type` is in `only` (all of them when `None`).
    ///
    /// Their schemas describe what the server sends, so they are generated when the contract is
    /// assembled, in serialize mode; `generator` is not used.
    pub fn add_problems<E: ProblemCatalog + JsonSchema>(
        &mut self,
        _generator: &mut SchemaGenerator,
        only: Option<&[&str]>,
    ) {
        self.problems.push(PendingProblems {
            types: E::PROBLEM_TYPES,
            schema: E::json_schema,
            only: only.map(|only| only.iter().map(|t| (*t).to_owned()).collect()),
        });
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
    /// Records what this extractor reads. `generator` describes what the server accepts
    /// (serde's deserialize side).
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
    /// Records what this response sends. `generator` describes what the server sends (serde's
    /// serialize side), which can differ: `skip_serializing_if`, `rename(serialize = ...)`.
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

/// What an operation records once its problem schemas are generated.
pub(crate) type Recorded = (String, OperationSpec, Vec<(ProblemType, Value)>);

/// Assembles a [`Contract`] from recorded operations, sorted by path and method. `input` holds
/// the schemas of what the server reads, `output` those of what it sends (responses and
/// problems); see [`merge_definitions`].
pub(crate) fn assemble(
    operations: Vec<Recorded>,
    mut input: SchemaGenerator,
    mut output: SchemaGenerator,
) -> Result<Contract, ConflictingProblem> {
    let input_defs = input.take_definitions(true);
    let mut output_defs = output.take_definitions(true);
    output_defs.values_mut().for_each(nullable_floats);
    let (schemas, renames) = merge_definitions(input_defs, output_defs);
    let fix = |mut schema: Value| {
        nullable_floats(&mut schema);
        rename_refs(&mut schema, &renames);
        schema
    };
    let mut problems: BTreeMap<String, ProblemEntry> = BTreeMap::new();
    let mut out = Vec::with_capacity(operations.len());
    for (path, spec, recorded) in operations {
        let mut types = BTreeSet::new();
        for (problem, schema) in recorded {
            let type_uri = problem_type_uri(problem.type_ref);
            let entry = ProblemEntry {
                type_uri: type_uri.clone(),
                title: problem.title.to_owned(),
                status: problem.status,
                schema: fix(schema),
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
            query: combine(&schemas, spec.query),
            path_params: combine(&schemas, spec.path_params),
            response: spec.response.map(|body| Body {
                schema: fix(body.schema),
                ..body
            }),
            problems: types.into_iter().collect(),
        });
    }
    Ok(Contract {
        operations: out,
        problems: problems.into_values().collect(),
        schemas,
    })
}

/// The parameters that one or more extractors read, as one schema: the only one as it is, or an
/// object with the properties and required keys of all of them. A key that two of them read must
/// satisfy both. Parts that are not plain objects (an enum, say) are joined with `allOf`.
fn combine(schemas: &BTreeMap<String, Value>, parts: Vec<Value>) -> Option<Value> {
    if parts.len() < 2 {
        return parts.into_iter().next();
    }
    let mut properties = Map::new();
    let mut required: Vec<Value> = Vec::new();
    for part in &parts {
        let object = part
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/components/schemas/"))
            .and_then(|name| schemas.get(name))
            .unwrap_or(part);
        let plain = ["oneOf", "anyOf", "allOf", "$ref"]
            .iter()
            .all(|keyword| object.get(keyword).is_none());
        let Some(own) = object
            .get("properties")
            .and_then(Value::as_object)
            .filter(|_| plain)
        else {
            return Some(serde_json::json!({ "allOf": parts }));
        };
        for (key, schema) in own {
            match properties.entry(key.clone()) {
                serde_json::map::Entry::Vacant(entry) => {
                    entry.insert(schema.clone());
                }
                serde_json::map::Entry::Occupied(mut entry) => {
                    if entry.get() != schema {
                        let both = serde_json::json!({ "allOf": [entry.get(), schema] });
                        entry.insert(both);
                    }
                }
            }
        }
        for key in object
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if !required.contains(key) {
                required.push(key.clone());
            }
        }
    }
    let mut object = serde_json::json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        object["required"] = Value::Array(required);
    }
    Some(object)
}

/// One set of named schemas from the read side (`input`) and the send side (`output`). A type
/// that reads and writes the same way keeps one entry. One that differs, or that refers to one
/// that differs, keeps its name for the read side, and its send side gets `<Name>Output`
/// (`<Name>Output2`, ... if taken). Returns the schemas and the send side's renames.
#[must_use]
pub fn merge_definitions(
    input: Map<String, Value>,
    output: Map<String, Value>,
) -> (BTreeMap<String, Value>, BTreeMap<String, String>) {
    // A send-side schema needs its own name when the read side has a different schema under its
    // name, or when it refers to one that does; repeat until nothing new is found, which takes
    // at most one pass per schema.
    let mut differs: BTreeSet<&str> = output
        .iter()
        .filter(|(name, schema)| input.get(*name).is_some_and(|other| other != *schema))
        .map(|(name, _)| name.as_str())
        .collect();
    for _ in 0..output.len() {
        let more: Vec<&str> = output
            .iter()
            .filter(|(name, schema)| {
                input.contains_key(*name) && !differs.contains(name.as_str()) && {
                    let mut refs = BTreeSet::new();
                    references(schema, &mut refs);
                    refs.iter().any(|r| differs.contains(r.as_str()))
                }
            })
            .map(|(name, _)| name.as_str())
            .collect();
        if more.is_empty() {
            break;
        }
        differs.extend(more);
    }
    let mut taken: BTreeSet<String> = input.keys().chain(output.keys()).cloned().collect();
    let mut renames = BTreeMap::new();
    for name in &differs {
        let base = format!("{name}Output");
        let mut candidate = base.clone();
        let mut n = 1;
        while taken.contains(&candidate) {
            n += 1;
            candidate = format!("{base}{n}");
        }
        taken.insert(candidate.clone());
        renames.insert((*name).to_owned(), candidate);
    }
    let mut schemas: BTreeMap<String, Value> = input.into_iter().collect();
    for (name, mut schema) in output {
        rename_refs(&mut schema, &renames);
        let name = renames.get(&name).cloned().unwrap_or(name);
        schemas.insert(name, schema);
    }
    (schemas, renames)
}

const SCHEMA_REF: &str = "#/components/schemas/";

/// The schema names `schema` refers to.
fn references(schema: &Value, out: &mut BTreeSet<String>) {
    match schema {
        Value::Object(object) => {
            if let Some(name) = object
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix(SCHEMA_REF))
            {
                out.insert(name.to_owned());
            }
            object.values().for_each(|v| references(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| references(v, out)),
        _ => {}
    }
}

/// Points `$ref`s to renamed schemas at their new names.
fn rename_refs(schema: &mut Value, renames: &BTreeMap<String, String>) {
    match schema {
        Value::Object(object) => {
            if let Some(Value::String(reference)) = object.get_mut("$ref")
                && let Some(new) = reference
                    .strip_prefix(SCHEMA_REF)
                    .and_then(|name| renames.get(name))
            {
                *reference = format!("{SCHEMA_REF}{new}");
            }
            object.values_mut().for_each(|v| rename_refs(v, renames));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rename_refs(v, renames)),
        _ => {}
    }
}

/// `serde_json` writes a NaN or infinite `f32`/`f64` as `null`, so on the send side a float
/// may be `null`.
fn nullable_floats(schema: &mut Value) {
    match schema {
        Value::Object(object) => {
            let float = matches!(
                object.get("format").and_then(Value::as_str),
                Some("float" | "double")
            );
            if float && object.get("type") == Some(&Value::from("number")) {
                object.insert("type".to_owned(), serde_json::json!(["number", "null"]));
            }
            object.values_mut().for_each(nullable_floats);
        }
        Value::Array(items) => items.iter_mut().for_each(nullable_floats),
        _ => {}
    }
}
