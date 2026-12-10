//! `Valid<E>` for garde and validator, end to end through axum (VA*), and laws (PL3, PL4).
// The naive model spells out each bound on purpose instead of mirroring the rule syntax.
#![allow(clippy::manual_range_contains)]
#![cfg(all(feature = "garde", feature = "validator"))]

use std::collections::{BTreeMap, BTreeSet};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query};
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use axum_contract::{BuiltIn, Location, ProblemCatalog, garde, validator};
use http_body_util::BodyExt;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde::Deserialize;
use serde_json::{Value, json};
use tower::ServiceExt;
// validator's derive calls `.validate()` on nested fields and needs its trait in scope.
use ::validator::Validate as _;

// The same rules written for both backends.

#[derive(Debug, Deserialize, ::garde::Validate)]
struct GardeUser {
    #[garde(length(min = 1, max = 50))]
    name: String,
    #[garde(email)]
    email: String,
    #[garde(range(min = 0, max = 150))]
    age: i64,
    #[garde(dive)]
    #[serde(default)]
    pets: Vec<GardePet>,
}

#[derive(Debug, Deserialize, ::garde::Validate)]
struct GardePet {
    #[garde(length(min = 1))]
    name: String,
}

#[derive(Debug, Deserialize, ::validator::Validate)]
struct ValidatorUser {
    #[validate(length(min = 1, max = 50))]
    name: String,
    #[validate(email)]
    email: String,
    #[validate(range(min = 0, max = 150))]
    age: i64,
    #[validate(nested)]
    #[serde(default)]
    pets: Vec<ValidatorPet>,
}

#[derive(Debug, Deserialize, ::validator::Validate)]
struct ValidatorPet {
    #[validate(length(min = 1, message = "a pet needs a name"))]
    name: String,
}

#[derive(Debug, Deserialize, ::garde::Validate)]
struct GardePage {
    #[garde(range(min = 1))]
    page: u32,
}

#[derive(Debug, Deserialize, ::validator::Validate)]
struct ValidatorPage {
    #[validate(range(min = 1))]
    page: u32,
}

#[derive(Debug, Deserialize, ::validator::Validate)]
#[validate(schema(function = "dates_in_order"))]
struct Range {
    from: u32,
    to: u32,
}

fn dates_in_order(range: &Range) -> Result<(), ::validator::ValidationError> {
    if range.from <= range.to {
        Ok(())
    } else {
        Err(::validator::ValidationError::new("order"))
    }
}

#[derive(Clone, Copy, Debug)]
enum Backend {
    Garde,
    Validator,
}

const BACKENDS: [Backend; 2] = [Backend::Garde, Backend::Validator];

fn app(backend: Backend) -> Router {
    match backend {
        Backend::Garde => Router::new()
            .route(
                "/users",
                post(|garde::Valid(Json(u)): garde::Valid<Json<GardeUser>>| async move {
                    u.name
                }),
            )
            .route(
                "/pages",
                get(|garde::Valid(Query(p)): garde::Valid<Query<GardePage>>| async move {
                    p.page.to_string()
                }),
            )
            .route(
                "/form",
                get(form_garde).post(form_garde),
            )
            .route(
                "/pages/{page}",
                get(|garde::Valid(Path(p)): garde::Valid<Path<GardePage>>| async move {
                    p.page.to_string()
                }),
            )
            .route(
                "/no-params",
                get(|garde::Valid(Path(p)): garde::Valid<Path<GardePage>>| async move {
                    p.page.to_string()
                }),
            ),
        Backend::Validator => Router::new()
            .route(
                "/users",
                post(
                    |validator::Valid(Json(u)): validator::Valid<Json<ValidatorUser>>| async move {
                        u.name
                    },
                ),
            )
            .route(
                "/pages",
                get(
                    |validator::Valid(Query(p)): validator::Valid<Query<ValidatorPage>>| async move {
                        p.page.to_string()
                    },
                ),
            )
            .route("/form", get(form_validator).post(form_validator))
            .route(
                "/pages/{page}",
                get(
                    |validator::Valid(Path(p)): validator::Valid<Path<ValidatorPage>>| async move {
                        p.page.to_string()
                    },
                ),
            )
            .route(
                "/no-params",
                get(
                    |validator::Valid(Path(p)): validator::Valid<Path<ValidatorPage>>| async move {
                        p.page.to_string()
                    },
                ),
            )
            .route(
                "/range",
                post(
                    |validator::Valid(Json(r)): validator::Valid<Json<Range>>| async move {
                        format!("{}-{}", r.from, r.to)
                    },
                ),
            ),
    }
}

