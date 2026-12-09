//! `Contract::to_openapi` and `Contract::to_utoipa`: the contract as an OpenAPI 3.1 document.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::contract::{Body, Contract, Operation};
use crate::problem::PROBLEM_JSON_CONTENT_TYPE;

impl Contract {
    /// The contract as an OpenAPI 3.1 document, with every schema exactly as in `contract.json`.
    ///
    /// Each operation gets its request body, query and path parameters (one per `{name}` in the
    /// path), a `2XX` response with the success body, and one `application/problem+json`
    /// response per problem status whose schema is a `oneOf` over that status's problem types.
    #[must_use]
    pub fn to_openapi(&self, title: &str, version: &str) -> Value {
        let mut paths: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        for operation in &self.operations {
            paths
                .entry(openapi_path(&operation.path))
                .or_default()
                .insert(
                    operation.method.to_ascii_lowercase(),
                    self.operation(operation),
                );
        }
        let mut document = json!({
            "openapi": "3.1.0",
            "info": { "title": title, "version": version },
            "paths": paths,
        });
        if !self.schemas.is_empty() {
            document["components"] = json!({ "schemas": self.schemas });
        }
        document
    }

    fn operation(&self, operation: &Operation) -> Value {
        let mut parameters = self.path_parameters_json(operation);
        if let Some(schema) = &operation.query {
            parameters.extend(self.query_parameters(schema));
        }
        let mut responses = Map::new();
        responses.insert(
            "2XX".to_owned(),
            match &operation.response {
                Some(body) => json!({ "description": "Success", "content": content(body) }),
                None => json!({ "description": "Success" }),
            },
        );
        let mut by_status: BTreeMap<u16, Vec<&crate::ProblemEntry>> = BTreeMap::new();
        for problem in &self.problems {
            if operation.problems.contains(&problem.type_uri) {
                by_status.entry(problem.status).or_default().push(problem);
            }
        }
        for (status, problems) in by_status {
            let titles: Vec<&str> = problems.iter().map(|p| p.title.as_str()).collect();
            let schemas: Vec<&Value> = problems.iter().map(|p| &p.schema).collect();
            let schema = match schemas.as_slice() {
                [only] => (*only).clone(),
                _ => json!({ "oneOf": schemas }),
            };
            responses.insert(
                status.to_string(),
                json!({
                    "description": titles.join(" / "),
                    "content": { PROBLEM_JSON_CONTENT_TYPE: { "schema": schema } },
                }),
            );
        }
        let mut value = json!({ "responses": responses });
        if !parameters.is_empty() {
            value["parameters"] = Value::Array(parameters);
        }
        if let Some(body) = &operation.body {
            value["requestBody"] = json!({ "required": true, "content": content(body) });
        }
        value
    }

    /// A named schema followed through one `$ref`.
    fn resolve<'a>(&'a self, schema: &'a Value) -> &'a Value {
        schema
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/components/schemas/"))
            .and_then(|name| self.schemas.get(name))
            .unwrap_or(schema)
    }

    /// One required parameter per `{name}` in the path.
    fn path_parameters_json(&self, operation: &Operation) -> Vec<Value> {
        self.path_parameters(operation)
            .into_iter()
            .map(|(name, schema)| json!({ "name": name, "in": "path", "required": true, "schema": schema }))
            .collect()
    }

