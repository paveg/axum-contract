<div align="center">

# axum-contract

**Typed validation errors and RFC 9457 Problem Details for [axum](https://github.com/tokio-rs/axum),<br>
with every error `type` listed in a contract your OpenAPI document and TypeScript client can read.**

[![crates.io](https://img.shields.io/crates/v/axum-contract.svg)](https://crates.io/crates/axum-contract)
[![docs.rs](https://img.shields.io/docsrs/axum-contract)](https://docs.rs/axum-contract)
[![CI](https://github.com/paveg/axum-contract/actions/workflows/ci.yml/badge.svg)](https://github.com/paveg/axum-contract/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-orange.svg)](#msrv-and-versioning)
[![License](https://img.shields.io/crates/l/axum-contract.svg)](#license)
[![Live demo](https://img.shields.io/badge/demo-run_it_in_your_browser-2f5bd3)](https://paveg.github.io/axum-contract/)

</div>

```http
HTTP/1.1 422 Unprocessable Content
Content-Type: application/problem+json

{
  "type": "https://api.example.com/problems/validation-failed",
  "title": "Request validation failed",
  "status": 422,
  "detail": "2 field(s) failed validation",
  "errors": [
    { "pointer": "#/email", "detail": "not a valid email: value is missing `@`" },
    { "pointer": "#/name", "detail": "length is lower than 1" }
  ]
}
```

Every failure a route can give, from a malformed body to your own business errors, comes back as
Problem Details like this, and every `type` it can answer with is listed in `contract.json`.

## Try it in your browser

The [live demo](https://paveg.github.io/axum-contract/) runs the [quick start](#quick-start)
compiled to WebAssembly. The page hands each request to axum's `Router` inside the tab, so the 422,
409 and 200 you see come from axum-contract itself, with no server behind them. Its source is in
[`demo/`](https://github.com/paveg/axum-contract/tree/main/demo).

[![The live demo answering an invalid request with a 422 problem](https://raw.githubusercontent.com/paveg/axum-contract/main/docs/assets/demo.png)](https://paveg.github.io/axum-contract/)

## Features

- ✅ **One error shape.** Validation failures, malformed JSON, wrong content types and your own
  errors all answer with `application/problem+json`. Handlers never leak a plain-text rejection.
- 🛡️ **garde or validator.** `Valid<Json<T>>`, `Valid<Query<T>>`, `Valid<Path<T>>` and
  `Valid<Form<T>>` run your existing rules; each error points at the key the client sent.
- 🏷️ **`#[derive(Problem)]`.** Turn an error enum into problem types: `Display` becomes `detail`,
  named fields become extension members.
- 🔒 **5xx masking.** Server errors keep `type`, `title` and `status`, and drop everything else.
- 📜 **A contract you can diff.** `ContractRouter` records every route's inputs, success body and
  problem types into a deterministic `contract.json`.
- 📘 **OpenAPI 3.1.** Export the contract as plain JSON or as a utoipa document; problem
  responses become a `oneOf` that openapi-typescript turns into a union you can `switch` on.
- 🧩 **TypeScript from the contract.** `axum-contract-codegen` writes the types, one union of
  problems per route that `switch (problem.type)` checks exhaustively, and a small typed `fetch`
  client, from a `cargo test` that fails when the files go stale.
- ✅ **Zod and Valibot from your Rust rules.** Opt in to zod 4 and/or valibot 1 schemas that accept
  exactly what the handler accepts, checked against the types with `satisfies` and held to the
  server's verdicts by a differential test.
- 🔁 **TanStack Query.** Opt in to `query.ts`: `queryOptions` and `mutationOptions` for every
  route, with the route's problem union as the typed `error`.
- 🚧 **Breaking changes caught.** Regenerating refuses a contract that breaks clients of the old
  one (a new required field, a tighter rule, a problem type added to a route) unless you allow it;
  point it at main's `contract.json` to check every pull request.
- 🧪 **Contract tests.** The `testing` feature sends boundary values from every schema through
  the app and fails when it accepts what the schema refuses, refuses what the schema allows, or
  answers with a problem type the route does not declare.
- 🪶 **Plain axum.** Keep your REST routes and handlers, and adopt it one handler at a time.

## Install

```sh
cargo add axum-contract --features garde   # or --features validator
cargo add garde --features derive,email
cargo add schemars
cargo add serde --features derive
cargo add --dev axum-contract-codegen   # optional: TypeScript types, client, zod / valibot
```

| Feature | Enables |
|---|---|
| `garde` | `axum_contract::garde::Valid` |
| `validator` | `axum_contract::validator::Valid` |
| `utoipa` | `Contract::to_utoipa` for [utoipa](https://crates.io/crates/utoipa) 6 |
| `tracing` | logs the hidden detail of masked 5xx problems |
| `testing` | `axum_contract::testing`: contract tests (dev-dependency use) |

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

Posting `{"name": "", "email": "x"}` to it gives the 422 at the top. A body that is not JSON gets the same shape (`malformed-request`, 400), and so does a missing
content type (`unsupported-media-type`, 415).

## Documentation

The [guide](https://github.com/paveg/axum-contract/blob/main/docs/guide.md) covers everything
in detail, and [docs.rs](https://docs.rs/axum-contract) has the API reference. For LLMs and coding
agents, [llms.txt](https://github.com/paveg/axum-contract/blob/main/llms.txt) sums up the API in one page.

- [`Valid<E>`](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#valide): what each extractor answers, and where errors point
- [`#[derive(Problem)]`](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#deriveproblem): declaring problem types and resolving them against a base URI
- [5xx masking](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#5xx-masking) and [`Problem` without a derive](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#problem-without-a-derive)
- [`ContractRouter` and `contract.json`](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#contractrouter-and-contractjson): what a tracked route must name
- [OpenAPI export](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#openapi-export): plain JSON and utoipa
- [TypeScript](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#typescript): generated types, problem unions and the typed client
- [Breaking changes](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#breaking-changes): what counts, and the CI step
- [Performance](https://github.com/paveg/axum-contract/blob/main/docs/performance.md): request-time cost next to plain axum and axum-valid, and generated bundle sizes
- [Contract tests](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#contract-tests): boundary values from the schemas, sent through the app
- [Cloudflare Workers](https://github.com/paveg/axum-contract/blob/main/docs/guide.md#cloudflare-workers): `ContractRouter` on workers-rs, without `Send`

## Compared with

| | axum-valid | axum-problem | openapi-axum | reflectapi | **axum-contract** |
|---|---|---|---|---|---|
| Validation extractor (garde / validator) | ✅ | – | schema-based | – | ✅ |
| RFC 9457 Problem Details | – | ✅ | – | – | ✅ |
| Deserialization errors as Problem Details | – | – | – | – | ✅ |
| Error `type`s as a closed, listed set | – | – | per status | per route (RPC) | ✅ |
| Works with plain REST axum routes | ✅ | ✅ | ✅ | RPC-style | ✅ |
| Typed TS errors you can `switch` on `type` | – | – | – | ✅ (own client) | ✅ |
| Zod / Valibot schemas from garde / validator rules | – | – | – | – | ✅ |

## Roadmap

Phase 1 (validation, Problem Details, `ContractRouter`, OpenAPI) shipped in 0.1. Phase 2 added
TypeScript types, per-route problem unions, the typed client, and zod / valibot schemas
(`axum-contract-codegen`), contract tests (feature `testing`), the breaking-change check, and
Cloudflare Workers support (a CI-built example on workers-rs).

## MSRV and versioning

Rust 1.88 (edition 2024), axum 0.8. Pre-1.0: breaking changes bump the minor version.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/paveg/axum-contract/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/paveg/axum-contract/blob/main/LICENSE-MIT)
at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