async fn form_garde(garde::Valid(Form(p)): garde::Valid<Form<GardePage>>) -> String {
    p.page.to_string()
}

async fn form_validator(
    validator::Valid(Form(p)): validator::Valid<Form<ValidatorPage>>,
) -> String {
    p.page.to_string()
}

struct Reply {
    status: StatusCode,
    content_type: Option<String>,
    body: Value,
}

async fn send(router: Router, request: Request<Body>) -> Reply {
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap().to_owned());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else if content_type.as_deref().is_some_and(|t| t.contains("json")) {
        serde_json::from_slice(&bytes).unwrap()
    } else {
        Value::String(String::from_utf8_lossy(&bytes).into_owned())
    };
    Reply {
        status,
        content_type,
        body,
    }
}

fn post_json(uri: &str, body: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn get_uri(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

fn locations(body: &Value) -> Vec<(String, String)> {
    body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let (kind, value) = e
                .as_object()
                .unwrap()
                .iter()
                .find(|(k, _)| *k == "pointer" || *k == "parameter")
                .unwrap();
            (kind.clone(), value.as_str().unwrap().to_owned())
        })
        .collect()
}

#[tokio::test]
async fn va1_a_valid_body_reaches_the_handler() {
    for backend in BACKENDS {
        let reply = send(
            app(backend),
            post_json(
                "/users",
                r#"{"name":"Ann","email":"ann@example.com","age":30}"#,
            ),
        )
        .await;
        assert_eq!(reply.status, StatusCode::OK, "{backend:?}");
        assert_eq!(reply.body, "Ann");
    }
}

#[tokio::test]
async fn va2_rule_violations_are_422_with_one_pointer_per_failed_rule() {
    for backend in BACKENDS {
        let reply = send(
            app(backend),
            post_json(
                "/users",
                r#"{"name":"","email":"nope","age":200,"pets":[{"name":"Rex"},{"name":""}]}"#,
            ),
        )
        .await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{backend:?}"
        );
        assert_eq!(
            reply.content_type.as_deref(),
            Some("application/problem+json")
        );
        assert_eq!(reply.body["type"], "validation-failed");
        assert_eq!(reply.body["title"], "Request validation failed");
        assert_eq!(reply.body["detail"], "4 field(s) failed validation");
        let mut got = locations(&reply.body);
        got.sort();
        let want: Vec<_> = ["#/age", "#/email", "#/name", "#/pets/1/name"]
            .iter()
            .map(|p| ("pointer".to_owned(), (*p).to_owned()))
            .collect();
        assert_eq!(got, want, "{backend:?}");
    }
}

#[tokio::test]
async fn va3_validator_entries_carry_the_rule_code_and_a_readable_detail() {
    let reply = send(
        app(Backend::Validator),
        post_json(
            "/users",
            r#"{"name":"","email":"a@example.com","age":1,"pets":[{"name":""}]}"#,
        ),
    )
    .await;
    assert_eq!(
        reply.body["errors"],
        json!([
            { "pointer": "#/name", "code": "length", "detail": "failed length (max = 50, min = 1)" },
            { "pointer": "#/pets/0/name", "code": "length", "detail": "a pet needs a name" },
        ])
    );
}

