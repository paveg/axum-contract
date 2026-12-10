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

/// Read and written differently: the read side keeps `Order`, the send side gets `OrderOutput`.
#[derive(Deserialize, Serialize, JsonSchema, garde::Validate)]
struct Order {
    #[garde(skip)]
    #[serde(rename(serialize = "total_cents"))]
    total: u64,
    #[garde(skip)]
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    warnings: Vec<String>,
    #[garde(skip)]
    #[serde(skip_serializing, default)]
    internal: String,
    #[garde(skip)]
    ratio: f64,
}

/// Holds an `Order`, read and written the same way itself.
#[derive(Deserialize, Serialize, JsonSchema, garde::Validate)]
struct Basket {
    #[garde(dive)]
    order: Order,
}

/// Refers to `Order` only from inside lists: `Option` (an `anyOf`) and a tuple.
#[derive(Serialize, JsonSchema)]
struct Wrapper {
    maybe: Option<Order>,
    pair: (f64, u8),
    #[schemars(schema_with = "plain_number")]
    plain: u32,
}

/// A number with no float format: never `null`.
fn plain_number(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({ "type": "number" })
}

async fn wrapped() -> Json<Wrapper> {
    Json(Wrapper {
        maybe: None,
        pair: (0.0, 0),
        plain: 0,
    })
}

/// Read and written the same way itself, but holds an `Order` only inside a list (a tuple's
/// `prefixItems`).
#[derive(Deserialize, Serialize, JsonSchema, garde::Validate)]
struct Holder {
    #[garde(skip)]
    pair: (Order, u8),
}

async fn echo_holder(Valid(Json(h)): Valid<Json<Holder>>) -> Json<Holder> {
    Json(h)
}

async fn echo_basket(Valid(Json(b)): Valid<Json<Basket>>) -> Json<Basket> {
    Json(b)
}

#[derive(Debug, thiserror::Error, Problem)]
enum RatioError {
    #[error("bad ratio")]
    #[problem(type = "bad-ratio", status = 409, title = "Bad ratio")]
    Bad { ratio: f64 },
}

async fn ratio() -> Result<Json<Order>, RatioError> {
    Err(RatioError::Bad { ratio: f64::NAN })
}

/// CR9: responses and problems are described as the server writes them (serde's serialize
/// side), bodies as it reads them; a type that differs gets a second, `Output` schema, and so
/// does every type that holds one. A float the server writes may be `null` (NaN, infinity).
#[test]
#[allow(clippy::too_many_lines)] // one router, checked schema by schema
fn cr9_responses_and_problems_use_the_send_side() {
    let (_, contract) = ContractRouter::<()>::new()
        .route("/baskets", routing::post(echo_basket))
        .route("/ratio", routing::get(ratio))
        .route("/wrapped", routing::get(wrapped))
        .route("/holders", routing::post(echo_holder))
        .split()
        .unwrap();
    let names: Vec<&str> = contract.schemas.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "Basket",
            "BasketOutput",
            "FieldError",
            "Holder",
            "HolderOutput",
            "Order",
            "OrderOutput",
            "Wrapper"
        ]
    );
    assert_eq!(
        contract.schemas["HolderOutput"]["properties"]["pair"]["prefixItems"][0]["$ref"],
        "#/components/schemas/OrderOutput"
    );
    assert_eq!(
        contract.schemas["Holder"]["properties"]["pair"]["prefixItems"][0]["$ref"],
        "#/components/schemas/Order"
    );
    let wrapper = &contract.schemas["Wrapper"]["properties"];
    assert_eq!(
        wrapper["maybe"]["anyOf"][0]["$ref"],
        "#/components/schemas/OrderOutput"
    );
    assert_eq!(
        wrapper["pair"]["prefixItems"][0]["type"],
        json!(["number", "null"])
    );
    assert_eq!(wrapper["plain"]["type"], "number");
    let read = &contract.schemas["Order"];
    assert_eq!(
        read["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["internal", "ratio", "total", "warnings"]
    );
    assert_eq!(read["properties"]["ratio"]["type"], "number");
    let sent = &contract.schemas["OrderOutput"];
    assert_eq!(
        sent["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["ratio", "total_cents", "warnings"]
    );
    assert_eq!(sent["required"], json!(["total_cents", "ratio"]));
    assert_eq!(
        sent["properties"]["ratio"]["type"],
        json!(["number", "null"])
    );
    assert_eq!(
        contract.schemas["BasketOutput"]["properties"]["order"]["$ref"],
        "#/components/schemas/OrderOutput"
    );
    assert_eq!(
        contract.schemas["Basket"]["properties"]["order"]["$ref"],
        "#/components/schemas/Order"
    );
    let basket = &contract.operations[0];
    assert_eq!(
        basket.body.as_ref().unwrap().schema["$ref"],
        "#/components/schemas/Basket"
    );
    assert_eq!(
        basket.response.as_ref().unwrap().schema["$ref"],
        "#/components/schemas/BasketOutput"
    );
    let ratio = contract
        .operations
        .iter()
        .find(|o| o.path == "/ratio")
        .unwrap();
    assert_eq!(
        ratio.response.as_ref().unwrap().schema["$ref"],
        "#/components/schemas/OrderOutput"
    );
    let problem = contract
        .problems
        .iter()
        .find(|p| p.type_uri.ends_with("bad-ratio"))
        .unwrap();
    assert_eq!(
        problem.schema["properties"]["ratio"]["type"],
        json!(["number", "null"])
    );
    // A type written as it is read keeps one schema.
    let (_, plain) = ContractRouter::<String>::new()
        .route("/users", routing::post(create_user))
        .split()
        .unwrap();
    assert!(
        plain.schemas.keys().all(|name| !name.ends_with("Output")),
        "{:?}",
        plain.schemas.keys()
    );
}

/// CR10: a free `Output` name is found when `<Name>Output` is taken.
#[test]
fn cr10_output_names_skip_taken_ones() {
    use axum_contract::__private::merge_definitions;
    let map = |pairs: &[(&str, Value)]| -> serde_json::Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    };
    let input = map(&[
        ("A", json!(1)),
        ("AOutput", json!(2)),
        ("AOutput2", json!(3)),
    ]);
    let output = map(&[("A", json!(4))]);
    let (schemas, renames) = merge_definitions(input, output);
    assert_eq!(renames["A"], "AOutput3");
    assert_eq!(schemas["AOutput3"], json!(4));
    assert_eq!(schemas["AOutput"], json!(2));
}

