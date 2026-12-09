//! The base is fixed by the first resolved `type` (CT*). Its own process, so nothing else sets
//! the base first.

use axum_contract::{problem_type_uri, set_problem_base};

#[test]
fn ct3_the_first_resolution_fixes_the_base() {
    assert_eq!(problem_type_uri("email-taken"), "email-taken");

    let error = set_problem_base("https://api.example.com/problems/").unwrap_err();
    assert!(error.contains("already fixed"), "{error}");
    assert_eq!(problem_type_uri("email-taken"), "email-taken");
}
