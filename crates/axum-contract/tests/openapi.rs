//! `Contract::to_openapi` and `Contract::to_utoipa` (OA*), and law PL8.
#![cfg(all(feature = "garde", feature = "utoipa"))]
// Types here only describe the contract; their fields and variants are not used.
#![allow(dead_code)]

use axum::Json;
use axum::extract::{Path, Query};
use axum_contract::garde::Valid;
use axum_contract::{ContractRouter, Problem, routing};
use proptest::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct CreateUser {
    #[garde(length(min = 1))]
    name: String,
}

#[derive(Serialize, JsonSchema)]
struct User {
    name: String,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Filter {
    #[garde(range(min = 1))]
    page: u32,
    #[garde(skip)]
    q: Option<String>,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Id {
    #[garde(skip)]
    id: u64,
}

#[derive(Debug, thiserror::Error, Problem)]
enum UserError {
    #[error("taken")]
    #[problem(type = "email-taken", status = 409, title = "Email already registered")]
    Taken,
    #[error("other conflict")]
    #[problem(type = "version-conflict", status = 409, title = "Version conflict")]
    Version,
}

async fn create(Valid(Json(u)): Valid<Json<CreateUser>>) -> Result<Json<User>, UserError> {
    Ok(Json(User { name: u.name }))
}

async fn list(Valid(Path(_)): Valid<Path<Id>>, Valid(Query(_)): Valid<Query<Filter>>) {}

fn openapi() -> Value {
    let (_, contract) = ContractRouter::<()>::new()
        .route("/users", routing::post(create))
        .route("/users/{id}/items", routing::get(list))
        .split()
        .unwrap();
    let document = contract.to_utoipa("Users", "1.0.0").unwrap();
    serde_json::to_value(&document).unwrap()
}

#[test]
fn oa1_the_document_has_info_and_components() {
    let doc = openapi();
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(doc["info"]["title"], "Users");
    assert_eq!(doc["info"]["version"], "1.0.0");
    assert_eq!(
        doc["components"]["schemas"]["CreateUser"]["properties"]["name"]["minLength"],
        1
    );
}

#[test]
fn oa2_an_operation_has_its_body_success_and_problem_responses() {
    let post = &openapi()["paths"]["/users"]["post"];
    assert_eq!(
        post["requestBody"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/CreateUser" })
    );
    assert_eq!(post["requestBody"]["required"], true);
    assert_eq!(
        post["responses"]["2XX"]["content"]["application/json"]["schema"],
        json!({ "$ref": "#/components/schemas/User" })
    );
    let conflict = &post["responses"]["409"];
    assert_eq!(
        conflict["description"],
        "Email already registered / Version conflict"
    );
    let one_of = conflict["content"]["application/problem+json"]["schema"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(one_of.len(), 2);
    assert_eq!(
        one_of[0]["properties"]["type"],
        json!({ "type": "string", "enum": ["email-taken"] })
    );
    let invalid = &post["responses"]["422"]["content"]["application/problem+json"]["schema"];
    assert_eq!(
        invalid["properties"]["type"],
        json!({ "type": "string", "enum": ["validation-failed"] })
    );
    let statuses: Vec<&String> = post["responses"].as_object().unwrap().keys().collect();
    assert_eq!(statuses, ["2XX", "400", "409", "413", "415", "422"]);
}

#[test]
fn oa3_path_and_query_parameters_come_from_their_schemas() {
    let get = &openapi()["paths"]["/users/{id}/items"]["get"];
    let parameters: Vec<(&str, &str, bool)> = get["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["name"].as_str().unwrap(),
                p["in"].as_str().unwrap(),
                p["required"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        parameters,
        [
            ("id", "path", true),
            ("page", "query", true),
            ("q", "query", false)
        ]
    );
    assert!(get.get("requestBody").is_none());
    assert_eq!(get["responses"]["2XX"], json!({ "description": "Success" }));
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
#[garde(transparent)]
struct UserNo(#[garde(range(min = 1))] u64);

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Pair(#[garde(skip)] u32, #[garde(skip)] String);

#[derive(Deserialize, JsonSchema, garde::Validate)]
#[garde(transparent)]
struct Rest(#[garde(length(min = 1))] String);

async fn by_no(_: Valid<Path<UserNo>>) {}
async fn by_pair(_: Valid<Path<Pair>>) {}
async fn by_rest(_: Valid<Path<Rest>>) {}

fn path_parameters(document: &Value, path: &str) -> Value {
    document["paths"][path]["get"]["parameters"].clone()
}

#[test]
fn oa4_every_path_template_name_is_a_required_parameter() {
    let (_, contract) = ContractRouter::<()>::new()
        .route("/users/{no}", routing::get(by_no))
        .route("/pairs/{a}/{b}", routing::get(by_pair))
        .route("/files/{*rest}", routing::get(by_rest))
        .split()
        .unwrap();
    let document = contract.to_openapi("T", "1");

    assert_eq!(
        path_parameters(&document, "/users/{no}"),
        json!([{ "name": "no", "in": "path", "required": true,
                 "schema": { "type": "integer", "format": "uint64", "minimum": 1 } }])
    );
    let pair = path_parameters(&document, "/pairs/{a}/{b}");
    assert_eq!(pair[0]["name"], "a");
    assert_eq!(pair[0]["schema"]["type"], "integer");
    assert_eq!(pair[1]["name"], "b");
    assert_eq!(pair[1]["schema"]["type"], "string");
    assert_eq!(
        path_parameters(&document, "/files/{rest}")[0]["name"],
        "rest"
    );
    assert!(document["paths"].get("/files/{*rest}").is_none());

    // utoipa has no `prefixItems`: rather than drop it, to_utoipa refuses.
    let Err(error) = contract.to_utoipa("T", "1") else {
        panic!("to_utoipa dropped prefixItems silently");
    };
    assert!(error.to_string().contains("prefixItems"), "{error}");
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Awkward {
    #[serde(rename = "const")]
    #[garde(skip)]
    constant: String,
    #[garde(skip)]
    anything: Value,
}

async fn awkward(_: Valid<Json<Awkward>>) {}

#[test]
fn oa5_utoipa_keeps_field_locations_const_properties_and_any_values() {
    let (_, contract) = ContractRouter::<()>::new()
        .route("/a", routing::post(awkward))
        .split()
        .unwrap();
    let document = serde_json::to_value(contract.to_utoipa("T", "1").unwrap()).unwrap();
    let schemas = &document["components"]["schemas"];

    let field_error = schemas["FieldError"]["properties"].as_object().unwrap();
    assert!(field_error.contains_key("pointer"));
    assert!(field_error.contains_key("parameter"));
    let awkward = schemas["Awkward"]["properties"].as_object().unwrap();
    assert_eq!(awkward["const"]["type"], "string");
    assert!(awkward.contains_key("anything"));
}

fn hand_built(operation: axum_contract::Operation) -> axum_contract::Contract {
    axum_contract::Contract {
        operations: vec![operation],
        problems: Vec::new(),
        schemas: std::collections::BTreeMap::new(),
    }
}

#[test]
fn oa6_a_path_name_missing_from_the_struct_is_a_string() {
    let contract = hand_built(axum_contract::Operation {
        method: "GET".into(),
        path: "/u/{id}".into(),
        body: None,
        query: None,
        path_params: Some(
            json!({ "type": "object", "properties": { "x": { "type": "integer" } } }),
        ),
        response: None,
        problems: Vec::new(),
    });
    let document = contract.to_openapi("T", "1");
    assert_eq!(
        path_parameters(&document, "/u/{id}")[0]["schema"],
        json!({ "type": "string" })
    );
}

#[test]
fn oa7_utoipa_reads_typeless_schemas_in_parameters_bodies_and_items() {
    let contract = hand_built(axum_contract::Operation {
        method: "POST".into(),
        path: "/x".into(),
        body: Some(axum_contract::Body {
            content_type: "application/json".into(),
            schema: json!({ "type": "array", "items": true }),
        }),
        query: Some(json!({ "type": "object", "properties": { "any": true } })),
        path_params: None,
        response: None,
        problems: Vec::new(),
    });
    let document = serde_json::to_value(contract.to_utoipa("T", "1").unwrap()).unwrap();
    let operation = &document["paths"]["/x"]["post"];
    assert!(operation["parameters"][0]["schema"]["type"].is_array());
    assert!(
        operation["requestBody"]["content"]["application/json"]["schema"]["items"]["type"]
            .is_array()
    );
}

// PL8: the utoipa export reports a dropped member exactly when one is dropped.

fn tree() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        any::<bool>().prop_map(Value::from),
        (0i64..4).prop_map(Value::from),
        "[ab]".prop_map(Value::from),
    ];
    leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 1..3).prop_map(Value::Array),
            prop::collection::btree_map("[a-c~/]", inner, 1..3)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

/// `want` and a copy that may have lost or changed members, or gained some.
fn pair() -> impl Strategy<Value = (Value, Value)> {
    (tree(), tree(), any::<u8>()).prop_map(|(want, other, how)| {
        let got = match how % 4 {
            0 => want.clone(),
            1 => other,
            2 => merge(&want, &other),
            _ => merge(&other, &want),
        };
        (want, got)
    })
}

/// `a` with the members and trailing items of `b` added where `a` has none.
fn merge(a: &Value, b: &Value) -> Value {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            let mut out = a.clone();
            for (key, value) in b {
                let merged = match a.get(key) {
                    Some(mine) => merge(mine, value),
                    None => value.clone(),
                };
                out.insert(key.clone(), merged);
            }
            Value::Object(out)
        }
        (Value::Array(a), Value::Array(b)) => {
            let mut out: Vec<Value> = a
                .iter()
                .zip(b)
                .map(|(mine, theirs)| merge(mine, theirs))
                .collect();
            out.extend(a.iter().skip(b.len()).cloned());
            out.extend(b.iter().skip(a.len()).cloned());
            Value::Array(out)
        }
        (a, _) => a.clone(),
    }
}

/// The naive model: every leaf of `want`, by its path, is in `got` with the same value.
fn leaves(value: &Value, at: String, out: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(map) => map
            .iter()
            .for_each(|(k, v)| leaves(v, format!("{at}.{k:?}"), out)),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(i, v)| leaves(v, format!("{at}[{i}]"), out)),
        leaf => out.push((at, leaf.clone())),
    }
}

fn kept(want: &Value, got: &Value) -> bool {
    let (mut w, mut g) = (Vec::new(), Vec::new());
    leaves(want, String::new(), &mut w);
    leaves(got, String::new(), &mut g);
    w.iter().all(|leaf| g.contains(leaf))
}

fn pl8_holds(
    dropped: impl Fn(&Value, &Value) -> Vec<String>,
    (want, got): &(Value, Value),
) -> bool {
    dropped(want, got).is_empty() == kept(want, got)
}

fn crate_dropped(want: &Value, got: &Value) -> Vec<String> {
    let mut out = Vec::new();
    axum_contract::__private::dropped_members(want, got, "", &mut out);
    out
}

proptest! {
    #[test]
    fn pl8_dropped_members_are_reported_exactly(case in pair()) {
        prop_assert!(pl8_holds(crate_dropped, &case));
    }
}

#[test]
fn pl8_calibration_catches_a_check_that_reports_nothing() {
    let found = proptest::test_runner::TestRunner::default()
        .run(&pair(), |case| {
            prop_assert!(pl8_holds(|_, _| Vec::new(), &case));
            Ok(())
        })
        .is_err();
    assert!(found);
}
