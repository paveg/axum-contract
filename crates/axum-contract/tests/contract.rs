//! `ContractRouter` and `Contract` (CR*), and law PL5.
#![cfg(feature = "garde")]
// Error variants exist for the contract; tests do not construct all of them.
#![allow(dead_code)]

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{Request, StatusCode};
use axum::routing::get as axum_get;
use axum_contract::garde::Valid;
use axum_contract::{ContractInput, ContractRouter, Problem, routing};
use http_body_util::BodyExt;
use proptest::prelude::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tower::ServiceExt;

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct CreateUser {
    #[garde(length(min = 1, max = 50))]
    name: String,
}

#[derive(Serialize, JsonSchema)]
struct User {
    id: u64,
    name: String,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct UserId {
    #[garde(range(min = 1))]
    id: u64,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Paging {
    #[garde(range(min = 1))]
    page: u32,
}

#[derive(Debug, thiserror::Error, Problem)]
enum UserError {
    #[error("{email} is taken")]
    #[problem(type = "email-taken", status = 409, title = "Email already registered")]
    EmailTaken { email: String },
    #[error("no such user")]
    #[problem(type = "user-not-found", status = 404, title = "User not found")]
    NotFound,
}

async fn create_user(
    State(prefix): State<String>,
    Valid(Json(input)): Valid<Json<CreateUser>>,
) -> Result<(StatusCode, Json<User>), UserError> {
    Ok((
        StatusCode::CREATED,
        Json(User {
            id: 1,
            name: format!("{prefix}{}", input.name),
        }),
    ))
}

async fn get_user(Valid(Path(id)): Valid<Path<UserId>>) -> Result<Json<User>, UserError> {
    if id.id == 1 {
        Ok(Json(User {
            id: 1,
            name: "Ann".into(),
        }))
    } else {
        Err(UserError::NotFound)
    }
}

async fn list_users(Valid(Query(_paging)): Valid<Query<Paging>>) -> Json<Vec<User>> {
    Json(Vec::new())
}

async fn health() -> &'static str {
    "ok"
}

fn app() -> ContractRouter<String> {
    ContractRouter::new()
        .route("/users", routing::post(create_user).get(list_users))
        .route("/users/{id}", routing::get(get_user))
        .route_untracked("/health", axum_get(health))
}

#[test]
fn cr1_the_contract_lists_operations_sorted_with_their_problem_types() {
    let (_, contract) = app().split().unwrap();
    let ops: Vec<(&str, &str, &Vec<String>)> = contract
        .operations
        .iter()
        .map(|o| (o.method.as_str(), o.path.as_str(), &o.problems))
        .collect();
    assert_eq!(
        ops,
        [
            ("GET", "/users", &vec!["validation-failed".to_owned()]),
            (
                "POST",
                "/users",
                &vec![
                    "email-taken".to_owned(),
                    "malformed-request".to_owned(),
                    "payload-too-large".to_owned(),
                    "unsupported-media-type".to_owned(),
                    "user-not-found".to_owned(),
                    "validation-failed".to_owned(),
                ]
            ),
            (
                "GET",
                "/users/{id}",
                &vec![
                    "email-taken".to_owned(),
                    "server-misconfigured".to_owned(),
                    "user-not-found".to_owned(),
                    "validation-failed".to_owned(),
                ]
            ),
        ]
    );
}

#[test]
fn cr2_bodies_and_parameters_reference_named_schemas() {
    let (_, contract) = app().split().unwrap();
    let post = &contract.operations[1];
    let body = post.body.as_ref().unwrap();
    assert_eq!(body.content_type, "application/json");
    assert_eq!(
        body.schema,
        json!({ "$ref": "#/components/schemas/CreateUser" })
    );
    let response = post.response.as_ref().unwrap();
    assert_eq!(
        response.schema,
        json!({ "$ref": "#/components/schemas/User" })
    );

    assert_eq!(
        contract.operations[0].query,
        Some(json!({ "$ref": "#/components/schemas/Paging" }))
    );
    assert_eq!(
        contract.operations[2].path_params,
        Some(json!({ "$ref": "#/components/schemas/UserId" }))
    );
    assert!(contract.operations[2].body.is_none());

    let create_user = &contract.schemas["CreateUser"];
    assert_eq!(create_user["properties"]["name"]["minLength"], 1);
    assert_eq!(create_user["properties"]["name"]["maxLength"], 50);
    assert_eq!(
        contract.schemas.keys().collect::<Vec<_>>(),
        ["CreateUser", "FieldError", "Paging", "User", "UserId"]
    );
}

#[test]
fn cr3_problem_entries_are_unique_sorted_and_carry_their_schema() {
    let (_, contract) = app().split().unwrap();
    let types: Vec<(&str, u16)> = contract
        .problems
        .iter()
        .map(|p| (p.type_uri.as_str(), p.status))
        .collect();
    assert_eq!(
        types,
        [
            ("email-taken", 409),
            ("malformed-request", 400),
            ("payload-too-large", 413),
            ("server-misconfigured", 500),
            ("unsupported-media-type", 415),
            ("user-not-found", 404),
            ("validation-failed", 422),
        ]
    );
    let email_taken = &contract.problems[0];
    assert_eq!(email_taken.title, "Email already registered");
    assert_eq!(
        email_taken.schema["properties"]["type"],
        json!({ "type": "string", "const": "email-taken" })
    );
    assert_eq!(email_taken.schema["properties"]["email"]["type"], "string");
    let validation = &contract.problems[6];
    assert_eq!(
        validation.schema["properties"]["errors"]["items"],
        json!({ "$ref": "#/components/schemas/FieldError" })
    );
}

#[tokio::test]
async fn cr4_the_router_serves_tracked_and_untracked_routes() {
    let (router, _) = app().split().unwrap();
    let router = router.with_state("Dr. ".to_owned());

    let request = Request::post("/users")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"name":"Ann"}"#))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["name"], "Dr. Ann");