// PL13: merging the read-side and send-side schema sets loses nothing: every schema, with its
// references followed, reads the same through the merged set (under its new name, if renamed)
// as through the set it came from.

type Defs = serde_json::Map<String, Value>;

/// Naive model: `schema` with every reference replaced by the schema it names, `depth` deep.
fn expand(schema: &Value, defs: &Defs, depth: usize) -> Value {
    match schema {
        Value::Object(object) => {
            if let Some(name) = object
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/components/schemas/"))
            {
                return match (depth, defs.get(name)) {
                    (0, _) | (_, None) => json!("…"),
                    (_, Some(target)) => expand(target, defs, depth - 1),
                };
            }
            Value::Object(
                object
                    .iter()
                    .map(|(k, v)| (k.clone(), expand(v, defs, depth)))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

fn defs() -> impl Strategy<Value = Defs> {
    let schema = (
        0..2u8,
        proptest::option::of(prop::sample::select(vec!["A", "B", "C", "AOutput"])),
    )
        .prop_map(|(k, r)| match r {
            Some(r) => json!({ "k": k, "r": { "$ref": format!("#/components/schemas/{r}") } }),
            None => json!({ "k": k }),
        });
    // A generator's set is closed: each reference names a schema in it.
    prop::collection::btree_map(
        prop::sample::select(vec!["A", "B", "C", "AOutput"]),
        schema,
        0..4,
    )
    .prop_map(|m| {
        let names: Vec<String> = m.keys().map(|k| (*k).to_owned()).collect();
        m.into_iter()
            .map(|(k, mut v)| {
                let dangling = v["r"]["$ref"]
                    .as_str()
                    .is_some_and(|r| !names.iter().any(|n| r.ends_with(&format!("/{n}"))));
                if dangling {
                    v.as_object_mut().unwrap().remove("r");
                }
                (k.to_owned(), v)
            })
            .collect()
    })
}

type Merge = fn(
    Defs,
    Defs,
) -> (
    std::collections::BTreeMap<String, Value>,
    std::collections::BTreeMap<String, String>,
);

fn pl13_holds(merge: Merge, input: &Defs, output: &Defs) -> bool {
    let (schemas, renames) = merge(input.clone(), output.clone());
    let merged: Defs = schemas.into_iter().collect();
    let r = |name: &str| json!({ "$ref": format!("#/components/schemas/{name}") });
    let same = |name: &str, new: &str, from: &Defs| {
        expand(&r(name), from, 4) == expand(&r(new), &merged, 4)
    };
    input.keys().all(|name| same(name, name, input))
        && output
            .keys()
            .all(|name| same(name, renames.get(name).map_or(name, String::as_str), output))
}

proptest! {
    #[test]
    fn pl13_merged_schemas_read_as_their_sources(input in defs(), output in defs()) {
        prop_assert!(pl13_holds(axum_contract::__private::merge_definitions, &input, &output));
    }
}

#[test]
fn pl13_calibration_catches_a_merge_that_does_not_follow_references() {
    // Broken implementation: only a schema that differs itself is renamed, so one that holds
    // it still points at the read side's version.
    let shallow: Merge = |input, output| {
        let renames: std::collections::BTreeMap<String, String> = output
            .iter()
            .filter(|(k, v)| input.get(*k).is_some_and(|i| i != *v))
            .map(|(k, _)| (k.clone(), format!("{k}Output9")))
            .collect();
        let mut schemas: std::collections::BTreeMap<String, Value> = input.into_iter().collect();
        for (k, v) in output {
            schemas.insert(renames.get(&k).cloned().unwrap_or(k), v);
        }
        (schemas, renames)
    };
    let found = proptest::test_runner::TestRunner::default()
        .run(&(defs(), defs()), |(input, output)| {
            prop_assert!(pl13_holds(shallow, &input, &output));
            Ok(())
        })
        .is_err();
    assert!(found);
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct Filter {
    #[garde(length(min = 1))]
    q: String,
    #[garde(range(max = 50))]
    page: Option<u32>,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct OrgPath {
    #[garde(range(min = 1))]
    org: u32,
}

#[derive(Deserialize, JsonSchema, garde::Validate)]
struct MemberPath {
    #[garde(range(min = 1))]
    user: u32,
}

#[tokio::test]
async fn cr11_two_extractors_of_one_kind_both_reach_the_contract() {
    async fn list(_: Valid<Query<Paging>>, _: Valid<Query<Filter>>) {}
    async fn member(_: Valid<Path<OrgPath>>, _: Valid<Path<MemberPath>>) {}

    let (router, contract) = ContractRouter::<()>::new()
        .route("/items", routing::get(list))
        .route("/orgs/{org}/users/{user}", routing::get(member))
        .split()
        .unwrap();
    let page = &contract.schemas["Paging"]["properties"]["page"];
    let filter_page = &contract.schemas["Filter"]["properties"]["page"];
    assert_eq!(
        contract.operations[0].query,
        Some(json!({
            "type": "object",
            "properties": {
                "page": { "allOf": [page, filter_page] },
                "q": contract.schemas["Filter"]["properties"]["q"],
            },
            "required": ["page", "q"],
        }))
    );
    assert_eq!(
        contract.operations[1].path_params,
        Some(json!({
            "type": "object",
            "properties": {
                "org": contract.schemas["OrgPath"]["properties"]["org"],
                "user": contract.schemas["MemberPath"]["properties"]["user"],
            },
            "required": ["org", "user"],
        }))
    );
    for (uri, status) in [
        ("/items?page=2&q=x", StatusCode::OK),
        ("/items?page=2", StatusCode::UNPROCESSABLE_ENTITY),
        ("/orgs/1/users/2", StatusCode::OK),
        ("/orgs/1/users/0", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), status, "{uri}");
    }
}

#[test]
fn cr11b_parameters_that_are_not_plain_objects_are_joined_with_all_of() {
    #[derive(Deserialize, JsonSchema, garde::Validate)]
    #[serde(untagged)]
    enum Either {
        Id(#[garde(skip)] UserIdOnly),
    }
    #[derive(Deserialize, JsonSchema)]
    struct UserIdOnly {
        id: u64,
    }
    async fn list(_: Valid<Query<Paging>>, _: Valid<Query<Either>>) {}

    let (_, contract) = ContractRouter::<()>::new()
        .route("/items", routing::get(list))
        .split()
        .unwrap();
    assert_eq!(
        contract.operations[0].query,
        Some(json!({ "allOf": [
            { "$ref": "#/components/schemas/Paging" },
            { "$ref": "#/components/schemas/Either" },
        ] }))
    );
}
