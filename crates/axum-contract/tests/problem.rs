//! `ProblemDetails`: end-to-end responses (PD*) and law tests (PL*).

use std::collections::BTreeMap;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use axum_contract::{IntoProblem, PROBLEM_JSON_CONTENT_TYPE, ProblemDetails};
use http_body_util::BodyExt;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn get_response(router: Router) -> (StatusCode, Option<String>, Value) {
    let response = router
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        serde_json::from_slice(&bytes).unwrap(),
    )
}

#[tokio::test]
async fn pd1_a_client_error_is_sent_whole_as_problem_json() {
    let router = Router::new().route(
        "/",
        get(|| async {
            ProblemDetails::new(StatusCode::CONFLICT)
                .with_type("https://api.example.com/problems/email-taken")
                .with_title("Email already registered")
                .with_detail("a@example.com is taken")
                .with_instance("/users")
                .with_extension("email", "a@example.com")
        }),
    );

    let (status, content_type, body) = get_response(router).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type.as_deref(), Some(PROBLEM_JSON_CONTENT_TYPE));
    assert_eq!(
        body,
        json!({
            "type": "https://api.example.com/problems/email-taken",
            "title": "Email already registered",
            "status": 409,
            "detail": "a@example.com is taken",
            "instance": "/users",
            "email": "a@example.com",
        })
    );
}

#[tokio::test]
async fn pd2_a_server_error_hides_detail_and_extensions() {
    let router = Router::new().route(
        "/",
        get(|| async {
            ProblemDetails::new(StatusCode::INTERNAL_SERVER_ERROR)
                .with_detail("connection refused: db.internal:5432")
                .with_extension("query", "SELECT * FROM users")
        }),
    );

    let (status, _, body) = get_response(router).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        body,
        json!({ "type": "about:blank", "title": "Internal Server Error", "status": 500 })
    );
}

#[tokio::test]
async fn pd3_expose_sends_server_error_detail() {
    let router = Router::new().route(
        "/",
        get(|| async {
            ProblemDetails::new(StatusCode::SERVICE_UNAVAILABLE)
                .with_detail("maintenance until 10:00")
                .with_extension("retry_after", 60)
                .expose()
        }),
    );

    let (_, _, body) = get_response(router).await;

    assert_eq!(body["detail"], "maintenance until 10:00");
    assert_eq!(body["retry_after"], 60);
}

#[derive(Debug)]
struct NotFound(u64);

impl IntoProblem for NotFound {
    fn into_problem(self) -> ProblemDetails {
        ProblemDetails::new(StatusCode::NOT_FOUND).with_detail(format!("user {} not found", self.0))
    }
}

fn find_user(id: u64) -> Result<String, NotFound> {
    Err(NotFound(id))
}

#[tokio::test]
async fn pd4_question_mark_converts_any_into_problem() {
    async fn handler() -> Result<String, ProblemDetails> {
        Ok(find_user(7)?)
    }
    let router = Router::new().route("/", get(handler));

    let (status, _, body) = get_response(router).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["detail"], "user 7 not found");
}

#[tokio::test]
async fn pd7_serializing_a_server_error_masks_it_too() {
    let problem = ProblemDetails::new(StatusCode::INTERNAL_SERVER_ERROR)
        .with_detail("db password=hunter2")
        .with_extension("sql", "select 1");
    let expected =
        json!({ "type": "about:blank", "title": "Internal Server Error", "status": 500 });

    assert_eq!(serde_json::to_value(&problem).unwrap(), expected);
    let router = Router::new().route("/", get(move || async move { axum::Json(problem) }));
    let (_, _, body) = get_response(router).await;
    assert_eq!(body, expected);
}

#[test]
fn pd8_statuses_above_599_are_masked() {
    let problem = ProblemDetails::new(StatusCode::from_u16(600).unwrap())
        .with_detail("secret")
        .with_extension("sql", "select 1");

    assert!(problem.is_masked());
    assert_eq!(
        problem.to_response_body(),
        json!({ "type": "about:blank", "status": 600 })
    );
}

