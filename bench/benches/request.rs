//! One request through each app: the body parsed, validated, and the response body read.
//! `valid` measures the success path, `invalid` the 422 path with its error body.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use axum_contract_bench as apps;
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

fn main() {
    divan::main();
}

const APPS: &[&str] = &[
    "1 plain Json (no validation)",
    "2 Json + garde by hand",
    "3 axum-valid Garde",
    "4 axum-contract garde::Valid",
    "5 axum-contract validator::Valid",
    "6 axum-contract via ContractRouter",
];

fn app(name: &str) -> Router {
    match name.as_bytes()[0] {
        b'1' => apps::plain(),
        b'2' => apps::manual_garde(),
        b'3' => apps::axum_valid_garde(),
        b'4' => apps::contract_garde(),
        b'5' => apps::contract_validator(),
        _ => apps::contract_router(),
    }
}

fn run(bencher: divan::Bencher, name: &str, body: &'static str) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let app = app(name);
    bencher.bench_local(|| {
        runtime.block_on(async {
            let request = Request::post("/users")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body))
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            divan::black_box((status, bytes))
        })
    });
}

#[divan::bench(args = APPS)]
fn valid(bencher: divan::Bencher, name: &str) {
    run(bencher, name, apps::VALID);
}

#[divan::bench(args = APPS)]
fn invalid(bencher: divan::Bencher, name: &str) {
    run(bencher, name, apps::INVALID);
}
