//! Each app does the work its benchmark claims: 201 for the valid body, 422 for the invalid one.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum_contract_bench as apps;
use http_body_util::BodyExt as _;
use tower::ServiceExt as _;

async fn send(app: Router, body: &'static str) -> (StatusCode, String) {
    let request = Request::post("/users")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn every_app_accepts_the_valid_body_and_refuses_the_invalid_one() {
    type App = fn() -> Router;
    let validating: [(&str, App); 5] = [
        ("manual", apps::manual_garde),
        ("axum-valid", apps::axum_valid_garde),
        ("contract garde", apps::contract_garde),
        ("contract validator", apps::contract_validator),
        ("contract router", apps::contract_router),
    ];
    for (name, app) in validating {
        let (status, body) = send(app(), apps::VALID).await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::CREATED, r#"{"id":1,"name":"Ada Lovelace"}"#),
            "{name}"
        );
        let (status, body) = send(app(), apps::INVALID).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
        println!("{name}: {body}");
    }
    // The floor does no validation, so it accepts both.
    assert_eq!(
        send(apps::plain(), apps::INVALID).await.0,
        StatusCode::CREATED
    );
}
