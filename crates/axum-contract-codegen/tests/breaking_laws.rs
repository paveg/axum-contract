//! Law PL15: a contract change reported as safe keeps every value a client could rely on.
// The model is a plain keyword-by-keyword check, kept naive on purpose; it is the same model
// as axum-contract's PL14.
#![allow(
    clippy::too_many_lines,
    clippy::collapsible_if,
    clippy::match_same_arms,
    clippy::float_cmp,
    clippy::cast_precision_loss
)]

use std::collections::{BTreeMap, BTreeSet};

use axum_contract::Contract;
use axum_contract::testing::{Expect, Wire, cases};
use axum_contract_codegen::{BreakingChange, breaking_changes};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

type Defs = BTreeMap<String, Value>;

/// The model: whether `value` passes `schema`, written as a plain recursive check of each
/// keyword. Sets (`uniqueItems`) count distinct items, as serde keeps them.
fn valid(schema: &Value, value: &Value, defs: &Defs) -> bool {
    if let Some(Value::String(r)) = schema.get("$ref") {
        let name = r.trim_start_matches("#/components/schemas/");
        return defs.get(name).is_some_and(|s| valid(s, value, defs));
    }
    if let Some(Value::Array(branches)) = schema.get("anyOf") {
        return branches.iter().any(|b| valid(b, value, defs));
    }
    if let Some(Value::Array(listed)) = schema.get("enum") {
        if !listed.contains(value) {
            return false;
        }
    }
    let types: Vec<&str> = match schema.get("type") {
        Some(Value::String(t)) => vec![t.as_str()],
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    let type_ok = types.is_empty()
        || types.iter().any(|t| match (*t, value) {
            ("null", Value::Null) => true,
            ("boolean", Value::Bool(_)) => true,
            ("string", Value::String(_)) => true,
            ("number", Value::Number(_)) => true,
            ("integer", Value::Number(n)) => n.as_f64().is_some_and(|f| f == f.trunc()),
            ("array", Value::Array(_)) => true,
            ("object", Value::Object(_)) => true,
            _ => false,
        });
    if !type_ok {
        return false;
    }
    let num = |k: &str| schema.get(k).and_then(Value::as_f64);
    if let Value::Number(n) = value {
        let n = n.as_f64().unwrap();
        let ranges = [
            num("minimum").is_none_or(|m| n >= m),
            num("maximum").is_none_or(|m| n <= m),
            num("exclusiveMinimum").is_none_or(|m| n > m),
            num("exclusiveMaximum").is_none_or(|m| n < m),
            schema.get("format") != Some(&json!("uint8")) || (0.0..=255.0).contains(&n),
        ];
        if ranges.contains(&false) {
            return false;
        }
    }
    if let Value::String(s) = value {
        let len = s.chars().count() as f64;
        if num("minLength").is_some_and(|m| len < m) || num("maxLength").is_some_and(|m| len > m) {
            return false;
        }
        if schema.get("format") == Some(&json!("email")) {
            let parts: Vec<&str> = s.split('@').collect();
            if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
                return false;
            }
        }
    }
    if let Value::Array(items) = value {
        let count = if schema.get("uniqueItems") == Some(&json!(true)) {
            items
                .iter()
                .map(Value::to_string)
                .collect::<BTreeSet<_>>()
                .len()
        } else {
            items.len()
        } as f64;
        if num("minItems").is_some_and(|m| count < m) || num("maxItems").is_some_and(|m| count > m)
        {
            return false;
        }
        if let Some(item) = schema.get("items") {
            if !items.iter().all(|i| valid(item, i, defs)) {
                return false;
            }
        }
    }
    if let Value::Object(object) = value {
        let empty = Map::new();
        let properties = schema
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let required = schema
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !required
            .iter()
            .all(|r| r.as_str().is_some_and(|k| object.contains_key(k)))
        {
            return false;
        }
        for (key, v) in object {
            match properties.get(key) {
                Some(p) => {
                    if !valid(p, v, defs) {
                        return false;
                    }
                }
                None if schema.get("additionalProperties") == Some(&json!(false)) => return false,
                None => {}
            }
        }
    }
    true
}

