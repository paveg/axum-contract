# axum-contract demo

Live: https://paveg.github.io/axum-contract/

A static page that runs the README's quick start in the browser. axum's `Router` is a tower
`Service`, so the page builds an `http::Request` from the form and calls the router through
`tower::ServiceExt::oneshot`, with no socket and no server. The crate is compiled to
`wasm32-unknown-unknown` with [wasm-pack](https://github.com/drager/wasm-pack), and every response
comes from axum and axum-contract themselves.

- `src/lib.rs`: the route (`POST /users`, `Valid<Json<CreateUser>>`) and the exported
  `handle(method, path, body)`, which resolves to `{ status, contentType, body }`.
- `index.html`: the page: example requests, the request and response side by side, and the
  route's source with the lines behind the last response highlighted.
- `build.sh`: builds the Wasm module and assembles the site in `_site/`, copying the route's
  source (between `// demo:start` and `// demo:end` in `src/lib.rs`) to `handler.rs` for the page.

The crate is its own workspace, so the library's workspace build and tests never see it. Problem
types resolve against `https://paveg.github.io/axum-contract/problems/`, under the demo's own site; they
identify the types and are never fetched.

## Build and run locally

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack
demo/build.sh            # add --no-opt to skip wasm-opt (it downloads binaryen)
python3 -m http.server -d demo/_site 8000
```

Open http://localhost:8000. The page must be served over HTTP: browsers do not load Wasm modules
from `file://`.

Try these:

| email | name | response |
|---|---|---|
| `not-an-email` | (empty) | 422 `validation-failed`, one error per field |
| `taken@example.com` | `Ada` | 409 `email-taken` |
| `ada@example.com` | `Ada` | 200 `{"id":1,"name":"Ada"}` |

## Deploy

`.github/workflows/demo-pages.yml` builds the site and deploys it to GitHub Pages on pushes to
main that touch `demo/` or `crates/`, and by hand (workflow_dispatch). CI's `worker` job runs
`cargo fmt --check` and `cargo clippy --target wasm32-unknown-unknown` on the crate for every pull
request.
