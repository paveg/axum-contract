//! The fixture app shared by the codegen tests.
#![allow(dead_code)] // fixture types exist for their schemas

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::extract::{Form, Path, Query};
use axum::http::StatusCode;
use axum_contract::{Contract, ContractRouter, Problem, garde::Valid, routing};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A new user.
#[derive(Deserialize, JsonSchema, garde::Validate)]
#[serde(rename_all = "camelCase")]
struct CreateUser {
    /// Shown to other users. `chars` counts characters, as JSON Schema does; garde's
    /// default counts UTF-8 bytes.
    #[garde(length(chars, min = 1, max = 50))]
    display_name: String,
    #[garde(email)]
    email: String,
    #[garde(range(min = 0, max = 150))]
    age: Option<u8>,
    #[garde(dive)]
    tags: Vec<Tag>,
    #[garde(skip)]
    role: Role,
    #[garde(skip)]
    labels: BTreeMap<String, u32>,
    #[garde(skip)]
    contact: Contact,
}

#[derive(Deserialize, Serialize, JsonSchema, garde::Validate)]
struct Tag {
    #[garde(pattern(r"^[a-z]+$"))]
    name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Role {
    Admin,
    Member,
}

/// How to reach the user.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Contact {
    Email {
        address: String,
    },
    Phone {
        number: String,
        extension: Option<String>,
    },
    None,
}

#[derive(Serialize, JsonSchema)]
struct User {
    id: u64,
    display_name: String,
    role: Role,
    tags: Vec<Tag>,
    score: f64,
    meta: Option<serde_json::Value>,
    pair: (u8, String),
    #[serde(rename = "x-trace")]
    trace: Option<Box<User>>,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
#[allow(clippy::struct_field_names)] // `page` is the query parameter clients send
struct Page {
    #[garde(range(min = 1))]
    page: u32,
    #[garde(skip)]
    q: Option<String>,
    /// An `f32` default, which reads back from contract.json only with exact float parsing.
    #[garde(skip)]
    #[serde(default = "default_rate")]
    rate: f32,
}

fn default_rate() -> f32 {
    0.03
}

/// A CSV response.
struct Csv(String);

impl axum::response::IntoResponse for Csv {
    fn into_response(self) -> axum::response::Response {
        ([(axum::http::header::CONTENT_TYPE, "text/csv")], self.0).into_response()
    }
}

impl axum_contract::ContractOutput for Csv {
    fn describe(
        spec: &mut axum_contract::OperationSpec,
        generator: &mut schemars::SchemaGenerator,
    ) {
        spec.set_response("text/csv", generator.subschema_for::<String>().to_value());
    }
}

/// Raw bytes in and out.
struct Blob(bytes::Bytes);

impl<S: Send + Sync> axum::extract::FromRequest<S> for Blob {
    type Rejection = std::convert::Infallible;

    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(
            bytes::Bytes::from_request(req, state)
                .await
                .unwrap_or_default(),
        ))
    }
}

impl axum_contract::ContractInput for Blob {
    fn describe(
        spec: &mut axum_contract::OperationSpec,
        generator: &mut schemars::SchemaGenerator,
    ) {
        spec.set_body(
            "application/octet-stream",
            generator.subschema_for::<Vec<u8>>().to_value(),
        );
    }
}

