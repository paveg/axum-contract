//! The apps the benchmarks send requests to: one route that takes a validated JSON body, written
//! six ways. Every app answers 201 with the same body on success; only the failure body differs.
//! axum-valid appears with garde only: 0.25 depends on validator 0.20, and this crate uses 0.21.

use axum::http::StatusCode;
use axum::response::IntoResponse as _;
use axum::routing::post;
use axum::{Json, Router};
use axum_contract::routing;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
// validator's derive calls `.validate()` on nested fields and needs its trait in scope.
use validator::Validate as _;

/// The body every route takes, with the same rules for garde and validator.
#[derive(Deserialize, JsonSchema, garde::Validate, validator::Validate)]
pub struct CreateUser {
    #[garde(length(chars, min = 1, max = 50))]
    #[validate(length(min = 1, max = 50))]
    pub name: String,
    #[garde(email)]
    #[validate(email)]
    pub email: String,
    #[garde(range(min = 0, max = 150))]
    #[validate(range(min = 0, max = 150))]
    pub age: i64,
    #[garde(dive)]
    #[validate(nested)]
    pub pets: Vec<Pet>,
}

/// A nested item, so that errors point below the top level.
#[derive(Deserialize, JsonSchema, garde::Validate, validator::Validate)]
pub struct Pet {
    #[garde(length(chars, min = 1, max = 30))]
    #[validate(length(min = 1, max = 30))]
    pub name: String,
}

/// The success body.
#[derive(Serialize, JsonSchema)]
pub struct User {
    pub id: u64,
    pub name: String,
}

/// A valid body.
pub const VALID: &str = r#"{"name":"Ada Lovelace","email":"ada@example.com","age":36,"pets":[{"name":"Pip"},{"name":"Tib"},{"name":"Moss"}]}"#;

/// A body that parses but breaks three rules, one of them nested.
pub const INVALID: &str = r#"{"name":"","email":"not-an-email","age":36,"pets":[{"name":"Pip"},{"name":""},{"name":"Moss"}]}"#;

fn created(input: &CreateUser) -> (StatusCode, Json<User>) {
    (
        StatusCode::CREATED,
        Json(User {
            id: 1,
            name: input.name.clone(),
        }),
    )
}

/// The floor: axum's `Json` with no validation at all.
pub fn plain() -> Router {
    Router::new().route(
        "/users",
        post(|Json(input): Json<CreateUser>| async move { created(&input) }),
    )
}

/// axum's `Json` and garde called by hand, answering 422 with garde's report as text.
pub fn manual_garde() -> Router {
    Router::new().route(
        "/users",
        post(|Json(input): Json<CreateUser>| async move {
            match garde::Validate::validate(&input) {
                Ok(()) => created(&input).into_response(),
                Err(report) => {
                    (StatusCode::UNPROCESSABLE_ENTITY, report.to_string()).into_response()
                }
            }
        }),
    )
}

/// axum-valid's `Garde<Json<T>>` (features `422` and `into_json`: a JSON error body).
pub fn axum_valid_garde() -> Router {
    Router::new().route(
        "/users",
        post(
            |axum_valid::Garde(Json(input)): axum_valid::Garde<Json<CreateUser>>| async move {
                created(&input)
            },
        ),
    )
}

/// axum-contract's garde `Valid<Json<T>>` on a plain axum `Router`.
pub fn contract_garde() -> Router {
    Router::new().route(
        "/users",
        post(
            |axum_contract::garde::Valid(Json(input)): axum_contract::garde::Valid<
                Json<CreateUser>,
            >| async move { created(&input) },
        ),
    )
}

/// axum-contract's validator `Valid<Json<T>>` on a plain axum `Router`.
pub fn contract_validator() -> Router {
    Router::new().route(
        "/users",
        post(
            |axum_contract::validator::Valid(Json(input)): axum_contract::validator::Valid<
                Json<CreateUser>,
            >| async move { created(&input) },
        ),
    )
}

/// The garde route registered through `ContractRouter`, which records it in the contract.
///
/// # Panics
///
/// Never: one route cannot conflict with itself.
pub fn contract_router() -> Router {
    let (router, _contract) = tracked().split().expect("one route cannot conflict");
    router
}

/// The tracked router, before `split`; the build benchmarks start from it.
pub fn tracked() -> axum_contract::ContractRouter {
    axum_contract::ContractRouter::new().route(
        "/users",
        routing::post(
            |axum_contract::garde::Valid(Json(input)): axum_contract::garde::Valid<
                Json<CreateUser>,
            >| async move { created(&input) },
        ),
    )
}
