//! Demo server for axum-contract, deployed on Northflank.
//! Serves a small form at `/` and the API it posts to at `POST /users`.

use axum::Json;
use axum::response::Html;
use axum_contract::{ContractRouter, Problem, garde::Valid, routing};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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

async fn index() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

async fn create_user(
    Valid(Json(input)): Valid<Json<CreateUser>>,
) -> Result<Json<User>, CreateUserError> {
    if input.email == "taken@example.com" {
        return Err(CreateUserError::EmailTaken { email: input.email });
    }
    Ok(Json(User { id: 1, name: input.name }))
}

#[tokio::main]
async fn main() {
    axum_contract::set_problem_base("https://axum-contract.dev/problems/").unwrap();
    let (app, _contract) = ContractRouter::new()
        .route("/", routing::get(index))
        .route("/users", routing::post(create_user))
        .split()
        .expect("problem types agree");
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.unwrap();
    println!("listening on {port}");
    axum::serve(listener, app).await.unwrap();
}