#[tokio::test]
async fn va4_garde_entries_carry_garde_messages_and_no_code() {
    let reply = send(
        app(Backend::Garde),
        post_json("/users", r#"{"name":"","email":"a@example.com","age":1}"#),
    )
    .await;
    let errors = reply.body["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["pointer"], "#/name");
    assert!(errors[0].get("code").is_none());
    assert!(errors[0]["detail"].as_str().unwrap().contains("length"));
}

#[tokio::test]
async fn va5_a_struct_level_validator_error_points_at_the_struct() {
    let reply = send(
        app(Backend::Validator),
        post_json("/range", r#"{"from":3,"to":1}"#),
    )
    .await;
    assert_eq!(
        reply.body["errors"],
        json!([{ "pointer": "#", "code": "order", "detail": "failed order" }])
    );
}

#[tokio::test]
async fn va6_deserialization_failures_become_problems_too() {
    for backend in BACKENDS {
        // JSON syntax error.
        let reply = send(app(backend), post_json("/users", r#"{"name":"#)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
        assert_eq!(reply.body["type"], "malformed-request");
        assert!(reply.body["detail"].as_str().unwrap().contains("EOF"));

        // Trailing characters after the value.
        let body = r#"{"name":"A","email":"a@example.com","age":1} x"#;
        let reply = send(app(backend), post_json("/users", body)).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
        assert_eq!(reply.body["type"], "malformed-request");

        // Wrong type: points at the field.
        let body = r#"{"name":"A","email":"a@example.com","age":"old"}"#;
        let reply = send(app(backend), post_json("/users", body)).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(locations(&reply.body), [("pointer".into(), "#/age".into())]);

        // Missing field: points at the missing field, not its parent.
        let body = r#"{"name":"A","age":1,"pets":[{}]}"#;
        let reply = send(app(backend), post_json("/users", body)).await;
        assert_eq!(
            locations(&reply.body),
            [("pointer".into(), "#/pets/0/name".into())]
        );
        let body = r#"{"name":"A","age":1}"#;
        let reply = send(app(backend), post_json("/users", body)).await;
        assert_eq!(
            locations(&reply.body),
            [("pointer".into(), "#/email".into())]
        );
        assert!(reply.body["errors"][0].get("code").is_none());
    }
}

#[tokio::test]
async fn va7_content_type_must_be_json() {
    let ok = r#"{"name":"A","email":"a@example.com","age":1}"#;
    for backend in BACKENDS {
        let missing = Request::post("/users").body(Body::from(ok)).unwrap();
        let reply = send(app(backend), missing).await;
        assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(reply.body["type"], "unsupported-media-type");
        assert_eq!(
            reply.body["detail"],
            "expected a request with Content-Type: application/json"
        );

        for accepted in [
            "application/json; charset=utf-8",
            "Application/JSON",
            "application/vnd.api+json",
        ] {
            let request = Request::post("/users")
                .header(header::CONTENT_TYPE, accepted)
                .body(Body::from(ok))
                .unwrap();
            assert_eq!(
                send(app(backend), request).await.status,
                StatusCode::OK,
                "{accepted}"
            );
        }
        for rejected in [
            "text/plain",
            "application/jsonx",
            "text/x+json",
            "application/x-json-stream",
        ] {
            let request = Request::post("/users")
                .header(header::CONTENT_TYPE, rejected)
                .body(Body::from(ok))
                .unwrap();
            assert_eq!(
                send(app(backend), request).await.status,
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "{rejected}"
            );
        }
    }
}

#[tokio::test]
async fn va8_query_failures_name_the_parameter() {
    for backend in BACKENDS {
        assert_eq!(send(app(backend), get_uri("/pages?page=2")).await.body, "2");

        for (uri, parameter) in [
            ("/pages?page=x", "page"),
            ("/pages?page=0", "page"),
            ("/pages", "page"),
        ] {
            let reply = send(app(backend), get_uri(uri)).await;
            assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(
                locations(&reply.body),
                [("parameter".into(), parameter.into())],
                "{backend:?} {uri}"
            );
        }
    }
}

#[tokio::test]
async fn va9_forms_read_the_query_on_get_and_the_body_otherwise() {
    for backend in BACKENDS {
        assert_eq!(send(app(backend), get_uri("/form?page=3")).await.body, "3");

        let request = Request::post("/form")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("page=4"))
            .unwrap();
        assert_eq!(send(app(backend), request).await.body, "4");

        let request = Request::post("/form")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("page=0"))
            .unwrap();
        let reply = send(app(backend), request).await;
        assert_eq!(
            locations(&reply.body),
            [("parameter".into(), "page".into())]
        );

        let request = Request::post("/form")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("page=4"))
            .unwrap();
        let reply = send(app(backend), request).await;
        assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            reply.body["detail"],
            "expected a request with Content-Type: application/x-www-form-urlencoded"
        );

        let head = Request::head("/form?page=0").body(Body::empty()).unwrap();
        assert_eq!(
            send(app(backend), head).await.status,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[tokio::test]
async fn va10_path_failures_name_the_parameter() {
    for backend in BACKENDS {
        assert_eq!(send(app(backend), get_uri("/pages/5")).await.body, "5");
        for uri in ["/pages/x", "/pages/0"] {
            let reply = send(app(backend), get_uri(uri)).await;
            assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(
                locations(&reply.body),
                [("parameter".into(), "page".into())]
            );
        }
    }
}

#[tokio::test]
async fn va11_a_path_struct_field_the_route_lacks_is_reported_as_that_parameter() {
    for backend in BACKENDS {
        let reply = send(app(backend), get_uri("/no-params")).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            locations(&reply.body),
            [("parameter".into(), "page".into())]
        );
    }
}

#[tokio::test]
async fn va11b_a_path_tuple_of_the_wrong_length_is_a_masked_500() {
    #[derive(Debug, Deserialize, ::garde::Validate)]
    struct Pair(#[garde(skip)] u32, #[garde(skip)] u32);

    let router =
        Router::new().route(
            "/one/{a}",
            get(
                |garde::Valid(Path(Pair(a, b))): garde::Valid<Path<Pair>>| async move {
                    format!("{a}{b}")
                },
            ),
        );
    let reply = send(router, get_uri("/one/1")).await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        reply.body,
        json!({ "type": "server-misconfigured", "title": "Server misconfigured", "status": 500 })
    );
}

#[tokio::test]
async fn va12_a_body_over_the_limit_is_413() {
    for backend in BACKENDS {
        let router = app(backend).layer(DefaultBodyLimit::max(8));
        let reply = send(router, post_json("/users", r#"{"name":"far too long"}"#)).await;
        assert_eq!(reply.status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(reply.body["type"], "payload-too-large");
        assert_eq!(reply.body["detail"], "the request body is too large");
    }
}

#[test]
fn va13_pointer_tokens_are_escaped_for_a_uri_fragment() {
    let root = Location::Pointer("#".into());
    assert_eq!(
        root.join("a/b~c d%é"),
        Location::Pointer("#/a~1b~0c%20d%25%C3%A9".into())
    );
    assert_eq!(
        root.join("x").join("-._~!$&'()*+,;=:@?"),
        Location::Pointer("#/x/-._~0!$&'()*+,;=:@?".into())
    );
    let params = Location::Parameters;
    assert_eq!(
        params.join("filter").join("name"),
        Location::Parameter("filter.name".into())
    );
}

#[test]
fn va14_built_in_problem_types() {
    let types: Vec<_> = BuiltIn::PROBLEM_TYPES
        .iter()
        .map(|t| (t.type_ref, t.status))
        .collect();
    assert_eq!(
        types,
        [
            ("validation-failed", 422),
            ("malformed-request", 400),
            ("unsupported-media-type", 415),
            ("payload-too-large", 413),
            ("server-misconfigured", 500),
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// Laws

#[derive(Debug, Clone)]
struct UserInput {
    name: String,
    email: String,
    age: i64,
    pets: Vec<String>,
}

fn user_input() -> impl Strategy<Value = UserInput> {
    (
        prop_oneof![Just(String::new()), "[a-z]{1,10}", "[a-z]{49,52}"],
        prop::sample::select(vec!["a@example.com", "x.y@b.co", "nope", "", "@b", "a@"]),
        prop_oneof![-3i64..3, 148i64..153, any::<i64>()],
        prop::collection::vec(prop_oneof![Just(String::new()), "[a-z]{1,4}"], 0..3),
    )
        .prop_map(|(name, email, age, pets)| UserInput {
            name,
            email: email.to_owned(),
            age,
            pets,
        })
}

/// The naive model: the pointers that must fail, from the rules restated by hand.
fn model(input: &UserInput) -> BTreeSet<String> {
    let mut failing = BTreeSet::new();
    let chars = input.name.chars().count();
    if chars < 1 || chars > 50 {
        failing.insert("#/name".to_owned());
    }
    if !matches!(input.email.as_str(), "a@example.com" | "x.y@b.co") {
        failing.insert("#/email".to_owned());
    }
    if input.age < 0 || input.age > 150 {
        failing.insert("#/age".to_owned());
    }
    for (index, pet) in input.pets.iter().enumerate() {
        if pet.is_empty() {
            failing.insert(format!("#/pets/{index}/name"));
        }
    }
    failing
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

fn reply_for(backend: Backend, input: &UserInput) -> Reply {
    let pets: Vec<_> = input
        .pets
        .iter()
        .map(|name| json!({ "name": name }))
        .collect();
    let body = json!({ "name": input.name, "email": input.email, "age": input.age, "pets": pets });
    run(send(app(backend), post_json("/users", &body.to_string())))
}

/// PL3: the response names exactly the pointers the model says fail, one entry each.
fn pl3_holds(reply: &Reply, input: &UserInput) -> bool {
    let expected = model(input);
    if expected.is_empty() {
        return reply.status == StatusCode::OK;
    }
    let pointers: Vec<String> = locations(&reply.body).into_iter().map(|(_, p)| p).collect();
    let unique: BTreeSet<String> = pointers.iter().cloned().collect();
    reply.status == StatusCode::UNPROCESSABLE_ENTITY
        && pointers.len() == unique.len()
        && unique == expected
}

proptest! {
    #![proptest_config(Config::with_cases(128))]

    #[test]
    fn pl3_errors_match_the_failed_rules_one_to_one(input in user_input()) {
        for backend in BACKENDS {
            prop_assert!(pl3_holds(&reply_for(backend, &input), &input), "{backend:?}");
        }
    }
}

#[test]
fn pl3_calibration_catches_a_dropped_error() {
    let found = TestRunner::new(Config::with_cases(256))
        .run(&user_input(), |input| {
            let mut reply = reply_for(Backend::Garde, &input);
            // Broken implementation: the last entry is lost.
            if let Some(errors) = reply.body["errors"].as_array_mut() {
                errors.pop();
            }
            prop_assert!(pl3_holds(&reply, &input));
            Ok(())
        })
        .is_err();
    assert!(found);
}

/// PL4: whatever arrives, the answer is 200 or a declared built-in problem with its status.
fn pl4_holds(reply: &Reply) -> bool {
    if reply.status == StatusCode::OK {
        return true;
    }
    let declared: BTreeMap<String, u16> = BuiltIn::PROBLEM_TYPES
        .iter()
        .map(|t| (t.type_ref.to_owned(), t.status))
        .collect();
    reply.content_type.as_deref() == Some("application/problem+json")
        && reply.body["type"]
            .as_str()
            .and_then(|t| declared.get(t))
            .is_some_and(|status| {
                *status == reply.status.as_u16() && reply.body["status"] == *status
            })
}

type RawRequest = (Option<&'static str>, Vec<u8>);

fn raw_request() -> impl Strategy<Value = RawRequest> {
    let content_type = prop::option::of(prop::sample::select(vec![
        "application/json",
        "application/problem+json",
        "text/plain",
        "application/x-www-form-urlencoded",
    ]));
    let body = prop_oneof![
        prop::collection::vec(any::<u8>(), 0..40),
        user_input().prop_map(|u| {
            json!({ "name": u.name, "email": u.email, "age": u.age })
                .to_string()
                .into_bytes()
        }),
        "\\{\"[a-z]{1,4}\":(1|\"x\"|null|\\[\\]|\\{\\})\\}".prop_map(String::into_bytes),
    ];
    (content_type, body)
}

fn build((content_type, body): &RawRequest) -> Request<Body> {
    let mut request = Request::post("/users");
    if let Some(content_type) = content_type {
        request = request.header(header::CONTENT_TYPE, *content_type);
    }
    request.body(Body::from(body.clone())).unwrap()
}

proptest! {
    #![proptest_config(Config::with_cases(256))]

    #[test]
    fn pl4_every_rejection_is_a_declared_built_in_problem(raw in raw_request()) {
        for backend in BACKENDS {
            prop_assert!(pl4_holds(&run(send(app(backend), build(&raw)))), "{backend:?}");
        }
    }
}

#[test]
fn pl4_calibration_catches_a_plain_text_rejection() {
    // Broken implementation: axum's own Json rejection, plain text.
    let router = Router::new().route(
        "/users",
        post(|Json(u): Json<GardeUser>| async move { u.name }),
    );
    let found = TestRunner::new(Config::with_cases(256))
        .run(&raw_request(), |raw| {
            prop_assert!(pl4_holds(&run(send(router.clone(), build(&raw)))));
            Ok(())
        })
        .is_err();
    assert!(found);
}

#[tokio::test]
async fn va15_a_body_that_fails_to_arrive_is_a_malformed_request() {
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct Broken;
    impl axum::body::HttpBody for Broken {
        type Data = axum::body::Bytes;
        type Error = std::io::Error;
        fn poll_frame(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
            Poll::Ready(Some(Err(std::io::Error::other("connection reset"))))
        }
    }

    for backend in BACKENDS {
        let request = Request::post("/users")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::new(Broken))
            .unwrap();
        let reply = send(app(backend), request).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
        assert_eq!(reply.body["type"], "malformed-request");
    }
}

#[tokio::test]
async fn va16_a_path_tuple_parse_error_names_the_position() {
    #[derive(Debug, Deserialize, ::garde::Validate)]
    struct Pair(#[garde(skip)] u32, #[garde(skip)] u32);

    let router =
        Router::new().route(
            "/two/{a}/{b}",
            get(
                |garde::Valid(Path(Pair(a, b))): garde::Valid<Path<Pair>>| async move {
                    format!("{a}{b}")
                },
            ),
        );
    let reply = send(router, get_uri("/two/1/x")).await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(locations(&reply.body), [("parameter".into(), "1".into())]);
}

#[tokio::test]
async fn va17_validator_errors_are_sorted_by_location() {
    #[derive(Debug, Deserialize, ::validator::Validate)]
    struct Many {
        #[validate(length(min = 1))]
        f: String,
        #[validate(length(min = 1))]
        b: String,
        #[validate(length(min = 1))]
        e: String,
        #[validate(length(min = 1))]
        a: String,
        #[validate(length(min = 1))]
        d: String,
        #[validate(length(min = 1))]
        c: String,
    }

    let router = Router::new().route(
        "/many",
        post(|validator::Valid(Json(m)): validator::Valid<Json<Many>>| async move { m.a }),
    );
    let body = r#"{"a":"","b":"","c":"","d":"","e":"","f":""}"#;
    let reply = send(router, post_json("/many", body)).await;
    let got: Vec<String> = locations(&reply.body).into_iter().map(|(_, p)| p).collect();
    assert_eq!(got, ["#/a", "#/b", "#/c", "#/d", "#/e", "#/f"]);
}

// Fields exist to be deserialized.
#[allow(dead_code)]
#[derive(Deserialize, ::garde::Validate)]
struct Shapes {
    #[garde(skip)]
    #[serde(default)]
    f: f32,
    #[garde(skip)]
    #[serde(default)]
    pair: Option<(u8, String)>,
    #[garde(skip)]
    #[serde(default)]
    by_id: BTreeMap<u32, String>,
    #[garde(skip)]
    #[serde(default)]
    n: u8,
}

#[tokio::test]
async fn va18_well_formed_json_with_a_value_the_type_cannot_hold_is_422() {
    let app = Router::new().route("/shapes", post(|_: garde::Valid<Json<Shapes>>| async {}));
    for (body, pointer) in [
        (r#"{"f": 1e39}"#, "#/f"),
        (r#"{"pair": [1, "a", 2]}"#, "#/pair"),
        (r#"{"by_id": {"01": "a"}}"#, "#/by_id"),
        (r#"{"by_id": {"x": "a"}}"#, "#/by_id"),
        (r#"{"n": 1e999}"#, "#/n"),
    ] {
        let reply = send(app.clone(), post_json("/shapes", body)).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(reply.body["type"], "validation-failed", "{body}");
        assert_eq!(locations(&reply.body), [("pointer".into(), pointer.into())]);
    }
    let reply = send(app, post_json("/shapes", r#"{"n": 1e999"#)).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
}
