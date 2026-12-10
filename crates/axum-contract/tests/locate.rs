//! Where `errors` entries point: the client's own keys (VL*), and the law for mapping Rust field
//! paths onto them (PL7).
#![cfg(all(feature = "garde", feature = "validator"))]
// Fields exist to be deserialized and validated, not read.
#![allow(dead_code)]

use axum::body::Body;
use axum::extract::{Path, Query};
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use axum_contract::__private::client_path;
use axum_contract::{garde, validator};
use http_body_util::BodyExt;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;
// validator's derive calls `.validate()` on nested fields and needs its trait in scope.
use ::validator::Validate as _;

#[derive(Deserialize, ::garde::Validate)]
#[serde(rename_all = "camelCase")]
struct GardeCamel {
    #[garde(length(min = 1))]
    user_name: String,
}

#[derive(Deserialize, ::validator::Validate)]
#[serde(rename_all = "camelCase")]
struct ValidatorCamel {
    #[validate(length(min = 1))]
    user_name: String,
}

#[derive(Deserialize, ::garde::Validate)]
struct GardeOuter {
    #[serde(flatten)]
    #[garde(dive)]
    inner: GardeInner,
}

#[derive(Deserialize, ::garde::Validate)]
struct GardeInner {
    #[garde(length(min = 1))]
    name: String,
}

#[derive(Deserialize, ::validator::Validate)]
struct ValidatorOuter {
    #[serde(flatten)]
    #[validate(nested)]
    inner: ValidatorInner,
}

#[derive(Deserialize, ::validator::Validate)]
struct ValidatorInner {
    #[validate(length(min = 1))]
    name: String,
}

#[derive(Deserialize, ::validator::Validate)]
#[serde(rename_all = "camelCase")]
struct CamelPage {
    #[validate(range(min = 1))]
    page_no: u32,
}

#[derive(Deserialize, ::validator::Validate)]
#[validate(schema(function = "in_order"))]
struct Span {
    from: u32,
    to: u32,
}

fn in_order(span: &Span) -> Result<(), ::validator::ValidationError> {
    if span.from <= span.to {
        Ok(())
    } else {
        Err(::validator::ValidationError::new("order"))
    }
}

#[derive(Deserialize, ::garde::Validate)]
#[garde(transparent)]
struct Id(#[garde(range(min = 1))] u32);

#[derive(Deserialize, ::garde::Validate)]
struct Drawing {
    #[garde(skip)]
    shape: Shape,
}

#[derive(Deserialize)]
enum Shape {
    Circle { r: u32 },
}

#[derive(Deserialize, ::garde::Validate)]
struct Aged {
    #[garde(range(max = 150))]
    age: u32,
}

#[derive(Deserialize, ::garde::Validate)]
struct Sorted {
    #[garde(skip)]
    sort: Order,
}

#[derive(Deserialize)]
enum Order {
    Asc,
}

#[derive(Deserialize, ::garde::Validate)]
struct Billed {
    #[garde(skip)]
    city: String,
    #[serde(rename = "billing")]
    #[garde(dive)]
    bill_addr: Addr,
}

#[derive(Default, Deserialize, ::garde::Validate)]
struct Addr {
    #[garde(length(min = 3))]
    city: String,
}

#[derive(Deserialize, ::garde::Validate)]
struct Shipped {
    #[serde(flatten)]
    #[garde(dive)]
    home: Addr,
    #[garde(dive)]
    shipping: Addr,
}

#[derive(Deserialize, ::garde::Validate)]
struct MaybeBilled {
    #[garde(skip)]
    city: String,
    #[serde(rename = "billing", default)]
    #[garde(dive)]
    bill_addr: Addr,
}

// serde_json reads members in key order, so `kind` and `mode` come before `order`.
#[derive(Deserialize, ::garde::Validate)]
struct AfterEnums {
    #[garde(skip)]
    mode: Mode,
    #[garde(skip)]
    kind: Kind,
    #[garde(dive)]
    order: Billed,
}

#[derive(Deserialize)]
enum Mode {
    Fast,
}

#[derive(Deserialize)]
enum Kind {
    Circle { r: u32 },
}

#[derive(Deserialize, ::garde::Validate)]
struct Batch {
    #[garde(dive)]
    items: Vec<Billed>,
}

fn app() -> Router {
    Router::new()
        .route(
            "/garde-camel",
            post(|_: garde::Valid<Json<GardeCamel>>| async {}),
        )
        .route(
            "/validator-camel",
            post(|_: validator::Valid<Json<ValidatorCamel>>| async {}),
        )
        .route(
            "/garde-flat",
            post(|_: garde::Valid<Json<GardeOuter>>| async {}),
        )
        .route(
            "/validator-flat",
            post(|_: validator::Valid<Json<ValidatorOuter>>| async {}),
        )
        .route(
            "/camel-query",
            get(|_: validator::Valid<Query<CamelPage>>| async {}),
        )
        .route(
            "/span",
            get(|_: validator::Valid<Query<Span>>| async {})
                .post(|_: validator::Valid<Form<Span>>| async {}),
        )
        .route("/ids/{id}", get(|_: garde::Valid<Path<Id>>| async {}))
        .route(
            "/spans/{from}/{to}",
            get(|_: validator::Valid<Path<Span>>| async {}),
        )
        .route("/drawing", post(|_: garde::Valid<Json<Drawing>>| async {}))
        .route("/aged", post(|_: garde::Valid<Json<Aged>>| async {}))
        .route("/sorted", get(|_: garde::Valid<Query<Sorted>>| async {}))
        .route("/billed", post(|_: garde::Valid<Json<Billed>>| async {}))
        .route("/shipped", post(|_: garde::Valid<Json<Shipped>>| async {}))
        .route("/batch", post(|_: garde::Valid<Json<Batch>>| async {}))
        .route(
            "/maybe-billed",
            post(|_: garde::Valid<Json<MaybeBilled>>| async {}),
        )
        .route(
            "/after-enums",
            post(|_: garde::Valid<Json<AfterEnums>>| async {}),
        )
}

async fn errors(request: Request<Body>) -> Value {
    let response = app().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    // Only the location: details differ between backends.
    let locations = body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let mut e = e.clone();
            e.as_object_mut()
                .unwrap()
                .retain(|k, _| k == "pointer" || k == "parameter");
            e
        })
        .collect();
    Value::Array(locations)
}

