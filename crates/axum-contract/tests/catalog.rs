//! Problem `type` resolution (CT*) and its law (PL6). Each tests/*.rs is its own process, so the
//! base set here does not leak into other test files.

use axum::http::StatusCode;
use axum_contract::__private::resolve_reference;
use axum_contract::{ProblemDetails, problem_type_uri, set_problem_base};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};

#[test]
fn ct1_relative_types_resolve_against_the_base_and_absolute_ones_stay() {
    set_problem_base("https://api.example.com/problems/").unwrap();

    for (relative, resolved) in [
        (
            "email-taken",
            "https://api.example.com/problems/email-taken",
        ),
        ("/errors/x", "https://api.example.com/errors/x"),
        ("../shared/x", "https://api.example.com/shared/x"),
        ("//other.example/p/x", "https://other.example/p/x"),
        ("#frag", "https://api.example.com/problems/#frag"),
        ("1a:x", "https://api.example.com/problems/1a:x"),
        ("./x:y", "https://api.example.com/problems/x:y"),
    ] {
        assert_eq!(problem_type_uri(relative), resolved);
    }
    for absolute in ["https://a/b", "urn:x", "about:blank", "a+b-c.d:x", "A1:x"] {
        assert_eq!(problem_type_uri(absolute), absolute);
    }

    // A problem built by hand resolves its type on the way out too.
    let problem = ProblemDetails::new(StatusCode::CONFLICT).with_type("email-taken");
    assert_eq!(problem.type_uri(), "email-taken");
    assert_eq!(
        problem.to_response_body()["type"],
        "https://api.example.com/problems/email-taken"
    );

    let late = set_problem_base("https://other/").unwrap_err();
    assert!(late.contains("already fixed"), "{late}");
}

#[test]
fn ct2_a_base_that_cannot_resolve_is_rejected() {
    for (base, why) in [
        ("api.example.com/problems/", "absolute URI"),
        ("https://api.example.com/problems", "end with `/`"),
        ("https://api.example.com", "end with `/`"),
        ("https://api.example.com/p/?x=1", "query or fragment"),
        ("https://api.example.com/p/#x", "query or fragment"),
        ("urn:example:problems/", "authority"),
    ] {
        let error = set_problem_base(base).unwrap_err();
        assert!(error.contains(why), "{base}: {error}");
    }
}

/// References built from segments that exercise every branch of RFC 3986 §5.2.
fn reference() -> impl Strategy<Value = String> {
    let segment = prop::sample::select(vec!["a", "b", "x:y", ".", "..", "", "%41"]);
    (
        prop::sample::select(vec!["", "/"]),
        prop::collection::vec(segment, 0..6),
        prop::sample::select(vec!["", "?q=1", "#f", "?q#f"]),
    )
        .prop_map(|(lead, segments, suffix)| format!("{lead}{}{suffix}", segments.join("/")))
        // `//` starts an authority, which the law below does not model; CT1 covers it.
        .prop_filter("no authority", |r| !r.starts_with("//"))
        // A first segment with a colon is a scheme only when it is a valid one; keep it relative.
        .prop_filter("no scheme", |r| !r.starts_with("x:y"))
}

fn base() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "https://api.example.com/problems/",
        "https://api.example.com/",
        "http://h:8080/a/b/c/",
    ])
}

/// PL6: resolving equals what the `url` crate (WHATWG URL, which agrees with RFC 3986 for these
/// http(s) references) computes.
fn pl6_holds(resolve: impl Fn(&str, &str) -> String, base: &str, reference: &str) -> bool {
    let expected = url::Url::parse(base).unwrap().join(reference).unwrap();
    resolve(base, reference) == expected.as_str()
}

fn crate_resolve(base: &str, reference: &str) -> String {
    resolve_reference(base, reference).unwrap()
}

/// A broken resolver: plain concatenation, the first version of this crate.
fn concatenate(base: &str, reference: &str) -> String {
    format!("{base}{reference}")
}

proptest! {
    #[test]
    fn pl6_relative_types_resolve_per_rfc_3986(base in base(), reference in reference()) {
        prop_assert!(pl6_holds(crate_resolve, base, &reference));
    }
}

#[test]
fn pl6_calibration_catches_concatenation() {
    let found = TestRunner::new(Config::with_cases(512))
        .run(&(base(), reference()), |(base, reference)| {
            prop_assert!(pl6_holds(concatenate, base, &reference));
            Ok(())
        })
        .is_err();
    assert!(found);
}
