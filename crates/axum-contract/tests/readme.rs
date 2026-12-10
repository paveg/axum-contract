//! The README's headline response is what its quick-start app answers (RM1).
#![cfg(feature = "garde")]
#![allow(dead_code)]

use axum::Json;
use axum::body::Body;
use axum::http::{Request, header};
use axum_contract::{ContractRouter, Problem, garde::Valid, routing};
use http_body_util::BodyExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tower::ServiceExt;

// The README's quick start, as written there.
#[derive(Deserialize, JsonSchema, garde::Validate)]
struct CreateUser {
    #[garde(length(min = 1, max = 50))]
    name: String,
    #[garde(email)]
    email: String,
}

#[derive(Serialize, JsonSchema)]
struct User {
    id: u64,
    name: String,
}

#[derive(Debug, thiserror::Error, Problem)]
enum CreateUserError {
    #[error("{email} is already registered")]
    #[problem(type = "email-taken", status = 409, title = "Email already registered")]
    EmailTaken { email: String },
    #[error("database error")]
    #[problem(type = "internal", status = 500, title = "Internal error")]
    Internal(#[source] std::io::Error),
}

async fn create_user(
    Valid(Json(input)): Valid<Json<CreateUser>>,
) -> Result<Json<User>, CreateUserError> {
    Ok(Json(User {
        id: 1,
        name: input.name,
    }))
}

/// The status line and JSON body of the README's first `http` block.
fn headline() -> (String, Value) {
    let readme = include_str!("../../../README.md");
    let block = readme
        .split("```http\n")
        .nth(1)
        .and_then(|rest| rest.split("```").next())
        .expect("an http block");
    let status = block.lines().next().unwrap().to_owned();
    let body = &block[block.find('{').unwrap()..];
    (status, serde_json::from_str(body).expect("JSON body"))
}

#[tokio::test]
async fn rm1_the_headline_422_is_what_the_quick_start_answers() {
    axum_contract::set_problem_base("https://api.example.com/problems/").unwrap();
    let (app, _) = ContractRouter::new()
        .route("/users", routing::post(create_user))
        .split()
        .unwrap();
    let request = Request::post("/users")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name": "", "email": "x"}"#))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = format!(
        "HTTP/1.1 {} Unprocessable Content",
        response.status().as_u16()
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!((status, body), headline());
}
