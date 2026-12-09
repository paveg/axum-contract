//! Problem `type` resolution (CT*). Each tests/*.rs is its own process, so the base set here does
//! not leak into other test files.

use axum_contract::{problem_type_uri, set_problem_base};

#[test]
fn ct1_relative_types_join_the_base_and_absolute_ones_stay() {
    set_problem_base("https://api.example.com/problems/").unwrap();

    assert_eq!(
        problem_type_uri("email-taken"),
        "https://api.example.com/problems/email-taken"
    );
    for relative in ["/x", "1a:x", ":x", "a b:x", "a_b:x", "./x:y"] {
        assert_eq!(
            problem_type_uri(relative),
            format!("https://api.example.com/problems/{relative}")
        );
    }
    for absolute in ["https://a/b", "urn:x", "about:blank", "a+b-c.d:x", "A1:x"] {
        assert_eq!(problem_type_uri(absolute), absolute);
    }
    assert_eq!(
        set_problem_base("https://other/"),
        Err("https://other/".to_owned())
    );
}