#[test]
fn pd5_new_problem_is_about_blank_titled_with_the_reason_phrase() {
    let problem = ProblemDetails::new(StatusCode::UNPROCESSABLE_ENTITY);

    assert_eq!(problem.type_uri(), "about:blank");
    assert_eq!(problem.title(), Some("Unprocessable Entity"));
    assert_eq!(problem.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(problem.detail(), None);
    assert_eq!(problem.instance(), None);
    assert!(problem.extensions().is_empty());
}

#[test]
fn pd6_getters_return_what_the_builders_set() {
    let problem = ProblemDetails::new(StatusCode::CONFLICT)
        .with_type("urn:problem:taken")
        .with_title("Taken")
        .with_detail("already taken")
        .with_instance("/users/1")
        .with_extension("field", "email");

    assert_eq!(problem.type_uri(), "urn:problem:taken");
    assert_eq!(problem.title(), Some("Taken"));
    assert_eq!(problem.detail(), Some("already taken"));
    assert_eq!(problem.instance(), Some("/users/1"));
    assert_eq!(problem.extensions()["field"], "email");
}

// ---------------------------------------------------------------------------------------------
// Laws

const STANDARD: [&str; 5] = ["type", "title", "status", "detail", "instance"];

#[derive(Debug, Clone)]
struct Input {
    status: u16,
    type_uri: String,
    title: Option<String>,
    detail: Option<String>,
    instance: Option<String>,
    extensions: Vec<(String, i64)>,
    expose: bool,
}

impl Input {
    fn build(&self) -> ProblemDetails {
        let mut problem = ProblemDetails::new(StatusCode::from_u16(self.status).unwrap())
            .with_type(&self.type_uri);
        if let Some(title) = &self.title {
            problem = problem.with_title(title);
        }
        if let Some(detail) = &self.detail {
            problem = problem.with_detail(detail);
        }
        if let Some(instance) = &self.instance {
            problem = problem.with_instance(instance);
        }
        for (name, value) in &self.extensions {
            problem = problem.with_extension(name, value);
        }
        if self.expose {
            problem.expose()
        } else {
            problem
        }
    }
}

fn input() -> impl Strategy<Value = Input> {
    // Extension names are drawn so that they often collide with a standard member.
    let name = prop_oneof![
        prop::sample::select(STANDARD.to_vec()).prop_map(str::to_owned),
        "[a-z]{1,6}",
    ];
    (
        400u16..1000,
        "[a-z:/.]{1,20}",
        proptest::option::of("[A-Za-z ]{0,12}"),
        proptest::option::of("[A-Za-z ]{0,12}"),
        proptest::option::of("/[a-z]{0,8}"),
        prop::collection::vec((name, any::<i64>()), 0..6),
        any::<bool>(),
    )
        .prop_map(
            |(status, type_uri, title, detail, instance, extensions, expose)| Input {
                status,
                type_uri,
                title,
                detail,
                instance,
                extensions,
                expose,
            },
        )
}

/// The naive model: what an unmasked body must contain. Extensions go in first and standard
/// members overwrite them, written as a plain map instead of the crate's filtering serializer.
fn model(input: &Input) -> BTreeMap<String, Value> {
    let mut body = BTreeMap::new();
    for (name, value) in &input.extensions {
        body.insert(name.clone(), json!(value));
    }
    for name in STANDARD {
        body.remove(name);
    }
    body.insert("type".into(), json!(input.type_uri));
    let reason = StatusCode::from_u16(input.status)
        .unwrap()
        .canonical_reason();
    if let Some(title) = input.title.as_deref().or(reason) {
        body.insert("title".into(), json!(title));
    }
    body.insert("status".into(), json!(input.status));
    if let Some(detail) = &input.detail {
        body.insert("detail".into(), json!(detail));
    }
    if let Some(instance) = &input.instance {
        body.insert("instance".into(), json!(instance));
    }
    body
}

fn as_map(value: Value) -> BTreeMap<String, Value> {
    match value {
        Value::Object(map) => map.into_iter().collect(),
        other => panic!("not an object: {other}"),
    }
}

/// PL1: an unmasked body equals the model, so standard members win over extensions.
fn pl1_holds(render: impl Fn(&ProblemDetails) -> Value, input: &Input) -> bool {
    let unmasked = Input {
        status: input.status % 100 + 400,
        ..input.clone()
    };
    as_map(render(&unmasked.build())) == model(&unmasked)
}

/// PL2: a masked body (status >= 500, not exposed) has only type/title/status/instance, with
/// the model's values; any other body keeps everything.
fn pl2_holds(render: impl Fn(&ProblemDetails) -> Value, input: &Input) -> bool {
    let body = as_map(render(&input.build()));
    let mut expected = model(input);
    if input.status >= 500 && !input.expose {
        expected.retain(|name, _| ["type", "title", "status", "instance"].contains(&name.as_str()));
    }
    body == expected
}

fn crate_render(problem: &ProblemDetails) -> Value {
    problem.to_response_body()
}

/// A broken renderer: extensions written after the standard members, so a colliding extension
/// overwrites `type`, `status` and friends.
fn extensions_last(problem: &ProblemDetails) -> Value {
    let mut body = problem.to_response_body();
    for (name, value) in problem.extensions() {
        body[name] = value.clone();
    }
    body
}

/// A broken renderer: masks nothing.
fn never_masks(problem: &ProblemDetails) -> Value {
    let mut body = problem.extensions().clone();
    for name in STANDARD {
        body.remove(name);
    }
    body.insert("type".into(), json!(problem.type_uri()));
    body.insert("status".into(), json!(problem.status().as_u16()));
    for (name, value) in [
        ("title", problem.title()),
        ("detail", problem.detail()),
        ("instance", problem.instance()),
    ] {
        if let Some(value) = value {
            body.insert(name.into(), json!(value));
        }
    }
    Value::Object(body)
}

fn law_finds_a_counterexample(law: impl Fn(&Input) -> bool) -> bool {
    TestRunner::new(Config::with_cases(512))
        .run(&input(), |input| {
            prop_assert!(law(&input));
            Ok(())
        })
        .is_err()
}

proptest! {
    #[test]
    fn pl1_standard_members_win_over_extensions(input in input()) {
        prop_assert!(pl1_holds(crate_render, &input));
    }

    #[test]
    fn pl2_server_errors_are_masked_unless_exposed(input in input()) {
        prop_assert!(pl2_holds(crate_render, &input));
    }
}

#[test]
fn pl1_calibration_catches_extensions_written_last() {
    assert!(law_finds_a_counterexample(|input| pl1_holds(
        extensions_last,
        input
    )));
}

#[test]
fn pl2_calibration_catches_a_renderer_that_never_masks() {
    assert!(law_finds_a_counterexample(|input| pl2_holds(
        never_masks,
        input
    )));
}
