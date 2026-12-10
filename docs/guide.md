# Guide

The full reference for [axum-contract](https://github.com/paveg/axum-contract): what each
extractor answers, how problem types are declared and resolved, what `ContractRouter` records,
and how the OpenAPI export works. Start with the [README](https://github.com/paveg/axum-contract#readme)
for the quick start.

## `Valid<E>`

`Valid` wraps an axum extractor, runs it, then validates the result.

| Extractor | Failure → problem `type` | Status |
|---|---|---|
| `Valid<Json<T>>` | JSON syntax error, trailing characters, unreadable body → `malformed-request` | 400 |
| | missing or wrong `Content-Type` (`application/json` or `application/*+json`) → `unsupported-media-type` | 415 |
| | body over the `DefaultBodyLimit` → `payload-too-large` | 413 |
| | wrong field type, missing field, a value the type cannot hold (an `f32` past its range, a map key that is not a number, a tuple too long) → `validation-failed` (one entry, with `pointer`) | 422 |
| | rule violation → `validation-failed` (one entry per failed rule) | 422 |
| `Valid<Query<T>>` | parse error or rule violation → `validation-failed` (entries carry `parameter`) | 422 |
| `Valid<Form<T>>` | as `Query` (GET/HEAD read the query string); other methods need `application/x-www-form-urlencoded` (415) | 422 |
| `Valid<Path<T>>` | parse error or rule violation → `validation-failed` (entries carry `parameter`) | 422 |
| | the route cannot supply `T` (wrong tuple length) → `server-misconfigured`, masked | 500 |

Each `errors` entry has `pointer` (a JSON Pointer into the body, as a URI fragment: `#/items/0/name`) or `parameter` (a query, form or path parameter name), plus `detail`. A rule over a whole query or form, such as validator's `#[validate(schema(...))]`, has neither. `axum_contract::validator::Valid` adds `code` (the validator rule, such as `length`); garde reports no rule code. Entries from validator are sorted by location.

Locations use the keys the client sent. garde and validator report Rust field names, so each name is matched against the request: a key that differs only in case, `_` or `-` (`#[serde(rename_all = "camelCase")]`) is used, and a `#[serde(flatten)]` field is skipped. A JSON body is read once more to learn which of its objects are plain structs (no flattened field): there, a field renamed to an unrelated name (`#[serde(rename = "billing")] bill_addr: Address`) is the one key under which the rest of the path is found. Elsewhere such a field keeps its Rust name; with garde, add `#[garde(rename = "...")]`. A type error inside a flattened field or an internally tagged enum points at the nearest object serde can see.

`axum_contract::garde::Valid` uses `garde::Validate` with `Context = ()`; `axum_contract::validator::Valid` uses `validator::Validate`. The built-in problem types are listed in `axum_contract::BuiltIn::PROBLEM_TYPES`.

## `#[derive(Problem)]`

Derive it on your error enum and the enum:

- implements `IntoResponse` (status, `application/problem+json`, body),
- implements `JsonSchema` as a `oneOf`, one branch per variant, with `type` as a `const`,
- lists its problem types at compile time: `CreateUserError::PROBLEM_TYPES`.

`Display` becomes `detail`. Named fields become extension members (they need `Serialize` and `JsonSchema`), except fields marked `#[problem(skip)]`, `#[source]` or `#[from]`. Standard members always win over an extension with the same name (RFC 9457 §3.1).

A `type` without a URI scheme, such as `email-taken`, is resolved (RFC 3986) against the base set once with `set_problem_base`, such as `https://api.example.com/problems/`. A `type` with a scheme (`https://...`, `urn:...`) is used as is. Call `set_problem_base` at startup: the first contract or problem response fixes the base, so the contract and the responses always agree. `about:blank` names no problem type, so the derive refuses it.

## 5xx masking

For any status ≥ 500, the response keeps `type`, `title` and `status`, and drops `detail` and every extension member. This holds wherever a `ProblemDetails` is serialized, `Json(problem)` included. With the `tracing` feature the original error is logged at `error` level. Opt out per variant with `#[problem(expose)]`.

## `Problem` without a derive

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

## `ContractRouter` and `contract.json`

`ContractRouter` is a thin wrapper around `axum::Router`. Route with `axum_contract::routing::{get, post, put, patch, delete, head, options}` instead of axum's, and `split()` gives back the plain `Router` plus a `Contract`:

- every operation: method, path, request body, query and path parameter schemas, success body, and the `type` of every problem it can answer with (from `Valid` and from the error types it returns);
- every problem type once, with its status, title and response schema;
- every named schema, referenced as `#/components/schemas/<name>`.

Request bodies, queries and path parameters are described as serde reads them, success bodies and problems as serde writes them. A type that differs between the two (`skip_serializing_if`, `skip_serializing`, `rename(serialize = "...")`) gets a second schema, `<Name>Output`, for what the server sends, and so does every type that holds one. An `f32` or `f64` the server sends may be `null`, since serde_json writes NaN and infinity that way.

The output is deterministic: sorted, and independent of the order routes are added in, so `contract.json` diffs cleanly in review. `split()` fails when two error types declare one `type` with a different status, title or members. Routes added with `route_untracked` (health checks, static files) stay out of the contract.

Handlers must name their types, and a tracked route compiles only when the contract can describe every answer it gives:

- An extractor needs `ContractInput`. `Valid<Json<T>>`, `Valid<Query<T>>`, `Valid<Path<T>>` and `Valid<Form<T>>` implement it, as do `State`, `Extension`, `HeaderMap` and the other extractors that cannot fail on client input. axum's plain `Json`, `Query`, `Path` and `Form` do not: they reject with plain text that no contract lists. Add `impl ContractInput for MyExtractor {}` for your own extractors. A `Valid<Form<T>>` on GET is recorded as query parameters, which is what it reads. Two extractors that read the query (`Valid<Query<Paging>>` and `Valid<Query<Filter>>`), or the path, are recorded as one object with the keys of both; a key both read must pass both schemas.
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

## OpenAPI export

axum-contract has no OpenAPI engine of its own. Schemas come from [schemars](https://crates.io/crates/schemars) 1.x, which reads `#[garde(...)]` and `#[validate(...)]` rules (`length`, `range`, `email`, `url`, `pattern`) into JSON Schema keywords.

- **Plain JSON**: `contract.to_openapi("My API", "1.0.0")` returns an OpenAPI 3.1 document as a `serde_json::Value`, with every schema exactly as in `contract.json`. Each path template name (`{id}`, `{*rest}`) becomes a required path parameter. Each problem status gets an `application/problem+json` response whose schema is a `oneOf` over that status's problem types, with `type` as a constant, so OpenAPI TypeScript generators such as openapi-typescript produce a union you can `switch` on.
- **utoipa** (6.x, feature `utoipa`): `contract.to_utoipa("My API", "1.0.0")` returns the same document as a `utoipa::openapi::OpenApi` to merge with your `#[utoipa::path]` documents or serve with utoipa's UI crates. `const` becomes a one-value `enum`, which utoipa keeps. Where utoipa's model would drop part of a schema (tuple `prefixItems`, for one), `to_utoipa` returns an error naming it instead of a document that no longer matches the server; serve `to_openapi` then.
- **aide**: planned once aide 0.16 (schemars 1) is stable. Until then, `contract.json` holds every schema as plain JSON.

## TypeScript

`axum-contract-codegen` turns the contract into TypeScript. Add it as a dev-dependency and
generate from a test, so CI fails when the files no longer match the server:

```rust,no_run
# fn app_contract() -> axum_contract::Contract { unimplemented!() }
use axum_contract_codegen::{Targets, check_or_write};

#[test]
fn typescript_is_fresh() {
    let contract = app_contract(); // the Contract from ContractRouter::split
    let targets = Targets::new("../web/src/api").zod(true); // and/or .valibot(true)
    check_or_write(&contract, &targets).unwrap();
}
```

`UPDATE_CONTRACT=1 cargo test` writes the files; a plain `cargo test` fails with the names of
the files that differ (line endings aside, so a CRLF checkout passes). No Node and no CLI are
needed on the Rust side. These files are written:

- `contract.json`: the contract itself, for review diffs and other tools.
- `types.ts`: one type per schema, one per problem type (`EmailTakenProblem`, named after the last
  segment of its `type`), `AnyProblem`, and `Operations`: for each route (`"POST /users"`), its
  `input` (`body`, `query`, `path`), `response` and `problem` union. No runtime dependency.
- `client.ts`: `createClient({ baseUrl, fetch?, headers? })` returns `request(operation, input)`,
  which resolves to `{ ok: true, data }` or `{ ok: false, problem }` with the route's own union,
  and rejects with an `UnexpectedResponseError` for a problem the route does not declare or a
  response that is not a problem at all, so an exhaustive `switch` stays honest. A path parameter
  of `""`, `.` or `..` (or such a segment in a `{*rest}` wildcard) rejects with a `TypeError`
  before anything is sent, since it would reach another route. Bodies go out with the content type
  the route declares; one that is not JSON, a form or `text/*` is an `ArrayBuffer` both ways.
- `zod.ts` (`.zod(true)`, zod 4.6+) and `valibot.ts` (`.valibot(true)`, valibot 1.6+): one schema
  per type and per problem type, plus `AnyProblem` as a discriminated union on `type`. Each is
  checked against `types.ts` with `satisfies`, so a schema that drifts from its type fails `tsc`.
- `query.ts` (`.tanstack_query("@tanstack/react-query")`, or another adapter on TanStack Query 5
  that exports `queryOptions` and `mutationOptions`: `@tanstack/vue-query` or `@tanstack/solid-query`
  5.108+, `@tanstack/svelte-query` 6+): `createQueries(client)` returns
  `queryOptions(operation, input)` and `mutationOptions(operation)`. A declared problem rejects
  with a `ProblemError` whose `problem` is the route's union, so TanStack Query reports it as
  `error`; `isProblemError(error)` narrows it. A route without a success body resolves to `null`
  (TanStack Query refuses `undefined`). The query key is `[operation, input]`, and `[operation]`
  alone matches every input; a route with a binary body is a mutation only, since an
  `ArrayBuffer` cannot be told apart in a key.

For other client styles (SWR, axios, one hook per route), give the [OpenAPI export](#openapi-export)
to a generator such as orval; its errors are then typed per status code, not per problem `type`.

```ts no-check
import { createClient } from "./api/client.js";

const api = createClient({ baseUrl: "https://api.example.com" });
const result = await api.request("POST /users", { body: { name: "Ada", email: "ada@example.com" } });
if (!result.ok) {
  switch (result.problem.type) {
    case "https://api.example.com/problems/email-taken":
      showError(`${result.problem.email} is taken`);
      break;
    case "https://api.example.com/problems/validation-failed":
      showFieldErrors(result.problem.errors);
      break;
    // ...one case per problem the route declares.
    default: {
      // Fails `tsc` when the route gains a problem type this switch does not handle.
      const unhandled: never = result.problem;
      throw new Error(`unhandled problem ${JSON.stringify(unhandled)}`);
    }
  }
}
```

```tsx no-check
import { useQuery } from "@tanstack/react-query";
import { createClient } from "./api/client.js";
import { createQueries, isProblemError } from "./api/query.js";

const queries = createQueries(createClient({ baseUrl: "https://api.example.com" }));

const Profile = ({ id }: { id: number }) => {
  const { data, error } = useQuery(queries.queryOptions("GET /users/{id}", { path: { id } }));
  if (isProblemError(error) && error.problem.type === "https://api.example.com/problems/user-not-found") {
    return <NotFound />;
  }
  // ...
};
```

```ts no-check
import { CreateUser } from "./api/zod.js";

const parsed = CreateUser.safeParse(formValues); // the rules the handler enforces
```

The schemas accept exactly what the server accepts. The repository's differential test (PL6)
sends a corpus of bodies at the edge of every rule through a fixture app and holds zod and
valibot to the server's verdict on each. That is why some rules are written out instead of using
the library's own check:

- **Lengths** count characters (code points), as JSON Schema's `minLength`/`maxLength` do.
  garde's plain `length(...)` counts UTF-8 bytes, so a non-ASCII string would pass the client and
  fail the server; write `#[garde(length(chars, min = 1, max = 50))]`. validator's `length`
  already counts characters.
- **E-mail** is garde's and validator's rule (the HTML living standard's syntax, a local part of
  up to 64 characters, a domain name or a bracketed IP address), not zod's or valibot's.
  Internationalized domain names (validator, or garde's `email-idna` feature) are refused by the
  client.
- **Sets** (`BTreeSet`, `HashSet`): serde drops repeated items without an error, so repeats are
  allowed and `minItems`/`maxItems` count distinct items.
- **Numbers** get their type's range even without a rule: `u8` is 0 to 255, an `f32` stops at
  its largest value. A 64-bit integer stops at the last number whose JSON text still fits
  (2^63 - 1024 for `i64`), since a JavaScript number past 2^53 is rounded; zod's `z.int()`, which
  stops at 2^53, is not used for them.
- **Patterns** are read as the `regex` crate reads them and written for JavaScript's `u` flag:
  `.` is any character but `\n` (an emoji is one character), `(?i)` and `\d` become the classes
  they stand for, `\z` and `$` are the very end, and a Unicode `\b` is spelled out. A pattern
  JavaScript cannot express (`\b{start}`, CRLF mode) is an error naming it.
- **Strings** refuse a lone UTF-16 surrogate (half of an emoji, as `slice` can leave), which
  JSON text cannot carry and the server refuses.
- **Map keys** of an integer type (`BTreeMap<u32, _>`) are checked as JSON reads them (no
  leading zeros, no `-0`), but not against the type's range, so a key past `u32::MAX` passes
  the client and fails the server.
- **Objects** refuse arrays in valibot too (its object and record schemas take them).

Rules JSON Schema cannot express (custom validators, rules across fields) are checked only by
the server.

Types follow the wire. A map with non-string keys (`HashMap<u32, _>`) is an object with string
keys, as in JSON. A `#[serde(flatten)]` map next to named fields gets an index signature that
admits the named fields' types too, which TypeScript requires. An internally tagged enum's
newtype variant keeps its tag (`Card & { kind: "card" }`). Integers wider than 53 bits (`u64`,
`i128`) are `number`, so values past `Number.MAX_SAFE_INTEGER` lose precision in `JSON.parse`;
send them as strings if they can get that large.

Generation refuses what it cannot type exactly instead of writing `unknown`: a JSON Schema
keyword outside the subset schemars produces (`not`, `if`, `$defs`, ...), a keyword for one type
without its `type` (`items` alone), a schema that is only itself (`struct A(Option<Box<A>>)`),
a list or an object in a query or form (serde_urlencoded reads neither, so the server would
reject every value), two schemas or problem types that map to one TypeScript name, or (for zod
and valibot) a string `format` other than `email`, `uri`, `url`, `uuid`, `date-time`, `date`,
`ipv4` and `ipv6`. The error names the place in `contract.json` and the fix.


## Breaking changes

`check_or_write` also refuses a contract that breaks clients of an older one. When it rewrites
the files (`UPDATE_CONTRACT=1`), it compares with the `contract.json` it is about to replace;
set a base with `Targets::base(path)` or the `CONTRACT_BASE` variable to compare with another
copy, such as the one on main, in CI too. `ALLOW_BREAKING=1` (or `.allow_breaking(true)`) lets
an intended break through. A base that does not exist or is empty is skipped, so the first run
passes. These changes break a client:

- an operation removed, or a body added to one that had none;
- a request the server no longer accepts: a new required member or query or path parameter, a
  tighter rule (`maxLength` down, `minimum` up, a new `pattern` or `format`), an enum value or a
  type dropped, a choice of a `oneOf` dropped, unknown members newly refused;
- a response the client does not expect: a member no longer always sent, a type or an enum
  value added (`null` included), a choice of a `oneOf` added, a set that may now repeat items,
  the success body removed;
- a problem type added to an operation, which breaks an exhaustive `switch`, or a problem's
  status changed;
- a media type changed, and any change to a keyword the check does not compare.

Adding an operation, an optional request member or a response member, loosening a rule, and
dropping a problem type are not breaking. `breaking_changes(&old, &new)` returns the list for
other uses.

In CI, compare with the base branch:

```yaml
- run: git show origin/main:web/src/api/contract.json > base.json || true
- run: cargo test
  env:
    CONTRACT_BASE: base.json
    # Let a pull request labelled breaking-change through.
    ALLOW_BREAKING: ${{ contains(github.event.pull_request.labels.*.name, 'breaking-change') && '1' || '0' }}
```

## Contract tests

The `testing` feature checks that the app answers the way its contract says. Give one valid
request per operation; `ContractTest` sends it, then sends it changed in one place at a time:

- each number at the edge of its range (`minimum`, `exclusiveMaximum`, a `u8`'s 255) and one step
  past it,
- each string at `minLength` and `maxLength` (the longest one in two-byte characters) and one
  character past them, and a value outside a listed `enum` or a checked `format`,
- each list at `minItems` and `maxItems` and one item past them,
- each required member left out, a member a `deny_unknown_fields` struct does not list, and a
  value of the wrong type.

It fails, listing every case, when the sample is not accepted, when a value past a rule is
accepted or answered with anything but a declared 4xx problem with the catalog's status, when a
`validation-failed` answer has no error at the changed place, or when a value on the edge is
refused as `validation-failed` or `malformed-request`: the schema promises the client more than
the validator allows (garde's plain `length` counting bytes is the usual cause). Any other
answer must be a problem the operation declares.

```toml
[dev-dependencies]
axum-contract = { version = "0.1", features = ["garde", "testing"] }
tokio = { version = "1", features = ["macros", "rt"] }
```

```rust,no_run
# fn app() -> axum_contract::ContractRouter { axum_contract::ContractRouter::new() }
use axum_contract::testing::{ContractTest, Sample};
use serde_json::json;

#[tokio::test]
async fn the_app_keeps_its_contract() {
    let (router, contract) = app().split().unwrap();
    ContractTest::new(router, contract)
        .sample("POST /users", Sample::new().body(json!({ "name": "Ann" })))
        .sample(
            "GET /users/{id}",
            Sample::new().path(json!({ "id": 1 })).query(json!({ "fields": "name" })),
        )
        .run()
        .await
        .unwrap();
}
```

Every operation with a body, path parameters or a required query parameter needs a sample, and
a sample for an operation the contract does not have is a failure too, so the test keeps up
with the routes. Samples run against the router as is: give the router its state and fakes for
anything slow or shared before `split`. Bodies other than JSON and forms are sent as given,
without cases. Inside an enum, the cases follow the variant the sample is: serde picks it by its
tag (`#[serde(tag = "...")]`) or, for an externally tagged enum, by its one key. Untagged
variants (`#[serde(untagged)]`) cannot be told apart and get no cases, nor do strings with a
`pattern`. Map values (`BTreeMap<String, T>`) get the cases of `T`.

## Cloudflare Workers

axum-contract builds for `wasm32-unknown-unknown` with every feature, and `ContractRouter` runs
on [workers-rs](https://github.com/cloudflare/workers-rs) (`worker` 0.9, features `axum` and
`http`, Rust 1.91+) without changes. Workers run one thread, so JavaScript-backed values such as
`KvStore` or `D1Database` are not `Send`, while axum wants `Send` handlers. Two helpers from
`worker::send` bridge that:

- wrap the store in `SendWrapper` before it goes into the router's state, and
- put `#[worker::send]` on each handler that holds one across an `.await`. Without it, the
  compiler says the function is not an axum `Handler`.

```rust,ignore
#[derive(Clone)]
struct KvNotes(SendWrapper<worker::kv::KvStore>);

#[worker::send]
async fn read(
    State(notes): State<KvNotes>,
    Valid(Path(NoteId { id })): Valid<Path<NoteId>>,
) -> Result<Json<Note>, NoteError> {
    // ...
}

#[worker::event(fetch)]
async fn fetch(req: HttpRequest, env: Env, _ctx: Context) -> worker::Result<Response<Body>> {
    // An isolate serves many requests: build the router and check its problem types once.
    static ROUTER: OnceLock<axum::Router<KvNotes>> = OnceLock::new();
    let router = ROUTER.get_or_init(|| {
        axum_contract::set_problem_base("https://notes.example.com/problems/").unwrap();
        app().split().expect("problem types agree").0
    });
    let notes = KvNotes(SendWrapper::new(env.kv("NOTES")?));
    Ok(router.clone().with_state(notes).call(req).await?)
}
```

`contract.json`, the TypeScript and the contract tests come from native `cargo test` runs, as
for any other app. A KV or D1 call cannot run outside a Worker, so keep the handlers generic
over the store and test them with an in-memory one. The
[example Worker](https://github.com/paveg/axum-contract/tree/main/examples/worker) does this:
a notes API on KV whose contract test runs against `MemoryNotes`, built for `wasm32` in CI.
Deploy it with `npx wrangler deploy` after setting the KV namespace id in `wrangler.toml`.