    /// The path parameters of `operation`: one `(name, schema)` per `{name}` or `{*name}`
    /// segment, in path order. The schema is the struct field of that name, the tuple item at
    /// its position, or the whole schema for a single parameter; `{"type": "string"}` when the
    /// handler names none.
    #[must_use]
    pub fn path_parameters(&self, operation: &Operation) -> Vec<(String, Value)> {
        let names = template_names(&operation.path);
        let schema = operation.path_params.as_ref().map(|s| self.resolve(s));
        names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let property = schema.and_then(|schema| {
                    schema
                        .get("properties")
                        .and_then(|p| p.get(name))
                        .or_else(|| schema.get("prefixItems").and_then(|items| items.get(index)))
                        .or_else(|| {
                            (names.len() == 1 && schema.get("properties").is_none())
                                .then_some(schema)
                        })
                });
                let schema = property
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "string" }));
                (name.clone(), schema)
            })
            .collect()
    }

    /// One parameter per property of an object schema.
    fn query_parameters(&self, schema: &Value) -> Vec<Value> {
        let schema = self.resolve(schema);
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            return Vec::new();
        };
        properties
            .iter()
            .map(|(name, property)| {
                json!({
                    "name": name,
                    "in": "query",
                    "required": required.contains(&name.as_str()),
                    "schema": property,
                })
            })
            .collect()
    }
}

/// The names in an axum path's `{name}` and `{*name}` segments, in order.
fn template_names(path: &str) -> Vec<String> {
    path.split('/')
        .filter_map(|segment| segment.strip_prefix('{')?.strip_suffix('}'))
        .map(|name| name.trim_start_matches('*').to_owned())
        .collect()
}

/// An axum path as an OpenAPI path: `{*rest}` becomes `{rest}`.
fn openapi_path(path: &str) -> String {
    path.replace("{*", "{")
}

/// Collects the JSON Pointers (from `at`) of members of `want` that `got` lacks or holds
/// differently; members only `got` has are ignored.
pub fn dropped_members(want: &Value, got: &Value, at: &str, out: &mut Vec<String>) {
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => {
            for (key, value) in w {
                let at = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
                match g.get(key) {
                    Some(other) => dropped_members(value, other, &at, out),
                    None => out.push(at),
                }
            }
        }
        (Value::Array(w), Value::Array(g)) => {
            for (index, value) in w.iter().enumerate() {
                let at = format!("{at}/{index}");
                match g.get(index) {
                    Some(other) => dropped_members(value, other, &at, out),
                    None => out.push(at),
                }
            }
        }
        (w, g) if w == g => {}
        _ => out.push(at.to_owned()),
    }
}

fn content(body: &Body) -> Value {
    json!({ body.content_type.as_str(): { "schema": body.schema } })
}

#[cfg(feature = "utoipa")]
mod utoipa_export {
    use serde_json::{Map, Value};

    use crate::contract::Contract;

    /// Why [`Contract::to_utoipa`] failed.
    #[derive(Debug)]
    pub enum UtoipaExportError {
        /// utoipa could not read the document.
        Unreadable(serde_json::Error),
        /// utoipa read the document but dropped these members (JSON Pointers into
        /// [`Contract::to_openapi`]'s output), such as tuple `prefixItems`, which its schema model
        /// lacks. Serve `to_openapi` instead.
        Lossy(Vec<String>),
    }

