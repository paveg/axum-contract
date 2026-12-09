//! The fixture app's generated files are committed under tests/ts/generated, where the
//! `typescript` CI job type-checks them and runs the client against a fake `fetch`.
//! `UPDATE_CONTRACT=1 cargo test -p axum-contract-codegen` rewrites them.
#![allow(dead_code)] // fixture types exist for their schemas

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Form, Path, Query};
use axum::http::StatusCode;
use axum_contract::{Contract, ContractRouter, Problem, garde::Valid, routing};
use axum_contract_codegen::{CodegenError, Targets, check_or_write, generate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A new user.
#[derive(Deserialize, JsonSchema, garde::Validate)]
#[serde(rename_all = "camelCase")]
struct CreateUser {
    /// Shown to other users.
    #[garde(length(min = 1, max = 50))]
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
struct Page {
    #[garde(range(min = 1))]
    page: u32,
    #[garde(skip)]
    q: Option<String>,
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

async fn health() -> &'static str {
    "ok"
}

fn fixture() -> Contract {
    // The process may already have fixed the base; any base works for this file.
    let _ = axum_contract::set_problem_base("https://api.example.com/problems/");
    let (_, contract) = ContractRouter::<()>::new()
        .route("/users", routing::post(create_user).get(list_users))
        .route("/users/{id}", routing::get(get_user).delete(delete_user))
        .route("/files/{owner}/{*rest}", routing::get(read_file))
        .route("/login", routing::post(login))
        .route("/health", routing::get(health))
        .split()
        .unwrap();
    contract
}

const GENERATED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ts/generated");

/// CG1: the committed TypeScript is what the fixture contract generates.
#[test]
fn cg1_generated_files_are_fresh() {
    check_or_write(&fixture(), &Targets::new(GENERATED)).unwrap();
}

/// CG2: a stale or missing file is reported by path, and update mode rewrites it.
#[test]
fn cg2_stale_files_are_reported_then_rewritten() {
    let dir =
        std::env::temp_dir().join(format!("axum-contract-codegen-cg2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let error = check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap_err();
    let CodegenError::Stale { files } = &error else {
        panic!("{error}")
    };
    assert_eq!(files.len(), 3);
    assert!(
        error.to_string().contains("UPDATE_CONTRACT=1 cargo test"),
        "{error}"
    );

    check_or_write(&fixture(), &Targets::new(&dir).update(true)).unwrap();
    check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap();

    std::fs::write(dir.join("types.ts"), "// edited\n").unwrap();
    let error = check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap_err();
    let CodegenError::Stale { files } = &error else {
        panic!("{error}")
    };
    assert_eq!(files, &[dir.join("types.ts")]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// CG3: contract.json is the contract, pretty-printed, and reads back as the same contract.
#[test]
fn cg3_contract_json_round_trips() {
    let contract = fixture();
    let files = generate(&contract).unwrap();
    assert_eq!(
        files.iter().map(|f| f.name).collect::<Vec<_>>(),
        ["contract.json", "types.ts", "client.ts"]
    );
    let back: Contract = serde_json::from_str(&files[0].contents).unwrap();
    assert_eq!(back, contract);
    assert!(files[0].contents.ends_with("}\n"));
}
