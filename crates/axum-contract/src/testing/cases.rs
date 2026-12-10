//! Boundary cases from a schema and a valid sample: pure, so the law tests can check them
//! against a JSON Schema model.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::Location;

/// What the server must do with a case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// The value breaks the schema: the server answers with a declared 4xx problem.
    Reject,
    /// The value is on the edge of the schema: the server must not refuse it as invalid.
    Accept,
}

/// One request input (a body, query or path) changed in one place.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// The whole input, with the change made.
    pub input: Value,
    /// Where the change is.
    pub location: Location,
    /// What changed, such as `51 characters (maxLength 50)`.
    pub what: String,
    /// What the server must do.
    pub expect: Expect,
}

/// How the input travels: as JSON, or as text (query, form and path values are strings, so a
/// string schema accepts every value and lists are not sent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    /// A JSON body.
    Json,
    /// A query, form body or path.
    Text,
}

/// The cases for an input with schema `schema` and valid value `sample`, resolving
/// `#/components/schemas/<name>` in `schemas`.
#[must_use]
pub fn cases<'a>(
    schema: &'a Value,
    schemas: &'a BTreeMap<String, Value>,
    sample: &'a Value,
    wire: Wire,
) -> Vec<Case> {
    let root = match wire {
        Wire::Json => Location::Pointer("#".to_owned()),
        Wire::Text => Location::Parameters,
    };
    let mut walk = Walk {
        schemas,
        wire,
        root: sample,
        out: Vec::new(),
    };
    walk.node(schema, &mut Vec::new(), &root, Some(sample));
    walk.out
}

struct Walk<'a> {
    schemas: &'a BTreeMap<String, Value>,
    wire: Wire,
    root: &'a Value,
    out: Vec<Case>,
}

/// A step into a JSON value: an object key or an array index.
#[derive(Debug, Clone)]
enum Step {
    Key(String),
    Index(usize),
}