/// A schema with a value that passes it.
fn scalar() -> impl Strategy<Value = (Value, Value)> {
    prop_oneof![
        (-5i64..5, 0i64..6, any::<bool>(), any::<bool>()).prop_flat_map(|(lo, span, excl, u8f)| {
            let hi = lo + span;
            let schema = match (excl, u8f && lo >= 0) {
                (_, true) => json!({ "type": "integer", "format": "uint8", "minimum": lo }),
                (true, _) => json!({ "type": "integer", "exclusiveMinimum": lo - 1, "exclusiveMaximum": hi + 1 }),
                (false, _) => json!({ "type": "integer", "minimum": lo, "maximum": hi }),
            };
            (Just(schema), (lo..=hi).prop_map(|n| json!(n)))
        }),
        (prop::sample::select(vec![-1.5, 0.0, 0.5]), prop::sample::select(vec![0.25, 1.0, 10.0]))
            .prop_map(|(lo, span)| (json!({ "type": "number", "minimum": lo, "maximum": lo + span }), json!(lo + span / 2.0))),
        (0u64..3, prop::option::of(0u64..4), any::<bool>()).prop_flat_map(|(min, extra, nullable)| {
            let max = extra.map(|e| min + e);
            let mut schema = json!({ "type": if nullable { json!(["string", "null"]) } else { json!("string") }, "minLength": min });
            if let Some(max) = max {
                schema["maxLength"] = json!(max);
            }
            let len = min..=max.unwrap_or(min + 3);
            (Just(schema), len.prop_map(|n| json!("b".repeat(usize::try_from(n).unwrap()))))
        }),
        Just((json!({ "type": "string", "enum": ["a", "b"] }), json!("b"))),
        Just((json!({ "type": "string", "format": "email" }), json!("a@b.co"))),
        Just((json!({ "type": "boolean" }), json!(true))),
        Just((json!({}), json!(1))),
    ]
}

fn node() -> impl Strategy<Value = (Value, Value)> {
    scalar().prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            (
                inner.clone(),
                0usize..2,
                prop::option::of(0usize..3),
                any::<bool>(),
                0usize..3
            )
                .prop_map(|((item, sample), min, extra, unique, len)| {
                    let min = if unique { min.min(1) } else { min };
                    let max = extra.map(|e| min.max(1) + e);
                    let n = (min + len).min(max.unwrap_or(usize::MAX)).max(min).max(1);
                    let mut schema = json!({ "type": "array", "items": item, "minItems": min });
                    if let Some(max) = max {
                        schema["maxItems"] = json!(max);
                    }
                    if unique {
                        schema["uniqueItems"] = json!(true);
                    }
                    (schema, Value::Array(vec![sample; n]))
                }),
            (
                prop::collection::vec((inner, any::<bool>(), any::<bool>()), 0..3),
                any::<bool>()
            )
                .prop_map(|(props, closed)| {
                    let mut properties = Map::new();
                    let mut required = Vec::new();
                    let mut sample = Map::new();
                    for (i, ((schema, value), req, present)) in props.into_iter().enumerate() {
                        let key = ["a", "b", "c"][i].to_owned();
                        if req {
                            required.push(json!(key));
                        }
                        if req || present {
                            sample.insert(key.clone(), value);
                        }
                        properties.insert(key, schema);
                    }
                    let mut schema =
                        json!({ "type": "object", "properties": properties, "required": required });
                    if closed {
                        schema["additionalProperties"] = json!(false);
                    }
                    (schema, Value::Object(sample))
                }),
        ]
    })
}

/// One tweak to one node of a schema: a bound moved, a rule added or dropped, a member made
/// required or optional, a type widened or narrowed, a list value added or dropped.
#[derive(Debug, Clone)]
struct Tweak {
    target: usize,
    kind: u8,
    delta: i64,
}

