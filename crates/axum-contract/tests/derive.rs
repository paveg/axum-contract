//! `#[derive(Problem)]` (DP*).

use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum_contract::{IntoProblem, PROBLEM_JSON_CONTENT_TYPE, Problem, ProblemCatalog, ProblemType};
use http_body_util::BodyExt;
use schemars::schema_for;
use serde_json::{Value, json};

#[derive(Debug, thiserror::Error, Problem)]
enum CreateUserError {
    #[error("{email} is already registered")]
    #[problem(type = "email-taken", status = 409, title = "Email already registered")]
    EmailTaken { email: String, attempts: u32 },

    #[error("too many requests")]
    #[problem(
        type = "https://example.com/rate-limited",
        status = 429,
        title = "Slow down"
    )]
    RateLimited {
        retry_after: u64,
        #[problem(skip)]
        #[allow(dead_code)]
        client_ip: String,
    },

    #[error("database unavailable: {0}")]
    #[problem(type = "internal", status = 500, title = "Internal error")]
    Internal(#[source] std::io::Error),

    #[error("maintenance")]
    #[problem(
        type = "maintenance",
        status = 503,
        title = "Down for maintenance",
        expose
    )]
    Maintenance { until: String },

    #[error("title clash")]
    #[problem(type = "clash", status = 400, title = "Clash")]
    Clash { title: String },

    #[error("io")]
    #[problem(type = "io", status = 502, title = "Upstream failed", expose)]
    Io {
        #[from]
        cause: std::io::Error,
    },
}

async fn respond(error: CreateUserError) -> (StatusCode, String, Value) {
    let response = error.into_response();
    let status = response.status();
    let content_type = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        serde_json::from_slice(&bytes).unwrap(),
    )
}

#[tokio::test]
async fn dp1_a_variant_responds_with_its_status_type_title_detail_and_fields() {
    let (status, content_type, body) = respond(CreateUserError::EmailTaken {
        email: "a@example.com".into(),
        attempts: 2,
    })
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type, PROBLEM_JSON_CONTENT_TYPE);
    assert_eq!(
        body,
        json!({
            "type": "email-taken",
            "title": "Email already registered",
            "status": 409,
            "detail": "a@example.com is already registered",
            "email": "a@example.com",
            "attempts": 2,
        })
    );
}

#[tokio::test]
async fn dp2_skipped_fields_and_source_errors_are_not_sent() {
    let (_, _, body) = respond(CreateUserError::RateLimited {
        retry_after: 30,
        client_ip: "10.0.0.1".into(),
    })
    .await;
    assert_eq!(body["retry_after"], 30);
    assert!(body.get("client_ip").is_none());
    assert_eq!(body["type"], "https://example.com/rate-limited");

    let (status, _, body) = respond(CreateUserError::Internal(std::io::Error::other(
        "db.internal:5432",
    )))
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        body,
        json!({ "type": "internal", "title": "Internal error", "status": 500 })
    );
}

#[tokio::test]
async fn dp3_expose_keeps_server_error_detail_and_fields() {
    let (status, _, body) = respond(CreateUserError::Maintenance {
        until: "10:00".into(),
    })
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["detail"], "maintenance");
    assert_eq!(body["until"], "10:00");
}

#[test]
fn dp4_problem_types_are_listed_in_declaration_order() {
    let types: Vec<(&str, u16, bool)> = CreateUserError::PROBLEM_TYPES
        .iter()
        .map(|t| (t.type_ref, t.status, t.expose))
        .collect();

    assert_eq!(
        types,
        [
            ("email-taken", 409, false),
            ("https://example.com/rate-limited", 429, false),
            ("internal", 500, false),
            ("maintenance", 503, true),
            ("clash", 400, false),
            ("io", 502, true),
        ]
    );
    assert_eq!(
        CreateUserError::PROBLEM_TYPES[0],
        ProblemType {
            type_ref: "email-taken",
            title: "Email already registered",
            status: 409,
            expose: false,
        }
    );
}

