//! The README quick start, compiled to WebAssembly so a static page can run it.
//!
//! axum's `Router` is a tower `Service`, so [`handle`] calls it with an `http::Request` built
//! from the page's form, without a socket. Every response the page shows comes from axum and
//! axum-contract themselves.

use std::cell::RefCell;

use axum::body::Body;
use axum::http::{Request, header};
use axum::{Json, Router};
use axum_contract::{ContractRouter, Problem, garde::Valid, routing};
use http_body_util::BodyExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tower::ServiceExt;
use wasm_bindgen::prelude::*;

// demo:start (build.sh copies the lines up to demo:end to the page)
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
}

async fn create_user(
    Valid(Json(input)): Valid<Json<CreateUser>>,
) -> Result<Json<User>, CreateUserError> {
    if input.email == "taken@example.com" {
        return Err(CreateUserError::EmailTaken { email: input.email });
    }
    Ok(Json(User {
        id: 1,
        name: input.name,
    }))
}
// demo:end

fn app() -> Router {
    axum_contract::set_problem_base("https://paveg.github.io/axum-contract/problems/")
        .expect("the base is set once, before any problem is resolved");
    ContractRouter::new()
        .route("/users", routing::post(create_user))
        .split()
        .expect("problem types agree")
        .0
}

thread_local! {
    // The page has one thread; the router is built on the first call and cloned for each request.
    static APP: RefCell<Option<Router>> = const { RefCell::new(None) };
}

/// The response the page renders.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    status: u16,
    content_type: String,
    body: String,
}

/// Sends one JSON request through the router and resolves to
/// `{ status, contentType, body }`.
///
/// # Errors
///
/// Rejects when `method` or `path` cannot form a request, or the body cannot be read.
#[wasm_bindgen]
pub async fn handle(method: String, path: String, body: String) -> Result<JsValue, JsError> {
    let app = APP.with(|cell| cell.borrow_mut().get_or_insert_with(app).clone());
    let request = Request::builder()
        .method(method.as_str())
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))?;
    let response = app.oneshot(request).await?;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = response.into_body().collect().await?.to_bytes();
    let reply = Reply {
        status,
        content_type,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    };
    // A plain JS object, through JSON so no extra serializer crate is needed.
    js_sys::JSON::parse(&serde_json::to_string(&reply)?)
        .map_err(|_| JsError::new("the reply is not JSON"))
}
