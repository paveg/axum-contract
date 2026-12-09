//! Compile errors of `#[derive(Problem)]` (DC1). Messages are rustc-version dependent, so CI runs
//! this on stable only.

#[test]
fn dc1_derive_rejects_invalid_input() {
    trybuild::TestCases::new().compile_fail("tests/ui/*.rs");
}