    let request = Request::get("/users/2").body(Body::empty()).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let request = Request::get("/health").body(Body::empty()).unwrap();
    assert_eq!(
        router.oneshot(request).await.unwrap().status(),
        StatusCode::OK
    );
}

#[test]
fn cr5_two_declarations_of_one_type_that_disagree_are_rejected() {
    #[derive(Debug, thiserror::Error, Problem)]
    enum Other {
        #[error("taken")]
        #[problem(type = "email-taken", status = 422, title = "Email already registered")]
        Taken,
    }
    async fn other() -> Result<(), Other> {
        Ok(())
    }

    let error = ContractRouter::<String>::new()
        .route("/a", routing::get(get_user))
        .route("/b", routing::put(other))
        .split()
        .unwrap_err();
    assert_eq!(error.first.type_uri, "email-taken");
    assert_eq!(error.first.status, 409);
    assert_eq!(error.second.status, 422);
    assert_eq!(
        error.to_string(),
        "problem type email-taken is declared as 409 \"Email already registered\" and as 422 \"Email already registered\""
    );
}

#[test]
fn cr5b_one_type_with_different_members_or_masking_is_rejected() {
    #[derive(Debug, thiserror::Error, Problem)]
    enum A {
        #[error("a")]
        #[problem(type = "dup", status = 409, title = "Dup")]
        Dup { a: String },
        #[error("a")]
        #[problem(type = "boom", status = 500, title = "Boom")]
        Boom { secret: String },
    }
    #[derive(Debug, thiserror::Error, Problem)]
    enum B {
        #[error("b")]
        #[problem(type = "dup", status = 409, title = "Dup")]
        Dup { b: u32 },
    }
    #[derive(Debug, thiserror::Error, Problem)]
    enum C {
        #[error("c")]
        #[problem(type = "boom", status = 500, title = "Boom", expose)]
        Boom { secret: String },
    }
    async fn a() -> Result<(), A> {
        Ok(())
    }
    async fn b() -> Result<(), B> {
        Ok(())
    }
    async fn c() -> Result<(), C> {
        Ok(())
    }

    let members = ContractRouter::<()>::new()
        .route("/a", routing::get(a))
        .route("/b", routing::get(b))
        .split()
        .unwrap_err();
    assert_eq!(
        members.to_string(),
        "problem type dup is declared twice with different members"
    );
    let masking = ContractRouter::<()>::new()
        .route("/a", routing::get(a))
        .route("/c", routing::get(c))
        .split()
        .unwrap_err();
    assert_eq!(masking.first.type_uri, "boom");
}

