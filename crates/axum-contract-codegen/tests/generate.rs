//! The fixture app's generated files are committed under tests/ts/generated, where the
//! `typescript` CI job type-checks them and runs the client against a fake `fetch`.
//! `UPDATE_CONTRACT=1 cargo test -p axum-contract-codegen` rewrites them.

mod common;

use axum_contract::Contract;
use axum_contract_codegen::{CodegenError, Targets, check_or_write, generate};
use common::fixture;

const GENERATED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ts/generated");

/// CG1: the committed TypeScript is what the fixture contract generates.
#[test]
fn cg1_generated_files_are_fresh() {
    check_or_write(
        &fixture(),
        &Targets::new(GENERATED)
            .zod(true)
            .valibot(true)
            .tanstack_query("@tanstack/react-query"),
    )
    .unwrap();
}

/// CG8: query.ts for a second adapter, @tanstack/vue-query, which tsc checks against the fixture's
/// types in tests/ts/generated/vue.
#[test]
fn cg8_query_ts_for_vue_query_is_fresh() {
    check_or_write(
        &fixture(),
        &Targets::new(format!("{GENERATED}/vue")).tanstack_query("@tanstack/vue-query"),
    )
    .unwrap();
}

/// CG4: an app whose routes declare no problem still gets files that type-check; tsc reads
/// them from tests/ts/generated/bare.
#[test]
fn cg4_an_app_without_problems_is_fresh() {
    let contract = common::bare();
    assert_eq!(contract.problems, Vec::new());
    check_or_write(&contract, &Targets::new(format!("{GENERATED}/bare"))).unwrap();
}

/// CG2: a stale or missing file is reported by path, and update mode rewrites it.
#[test]
fn cg2_stale_files_are_reported_then_rewritten() {
    let dir =
        std::env::temp_dir().join(format!("axum-contract-codegen-cg2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let error = check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap_err();
    let CodegenError::Stale { files } = &error else {
        panic!("{error}")
    };
    assert_eq!(files.len(), 3);
    assert!(
        error.to_string().contains("UPDATE_CONTRACT=1 cargo test"),
        "{error}"
    );

    check_or_write(&fixture(), &Targets::new(&dir).update(true)).unwrap();
    check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap();

    // CRLF line endings are the same file.
    let crlf = std::fs::read_to_string(dir.join("client.ts"))
        .unwrap()
        .replace('\n', "\r\n");
    std::fs::write(dir.join("client.ts"), crlf).unwrap();
    check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap();

    std::fs::write(dir.join("types.ts"), "// edited\n").unwrap();
    let error = check_or_write(&fixture(), &Targets::new(&dir).update(false)).unwrap_err();
    let CodegenError::Stale { files } = &error else {
        panic!("{error}")
    };
    assert_eq!(files, &[dir.join("types.ts")]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// CG3: contract.json is the contract, pretty-printed, and reads back as the same contract.
#[test]
fn cg3_contract_json_round_trips() {
    let contract = fixture();
    let files = generate(&contract, &Targets::new("")).unwrap();
    assert_eq!(
        files.iter().map(|f| f.name).collect::<Vec<_>>(),
        ["contract.json", "types.ts", "client.ts"]
    );
    let back: Contract = serde_json::from_str(&files[0].contents).unwrap();
    assert_eq!(back, contract);
    assert!(files[0].contents.ends_with("}\n"));
}
