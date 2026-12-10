//! The Worker's handlers keep the contract: run natively against the in-memory store.

use axum_contract::testing::{ContractTest, Sample};
use axum_contract_example_worker::{MemoryNotes, Notes, app};
use serde_json::json;

#[tokio::test]
async fn the_notes_api_keeps_its_contract() {
    let notes = MemoryNotes::default();
    // The GET sample reads a note that exists.
    notes.put("a", "hi").await.unwrap();
    let (router, contract) = app::<MemoryNotes>().split().unwrap();
    let summary = ContractTest::new(router.with_state(notes), contract)
        .sample("GET /notes/{id}", Sample::new().path(json!({ "id": "a" })))
        .sample(
            "PUT /notes/{id}",
            Sample::new()
                .path(json!({ "id": "a" }))
                .body(json!({ "text": "hi" })),
        )
        .run()
        .await
        .unwrap();
    assert_eq!(summary.operations, 2);
}
