//! Contract tests (`axum_contract::testing`): CT*.
#![cfg(all(feature = "garde", feature = "testing"))]
// Error variants exist for the contract; tests do not construct all of them.
#![allow(dead_code)]

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Form, Path, Query};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum_contract::garde::Valid;
use axum_contract::testing::{ContractTest, Failures, Sample, Summary};
use axum_contract::{
    BuiltIn, ContractRouter, FieldError, Location, OperationSpec, Problem, ProblemDetails, routing,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, JsonSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
struct Order {
    #[garde(length(min = 1, max = 3), dive)]
    items: Vec<Item>,
    #[garde(range(min = 0.5, max = 1000.0))]
    budget: f64,
    #[garde(length(chars, max = 10))]
    note: Option<String>,
    #[garde(length(max = 2))]
    codes: BTreeSet<String>,
    #[garde(email)]
    contact: String,
    #[garde(skip)]
    priority: Priority,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Item {
    #[garde(length(chars, min = 2, max = 8))]
    sku: String,
    #[garde(range(min = 1, max = 99))]
    quantity: u8,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Priority {
    Low,
    High,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct OrderId {
    #[garde(range(min = 1))]
    id: u32,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Paging {
    #[garde(range(min = 1, max = 50))]
    limit: u16,
    #[garde(length(chars, max = 20))]
    q: Option<String>,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Browse {
    #[garde(range(max = 5))]
    page: Option<u8>,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Tag {
    #[garde(length(chars, min = 1, max = 12))]
    name: String,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Login {
    #[garde(length(chars, min = 3, max = 16))]
    user: String,
    #[garde(skip)]
    remember: bool,
}

#[derive(Debug, thiserror::Error, Problem)]
enum OrderError {
    #[error("no such order")]
    #[problem(type = "order-not-found", status = 404, title = "Order not found")]
    NotFound,
}

async fn create_order(Valid(Json(_order)): Valid<Json<Order>>) -> StatusCode {
    StatusCode::CREATED
}

async fn get_order(
    Valid(Path(id)): Valid<Path<OrderId>>,
    Valid(Query(_paging)): Valid<Query<Paging>>,
) -> Result<Json<u32>, OrderError> {
    // A declared problem for a value on the edge is the app's business, not a broken contract.
    if id.id == 404 || id.id == u32::MAX {
        Err(OrderError::NotFound)
    } else {
        Ok(Json(id.id))
    }
}

async fn search(Valid(Query(_paging)): Valid<Query<Paging>>) -> StatusCode {
    StatusCode::OK
}

async fn browse(Valid(Query(_browse)): Valid<Query<Browse>>) -> StatusCode {
    StatusCode::OK
}

/// Checks that the name arrives whole, whatever characters it holds.
async fn tag(Valid(Path(tag)): Valid<Path<Tag>>) -> Result<StatusCode, OrderError> {
    if tag.name.contains('/') && tag.name != "a b/c-d" {
        Err(OrderError::NotFound)
    } else {
        Ok(StatusCode::OK)
    }
}

async fn login(Valid(Form(_login)): Valid<Form<Login>>) -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn health() -> &'static str {
    "ok"
}

fn app() -> ContractRouter {
    ContractRouter::new()
        .route("/orders", routing::post(create_order))
        .route("/orders/{id}", routing::get(get_order))
        .route("/login", routing::post(login))
        .route("/health", routing::get(health))
        .route("/search", routing::get(search))
        .route("/browse", routing::get(browse))
        .route("/tags/{name}", routing::get(tag))
}

fn order() -> Value {
    json!({
        "items": [{ "sku": "AB", "quantity": 1 }],
        "budget": 10,
        "note": null,
        "codes": ["a"],
        "contact": "ann@example.com",
        "priority": "low",
    })
}

fn test(router: ContractRouter) -> ContractTest {
    let (router, contract) = router.split().unwrap();
    ContractTest::new(router, contract)
        .sample("POST /orders", Sample::new().body(order()))
        .sample(
            "GET /orders/{id}",
            Sample::new()
                .path(json!({ "id": 7 }))
                .query(json!({ "limit": 10 })),
        )
        .sample(
            "POST /login",
            Sample::new().body(json!({ "user": "ann", "remember": true })),
        )
        .sample("GET /search", Sample::new().query(json!({ "limit": 5 })))
        .sample(
            "GET /tags/{name}",
            Sample::new().path(json!({ "name": "a b/c-d" })),
        )
}

#[tokio::test]
async fn ct1_an_app_that_keeps_its_contract_passes() {
    let summary = test(app()).run().await.unwrap();
    // GET /browse needs no sample: its query parameters are all optional.
    assert_eq!(summary.operations, 6);
    // Six samples and every case: a count that drops means a kind of case went missing.
    assert_eq!(summary.requests, 80, "{summary:?}");
}

fn failures(result: Result<Summary, Failures>) -> Vec<(String, String)> {
    result
        .unwrap_err()
        .0
        .into_iter()
        .map(|f| (f.operation, f.case))
        .collect()
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct ByteCounted {
    // Plain `length` counts UTF-8 bytes, while the schema says characters.
    #[garde(length(max = 4))]
    name: String,
}

async fn bytes(Valid(Json(_v)): Valid<Json<ByteCounted>>) -> StatusCode {
    StatusCode::OK
}

#[tokio::test]
async fn ct2_a_schema_that_allows_more_than_the_validator_fails() {
    let (router, contract) = ContractRouter::new()
        .route("/names", routing::post(bytes))
        .split()
        .unwrap();
    let result = ContractTest::new(router, contract)
        .sample("POST /names", Sample::new().body(json!({ "name": "ann" })))
        .run()
        .await;
    let err = result.unwrap_err();
    assert_eq!(err.0.len(), 1, "{err}");
    assert_eq!(
        err.0[0].case,
        "body #/name: 4 non-ASCII characters (maxLength 4)"
    );
    assert!(
        err.0[0].problem.starts_with("refused as validation-failed"),
        "{err}"
    );
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Count {
    #[garde(range(min = 1, max = 9))]
    n: u8,
}

/// Reads any JSON body, while telling the contract it reads a validated `Count`.
struct Lax(Value);

impl<S: Send + Sync> axum::extract::FromRequest<S> for Lax {
    type Rejection = StatusCode;

    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, StatusCode> {
        let Json(value) = Json::<Value>::from_request(req, state)
            .await
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        Ok(Self(value))
    }
}

impl axum_contract::ContractInput for Lax {
    fn describe(spec: &mut OperationSpec, generator: &mut schemars::SchemaGenerator) {
        let schema = generator.subschema_for::<Count>().to_value();
        spec.set_body("application/json", schema);
        let only = ["validation-failed", "server-misconfigured"];
        spec.add_problems::<axum_contract::BuiltIn>(generator, Some(&only));
    }
}

/// Breaks the contract in a different way for each value of `n`.
async fn sloppy(Lax(raw): Lax) -> axum::response::Response {
    let elsewhere = || FieldError {
        location: Location::Pointer("#/m".to_owned()),
        code: None,
        detail: "wrong place".to_owned(),
    };
    match &raw["n"] {
        // A bare status, not a problem.
        Value::Number(n) if n.as_i64() == Some(9) => StatusCode::BAD_REQUEST.into_response(),
        // A problem type the operation does not declare.
        Value::Number(n) if n.as_i64() == Some(1) => OrderError::NotFound.into_response(),
        // A declared type with another status than the catalog's.
        Value::Number(n) if n.as_i64() == Some(0) => ProblemDetails::new(StatusCode::BAD_REQUEST)
            .with_type("validation-failed")
            .into_response(),
        // validation-failed, pointing somewhere else.
        Value::Number(n) if n.as_i64() == Some(10) => BuiltIn::ValidationFailed {
            errors: vec![elsewhere()],
        }
        .into_response(),
        // A server error for a client's mistake.
        Value::Bool(_) => BuiltIn::ServerMisconfigured {
            message: "oops".to_owned(),
        }
        .into_response(),
        // Accepts a missing `n`.
        _ => StatusCode::OK.into_response(),
    }
}

#[tokio::test]
async fn ct3_undeclared_answers_and_accepted_bad_values_fail() {
    let (router, contract) = ContractRouter::new()
        .route("/counts", routing::post(sloppy))
        .split()
        .unwrap();
    let result = ContractTest::new(router.clone(), contract.clone())
        .sample("POST /counts", Sample::new().body(json!({ "n": 9 })))
        .run()
        .await;
    let err = result.unwrap_err();
    assert_eq!(err.0.len(), 1, "{err}");
    assert!(
        err.0[0]
            .problem
            .starts_with("the sample was answered with 400"),
        "{err}"
    );

    let err = ContractTest::new(router, contract)
        .sample("POST /counts", Sample::new().body(json!({ "n": 5 })))
        .run()
        .await
        .unwrap_err();
    let found: Vec<(&str, &str)> = err
        .0
        .iter()
        .map(|f| (f.case.as_str(), f.problem.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "body #/n: a required member left out",
                "accepted with 200 OK; the schema refuses it"
            ),
            (
                "body #/n: true where integer is expected",
                "500 Internal Server Error server-misconfigured; a value the schema refuses is a client error"
            ),
            (
                "body #/n: 1 (on the edge: minimum 1)",
                "404 Not Found order-not-found is not a problem type this operation declares"
            ),
            (
                "body #/n: 0 (below the minimum: minimum 1)",
                "validation-failed came with 400 Bad Request; the catalog says 422"
            ),
            (
                "body #/n: 9 (on the edge: maximum 9)",
                "400 Bad Request is not an application/problem+json answer: \"\""
            ),
            (
                "body #/n: 10 (above the maximum: maximum 9)",
                err.0[5].problem.as_str()
            ),
        ],
        "{err}"
    );
    assert!(
        err.0[5]
            .problem
            .starts_with("no error in `errors` points at #/n: "),
        "{err}"
    );
}

#[tokio::test]
async fn ct4_missing_and_unknown_samples_fail() {
    let (router, contract) = app().split().unwrap();
    let err = ContractTest::new(router, contract)
        .sample(
            "POST /login",
            Sample::new().body(json!({ "user": "ann", "remember": true })),
        )
        .sample("DELETE /orders", Sample::new())
        .run()
        .await
        .unwrap_err();
    let found: Vec<(&str, &str)> = err
        .0
        .iter()
        .map(|f| {
            (
                f.operation.as_str(),
                &f.problem[..f.problem.find(':').unwrap_or(0)],
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("POST /orders", "no sample"),
            ("GET /orders/{id}", "no sample"),
            ("GET /search", "no sample"),
            ("GET /tags/{name}", "no sample"),
            ("DELETE /orders", ""),
        ],
        "{err}"
    );
    assert_eq!(err.0[4].problem, "no such operation in the contract");
    // `unwrap()` shows the list, not the struct.
    assert_eq!(format!("{err:?}"), err.to_string());
}

#[tokio::test]
async fn ct5_a_rejected_sample_fails_and_skips_its_cases() {
    let (router, contract) = app().split().unwrap();
    let result = ContractTest::new(router, contract)
        .sample("POST /orders", Sample::new().body(json!({ "items": [] })))
        .sample(
            "GET /orders/{id}",
            Sample::new()
                .path(json!({ "id": 404 }))
                .query(json!({ "limit": 10 })),
        )
        .sample(
            "POST /login",
            Sample::new().body(json!({ "user": "ann", "remember": true })),
        )
        .sample("GET /search", Sample::new().query(json!({ "limit": 5 })))
        .sample(
            "GET /tags/{name}",
            Sample::new().path(json!({ "name": "x" })),
        )
        .run()
        .await;
    let err = result.unwrap_err();
    assert_eq!(err.0.len(), 2, "{err}");
    assert!(
        err.0[0]
            .problem
            .starts_with("the sample was answered with 422"),
        "{err}"
    );
    assert!(
        err.0[1]
            .problem
            .starts_with("the sample was answered with 404"),
        "{err}"
    );
    assert!(
        err.to_string()
            .starts_with("2 contract test(s) failed:\n- POST /orders: sample: ")
    );
}

/// Reads the raw body, while telling the contract it reads a JSON or a plain-text string.
struct Raw<const JSON: bool>(String);

impl<S: Send + Sync, const JSON: bool> axum::extract::FromRequest<S> for Raw<JSON> {
    type Rejection = StatusCode;

    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, StatusCode> {
        let text = String::from_request(req, state)
            .await
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        Ok(Self(text))
    }
}

impl<const JSON: bool> axum_contract::ContractInput for Raw<JSON> {
    fn describe(spec: &mut OperationSpec, _generator: &mut schemars::SchemaGenerator) {
        let media = if JSON {
            "application/json"
        } else {
            "text/plain"
        };
        spec.set_body(media, json!({ "type": "string" }));
    }
}

async fn raw_json(Raw(text): Raw<true>) -> StatusCode {
    if text == "\"hello\"" {
        StatusCode::OK
    } else {
        StatusCode::IM_A_TEAPOT
    }
}

async fn raw_text(Raw(text): Raw<false>) -> StatusCode {
    if text == "hello" {
        StatusCode::OK
    } else {
        StatusCode::IM_A_TEAPOT
    }
}

#[tokio::test]
async fn ct8_a_json_string_is_sent_as_json_and_a_text_body_as_is() {
    let (router, contract) = ContractRouter::new()
        .route("/json", routing::post(raw_json))
        .route("/text", routing::post(raw_text))
        .split()
        .unwrap();
    let summary = ContractTest::new(router, contract)
        .sample("POST /json", Sample::new().body(json!("hello")))
        .sample("POST /text", Sample::new().body(json!("hello")))
        .run()
        .await
        .unwrap();
    assert_eq!(
        summary,
        Summary {
            operations: 2,
            requests: 2
        }
    );
}
