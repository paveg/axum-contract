//! Law PL14: contract-test cases agree with a JSON Schema model.
#![cfg(feature = "testing")]
// The model is a plain keyword-by-keyword check, kept naive on purpose.
#![allow(
    clippy::too_many_lines,
    clippy::collapsible_if,
    clippy::match_same_arms,
    clippy::float_cmp,
    clippy::cast_precision_loss
)]

use std::collections::{BTreeMap, BTreeSet};

use axum_contract::Location;
use axum_contract::testing::{Case, Expect, Wire, cases};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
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
    if let Some(Value::Array(branches)) = schema.get("oneOf") {
        return branches.iter().filter(|b| valid(b, value, defs)).count() == 1;
    }
    if let Some(one) = schema.get("const") {
        if one != value {
            return false;
        }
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
                None => match schema.get("additionalProperties") {
                    Some(Value::Bool(false)) => return false,
                    Some(other @ Value::Object(_)) if !valid(other, v, defs) => return false,
                    _ => {}
                },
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
                prop::collection::vec((inner.clone(), any::<bool>(), any::<bool>()), 0..3),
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
            // A map of `inner` values.
            inner.clone().prop_map(|(schema, sample)| {
                (json!({ "type": "object", "additionalProperties": schema }), json!({ "k": sample }))
            }),
            // An enum: tagged inside (`#[serde(tag = "kind")]`) or outside (serde's default).
            (inner, any::<bool>()).prop_map(|((schema, sample), inside)| {
                if inside {
                    let variant = |tag: &str, value: Option<&Value>| {
                        let mut properties = json!({ "kind": { "type": "string", "const": tag } });
                        if let Some(value) = value {
                            properties["v"] = value.clone();
                        }
                        let required = if value.is_some() { json!(["kind", "v"]) } else { json!(["kind"]) };
                        json!({ "type": "object", "properties": properties, "required": required })
                    };
                    (json!({ "oneOf": [variant("a", Some(&schema)), variant("b", None)] }), json!({ "kind": "a", "v": sample }))
                } else {
                    let a = json!({ "type": "object", "properties": { "A": schema }, "required": ["A"], "additionalProperties": false });
                    (json!({ "oneOf": [a, { "type": "string", "const": "B" }] }), json!({ "A": sample }))
                }
            }),
        ]
    })
}

/// A root object, sometimes behind a `$ref` or an `Option`'s `anyOf`.
fn input() -> impl Strategy<Value = (Value, Defs, Value)> {
    (node(), 0u8..3).prop_map(|((schema, sample), wrap)| {
        let mut defs = Defs::new();
        let r = json!({ "$ref": "#/components/schemas/Root" });
        let schema = match wrap {
            0 => schema,
            1 => {
                defs.insert("Root".to_owned(), schema);
                r
            }
            _ => {
                defs.insert("Root".to_owned(), schema);
                json!({ "anyOf": [r, { "type": "null" }] })
            }
        };
        (schema, defs, sample)
    })
}

/// The steps of a pointer location (`#/a/0`), whose tokens here need no decoding.
fn steps(location: &Location) -> Vec<String> {
    match location {
        Location::Pointer(p) => p
            .trim_start_matches('#')
            .split('/')
            .skip(1)
            .map(str::to_owned)
            .collect(),
        _ => unreachable!("JSON inputs are located by pointers"),
    }
}

/// `value` without what is at `steps`.
fn without(value: &Value, steps: &[String]) -> Value {
    let mut value = value.clone();
    let Some((last, parents)) = steps.split_last() else {
        return Value::Null;
    };
    let mut node = &mut value;
    for step in parents {
        node = match node {
            Value::Object(o) => o.get_mut(step).unwrap(),
            Value::Array(a) => &mut a[step.parse::<usize>().unwrap()],
            _ => unreachable!(),
        };
    }
    match node {
        Value::Object(o) => {
            o.remove(last);
        }
        Value::Array(a) => {
            a[last.parse::<usize>().unwrap()] = Value::Null;
        }
        _ => {}
    }
    value
}

/// PL14: each Reject case breaks the schema and each Accept case keeps it, and a case differs
/// from the sample only at its location.
fn pl14_holds(all: &[Case], schema: &Value, defs: &Defs, sample: &Value) -> Result<(), String> {
    for case in all {
        let ok = valid(schema, &case.input, defs);
        match case.expect {
            Expect::Reject if ok => return Err(format!("model accepts Reject case {case:?}")),
            Expect::Accept if !ok => return Err(format!("model refuses Accept case {case:?}")),
            _ => {}
        }
        let at = steps(&case.location);
        if without(&case.input, &at) != without(sample, &at) {
            return Err(format!("{case:?} changes more than {at:?}"));
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn pl14_cases_agree_with_the_schema((schema, defs, sample) in input()) {
        prop_assume!(valid(&schema, &sample, &defs));
        let all = cases(&schema, &defs, &sample, Wire::Json);
        if let Err(e) = pl14_holds(&all, &schema, &defs, &sample) {
            return Err(TestCaseError::fail(e));
        }
    }
}

#[test]
fn pl14_samples_are_valid() {
    // The generator writes valid samples, so the law above is not vacuous.
    let mut runner = proptest::test_runner::TestRunner::default();
    for _ in 0..256 {
        let (schema, defs, sample) = input().new_tree(&mut runner).unwrap().current();
        assert!(valid(&schema, &sample, &defs), "{schema} {sample}");
    }
}

#[test]
fn pl14_calibration_catches_an_edge_off_by_one() {
    // Broken implementation: the accepted edge of a range is one step outside it.
    let off_by_one = |all: Vec<Case>| -> Vec<Case> {
        all.into_iter()
            .map(|mut case| {
                if case.expect == Expect::Accept && case.what.contains("maximum") {
                    let mut at = case.input.pointer_mut("").unwrap();
                    for step in steps(&case.location) {
                        at = match at {
                            Value::Object(o) => o.get_mut(&step).unwrap(),
                            Value::Array(a) => &mut a[step.parse::<usize>().unwrap()],
                            _ => unreachable!(),
                        };
                    }
                    *at = json!(at.as_f64().unwrap() + 1.0);
                }
                case
            })
            .collect()
    };
    let found = proptest::test_runner::TestRunner::default()
        .run(&input(), |(schema, defs, sample)| {
            prop_assume!(valid(&schema, &sample, &defs));
            let all = off_by_one(cases(&schema, &defs, &sample, Wire::Json));
            pl14_holds(&all, &schema, &defs, &sample).map_err(TestCaseError::fail)
        })
        .is_err();
    assert!(found);
}

#[test]
fn pl14_calibration_catches_a_case_that_changes_two_places() {
    // Broken implementation: every case also drops the sample's first member.
    let found = proptest::test_runner::TestRunner::default()
        .run(&input(), |(schema, defs, sample)| {
            prop_assume!(valid(&schema, &sample, &defs));
            let all: Vec<Case> = cases(&schema, &defs, &sample, Wire::Json)
                .into_iter()
                .map(|mut case| {
                    if let Value::Object(o) = &mut case.input {
                        let first = o.keys().next().cloned();
                        if let Some(first) = first {
                            o.remove(&first);
                        }
                    }
                    case
                })
                .collect();
            pl14_holds(&all, &schema, &defs, &sample).map_err(TestCaseError::fail)
        })
        .is_err();
    assert!(found);
}