    impl std::fmt::Display for UtoipaExportError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Unreadable(error) => write!(f, "utoipa cannot read the contract: {error}"),
                Self::Lossy(lost) => write!(
                    f,
                    "utoipa drops parts of the contract ({}); use Contract::to_openapi",
                    lost.join(", ")
                ),
            }
        }
    }

    impl std::error::Error for UtoipaExportError {}

    impl Contract {
        /// The contract as a utoipa [`OpenApi`](utoipa::openapi::OpenApi) document, ready to
        /// merge with documents from `#[utoipa::path]` and to serve with utoipa's UI crates.
        ///
        /// The document is [`to_openapi`](Self::to_openapi)'s, with `const` written as a
        /// one-value `enum` and boolean schemas as objects, which utoipa's model needs.
        ///
        /// # Errors
        ///
        /// When utoipa cannot read the document, or would drop part of it: then nothing is
        /// returned rather than a document that no longer matches the server.
        pub fn to_utoipa(
            &self,
            title: &str,
            version: &str,
        ) -> Result<utoipa::openapi::OpenApi, UtoipaExportError> {
            let mut document = self.to_openapi(title, version);
            for schema in schemas_mut(&mut document) {
                schema_for_utoipa(schema);
            }
            let openapi: utoipa::openapi::OpenApi =
                serde_json::from_value(document.clone()).map_err(UtoipaExportError::Unreadable)?;
            let round_trip =
                serde_json::to_value(&openapi).map_err(UtoipaExportError::Unreadable)?;
            let mut lost = Vec::new();
            super::dropped_members(&document, &round_trip, "", &mut lost);
            if lost.is_empty() {
                Ok(openapi)
            } else {
                Err(UtoipaExportError::Lossy(lost))
            }
        }
    }

    fn values_mut(value: Option<&mut Value>) -> impl Iterator<Item = &mut Value> {
        value
            .and_then(Value::as_object_mut)
            .into_iter()
            .flat_map(Map::values_mut)
    }

    /// Every top-level schema in the document: parameters, bodies, responses and components.
    fn schemas_mut(document: &mut Value) -> Vec<&mut Value> {
        let mut out = Vec::new();
        let Value::Object(root) = document else {
            return out;
        };
        let mut paths = None;
        let mut components = None;
        for (key, value) in root.iter_mut() {
            match key.as_str() {
                "paths" => paths = Some(value),
                "components" => components = value.get_mut("schemas"),
                _ => {}
            }
        }
        out.extend(values_mut(components));
        for operation in values_mut(paths).flat_map(|path| values_mut(Some(path))) {
            let Value::Object(operation) = operation else {
                continue;
            };
            for (key, value) in operation.iter_mut() {
                match key.as_str() {
                    "parameters" => out.extend(
                        value
                            .as_array_mut()
                            .into_iter()
                            .flatten()
                            .filter_map(|p| p.get_mut("schema")),
                    ),
                    "requestBody" => out.extend(
                        values_mut(value.get_mut("content")).filter_map(|m| m.get_mut("schema")),
                    ),
                    "responses" => out.extend(
                        values_mut(Some(value))
                            .flat_map(|response| values_mut(response.get_mut("content")))
                            .filter_map(|m| m.get_mut("schema")),
                    ),
                    _ => {}
                }
            }
        }
        out
    }

    /// Rewrites a JSON Schema for utoipa, which reads neither `const` nor a schema without
    /// `type` (`true`, `{}`): `const` becomes a one-value `enum`, and a schema that constrains
    /// nothing lists every JSON type. Only schema positions are visited, so a property named
    /// `const` is left alone.
    fn schema_for_utoipa(schema: &mut Value) {
        if *schema == Value::Bool(true) {
            *schema = Value::Object(Map::new());
        }
        let Value::Object(map) = schema else {
            return;
        };
        if let Some(constant) = map.remove("const") {
            map.insert("enum".to_owned(), Value::Array(vec![constant]));
        }
        let combined = ["type", "$ref", "allOf", "anyOf", "oneOf", "not"];
        if !combined.iter().any(|keyword| map.contains_key(*keyword)) {
            map.insert(
                "type".to_owned(),
                serde_json::json!([
                    "object", "string", "number", "integer", "boolean", "array", "null"
                ]),
            );
        }
        for (keyword, value) in map.iter_mut() {
            match keyword.as_str() {
                "properties" | "patternProperties" | "$defs" | "dependentSchemas" => {
                    values_mut(Some(value)).for_each(schema_for_utoipa);
                }
                "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                    value
                        .as_array_mut()
                        .into_iter()
                        .flatten()
                        .for_each(schema_for_utoipa);
                }
                "items"
                | "additionalProperties"
                | "not"
                | "if"
                | "then"
                | "else"
                | "contains"
                | "propertyNames"
                | "unevaluatedItems"
                | "unevaluatedProperties" => {
                    schema_for_utoipa(value);
                }
                _ => {}
            }
        }
    }
}

#[cfg(feature = "utoipa")]
pub use utoipa_export::UtoipaExportError;
