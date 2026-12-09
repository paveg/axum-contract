use axum::Json;
use axum::http::StatusCode;
use axum_contract::{ContractRouter, ProblemDetails, routing};

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct In {
    name: String,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
struct Out {
    name: String,
}

// axum's Json rejects with plain text that no contract lists.
async fn plain_json(Json(input): Json<In>) -> Json<Out> {
    Json(Out { name: input.name })
}

// A ProblemDetails built at run time has no type the contract can list.
async fn dynamic_problem() -> Result<Json<Out>, ProblemDetails> {
    Err(ProblemDetails::new(StatusCode::NOT_FOUND))
}

// An error that is not a problem enum would replace the success body.
async fn tuple_error() -> Result<Json<Out>, (StatusCode, Json<Out>)> {
    Err((StatusCode::BAD_REQUEST, Json(Out { name: String::new() })))
}

fn main() {
    let _ = ContractRouter::<()>::new()
        .route("/a", routing::post(plain_json))
        .route("/b", routing::get(dynamic_problem))
        .route("/c", routing::get(tuple_error));
}
