# axum-contract

**Type-safe request validation and RFC 9457 Problem Details for [axum](https://github.com/tokio-rs/axum), with every error `type` declared up front so your OpenAPI document and TypeScript client can see it.**
Unlike [axum-valid](https://crates.io/crates/axum-valid) (validation only) or [axum-problem](https://crates.io/crates/axum-problem) (error bodies only), axum-contract makes validation failures, malformed requests and your business errors one closed, machine-readable set of Problem Details.
Unlike [reflectapi](https://crates.io/crates/reflectapi), it keeps your REST routes and plain axum handlers: adopt it one handler at a time.

> **Status: under construction.** Phase 1 is being built and nothing is on crates.io yet. The API below is the approved design; sections land as their pull requests merge.

## Install

```toml
[dependencies]
axum-contract = { version = "0.1", features = ["garde"] } # or "validator"
garde = { version = "0.23", features = ["derive", "email"] }
schemars = "1"
serde = { version = "1", features = ["derive"] }
```

| Feature | Enables |
|---|---|
| `garde` | `axum_contract::garde::Valid` |
| `validator` | `axum_contract::validator::Valid` |
| `utoipa` | `Contract::to_utoipa` for [utoipa](https://crates.io/crates/utoipa) 6 |
| `tracing` | logs the hidden detail of masked 5xx problems |

Features are additive: `garde` and `validator` can be on together.

## Quick start

```rust,no_run
use axum::Json;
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
    #[error("{email} is already registered")] // Display becomes `detail`
    #[problem(type = "email-taken", status = 409, title = "Email already registered")]
    EmailTaken { email: String },             // named fields become extension members
    #[error("database error")]
    #[problem(type = "internal", status = 500, title = "Internal error")]
    Internal(#[source] std::io::Error),       // 5xx: detail and extensions are masked
}

async fn create_user(
    Valid(Json(input)): Valid<Json<CreateUser>>,
) -> Result<Json<User>, CreateUserError> {
    Ok(Json(User { id: 1, name: input.name }))
}

#[tokio::main]
async fn main() {
    // Relative problem types such as "email-taken" resolve against this base.
    axum_contract::set_problem_base("https://api.example.com/problems/").unwrap();
    let (app, contract) = ContractRouter::new()
        .route("/users", routing::post(create_user))
        .split()
        .expect("problem types agree");
    std::fs::write("contract.json", serde_json::to_string_pretty(&contract).unwrap()).unwrap();
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
```

A body that fails validation:

```http
HTTP/1.1 422 Unprocessable Content
Content-Type: application/problem+json

{
  "type": "https://api.example.com/problems/validation-failed",
  "title": "Request validation failed",
  "status": 422,
  "errors": [
    { "pointer": "#/name", "detail": "length is lower than 1" },
    { "pointer": "#/email", "detail": "not a valid email address" }
  ]
}
```

A body that is not JSON gets the same shape (`type: .../malformed-request`, 400), and so does a missing content type (`.../unsupported-media-type`, 415). Your handler never sees a plain-text axum rejection.

## Concepts

### `Valid<E>`

`Valid` wraps an axum extractor, runs it, then validates the result.

| Extractor | Failure → problem `type` | Status |
|---|---|---|
| `Valid<Json<T>>` | JSON syntax error, trailing characters, unreadable body → `malformed-request` | 400 |
| | missing or wrong `Content-Type` (`application/json` or `application/*+json`) → `unsupported-media-type` | 415 |
| | body over the `DefaultBodyLimit` → `payload-too-large` | 413 |
| | wrong field type, missing field → `validation-failed` (one entry, with `pointer`) | 422 |
| | rule violation → `validation-failed` (one entry per failed rule) | 422 |
| `Valid<Query<T>>` | parse error or rule violation → `validation-failed` (entries carry `parameter`) | 422 |
| `Valid<Form<T>>` | as `Query` (GET/HEAD read the query string); other methods need `application/x-www-form-urlencoded` (415) | 422 |
| `Valid<Path<T>>` | parse error or rule violation → `validation-failed` (entries carry `parameter`) | 422 |
| | the route cannot supply `T` (wrong tuple length) → `server-misconfigured`, masked | 500 |

Each `errors` entry has `pointer` (a JSON Pointer into the body, as a URI fragment: `#/items/0/name`) or `parameter` (a query, form or path parameter name), plus `detail`. A rule over a whole query or form, such as validator's `#[validate(schema(...))]`, has neither. `axum_contract::validator::Valid` adds `code` (the validator rule, such as `length`); garde reports no rule code. Entries from validator are sorted by location.

Locations use the keys the client sent. garde and validator report Rust field names, so each name is matched against the request: a key that differs only in case, `_` or `-` (`#[serde(rename_all = "camelCase")]`) is used, and a `#[serde(flatten)]` field is skipped. A field renamed to an unrelated name keeps its Rust name; with garde, add `#[garde(rename = "...")]`. A type error inside a flattened field or an internally tagged enum points at the nearest object serde can see.

`axum_contract::garde::Valid` uses `garde::Validate` with `Context = ()`; `axum_contract::validator::Valid` uses `validator::Validate`. The built-in problem types are listed in `axum_contract::BuiltIn::PROBLEM_TYPES`.

### `#[derive(Problem)]`

Derive it on your error enum and the enum:

- implements `IntoResponse` (status, `application/problem+json`, body),
- implements `JsonSchema` as a `oneOf`, one branch per variant, with `type` as a `const`,
- lists its problem types at compile time: `CreateUserError::PROBLEM_TYPES`.

`Display` becomes `detail`. Named fields become extension members (they need `Serialize` and `JsonSchema`), except fields marked `#[problem(skip)]`, `#[source]` or `#[from]`. Standard members always win over an extension with the same name (RFC 9457 §3.1).

A `type` without a URI scheme, such as `email-taken`, is resolved (RFC 3986) against the base set once with `set_problem_base`, such as `https://api.example.com/problems/`. A `type` with a scheme (`https://...`, `urn:...`) is used as is. Call `set_problem_base` at startup: the first contract or problem response fixes the base, so the contract and the responses always agree. `about:blank` names no problem type, so the derive refuses it.

### 5xx masking

For any status ≥ 500, the response keeps `type`, `title` and `status`, and drops `detail` and every extension member. This holds wherever a `ProblemDetails` is serialized, `Json(problem)` included. With the `tracing` feature the original error is logged at `error` level. Opt out per variant with `#[problem(expose)]`.

### `Problem` without a derive

`axum_contract::ProblemDetails` is the plain value type (`type`, `title`, `status`, `detail`, `instance`, extensions). Implement `IntoProblem` for an error type of yours, and `?` turns it into a `ProblemDetails`:

```rust
# use axum::{Json, extract::Path, http::StatusCode};
# use axum_contract::{IntoProblem, ProblemDetails};
# #[derive(serde::Serialize)]
# struct User { id: u64 }
# fn load_user(id: u64) -> Result<User, UserNotFound> { Err(UserNotFound(id)) }
struct UserNotFound(u64);

impl IntoProblem for UserNotFound {
    fn into_problem(self) -> ProblemDetails {
        ProblemDetails::new(StatusCode::NOT_FOUND)
            .with_type("https://api.example.com/problems/user-not-found")
            .with_detail(format!("user {} not found", self.0))
    }
}

async fn get_user(Path(id): Path<u64>) -> Result<Json<User>, ProblemDetails> {
    Ok(Json(load_user(id)?)) // load_user returns Result<User, UserNotFound>
}
```

A `ProblemDetails` built at run time has no `type` a contract can list, so `ContractRouter` refuses handlers that return one. Add them with `route_untracked`, or derive `Problem`.

### `ContractRouter` and `contract.json`

`ContractRouter` is a thin wrapper around `axum::Router`. Route with `axum_contract::routing::{get, post, put, patch, delete, head, options}` instead of axum's, and `split()` gives back the plain `Router` plus a `Contract`:

- every operation: method, path, request body, query and path parameter schemas, success body, and the `type` of every problem it can answer with (from `Valid` and from the error types it returns);
- every problem type once, with its status, title and response schema;
- every named schema, referenced as `#/components/schemas/<name>`.

The output is deterministic: sorted, and independent of the order routes are added in, so `contract.json` diffs cleanly in review. `split()` fails when two error types declare one `type` with a different status, title or members. Routes added with `route_untracked` (health checks, static files) stay out of the contract.

Handlers must name their types, and a tracked route compiles only when the contract can describe every answer it gives:

- An extractor needs `ContractInput`. `Valid<Json<T>>`, `Valid<Query<T>>`, `Valid<Path<T>>` and `Valid<Form<T>>` implement it, as do `State`, `Extension`, `HeaderMap` and the other extractors that cannot fail on client input. axum's plain `Json`, `Query`, `Path` and `Form` do not: they reject with plain text that no contract lists. Add `impl ContractInput for MyExtractor {}` for your own extractors. A `Valid<Form<T>>` on GET is recorded as query parameters, which is what it reads.
- The return type needs `ContractOutput`: `Json<T>`, `String`, `StatusCode`, `(StatusCode, T)`, any `#[derive(Problem)]` enum, and `Result<T, E>` where `E` is such an enum. `impl IntoResponse` return types cannot be described.

Each derived error also lists its problem types at compile time:

```rust
use axum_contract::ProblemCatalog;
# #[derive(Debug, thiserror::Error, axum_contract::Problem)]
# enum CreateUserError {
#     #[error("{email} is already registered")]
#     #[problem(type = "email-taken", status = 409, title = "Email already registered")]
#     EmailTaken { email: String },
# }

for problem in CreateUserError::PROBLEM_TYPES {
    println!("{} {} {}", problem.status, problem.type_ref, problem.title);
}
```

## OpenAPI

axum-contract has no OpenAPI engine of its own. Schemas come from [schemars](https://crates.io/crates/schemars) 1.x, which reads `#[garde(...)]` and `#[validate(...)]` rules (`length`, `range`, `email`, `url`, `pattern`) into JSON Schema keywords.

- **Plain JSON**: `contract.to_openapi("My API", "1.0.0")` returns an OpenAPI 3.1 document as a `serde_json::Value`, with every schema exactly as in `contract.json`. Each path template name (`{id}`, `{*rest}`) becomes a required path parameter. Each problem status gets an `application/problem+json` response whose schema is a `oneOf` over that status's problem types, with `type` as a constant, so OpenAPI TypeScript generators such as openapi-typescript produce a union you can `switch` on.
- **utoipa** (6.x, feature `utoipa`): `contract.to_utoipa("My API", "1.0.0")` returns the same document as a `utoipa::openapi::OpenApi` to merge with your `#[utoipa::path]` documents or serve with utoipa's UI crates. `const` becomes a one-value `enum`, which utoipa keeps. Where utoipa's model would drop part of a schema (tuple `prefixItems`, for one), `to_utoipa` returns an error naming it instead of a document that no longer matches the server; serve `to_openapi` then.
- **aide**: planned once aide 0.16 (schemars 1) is stable. Until then, `contract.json` holds every schema as plain JSON.

## Compared with

| | axum-valid | axum-problem | openapi-axum | reflectapi | **axum-contract** |
|---|---|---|---|---|---|
| Validation extractor (garde / validator) | ✅ | – | schema-based | – | ✅ |
| RFC 9457 Problem Details | – | ✅ | – | – | ✅ |
| Deserialization errors as Problem Details | – | – | – | – | ✅ |
| Error `type`s as a closed, listed set | – | – | per status | per route (RPC) | ✅ |
| Works with plain REST axum routes | ✅ | ✅ | ✅ | RPC-style | ✅ |
| Typed TS errors you can `switch` on `type` | – | – | – | ✅ (own client) | Phase 2 |
| Zod / Valibot schemas from garde / validator rules | – | – | – | – | Phase 2 |

## Roadmap

**Phase 1 (in progress):** `Valid<E>` for Json / Query / Path / Form on garde and validator, `#[derive(Problem)]`, 5xx masking, the problem catalog, `ContractRouter` and `contract.json`, the OpenAPI export (plain and utoipa).

**Phase 2:**

1. **Error contracts in TypeScript.** Generate a discriminated union per endpoint from the catalog, so `switch (error.type)` is exhaustive and type-checked. Works through any OpenAPI → TS generator (the `oneOf` + `const` shape already produces a union in openapi-typescript), plus a small typed fetch wrapper.
2. **Zod and Valibot from your Rust rules.** Emit zod 4 and/or valibot 1 schemas from the same contract, so the frontend form uses the rules your handler enforces. Generated by `cargo test`, checked by `tsc` (`satisfies`); a stale file fails CI.
3. **Contract tests.** Generate boundary values from each schema (`minLength - 1`, `maximum + 1`, bad formats) and assert in `cargo test` that the handler answers with a declared problem type.
4. **Breaking-change check.** Fail CI when the OpenAPI document or the problem catalog changes incompatibly, including "a new problem type was added to an endpoint", which breaks exhaustive client `switch`es.
5. **Cloudflare Workers adapter** (workers-rs, no `Send`).

## MSRV and versioning

Rust 1.88 (edition 2024), axum 0.8. Pre-1.0: breaking changes bump the minor version.

## License

MIT OR Apache-2.0