fn tweak() -> impl Strategy<Value = Tweak> {
    (
        any::<usize>(),
        0u8..12,
        prop::sample::select(vec![-1i64, 1]),
    )
        .prop_map(|(target, kind, delta)| Tweak {
            target,
            kind,
            delta,
        })
}

/// Every node of a schema, depth first, as JSON Pointers.
fn nodes(schema: &Value, at: &str, out: &mut Vec<String>) {
    out.push(at.to_owned());
    if let Some(items) = schema.get("items") {
        nodes(items, &format!("{at}/items"), out);
    }
    if let Some(Value::Object(properties)) = schema.get("properties") {
        for (key, property) in properties {
            nodes(property, &format!("{at}/properties/{key}"), out);
        }
    }
}

fn apply(schema: &Value, tweak: &Tweak) -> Value {
    let mut out = schema.clone();
    let mut all = Vec::new();
    nodes(schema, "", &mut all);
    let at = &all[tweak.target % all.len()];
    let node = out.pointer_mut(at).unwrap();
    let Value::Object(object) = node else {
        return out;
    };
    let d = tweak.delta;
    let shift = |object: &mut Map<String, Value>, key: &str, default: i64| {
        let now = object.get(key).and_then(Value::as_i64).unwrap_or(default);
        object.insert(key.to_owned(), json!((now + d).max(0)));
    };
    match tweak.kind {
        0 => shift(object, "minimum", 0),
        1 => shift(object, "maximum", 5),
        2 => shift(object, "minLength", 1),
        3 => shift(object, "maxLength", 3),
        4 => shift(object, "minItems", 1),
        5 => shift(object, "maxItems", 2),
        6 => {
            let key = [
                "minimum",
                "maximum",
                "minLength",
                "maxLength",
                "minItems",
                "maxItems",
                "exclusiveMinimum",
            ][usize::try_from(d.rem_euclid(7)).unwrap()];
            object.remove(key);
        }
        7 => {
            // A member made required, or no longer required.
            let keys: Vec<String> = object
                .get("properties")
                .and_then(Value::as_object)
                .map(|p| p.keys().cloned().collect())
                .unwrap_or_default();
            if let Some(key) = keys.first() {
                let required = object.entry("required").or_insert(json!([]));
                let list = required.as_array_mut().unwrap();
                if let Some(i) = list.iter().position(|k| k == key) {
                    list.remove(i);
                } else {
                    list.push(json!(key));
                }
            }
        }
        8 => {
            let closed = object.get("additionalProperties") == Some(&json!(false));
            if closed {
                object.remove("additionalProperties");
            } else if object.get("type") == Some(&json!("object")) {
                object.insert("additionalProperties".to_owned(), json!(false));
            }
        }
        9 => {
            let widened = match object.get("type") {
                Some(Value::String(t)) if t == "integer" => json!("number"),
                Some(Value::String(t)) if t == "number" => json!("integer"),
                Some(Value::String(t)) => json!([t, "null"]),
                Some(Value::Array(ts)) => ts[0].clone(),
                _ => return out,
            };
            object.insert("type".to_owned(), widened);
        }
        10 => {
            if let Some(Value::Array(values)) = object.get_mut("enum") {
                if d > 0 {
                    values.push(json!("c"));
                } else if values.len() > 1 {
                    values.pop();
                }
            }
        }
        _ => {
            let unique = object.get("uniqueItems") == Some(&json!(true));
            if unique {
                object.remove("uniqueItems");
            } else if object.get("type") == Some(&json!("array")) {
                object.insert("uniqueItems".to_owned(), json!(true));
            }
        }
    }
    out
}

fn contract(body: Option<&Value>, response: Option<&Value>) -> Contract {
    let mut op = json!({ "method": "POST", "path": "/x", "problems": [] });
    if let Some(body) = body {
        op["body"] = json!({ "content_type": "application/json", "schema": body });
    }
    if let Some(response) = response {
        op["response"] = json!({ "content_type": "application/json", "schema": response });
    }
    serde_json::from_value(json!({ "operations": [op], "problems": [], "schemas": {} })).unwrap()
}