impl<'a> Walk<'a> {
    /// The schema behind `$ref`s, the one branch of an `Option`'s `anyOf` that is not `null`,
    /// and the variant of a tagged enum that `value` is (see [`Walk::tagged`]). `None` for any
    /// other choice between several schemas.
    fn resolve(&self, mut schema: &'a Value, value: Option<&Value>) -> Option<&'a Value> {
        // A chain of references that comes back to a schema describes no value.
        let mut seen = BTreeSet::new();
        loop {
            if let Some(name) = schema
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/components/schemas/"))
            {
                if !seen.insert(name) {
                    return None;
                }
                schema = self.schemas.get(name)?;
                continue;
            }
            let branches = schema
                .get("anyOf")
                .or_else(|| schema.get("oneOf"))
                .and_then(Value::as_array);
            let Some(branches) = branches else {
                return Some(schema);
            };
            let mut others = branches.iter().filter(|b| !is_null_schema(b));
            match (others.next(), others.next()) {
                (Some(only), None) => schema = only,
                (Some(_), Some(_)) => {
                    let mut fits = branches.iter().filter(|b| self.tagged(b, value));
                    match (fits.next(), fits.next()) {
                        (Some(variant), None) => schema = variant,
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
    }

    /// Whether `value` is the variant `branch` of a tagged enum, as serde picks it: by a tag
    /// member that the branch holds as a `const` (`#[serde(tag = ...)]`), or by the one key of
    /// an externally tagged variant's closed object. Untagged variants are not told apart.
    fn tagged(&self, branch: &'a Value, value: Option<&Value>) -> bool {
        let (Some(branch), Some(Value::Object(object))) = (self.resolve(branch, None), value)
        else {
            return false;
        };
        let Some(properties) = branch.get("properties").and_then(Value::as_object) else {
            return false;
        };
        let tags: Vec<(&String, &Value)> = properties
            .iter()
            .filter_map(|(key, property)| Some((key, property.get("const")?)))
            .collect();
        if tags.is_empty() {
            branch.get("additionalProperties") == Some(&Value::Bool(false))
                && object.len() == 1
                && object.keys().all(|key| properties.contains_key(key))
        } else {
            tags.iter().all(|(key, tag)| object.get(*key) == Some(*tag))
        }
    }

    fn push(
        &mut self,
        path: &[Step],
        location: &Location,
        value: Value,
        what: String,
        expect: Expect,
    ) {
        let mut input = self.root.clone();
        set(&mut input, path, Some(value));
        self.out.push(Case {
            input,
            location: location.clone(),
            what,
            expect,
        });
    }

    fn node(
        &mut self,
        schema: &'a Value,
        path: &mut Vec<Step>,
        at: &Location,
        value: Option<&'a Value>,
    ) {
        let Some(schema) = self.resolve(schema, value) else {
            return;
        };
        let types = types(schema);
        if !path.is_empty() {
            self.wrong_type(schema, &types, path, at);
            self.enumeration(schema, path, at);
        }
        if types.iter().any(|t| t == "integer" || t == "number") {
            self.numbers(schema, &types, path, at);
        }
        if types.iter().any(|t| t == "string") {
            self.strings(schema, path, at);
        }
        if types.iter().any(|t| t == "array")
            && self.wire == Wire::Json
            && let Some(Value::Array(items)) = value
        {
            self.arrays(schema, items, path, at);
        }
        if types.iter().any(|t| t == "object")
            && let Some(Value::Object(object)) = value
        {
            self.objects(schema, object, path, at);
        }
    }

    /// A value of a type the schema does not take.
    fn wrong_type(&mut self, schema: &Value, types: &[String], path: &[Step], at: &Location) {
        if types.is_empty() || schema.get("const").is_some() || schema.get("enum").is_some() {
            return;
        }
        let candidate = match self.wire {
            // Every text value reads as a string, and lists and objects are not sent.
            Wire::Text if types.iter().any(|t| !SCALARS.contains(&t.as_str())) => return,
            Wire::Text => json!("x"),
            Wire::Json => {
                let candidates = [json!(true), json!("x"), json!(1.5), json!([]), json!({})];
                let Some(found) = candidates.into_iter().find(|c| !accepts_type(types, c)) else {
                    return;
                };
                found
            }
        };
        let what = format!(
            "{} where {} is expected",
            describe(&candidate),
            types.join(" or ")
        );
        self.push(path, at, candidate, what, Expect::Reject);
    }

    /// A value outside an `enum` or `const`.
    fn enumeration(&mut self, schema: &Value, path: &[Step], at: &Location) {
        let listed: Vec<&Value> = match (schema.get("const"), schema.get("enum")) {
            (Some(one), _) => vec![one],
            (None, Some(Value::Array(values))) => values.iter().collect(),
            _ => return,
        };
        if listed.iter().all(|v| v.is_string()) {
            let outside = json!("__not_listed__");
            self.push(
                path,
                at,
                outside,
                "a value not listed in the schema".to_owned(),
                Expect::Reject,
            );
        }
    }

    fn numbers(&mut self, schema: &Value, types: &[String], path: &[Step], at: &Location) {
        let integer = !types.iter().any(|t| t == "number");
        let number = |key: &str| schema.get(key).and_then(Value::as_f64);
        let format = schema
            .get("format")
            .and_then(Value::as_str)
            .and_then(integer_range);
        let (format_min, format_max) = format.map_or((None, None), |(lo, hi)| (Some(lo), Some(hi)));
        let lower = edge(
            integer,
            number("minimum"),
            number("exclusiveMinimum"),
            format_min,
            Side::Lower,
        );
        let upper = edge(
            integer,
            number("maximum"),
            number("exclusiveMaximum"),
            format_max,
            Side::Upper,
        );
        for (bound, words) in [(lower, "below the minimum"), (upper, "above the maximum")] {
            let Some((accept, reject, rule)) = bound else {
                continue;
            };
            let (Some(accept), Some(reject)) = (to_json(accept, integer), to_json(reject, integer))
            else {
                continue;
            };
            let edge_what = format!("{} (on the edge: {rule})", describe(&accept));
            self.push(path, at, accept, edge_what, Expect::Accept);
            let out_what = format!("{} ({words}: {rule})", describe(&reject));
            self.push(path, at, reject, out_what, Expect::Reject);
        }
    }

    fn strings(&mut self, schema: &Value, path: &[Step], at: &Location) {
        if let Some(format) = schema.get("format").and_then(Value::as_str) {
            if CHECKED_FORMATS.contains(&format) {
                let what = format!("a string that is not a valid {format}");
                self.push(path, at, json!("not valid"), what, Expect::Reject);
            }
            return;
        }
        if schema.get("pattern").is_some()
            || schema.get("enum").is_some()
            || schema.get("const").is_some()
        {
            return;
        }
        let length = |key: &str| schema.get(key).and_then(Value::as_u64);
        if let Some(min) = length("minLength").filter(|&n| n > 0) {
            let accept = "a".repeat(usize::try_from(min).unwrap_or(usize::MAX));
            self.push(
                path,
                at,
                json!(accept),
                format!("{} (minLength {min})", plural(min, "character")),
                Expect::Accept,
            );
            let reject = "a".repeat(usize::try_from(min - 1).unwrap_or(usize::MAX));
            let what = format!("{} (minLength {min})", plural(min - 1, "character"));
            self.push(path, at, json!(reject), what, Expect::Reject);
        }
        if let Some(max) = length("maxLength") {
            let count = usize::try_from(max).unwrap_or(usize::MAX);
            // Characters of two UTF-8 bytes: JSON Schema counts characters, not bytes.
            let accept = "é".repeat(count);
            let what = format!("{} (maxLength {max})", plural(max, "non-ASCII character"));
            self.push(path, at, json!(accept), what, Expect::Accept);
            let reject = "a".repeat(count.saturating_add(1));
            let what = format!(
                "{} (maxLength {max})",
                plural(max.saturating_add(1), "character")
            );
            self.push(path, at, json!(reject), what, Expect::Reject);
        }
    }

    fn arrays(
        &mut self,
        schema: &'a Value,
        items: &'a [Value],
        path: &mut Vec<Step>,
        at: &Location,
    ) {
        let count = |key: &str| {
            schema
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
        };
        let unique = schema.get("uniqueItems") == Some(&Value::Bool(true));
        if let Some(min) = count("minItems").filter(|&n| n > 0 && n <= items.len()) {
            self.push(
                path,
                at,
                json!(items[..min]),
                format!("{} (minItems {min})", plural(min, "item")),
                Expect::Accept,
            );
            let what = format!("{} (minItems {min})", plural(min - 1, "item"));
            self.push(path, at, json!(items[..min - 1]), what, Expect::Reject);
        }
        if let (Some(max), Some(first)) = (count("maxItems"), items.first()) {
            let filled = |n: usize| -> Value {
                let mut out: Vec<Value> = items.iter().take(n).cloned().collect();
                out.resize(n, first.clone());
                Value::Array(out)
            };
            self.push(
                path,
                at,
                filled(max),
                format!("{} (maxItems {max})", plural(max, "item")),
                Expect::Accept,
            );
            // Repeats make no new items of a set: serde drops them.
            if !unique {
                let what = format!("{} (maxItems {max})", plural(max + 1, "item"));
                self.push(path, at, filled(max + 1), what, Expect::Reject);
            }
        }
        if let (Some(item), Some(first)) = (schema.get("items"), items.first()) {
            path.push(Step::Index(0));
            self.node(item, path, &at.join("0"), Some(first));
            path.pop();
        }
    }

    fn objects(
        &mut self,
        schema: &'a Value,
        object: &'a Map<String, Value>,
        path: &mut Vec<Step>,
        at: &Location,
    ) {
        static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let properties = schema
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or(&EMPTY);
        for (key, property) in properties {
            path.push(Step::Key(key.clone()));
            let here = at.join(key);
            if required.contains(&key.as_str()) && object.contains_key(key) {
                let mut input = self.root.clone();
                set(&mut input, path, None);
                self.out.push(Case {
                    input,
                    location: here.clone(),
                    what: "a required member left out".to_owned(),
                    expect: Expect::Reject,
                });
            }
            self.node(property, path, &here, object.get(key));
            path.pop();
        }
        // A map's values (`BTreeMap<String, T>`, or members beside a flattened map).
        if let Some(additional) = schema.get("additionalProperties").filter(|s| s.is_object()) {
            for (key, member) in object {
                if !properties.contains_key(key) {
                    path.push(Step::Key(key.clone()));
                    self.node(additional, path, &at.join(key), Some(member));
                    path.pop();
                }
            }
        }
        if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
            let key = "unexpectedMember";
            if !properties.contains_key(key) {
                path.push(Step::Key(key.to_owned()));
                let what = "a member the schema does not list".to_owned();
                self.push(path, &at.join(key), json!(1), what, Expect::Reject);
                path.pop();
            }
        }
    }
}

/// The types a text value can be read as other than a string.
const SCALARS: &[&str] = &["integer", "number", "boolean", "null"];

/// The formats the server checks (garde's and validator's rules, or a type serde parses).
const CHECKED_FORMATS: &[&str] = &[
    "email",
    "uri",
    "url",
    "uuid",
    "date-time",
    "date",
    "ipv4",
    "ipv6",
];

#[derive(Clone, Copy)]
enum Side {
    Lower,
    Upper,
}

/// The last accepted value, the first rejected one and the rule, for one side of a range.
fn edge(
    integer: bool,
    inclusive: Option<f64>,
    exclusive: Option<f64>,
    format: Option<f64>,
    side: Side,
) -> Option<(f64, f64, String)> {
    let mut best: Option<(f64, String)> = None;
    let mut consider = |accept: f64, rule: String| {
        let tighter = best.as_ref().is_none_or(|(b, _)| match side {
            Side::Lower => accept > *b,
            Side::Upper => accept < *b,
        });
        if tighter {
            best = Some((accept, rule));
        }
    };
    let (name, exclusive_name) = match side {
        Side::Lower => ("minimum", "exclusiveMinimum"),
        Side::Upper => ("maximum", "exclusiveMaximum"),
    };
    if let Some(m) = inclusive {
        let accept = match (integer, side) {
            (true, Side::Lower) => m.ceil(),
            (true, Side::Upper) => m.floor(),
            (false, _) => m,
        };
        consider(accept, format!("{name} {m}"));
    }
    if let Some(e) = exclusive {
        let accept = match (integer, side) {
            (true, Side::Lower) => e.floor() + 1.0,
            (true, Side::Upper) => e.ceil() - 1.0,
            (false, Side::Lower) => e.next_up(),
            (false, Side::Upper) => e.next_down(),
        };
        consider(accept, format!("{exclusive_name} {e}"));
    }
    if let Some(f) = format {
        consider(f, format!("the integer type's range ends at {f}"));
    }
    let (accept, rule) = best?;
    let reject = match (integer, side) {
        (true, Side::Lower) => accept - 1.0,
        (true, Side::Upper) => accept + 1.0,
        (false, Side::Lower) => accept.next_down(),
        (false, Side::Upper) => accept.next_up(),
    };
    Some((accept, reject, rule))
}

/// The range of a fixed-width integer `format` up to 32 bits.
fn integer_range(format: &str) -> Option<(f64, f64)> {
    Some(match format {
        "int8" => (i8::MIN.into(), i8::MAX.into()),
        "int16" => (i16::MIN.into(), i16::MAX.into()),
        "int32" => (i32::MIN.into(), i32::MAX.into()),
        "uint8" => (0.0, u8::MAX.into()),
        "uint16" => (0.0, u16::MAX.into()),
        "uint32" => (0.0, u32::MAX.into()),
        _ => return None,
    })
}

/// The largest integer every f64 near it represents exactly.
const EXACT: f64 = 9_007_199_254_740_991.0;

/// `n` as JSON: an integer when `integer`, if a double holds it exactly.
fn to_json(n: f64, integer: bool) -> Option<Value> {
    if !n.is_finite() {
        return None;
    }
    if integer {
        if n.abs() > EXACT {
            return None;
        }
        // In range and whole, so the conversion is exact.
        #[allow(clippy::cast_possible_truncation)]
        return Some(json!(n as i64));
    }
    serde_json::Number::from_f64(n).map(Value::Number)
}

fn types(schema: &Value) -> Vec<String> {
    match schema.get("type") {
        Some(Value::String(t)) => vec![t.clone()],
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn is_null_schema(schema: &Value) -> bool {
    schema.get("type") == Some(&json!("null"))
}

/// Whether a value of `candidate`'s JSON type passes a `type` list. No candidate is a whole
/// number, so `integer` takes none of them.
fn accepts_type(types: &[String], candidate: &Value) -> bool {
    types.iter().any(|t| {
        matches!(
            (t.as_str(), candidate),
            ("boolean", Value::Bool(_))
                | ("string", Value::String(_))
                | ("number", Value::Number(_))
                | ("array", Value::Array(_))
                | ("object", Value::Object(_))
        )
    })
}

/// `n` and `word`, plural unless `n` is 1.
fn plural<N: Copy + PartialEq + From<u8> + std::fmt::Display>(n: N, word: &str) -> String {
    if n == N::from(1) {
        format!("{n} {word}")
    } else {
        format!("{n} {word}s")
    }
}

fn describe(value: &Value) -> String {
    value.to_string()
}

/// Puts `value` at `path` in `root`, or removes what is there for `None`. Every path comes
/// from walking `root`, so each step exists.
fn set(root: &mut Value, path: &[Step], value: Option<Value>) {
    let Some((last, parents)) = path.split_last() else {
        if let Some(value) = value {
            *root = value;
        }
        return;
    };
    let mut node = Some(root);
    for step in parents {
        node = match (step, node) {
            (Step::Key(key), Some(Value::Object(object))) => object.get_mut(key),
            (Step::Index(i), Some(Value::Array(items))) => items.get_mut(*i),
            _ => None,
        };
    }
    match (last, node, value) {
        (Step::Key(key), Some(Value::Object(object)), Some(value)) => {
            object.insert(key.clone(), value);
        }
        (Step::Key(key), Some(Value::Object(object)), None) => {
            object.remove(key);
        }
        (Step::Index(i), Some(Value::Array(items)), Some(value)) => {
            if let Some(slot) = items.get_mut(*i) {
                *slot = value;
            }
        }
        _ => {}
    }
}