impl axum::response::IntoResponse for Blob {
    fn into_response(self) -> axum::response::Response {
        (
            [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
            self.0,
        )
            .into_response()
    }
}

impl axum_contract::ContractOutput for Blob {
    fn describe(
        spec: &mut axum_contract::OperationSpec,
        generator: &mut schemars::SchemaGenerator,
    ) {
        spec.set_response(
            "application/octet-stream",
            generator.subschema_for::<Vec<u8>>().to_value(),
        );
    }
}

async fn report() -> Csv {
    Csv(String::new())
}

async fn put_blob(blob: Blob) -> Blob {
    blob
}

async fn ping() -> Json<u8> {
    Json(1)
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct UserId {
    #[garde(skip)]
    id: u64,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct FilePath {
    #[garde(skip)]
    owner: String,
    #[garde(length(min = 1))]
    rest: String,
}

/// Numbers, arrays and sets, for the differential test.
#[derive(Deserialize, JsonSchema, garde::Validate)]
#[serde(deny_unknown_fields)]
pub struct Order {
    #[garde(length(min = 1, max = 3), dive)]
    items: Vec<Item>,
    #[garde(range(min = 0.5, max = 1000.0))]
    budget: f64,
    #[garde(length(chars, max = 10))]
    note: Option<String>,
    #[garde(length(max = 2))]
    codes: BTreeSet<String>,
    #[garde(skip)]
    express: bool,
    /// A map with integer keys (`patternProperties`).
    #[garde(skip)]
    slots: BTreeMap<u32, String>,
    #[garde(skip)]
    payment: Payment,
}

/// An internally tagged enum with a newtype variant: the tag sits next to a `$ref`.
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Payment {
    Card(Card),
    Cash,
}

#[derive(Deserialize, JsonSchema)]
struct Card {
    last4: String,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Item {
    #[garde(pattern(r"^[A-Z]{2}-[0-9]{3}$"))]
    sku: String,
    #[garde(range(min = 1, max = 99))]
    quantity: i32,
}

/// Patterns in Rust's regex syntax and wide numbers, for the differential test.
#[derive(Deserialize, JsonSchema, garde::Validate)]
pub struct Patterns {
    /// `.` is any character but `\n`, emoji included.
    #[garde(pattern(r"^.{1,3}$"))]
    dot: String,
    /// Case-insensitive, ASCII-only: a group JavaScript has no syntax for.
    #[garde(pattern(r"(?i-u)^ab$"))]
    ascii_ci: String,
    /// `\z`: the very end, no trailing newline.
    #[garde(pattern(r"^[a-z]+\z"))]
    end: String,
    /// An ASCII word boundary (garde's regex build has no Unicode `\b`).
    #[garde(pattern(r"(?-u:\b)cat(?-u:\b)"))]
    word: String,
    #[garde(skip)]
    big: u64,
    #[garde(skip)]
    signed: i64,
    #[garde(skip)]
    small: f32,
    #[garde(skip)]
    keys: BTreeMap<i32, String>,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Login {
    #[garde(length(min = 1))]
    user: String,
}

#[derive(Debug, thiserror::Error, Problem)]
enum UserError {
    #[error("{email} is already registered")]
    #[problem(type = "email-taken", status = 409, title = "Email already registered")]
    EmailTaken { email: String },
    #[error("user {id} not found")]
    #[problem(type = "user-not-found", status = 404, title = "User not found")]
    NotFound { id: u64 },
}

async fn create_user(Valid(Json(_)): Valid<Json<CreateUser>>) -> Result<Json<User>, UserError> {
    Err(UserError::EmailTaken {
        email: String::new(),
    })
}

async fn list_users(Valid(Query(_)): Valid<Query<Page>>) -> Json<Vec<User>> {
    Json(Vec::new())
}

async fn get_user(Valid(Path(p)): Valid<Path<UserId>>) -> Result<Json<User>, UserError> {
    Err(UserError::NotFound { id: p.id })
}

async fn delete_user(Valid(Path(_)): Valid<Path<UserId>>) -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn read_file(Valid(Path(_)): Valid<Path<FilePath>>) -> String {
    String::new()
}

async fn login(Valid(Form(_)): Valid<Form<Login>>) -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn create_order(Valid(Json(_)): Valid<Json<Order>>) -> StatusCode {
    StatusCode::CREATED
}

async fn create_patterns(Valid(Json(_)): Valid<Json<Patterns>>) -> StatusCode {
    StatusCode::CREATED
}

async fn health() -> &'static str {
    "ok"
}

/// The fixture app and its contract.
pub fn app() -> (axum::Router, Contract) {
    // The process may already have fixed the base; any base works for these files.
    let _ = axum_contract::set_problem_base("https://api.example.com/problems/");
    ContractRouter::<()>::new()
        .route("/users", routing::post(create_user).get(list_users))
        .route("/users/{id}", routing::get(get_user).delete(delete_user))
        .route("/files/{owner}/{*rest}", routing::get(read_file))
        .route("/login", routing::post(login))
        .route("/orders", routing::post(create_order))
        .route("/patterns", routing::post(create_patterns))
        .route("/health", routing::get(health))
        .route("/reports", routing::get(report))
        .route("/blobs", routing::put(put_blob))
        .route("/ping", routing::head(ping))
        .split()
        .unwrap()
}

/// The fixture app's contract.
pub fn fixture() -> Contract {
    app().1
}

/// An app whose routes declare no problem.
pub fn bare() -> Contract {
    ContractRouter::<()>::new()
        .route("/health", routing::get(health))
        .split()
        .unwrap()
        .1
}