/// Values of `schema`: the sample and the edge values the contract tests use.
fn values(schema: &Value, sample: &Value) -> Vec<Value> {
    let defs = Defs::new();
    let mut out = vec![sample.clone()];
    out.extend(
        cases(schema, &defs, sample, Wire::Json)
            .into_iter()
            .filter(|c| c.expect == Expect::Accept)
            .map(|c| c.input),
    );
    out.retain(|v| valid(schema, v, &defs));
    out
}

type Check = fn(&Contract, &Contract) -> Vec<BreakingChange>;

/// PL15: with no breaking change reported, every value the old request schema took is taken by
/// the new one, and every value the new response schema allows was allowed by the old one.
fn pl15_holds(
    check: Check,
    old: &Value,
    new: &Value,
    old_sample: &Value,
    new_sample: &Value,
) -> Result<(), String> {
    let defs = Defs::new();
    if check(&contract(Some(old), None), &contract(Some(new), None)).is_empty() {
        for v in values(old, old_sample) {
            if !valid(new, &v, &defs) {
                return Err(format!(
                    "input: {old} -> {new} reported safe, but {v} is now refused"
                ));
            }
        }
    }
    if check(&contract(None, Some(old)), &contract(None, Some(new))).is_empty() {
        for v in values(new, new_sample) {
            if !valid(old, &v, &defs) {
                return Err(format!(
                    "output: {old} -> {new} reported safe, but {v} can now be sent"
                ));
            }
        }
    }
    Ok(())
}

/// An old schema with a valid value, a tweaked new schema, and a value of the new one when the
/// tweak keeps the old value valid.
fn pair() -> impl Strategy<Value = (Value, Value, Value)> {
    (node(), prop::collection::vec(tweak(), 1..3)).prop_map(|((old, sample), tweaks)| {
        let new = tweaks.iter().fold(old.clone(), |s, t| apply(&s, t));
        (old, new, sample)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn pl15_safe_changes_keep_every_value((old, new, sample) in pair()) {
        prop_assume!(valid(&old, &sample, &Defs::new()));
        pl15_holds(breaking_changes, &old, &new, &sample, &sample).map_err(TestCaseError::fail)?;
    }
}

#[test]
fn pl15_some_tweaks_are_reported_safe_and_some_breaking() {
    // The law above is not vacuous: both outcomes occur.
    use proptest::strategy::ValueTree;
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let (mut safe, mut breaking) = (0, 0);
    for _ in 0..512 {
        let (old, new, _) = pair().new_tree(&mut runner).unwrap().current();
        if breaking_changes(&contract(Some(&old), None), &contract(Some(&new), None)).is_empty() {
            safe += 1;
        } else {
            breaking += 1;
        }
    }
    assert!(
        safe > 50 && breaking > 50,
        "{safe} safe, {breaking} breaking"
    );
}

fn calibration(check: Check) -> bool {
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
    let rng = TestRng::deterministic_rng(RngAlgorithm::ChaCha);
    TestRunner::new_with_rng(Config::with_cases(4096), rng)
        .run(&pair(), |(old, new, sample)| {
            prop_assume!(valid(&old, &sample, &Defs::new()));
            pl15_holds(check, &old, &new, &sample, &sample).map_err(TestCaseError::fail)
        })
        .is_err()
}

#[test]
fn pl15_calibration_catches_a_check_blind_to_lengths() {
    // Broken implementation: string length changes are never reported.
    assert!(calibration(|old, new| {
        breaking_changes(old, new)
            .into_iter()
            .filter(|c| !c.what.contains("Length"))
            .collect()
    }));
}

#[test]
fn pl15_calibration_catches_a_check_blind_to_required_members() {
    // Broken implementation: a member made required (or optional in a response) is missed.
    assert!(calibration(|old, new| {
        breaking_changes(old, new)
            .into_iter()
            .filter(|c| !c.what.contains("required") && !c.what.contains("always sent"))
            .collect()
    }));
}