fn post_json(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn get_uri(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn vl1_a_renamed_field_is_named_as_the_client_sent_it() {
    for uri in ["/garde-camel", "/validator-camel"] {
        assert_eq!(
            errors(post_json(uri, r#"{"userName":""}"#)).await,
            json!([{ "pointer": "#/userName" }]),
            "{uri}"
        );
    }
    assert_eq!(
        errors(get_uri("/camel-query?pageNo=0")).await,
        json!([{ "parameter": "pageNo" }])
    );
}

#[tokio::test]
async fn vl2_a_flattened_field_points_at_its_own_key() {
    for uri in ["/garde-flat", "/validator-flat"] {
        assert_eq!(
            errors(post_json(uri, r#"{"name":""}"#)).await,
            json!([{ "pointer": "#/name" }]),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn vl8_a_renamed_struct_is_told_from_a_flattened_one() {
    // `billing` is `bill_addr` renamed; the top-level `city` is the struct's own field.
    let billed = r#"{"city":"Springfield","billing":{"city":"X"}}"#;
    assert_eq!(
        errors(post_json("/billed", billed)).await,
        json!([{ "pointer": "#/billing/city" }])
    );
    // Here the top-level `city` is the flattened `home`, and `shipping` holds its own.
    let shipped = r#"{"city":"X","shipping":{"city":"Paris"}}"#;
    assert_eq!(
        errors(post_json("/shipped", shipped)).await,
        json!([{ "pointer": "#/city" }])
    );
    let batch = format!(r#"{{"items":[{billed}]}}"#);
    assert_eq!(
        errors(post_json("/batch", &batch)).await,
        json!([{ "pointer": "#/items/0/billing/city" }])
    );
    // A plain struct has no flattened field: a field it cannot find keeps its Rust name, even
    // when the next one is at the same level.
    assert_eq!(
        errors(post_json("/maybe-billed", r#"{"city":"Springfield"}"#)).await,
        json!([{ "pointer": "#/bill_addr/city" }])
    );
    let after = format!(r#"{{"kind":{{"Circle":{{"r":1}}}},"mode":"Fast","order":{billed}}}"#);
    assert_eq!(
        errors(post_json("/after-enums", &after)).await,
        json!([{ "pointer": "#/order/billing/city" }])
    );
}

#[tokio::test]
async fn vl3_a_rule_over_the_whole_query_or_form_names_no_parameter() {
    assert_eq!(errors(get_uri("/span?from=5&to=1")).await, json!([{}]));
    let form = Request::post("/span")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("from=5&to=1"))
        .unwrap();
    assert_eq!(errors(form).await, json!([{}]));
}

#[tokio::test]
async fn vl4_a_single_value_path_names_the_route_parameter() {
    for uri in ["/ids/abc", "/ids/0"] {
        assert_eq!(
            errors(get_uri(uri)).await,
            json!([{ "parameter": "id" }]),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn vl4b_a_path_with_several_parameters_names_the_failing_one_or_none() {
    assert_eq!(
        errors(get_uri("/spans/x/1")).await,
        json!([{ "parameter": "from" }])
    );
    // A rule over the whole struct names no parameter.
    assert_eq!(errors(get_uri("/spans/5/1")).await, json!([{}]));
}

#[test]
fn vl7_the_field_error_schema_lists_plain_optional_members() {
    let schema = serde_json::to_value(schemars::schema_for!(axum_contract::FieldError)).unwrap();
    let mut names: Vec<_> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    names.sort();
    assert_eq!(names, ["code", "detail", "parameter", "pointer"]);
    assert_eq!(schema["required"], json!(["detail"]));
}

#[tokio::test]
async fn vl5_an_externally_tagged_variant_is_part_of_the_pointer() {
    assert_eq!(
        errors(post_json("/drawing", r#"{"shape":{"Circle":{"r":"x"}}}"#)).await,
        json!([{ "pointer": "#/shape/Circle/r" }])
    );
}

#[tokio::test]
async fn vl6_a_value_quoting_serde_wording_cannot_move_the_pointer() {
    assert_eq!(
        errors(post_json("/aged", r#"{"age":"missing field `password`"}"#)).await,
        json!([{ "pointer": "#/age" }])
    );
    assert_eq!(
        errors(get_uri("/sorted?sort=missing%20field%20%60admin%60")).await,
        json!([{ "parameter": "sort" }])
    );
}

// PL7: a path of Rust field names maps back onto the client's keys.

/// A client path (keys in camelCase or as list indexes) and the tree it lives in.
fn client_tree() -> impl Strategy<Value = (Vec<String>, Value, Vec<bool>)> {
    let key = prop::sample::select(vec!["userName", "pets", "name", "x", "ageInYears"]);
    prop::collection::vec((key, any::<bool>(), any::<bool>()), 1..5).prop_map(|steps| {
        // Build the tree from the leaf up: each step is an object key, or a list index 0.
        let mut path = Vec::new();
        let mut flattened = Vec::new();
        for (key, is_list, flat) in &steps {
            path.push((*key).to_owned());
            flattened.push(*flat);
            if *is_list {
                path.push("0".to_owned());
                flattened.push(false);
            }
        }
        let mut tree = json!("leaf");
        for step in path.iter().rev() {
            tree = match step.parse::<usize>() {
                Ok(_) => json!([tree]),
                Err(_) => json!({ step.clone(): tree, "other": 1 }),
            };
        }
        (path, tree, flattened)
    })
}

/// What the Rust side reports for a client path: `snake_case` names, plus a phantom struct field
/// before each step marked flattened.
fn rust_path(path: &[String], flattened: &[bool]) -> Vec<String> {
    let mut out = Vec::new();
    for (key, flat) in path.iter().zip(flattened) {
        if *flat {
            out.push("flattened_inner".to_owned());
        }
        let mut snake = String::new();
        for c in key.chars() {
            if c.is_ascii_uppercase() {
                snake.push('_');
                snake.push(c.to_ascii_lowercase());
            } else {
                snake.push(c);
            }
        }
        out.push(snake);
    }
    out
}

fn pl7_holds(
    map: impl Fn(&[String], &Value) -> Vec<String>,
    case: &(Vec<String>, Value, Vec<bool>),
) -> bool {
    let (path, tree, flattened) = case;
    map(&rust_path(path, flattened), tree) == *path
}

proptest! {
    #[test]
    fn pl7_rust_paths_map_onto_the_client_keys(case in client_tree()) {
        prop_assert!(pl7_holds(client_path, &case));
    }
}

#[test]
fn pl7_calibration_catches_paths_kept_as_written() {
    let found = TestRunner::new(Config::with_cases(256))
        .run(&client_tree(), |case| {
            prop_assert!(pl7_holds(|path, _| path.to_vec(), &case));
            Ok(())
        })
        .is_err();
    assert!(found);
}