#[test]
fn dp5_the_schema_is_a_one_of_with_constant_type_title_and_status() {
    let schema = schema_for!(CreateUserError).to_value();
    let variants = schema["oneOf"].as_array().unwrap();
    assert_eq!(variants.len(), 6);

    let email_taken = &variants[0];
    assert_eq!(
        email_taken["properties"]["type"],
        json!({ "type": "string", "const": "email-taken" })
    );
    assert_eq!(
        email_taken["properties"]["title"],
        json!({ "type": "string", "const": "Email already registered" })
    );
    assert_eq!(
        email_taken["properties"]["status"],
        json!({ "type": "integer", "const": 409 })
    );
    assert_eq!(email_taken["properties"]["email"]["type"], "string");
    assert_eq!(email_taken["properties"]["detail"]["type"], "string");
    assert_eq!(email_taken["properties"]["instance"]["type"], "string");
    assert_eq!(
        email_taken["required"],
        json!(["type", "title", "status", "email", "attempts"])
    );

    let rate_limited = &variants[1]["properties"];
    assert!(rate_limited.get("client_ip").is_none());

    // A masked variant documents no detail and no extensions.
    let internal = &variants[2]["properties"];
    assert!(internal.get("detail").is_none());
    assert_eq!(internal["instance"]["type"], "string");

    let maintenance = &variants[3]["properties"];
    assert_eq!(maintenance["detail"]["type"], "string");
    assert_eq!(maintenance["until"]["type"], "string");

    // An extension named like a standard member is neither sent nor documented.
    let clash = &variants[4];
    assert_eq!(
        clash["properties"]["title"],
        json!({ "type": "string", "const": "Clash" })
    );
    assert_eq!(clash["required"], json!(["type", "title", "status"]));

    // A #[from] field is not an extension member.
    assert_eq!(variants[5]["required"], json!(["type", "title", "status"]));
}

#[tokio::test]
async fn dp8_from_fields_are_not_sent() {
    let error = CreateUserError::from(std::io::Error::other("refused"));
    let (status, _, body) = respond(error).await;

    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        body,
        json!({ "type": "io", "title": "Upstream failed", "status": 502, "detail": "io" })
    );
}

#[tokio::test]
async fn dp6_standard_members_win_over_a_field_with_the_same_name() {
    let (_, _, body) = respond(CreateUserError::Clash {
        title: "mine".into(),
    })
    .await;
    assert_eq!(body["title"], "Clash");
}

#[test]
fn dp7_into_problem_matches_the_response() {
    let problem = CreateUserError::EmailTaken {
        email: "b@example.com".into(),
        attempts: 1,
    }
    .into_problem();
    assert_eq!(problem.status(), StatusCode::CONFLICT);
    assert_eq!(
        problem.detail(),
        Some("b@example.com is already registered")
    );
}

#[derive(Debug, thiserror::Error, Problem)]
enum Awkward {
    #[error("raw")]
    #[problem(type = "raw", status = 400, title = "Raw")]
    Raw { r#type: String, r#match: u8 },

    #[error("clash")]
    #[problem(type = "locals", status = 400, title = "Locals")]
    Locals {
        detail: String,
        problem: String,
        generator: String,
    },
}

#[tokio::test]
async fn dp9_raw_and_awkward_field_names_become_plain_members() {
    let response = Awkward::Raw {
        r#type: "evil".into(),
        r#match: 1,
    }
    .into_response();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        body,
        json!({ "type": "raw", "title": "Raw", "status": 400, "detail": "raw", "match": 1 })
    );

    let problem = Awkward::Locals {
        detail: "mine".into(),
        problem: "p".into(),
        generator: "g".into(),
    }
    .into_problem();
    assert_eq!(
        problem.to_response_body(),
        json!({
            "type": "locals", "title": "Locals", "status": 400, "detail": "clash",
            "problem": "p", "generator": "g",
        })
    );

    let schema = serde_json::to_value(schema_for!(Awkward)).unwrap();
    assert_eq!(
        schema["oneOf"][0]["required"],
        json!(["type", "title", "status", "match"])
    );
    assert!(schema["oneOf"][0]["properties"].get("r#match").is_none());
}
