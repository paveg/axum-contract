//! TypeScript names and literals.

use std::fmt::Write as _;

/// A TypeScript identifier for `name`: every character that cannot appear in one becomes `_`,
/// and a leading digit gets a `_` in front. An empty name becomes `_`.
#[must_use]
pub fn identifier(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c == '$' || c == '_' || c.is_ascii_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.chars().next().is_none_or(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

/// Whether `key` can be written as a bare property name.
#[must_use]
pub fn is_bare_key(key: &str) -> bool {
    identifier(key) == key
}

/// A property name: bare when it can be, a string literal otherwise.
#[must_use]
pub fn property_key(key: &str) -> String {
    if is_bare_key(key) {
        key.to_owned()
    } else {
        string_literal(key)
    }
}

/// A TypeScript string literal for `value`. JSON string syntax is valid TypeScript.
#[must_use]
pub fn string_literal(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}

/// The type name for a problem `type` URI: its last segment in `PascalCase`, then `Problem`.
/// `https://api.example.com/problems/email-taken` becomes `EmailTakenProblem`. `None` when the
/// URI has no word characters to name it by.
#[must_use]
pub fn problem_name(type_uri: &str) -> Option<String> {
    let segment = type_uri
        .trim_end_matches(['/', '#'])
        .rsplit(['/', ':', '#'])
        .next()
        .unwrap_or_default();
    let words: String = segment
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect();
    if words.is_empty() {
        return None;
    }
    Some(identifier(&(words + "Problem")))
}

/// `text` as a `JSDoc` comment at `indent`, or nothing when `text` is `None`.
#[must_use]
pub fn doc_comment(text: Option<&str>, indent: &str) -> String {
    let Some(text) = text else {
        return String::new();
    };
    let text = text.replace("*/", "*\\/");
    let lines: Vec<&str> = text.lines().collect();
    if let [line] = lines.as_slice() {
        return format!("{indent}/** {line} */\n");
    }
    let mut out = format!("{indent}/**\n");
    for line in lines {
        if line.is_empty() {
            let _ = writeln!(out, "{indent} *");
        } else {
            let _ = writeln!(out, "{indent} * {line}");
        }
    }
    let _ = writeln!(out, "{indent} */");
    out
}