#[test]
fn cr6_every_method_function_and_extractor_impl_records_its_part() {
    struct Custom;
    impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Custom {
        type Rejection = StatusCode;
        fn from_request_parts(
            _: &mut axum::http::request::Parts,
            _: &S,
        ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
            std::future::ready(Ok(Custom))
        }
    }
    impl ContractInput for Custom {}

    async fn plain(
        _: Custom,
        _: axum::http::HeaderMap,
        _: Option<axum::Extension<u8>>,
        _: Valid<Query<Paging>>,
        _: Valid<Json<CreateUser>>,
    ) -> String {
        String::new()
    }
    async fn form(_: Valid<axum::Form<Paging>>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    async fn path(_: Valid<Path<UserId>>) {}

    let (_, contract) = ContractRouter::<()>::new()
        .route(
            "/x",
            routing::put(plain)
                .patch(form)
                .delete(path)
                .head(path)
                .options(path),
        )
        .split()
        .unwrap();
    let methods: Vec<&str> = contract
        .operations
        .iter()
        .map(|o| o.method.as_str())
        .collect();
    assert_eq!(methods, ["DELETE", "HEAD", "OPTIONS", "PATCH", "PUT"]);
    let put = &contract.operations[4];
    assert_eq!(put.body.as_ref().unwrap().content_type, "application/json");
    assert_eq!(
        put.query,
        Some(json!({ "$ref": "#/components/schemas/Paging" }))
    );
    assert_eq!(put.response.as_ref().unwrap().content_type, "text/plain");
    assert_eq!(
        put.problems,
        [
            "malformed-request",
            "payload-too-large",
            "unsupported-media-type",
            "validation-failed"
        ]
    );
    let patch = &contract.operations[3];
    assert_eq!(
        patch.body.as_ref().unwrap().content_type,
        "application/x-www-form-urlencoded"
    );
    assert!(patch.response.is_none());
    assert_eq!(
        contract.operations[0].path_params,
        Some(json!({ "$ref": "#/components/schemas/UserId" }))
    );
}

#[test]
fn cr6b_a_form_on_get_is_query_parameters_as_the_server_reads_it() {
    async fn search(_: Valid<axum::Form<Paging>>) {}

    let (_, contract) = ContractRouter::<()>::new()
        .route("/search", routing::get(search).post(search))
        .split()
        .unwrap();
    let get = &contract.operations[0];
    assert_eq!(get.method, "GET");
    assert!(get.body.is_none());
    assert_eq!(
        get.query,
        Some(json!({ "$ref": "#/components/schemas/Paging" }))
    );
    assert_eq!(get.problems, ["validation-failed"]);
    let post = &contract.operations[1];
    assert!(post.query.is_none());
    assert_eq!(
        post.body.as_ref().unwrap().content_type,
        "application/x-www-form-urlencoded"
    );
}

#[test]
fn cr7_the_contract_serializes_without_empty_members() {
    let (_, contract) = app().split().unwrap();
    let value = serde_json::to_value(&contract).unwrap();
    let get_users = &value["operations"][0];
    assert!(get_users.get("body").is_none());
    assert!(get_users.get("path_params").is_none());
    assert_eq!(get_users["response"]["content_type"], "application/json");
    assert_eq!(value["problems"][0]["type"], "email-taken");
}

// PL5: the contract does not depend on the order routes are registered in, also when two types
// share a schema name.

mod v1 {
    #[derive(serde::Serialize, schemars::JsonSchema)]
    pub struct User {
        pub id: u64,
    }
}

mod v2 {
    #[derive(serde::Serialize, schemars::JsonSchema)]
    pub struct User {
        pub name: String,
    }
}

async fn v1_user() -> Json<v1::User> {
    Json(v1::User { id: 1 })
}

async fn v2_user() -> Json<v2::User> {
    Json(v2::User { name: "a".into() })
}

type Add = fn(ContractRouter<String>) -> ContractRouter<String>;

fn additions() -> Vec<Add> {
    vec![
        |r| r.route("/users", routing::post(create_user)),
        |r| r.route("/users/{id}", routing::get(get_user)),
        |r| r.route("/list", routing::get(list_users)),
        |r| r.route("/other/{id}", routing::delete(get_user)),
        |r| r.route_untracked("/health", axum_get(health)),
        |r| r.route("/v1/user", routing::get(v1_user)),
        |r| r.route("/v2/user", routing::get(v2_user)),
    ]
}

fn contract_json(order: &[usize]) -> String {
    let adds = additions();
    let router = order.iter().fold(ContractRouter::new(), |r, &i| adds[i](r));
    serde_json::to_string(&router.split().unwrap().1).unwrap()
}

fn pl5_holds(render: impl Fn(&[usize]) -> String, order: &[usize]) -> bool {
    render(order) == render(&[0, 1, 2, 3, 4, 5, 6])
}

fn shuffled() -> impl Strategy<Value = Vec<usize>> {
    Just((0..7).collect::<Vec<usize>>()).prop_shuffle()
}

proptest! {
    #[test]
    fn pl5_the_contract_is_independent_of_registration_order(order in shuffled()) {
        prop_assert!(pl5_holds(contract_json, &order));
    }
}

#[test]
fn pl5_calibration_catches_a_contract_kept_in_registration_order() {
    // Broken implementation: operations listed as registered.
    let as_registered = |order: &[usize]| format!("{order:?}");
    let found = proptest::test_runner::TestRunner::default()
        .run(&shuffled(), |order| {
            prop_assert!(pl5_holds(as_registered, &order));
            Ok(())
        })
        .is_err();
    assert!(found);
}

#[test]
fn cr8_wrappers_delegate_to_what_they_wrap() {
    use axum_contract::{ContractOutput, OperationSpec};

    let (_, contract) = ContractRouter::<()>::new()
        .route("/s", routing::get(|| async { "static" }))
        .split()
        .unwrap();
    assert_eq!(
        contract.operations[0]
            .response
            .as_ref()
            .unwrap()
            .content_type,
        "text/plain"
    );

    let mut spec = OperationSpec::default();
    let mut generator = schemars::SchemaGenerator::default();
    <Option<Valid<Json<CreateUser>>> as ContractInput>::describe(&mut spec, &mut generator);
    <&'static str as ContractOutput>::describe(&mut spec, &mut generator);
    let debug = format!("{spec:?}");
    assert!(debug.contains("application/json"), "{debug}");
    assert!(debug.contains("text/plain"), "{debug}");
}
