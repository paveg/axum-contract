//! PL16: a garde / validator `pattern` written for JavaScript keeps its meaning. The oracle is the
//! `regex` crate itself, run on the original pattern and on the translation (which stays inside
//! the syntax both engines share), over generated patterns and inputs. How JavaScript's engine
//! reads the result is held to the server by the PL6 differential corpus.

use axum_contract_codegen::__private::regex_to_js;
use proptest::prelude::*;
use regex::Regex;

/// Patterns from atoms that need escaping, classes, case folding, groups and quantifiers.
fn pattern() -> impl Strategy<Value = String> {
    let atom = prop::sample::select(vec![
        "a",
        "b",
        ".",
        "[a-c]",
        "[^a]",
        r"\d",
        r"\.",
        "-",
        r"\*",
        "é",
        "😀",
        "(?i)a",
        "(?i:ab)",
        r"\w",
        r"\s",
        "\"",
        "/",
        r"\\",
        "[-a]",
        r"[\]x]",
        "(?-u:[a-c])",
        "^",
        "$",
        r"\A",
        r"\z",
        "{",
        "}",
    ])
    .prop_map(str::to_owned);
    atom.prop_recursive(3, 12, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 1..3).prop_map(|parts| parts.concat()),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a}|{b}")),
            inner.clone().prop_map(|a| format!("({a})")),
            (
                inner,
                prop::sample::select(vec!["*", "+", "?", "{1,2}", "{2}", "*?", "{1,}"])
            )
                .prop_map(|(a, q)| format!("(?:{a}){q}")),
        ]
    })
}

fn input() -> impl Strategy<Value = String> {
    "[ab.\\-*é😀\"/\\\\ \nA1{}x\\]]{0,6}"
}

/// PL16 law: `translate(p)` matches exactly the inputs `p` matches.
fn pl16_law(translate: fn(&str) -> Result<String, String>, p: &str, s: &str) -> Result<(), String> {
    let Ok(original) = Regex::new(p) else {
        return Ok(()); // the server could not compile it either
    };
    let js = translate(p).map_err(|e| format!("{p:?} refused: {e}"))?;
    let translated = Regex::new(&js).map_err(|e| format!("{p:?} -> {js:?}: {e}"))?;
    if original.is_match(s) == translated.is_match(s) {
        Ok(())
    } else {
        Err(format!(
            "{p:?} -> {js:?} on {s:?}: {} vs {}",
            original.is_match(s),
            translated.is_match(s)
        ))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]
    #[test]
    fn pl16_pattern_keeps_its_meaning(p in pattern(), s in input()) {
        pl16_law(regex_to_js, &p, &s).map_err(TestCaseError::fail)?;
    }
}

/// PL16 calibration: translations that drop the grouping around a quantified sequence, or the
/// escape of a syntax character, are caught.
#[test]
fn pl16_calibration_catches_a_broken_translation() {
    let ungrouped = |p: &str| regex_to_js(p).map(|js| js.replace("(?:", "").replace(')', ""));
    assert!(pl16_law(ungrouped, "^(?:ab)+$", "abab").is_err());
    let unescaped = |p: &str| regex_to_js(p).map(|js| js.replace(r"\.", "."));
    assert!(pl16_law(unescaped, r"\.", "x").is_err());
}

/// PL16 refusals: what JavaScript cannot say is refused, with the reason.
#[test]
fn pl16_refuses_what_javascript_lacks() {
    // Bytes past ASCII cannot be matched in UTF-8 text, so the regex crate refuses them first.
    assert!(
        regex_to_js(r"(?-u:\xFF)")
            .unwrap_err()
            .contains("not a valid regex")
    );
    assert_eq!(
        regex_to_js(r"(?-u:[\x00-\x7F])").unwrap(),
        r"[\u{0}-\u{7F}]"
    );
    assert!(
        regex_to_js(r"\b{start}cat")
            .unwrap_err()
            .contains("JavaScript lacks")
    );
    assert!(
        regex_to_js(r"(?Rm)$")
            .unwrap_err()
            .contains("JavaScript lacks")
    );
    assert_eq!(regex_to_js(r"(?m)^a$").unwrap(), r"(?<![^\n])a(?![^\n])");
    // A quantifier on one character needs no group; on more it does.
    assert_eq!(regex_to_js("ab+").unwrap(), "ab+");
    assert_eq!(regex_to_js("(?:ab)+").unwrap(), "(?:ab)+");
    // A Unicode word boundary is built from the regex crate's `\w`: `é` counts as a word character.
    let js = regex_to_js(r"\bcat").unwrap();
    assert!(js.starts_with("(?:(?<=[0-9A-Z_a-z") && js.contains(r"\u{D8}-\u{F6}"));
}
