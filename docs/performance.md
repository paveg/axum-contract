# Performance

What axum-contract costs at request time, at startup and in the browser, measured next to plain
axum and [axum-valid](https://crates.io/crates/axum-valid). The benchmarks live in
[`bench/`](../bench), a workspace of its own; they run by hand, not in CI.

These numbers show where the cost is, not that one crate is faster than another. Machines differ,
and the shared cloud VM these come from is noisy: read the ratios, not the microseconds.

## Request time

One `POST /users` with a JSON body (four fields, one of them a list of three nested objects),
sent through `tower::ServiceExt::oneshot` on a current-thread runtime, response body read. No
network. `valid` is a body that passes every rule; `invalid` breaks three of them, one nested.

| App | valid (median) | invalid (median) |
| --- | ---: | ---: |
| plain `Json<T>`, no validation (the floor) | 4.1 µs | 3.8 µs ¹ |
| `Json<T>` + garde called by hand, 422 as text | 6.2 µs | 5.8 µs |
| axum-valid `Garde<Json<T>>` (`422`, `into_json`) | 6.2 µs | 6.2 µs |
| axum-contract `garde::Valid<Json<T>>` | 6.2 µs | 12.5 µs |
| axum-contract `validator::Valid<Json<T>>` | 6.4 µs | 16.1 µs |
| axum-contract `garde::Valid`, routed by `ContractRouter` | 6.3 µs | 12.8 µs |

¹ The floor accepts the invalid body too: it does not validate.

- **Valid requests cost the same** as garde called by hand and as axum-valid. Parsing with
  `serde_path_to_error` (for the `pointer` of a malformed body) adds nothing measurable.
- **`ContractRouter` adds nothing per request.** `split` returns a plain axum `Router`; the
  contract is recorded once, at startup.
- **Refusing a request costs about 6 µs more than axum-valid.** The 422 does more work: it reads
  the body again to point each error at the key the client sent (`#/pets/1/name`, renamed fields
  included), and writes a full Problem Details document with `type`, `title`, `status`, `detail`
  and one `errors` entry per rule. axum-valid answers with garde's report as is.

The apps are in [`bench/src/lib.rs`](../bench/src/lib.rs); `bench/tests/responses.rs` checks
that each one answers 201 and 422 as claimed. axum-valid is measured with garde only: 0.25
depends on validator 0.20, and axum-contract on 0.21.

## Startup and codegen

| Step | median |
| --- | ---: |
| `ContractRouter::split` (one route: router and contract) | 52 µs |
| `generate`: types.ts and client.ts | 72 µs |
| `generate`: also zod.ts and valibot.ts | 146 µs |

Both are one-off costs: `split` runs once when the app starts, `generate` in a `cargo test`.

## Generated TypeScript

Minified and gzipped by esbuild, for the test fixture's 12 routes
(`crates/axum-contract-codegen/tests/ts/generated`). `types.ts` is types only and adds 0 bytes.

| File | own code | with its library |
| --- | ---: | ---: |
| client.ts | 1.2 KB | (no library) |
| zod.ts | 1.8 KB | 91.9 KB |
| valibot.ts | 1.9 KB | 4.7 KB |

zod 4's `z` namespace does not tree-shake, so a bundle that uses zod.ts carries most of zod.
Where bundle size matters (a Worker, a page budget), pick valibot.

## Running them

```sh
cd bench
cargo test                 # each app answers as the benchmark claims
cargo bench                # request time, then startup and codegen
./bundle-size.sh           # after `npm ci` in crates/axum-contract-codegen/tests/ts
```

Measured on 2026-12-10 (commit of this file), rustc 1.97.0, 4 vCPU Intel Xeon @ 2.10 GHz,
axum 0.8.9, garde 0.23.0, validator 0.21.0, axum-valid 0.25.0, esbuild 0.28.2, zod 4.6.7,
valibot 1.6.0.
