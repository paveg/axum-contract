//! Law tests for the naming and literal helpers: each law, a naive model written differently,
//! generated inputs, and a calibration that shows the law catches a broken implementation.

use axum_contract_codegen::__private::{
    identifier, parenthesize, problem_name, property_key, string_literal,
};
use proptest::prelude::*;

/// Naive model of a TypeScript identifier (ASCII subset): a letter, `_` or `$`, then also digits.
fn is_identifier(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_' || bytes[0] == b'$')
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'$')
}

/// PL9 law: `identifier` always yields an identifier, keeps one unchanged, and keeps length or
/// adds one leading `_`.
fn pl9_law(f: fn(&str) -> String, input: &str) -> Result<(), String> {
    let out = f(input);
    if !is_identifier(&out) {
        return Err(format!("{input:?} -> {out:?} is not an identifier"));
    }
    if is_identifier(input) && out != input {
        return Err(format!(
            "{input:?} was already an identifier but became {out:?}"
        ));
    }
    let n = input.chars().count();
    if out.chars().count() != n && out != format!("_{}", identifier_tail(input)) {
        return Err(format!("{input:?} -> {out:?} changed length unexpectedly"));
    }
    Ok(())
}

fn identifier_tail(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '$' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

proptest! {
    #[test]
    fn pl9_identifier(input in "\\PC{0,12}") {
        pl9_law(identifier, &input).map_err(TestCaseError::fail)?;
    }

    /// PL10: a string literal reads back (as JSON, a subset of TS string syntax) as the input.
    #[test]
    fn pl10_string_literal(input in "\\PC*|[\"\\\\\n\t\u{2028}]{0,4}") {
        let out = string_literal(&input);
        prop_assert_eq!(serde_json::from_str::<String>(&out).unwrap(), input.clone());
        let key = property_key(&input);
        if is_identifier(&input) {
            prop_assert_eq!(key, input);
        } else {
            prop_assert_eq!(key, out);
        }
    }

    /// PL11: `parenthesize` wraps exactly the types with a top-level `|` or `&`, and is idempotent.
    #[test]
    fn pl11_parenthesize(parts in proptest::collection::vec(prop_oneof![
        Just("string".to_owned()), Just("\"a|b\"".to_owned()), Just("\"q\\\"|\"".to_owned()),
        Just("{ a: x | y }".to_owned()), Just("Record<string, a & b>".to_owned()), Just("(a | b)".to_owned()),
        Just("[a | b]".to_owned()),
    ], 1..4), join in prop_oneof![Just(" | "), Just(" & ")]) {
        let ty = parts.join(join);
        let out = parenthesize(&ty);
        let top_level = parts.len() > 1;
        prop_assert_eq!(&out, &if top_level { format!("({ty})") } else { ty.clone() });
        prop_assert_eq!(parenthesize(&out), out);
    }

    /// PL12: a problem name depends only on the last segment, is an identifier, ends in
    /// `Problem`, and keeps the segment's words in order.
    #[test]
    fn pl12_problem_name(prefix in "(https://[a-z]{1,5}\\.example/[a-z]{0,4}/|urn:[a-z]{1,4}:|tag:[a-z]{1,3}#)",
                         other in "(https://x\\.example/|urn:y:)",
                         words in proptest::collection::vec("[a-z][a-z0-9]{0,5}", 1..4),
                         sep in "[-_.]") {
        let segment = words.join(&sep);
        let name = problem_name(&format!("{prefix}{segment}")).unwrap();
        prop_assert_eq!(Some(name.clone()), problem_name(&format!("{other}{segment}")));
        prop_assert_eq!(Some(name.clone()), problem_name(&format!("{other}{segment}/")));
        prop_assert!(is_identifier(&name) && name.ends_with("Problem"));
        let model: String = words.iter().map(|w| w[..1].to_uppercase() + &w[1..]).collect::<String>() + "Problem";
        prop_assert_eq!(name, if model.as_bytes()[0].is_ascii_digit() { format!("_{model}") } else { model });
    }
}

/// PL9 calibration: an identifier function that forgets the leading-digit rule breaks the law.
#[test]
fn pl9_calibration() {
    fn broken(s: &str) -> String {
        identifier_tail(s)
    }
    assert!(pl9_law(broken, "1a").is_err());
    assert!(pl9_law(broken, "").is_err());
    assert!(pl9_law(identifier, "1a").is_ok());
}

/// PL10 calibration: quoting without escaping does not read back.
#[test]
fn pl10_calibration() {
    let naive = |s: &str| format!("\"{s}\"");
    assert!(serde_json::from_str::<String>(&naive("a\"b")).is_err());
    assert_eq!(
        serde_json::from_str::<String>(&string_literal("a\"b")).unwrap(),
        "a\"b"
    );
}

/// PL11 calibration: a version that ignores string literals wraps `"a|b"` and fails the law.
#[test]
fn pl11_calibration() {
    let naive = |s: &str| {
        if s.contains('|') || s.contains('&') {
            format!("({s})")
        } else {
            s.to_owned()
        }
    };
    assert_ne!(naive("\"a|b\""), "\"a|b\"");
    assert_eq!(parenthesize("\"a|b\""), "\"a|b\"");
    assert_eq!(parenthesize("\"q\\\"|\""), "\"q\\\"|\"");
}

/// PL12 calibration: a name taken from the whole URI depends on the prefix.
#[test]
fn pl12_calibration() {
    let naive = |s: &str| identifier(s);
    assert_ne!(naive("https://a.example/x"), naive("urn:b:x"));
    assert_eq!(problem_name("https://a.example/x"), problem_name("urn:b:x"));
    assert_eq!(
        problem_name("https://a.example/9-lives").as_deref(),
        Some("_9LivesProblem")
    );
    assert_eq!(problem_name("https://a.example/-/"), None);
    assert_eq!(
        problem_name("https://a.example/a#b").as_deref(),
        Some("BProblem")
    );
}
