//! Changes between two contracts that break a client written against the older one.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use axum_contract::{Body, Contract, Operation};
use serde_json::{Value, json};

/// One change that breaks a client of the older contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreakingChange {
    /// The operation, such as `POST /users`, or `contract` for the whole contract.
    pub operation: String,
    /// Where in it, such as `body.name` or `problem email-taken`.
    pub at: String,
    /// What changed.
    pub what: String,
}

impl fmt::Display for BreakingChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.at.is_empty() {
            write!(f, "{}: {}", self.operation, self.what)
        } else {
            write!(f, "{} {}: {}", self.operation, self.at, self.what)
        }
    }
}

/// Every change from `old` to `new` that breaks a client written against `old`: an operation
/// removed; an input the server no longer accepts (a new required member or parameter, a
/// tighter rule, an enum value or type dropped); a response the client does not expect (a
/// member dropped or made optional, a new enum value or type); a problem type added to an
/// operation, which breaks an exhaustive `switch`, or a problem's status changed. A schema
/// keyword this check does not know is reported whenever its value changes.
#[must_use]
pub fn breaking_changes(old: &Contract, new: &Contract) -> Vec<BreakingChange> {
    let mut out = Vec::new();
    let new_ops: BTreeMap<(&str, &str), &Operation> = new
        .operations
        .iter()
        .map(|o| ((o.method.as_str(), o.path.as_str()), o))
        .collect();
    for old_op in &old.operations {
        let name = format!("{} {}", old_op.method, old_op.path);
        let Some(new_op) = new_ops.get(&(old_op.method.as_str(), old_op.path.as_str())) else {
            out.push(BreakingChange {
                operation: name,
                at: String::new(),
                what: "the operation was removed".to_owned(),
            });
            continue;
        };
        let mut walk = Walk {
            old: &old.schemas,
            new: &new.schemas,
            seen: BTreeSet::new(),
            operation: name,
            out: &mut out,
        };
        walk.operation(old_op, new_op, old, new);
    }
    out
}

/// Which way a schema must not narrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Dir {
    /// What the client sends: the new schema must accept every value the old one did.
    Input,
    /// What the server sends: the new schema must describe only values the old one did.
    Output,
}

struct Walk<'a> {
    old: &'a BTreeMap<String, Value>,
    new: &'a BTreeMap<String, Value>,
    /// Reference pairs already compared, so recursive schemas end.
    seen: BTreeSet<(String, String, Dir)>,
    operation: String,
    out: &'a mut Vec<BreakingChange>,
}

const EMPTY_OBJECT: &str = r#"{"type":"object","properties":{}}"#;

impl Walk<'_> {
    fn report(&mut self, at: &str, what: String) {
        self.out.push(BreakingChange {
            operation: self.operation.clone(),
            at: at.to_owned(),
            what,
        });
    }

    fn operation(&mut self, old: &Operation, new: &Operation, old_c: &Contract, new_c: &Contract) {
        match (&old.body, &new.body) {
            (None, Some(_)) => self.report("body", "a body is now required".to_owned()),
            (Some(o), Some(n)) => self.body("body", o, n, Dir::Input),
            _ => {}
        }
        let empty: Value = serde_json::from_str(EMPTY_OBJECT).unwrap_or_default();
        for (at, old_s, new_s) in [
            ("query", &old.query, &new.query),
            ("path", &old.path_params, &new.path_params),
        ] {
            if let Some(n) = new_s {
                self.schema(at, old_s.as_ref().unwrap_or(&empty), n, Dir::Input);
            }
        }
        match (&old.response, &new.response) {
            (Some(_), None) => self.report("response", "the success body was removed".to_owned()),
            (Some(o), Some(n)) => self.body("response", o, n, Dir::Output),
            _ => {}
        }
        let entries = |c: &Contract| -> BTreeMap<String, Value> {
            c.problems
                .iter()
                .map(|p| {
                    (
                        p.type_uri.clone(),
                        json!({ "status": p.status, "schema": p.schema }),
                    )
                })
                .collect()
        };
        let (old_entries, new_entries) = (entries(old_c), entries(new_c));
        for type_uri in &new.problems {
            let at = format!("problem {type_uri}");
            if !old.problems.contains(type_uri) {
                self.report(
                    &at,
                    "the operation can now answer with this problem type".to_owned(),
                );
                continue;
            }
            let (Some(o), Some(n)) = (old_entries.get(type_uri), new_entries.get(type_uri)) else {
                continue;
            };
            if o["status"] != n["status"] {
                self.report(
                    &at,
                    format!("the status changed from {} to {}", o["status"], n["status"]),
                );
            }
            self.schema(&at, &o["schema"], &n["schema"], Dir::Output);
        }
    }

    fn body(&mut self, at: &str, old: &Body, new: &Body, dir: Dir) {
        if old.content_type != new.content_type {
            self.report(
                at,
                format!(
                    "the media type changed from {} to {}",
                    old.content_type, new.content_type
                ),
            );
            return;
        }
        self.schema(at, &old.schema, &new.schema, dir);
    }

    /// Compares `old` with `new` in direction `dir`.
    fn schema(&mut self, at: &str, old: &Value, new: &Value, dir: Dir) {
        let (old_name, old) = resolve(old, self.old);
        let (new_name, new) = resolve(new, self.new);
        if let (Some(o), Some(n)) = (&old_name, &new_name)
            && !self.seen.insert((o.clone(), n.clone(), dir))
        {
            return;
        }
        let (Some(old), Some(new)) = (old, new) else {
            self.report(at, "a schema reference does not resolve".to_owned());
            return;
        };
        // The narrow side must fit in the wide one.
        let (narrow, wide) = match dir {
            Dir::Input => (old, new),
            Dir::Output => (new, old),
        };
        let narrow_branches = branches(narrow);
        let wide_branches = branches(wide);
        if narrow_branches.len() > 1 || wide_branches.len() > 1 {
            for branch in narrow_branches {
                let fits = wide_branches.iter().any(|w| {
                    let mut probe = self.probe();
                    probe.fit(at, branch, w, dir);
                    probe.out.is_empty()
                });
                if !fits {
                    let what = match dir {
                        Dir::Input => "a choice the server accepted is no longer accepted",
                        Dir::Output => "the server can send a choice the old schema did not list",
                    };
                    self.report(at, format!("{what}: {}", short(branch)));
                }
            }
            // Members beside the choices (a `#[serde(flatten)]` enum next to named fields) hold
            // for every choice. Types were compared branch by branch above.
            let (narrow_rest, wide_rest) = (beside_choices(narrow), beside_choices(wide));
            if narrow_rest.is_some() || wide_rest.is_some() {
                let empty = json!({});
                self.fit(
                    at,
                    narrow_rest.as_ref().unwrap_or(&empty),
                    wide_rest.as_ref().unwrap_or(&empty),
                    dir,
                );
            }
            return;
        }
        self.fit(at, narrow, wide, dir);
    }

    /// A walk that collects into its own list, for trying a pairing.
    fn probe(&self) -> Probe<'_> {
        Probe {
            old: self.old,
            new: self.new,
            seen: self.seen.clone(),
            operation: self.operation.clone(),
            out: Vec::new(),
        }
    }

    /// Reports where a value of `narrow` may not be a value of `wide`.
    fn fit(&mut self, at: &str, narrow: &Value, wide: &Value, dir: Dir) {
        let verb = |rule: &str| match dir {
            Dir::Input => format!("the server now accepts less: {rule}"),
            Dir::Output => format!("the server can now send more: {rule}"),
        };
        let (narrow_types, wide_types) = (types(narrow), types(wide));
        if !wide_types.is_empty() {
            let missing: Vec<&String> = narrow_types
                .iter()
                .filter(|t| {
                    !(wide_types.contains(*t) || (*t == "integer" && wide_types.contains("number")))
                })
                .collect();
            if narrow_types.is_empty() || !missing.is_empty() {
                let (old, new) = order(dir, &narrow_types, &wide_types);
                self.report(
                    at,
                    verb(&format!(
                        "type {} became {}",
                        type_list(old),
                        type_list(new)
                    )),
                );
                return;
            }
        }
        if let Some(allowed) = listed(wide) {
            let extra: Vec<String> = match listed(narrow) {
                Some(values) => values
                    .into_iter()
                    .filter(|v| !allowed.contains(v))
                    .map(|v| v.to_string())
                    .collect(),
                None => vec!["values outside the list".to_owned()],
            };
            if !extra.is_empty() {
                let rule = match dir {
                    Dir::Input => format!("{} no longer listed", extra.join(", ")),
                    Dir::Output => format!("{} newly listed", extra.join(", ")),
                };
                self.report(at, verb(&rule));
            }
        }
        self.bounds(at, narrow, wide, dir);
        for key in ["pattern", "format"] {
            if wide.get(key).is_some() && wide.get(key) != narrow.get(key) {
                let (old, new) = order(dir, narrow.get(key), wide.get(key));
                let rule = format!("`{key}` changed from {} to {}", show(old), show(new));
                self.report(at, verb(&rule));
            }
        }
        if dir == Dir::Output
            && wide.get("uniqueItems") == Some(&json!(true))
            && narrow.get("uniqueItems") != Some(&json!(true))
        {
            self.report(at, verb("items may now repeat"));
        }
        // A set keeps one of each repeated item, so its `minItems` counts distinct items: a list
        // that met the minimum with repeats may now fall short.
        if dir == Dir::Input
            && wide.get("uniqueItems") == Some(&json!(true))
            && narrow.get("uniqueItems") != Some(&json!(true))
            && wide
                .get("minItems")
                .and_then(Value::as_f64)
                .is_some_and(|n| n > 1.0)
        {
            self.report(at, verb("`minItems` now counts distinct items"));
        }
        if let (Some(n), Some(w)) = (narrow.get("items"), wide.get("items")) {
            self.pair(&format!("{at}[]"), n, w, dir);
        }
        self.tuple(at, narrow, wide, dir);
        self.object(at, narrow, wide, dir);
        for (key, value) in wide.as_object().into_iter().flatten() {
            if !KNOWN.contains(&key.as_str()) && narrow.get(key) != Some(value) {
                self.report(
                    at,
                    format!("`{key}` changed, which this check cannot compare"),
                );
            }
        }
    }

    /// Compares a narrow and a wide subschema, as old and new in `dir`.
    fn pair(&mut self, at: &str, narrow: &Value, wide: &Value, dir: Dir) {
        match dir {
            Dir::Input => self.schema(at, narrow, wide, dir),
            Dir::Output => self.schema(at, wide, narrow, dir),
        }
    }

    fn bounds(&mut self, at: &str, narrow: &Value, wide: &Value, dir: Dir) {
        let verb = |rule: String| match dir {
            Dir::Input => format!("the server now accepts less: {rule}"),
            Dir::Output => format!("the server can now send more: {rule}"),
        };
        // (keyword, whether a larger value is stricter)
        for (key, larger_is_stricter) in [
            ("minLength", true),
            ("maxLength", false),
            ("minItems", true),
            ("maxItems", false),
        ] {
            if let Some(w) = wide.get(key).and_then(Value::as_f64) {
                let stricter = narrow
                    .get(key)
                    .and_then(Value::as_f64)
                    .is_none_or(|n| if larger_is_stricter { n < w } else { n > w });
                if stricter {
                    let (old, new) = order(dir, narrow.get(key), wide.get(key));
                    self.report(
                        at,
                        verb(format!("`{key}` {} became {}", show(old), show(new))),
                    );
                }
            }
        }
        for side in [Side::Lower, Side::Upper] {
            let Some(w) = bound(wide, side) else {
                continue;
            };
            // Inside the wide bound, or on it with the narrow side no less exclusive.
            let fits = bound(narrow, side).is_some_and(|n| {
                let inside = match side {
                    Side::Lower => Ordering::Greater,
                    Side::Upper => Ordering::Less,
                };
                match n.0.partial_cmp(&w.0) {
                    Some(Ordering::Equal) => n.1 || !w.1,
                    order => order == Some(inside),
                }
            });
            if !fits {
                let describe = |b: Option<(f64, bool)>| match (b, side) {
                    (None, _) => "none".to_owned(),
                    (Some((v, true)), Side::Lower) => format!("> {v}"),
                    (Some((v, false)), Side::Lower) => format!(">= {v}"),
                    (Some((v, true)), Side::Upper) => format!("< {v}"),
                    (Some((v, false)), Side::Upper) => format!("<= {v}"),
                };
                let (old, new) = order(dir, bound(narrow, side), Some(w));
                let rule = format!("range {} became {}", describe(old), describe(new));
                self.report(at, verb(rule));
            }
        }
    }

    fn tuple(&mut self, at: &str, narrow: &Value, wide: &Value, dir: Dir) {
        let items = |v: &Value| v.get("prefixItems").and_then(Value::as_array).cloned();
        match (items(narrow), items(wide)) {
            (Some(n), Some(w)) if n.len() == w.len() => {
                for (i, (n, w)) in n.iter().zip(&w).enumerate() {
                    self.pair(&format!("{at}[{i}]"), n, w, dir);
                }
            }
            (None, None) => {}
            _ => self.report(at, "the tuple's length changed".to_owned()),
        }
    }

    fn object(&mut self, at: &str, narrow: &Value, wide: &Value, dir: Dir) {
        let required = |v: &Value| -> BTreeSet<String> {
            v.get("required")
                .and_then(Value::as_array)
                .map(|r| {
                    r.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let (narrow_required, wide_required) = (required(narrow), required(wide));
        for key in wide_required.difference(&narrow_required) {
            let what = match dir {
                Dir::Input => "a new required member",
                Dir::Output => "no longer always sent",
            };
            self.report(&join(at, key), what.to_owned());
        }
        let empty = serde_json::Map::new();
        let properties = |v: &Value| {
            v.get("properties")
                .and_then(Value::as_object)
                .unwrap_or(&empty)
                .clone()
        };
        let (narrow_props, wide_props) = (properties(narrow), properties(wide));
        let wide_extra = wide.get("additionalProperties");
        for (key, n) in &narrow_props {
            let here = join(at, key);
            match (wide_props.get(key), wide_extra) {
                (Some(w), _) => self.pair(&here, n, w, dir),
                (None, Some(Value::Bool(false))) => {
                    let what = match dir {
                        Dir::Input => "no longer accepted",
                        Dir::Output => "a member the client does not know",
                    };
                    self.report(&here, what.to_owned());
                }
                // `true` takes anything, so comparing with it finds nothing.
                (None, Some(extra)) => self.pair(&here, n, extra, dir),
                _ => {}
            }
        }
        // A member the wide side names that the narrow side took as an additional one (a
        // flattened map): its value must still fit.
        if let Some(extra @ Value::Object(_)) = narrow.get("additionalProperties") {
            for (key, w) in &wide_props {
                if !narrow_props.contains_key(key) {
                    self.pair(&join(at, key), extra, w, dir);
                }
            }
        }
        match (narrow.get("additionalProperties"), wide_extra) {
            (Some(Value::Bool(false)), _) | (_, None | Some(Value::Bool(true))) => {}
            (None | Some(Value::Bool(true)), Some(Value::Bool(false))) => {
                let what = match dir {
                    Dir::Input => "members the schema does not list are now refused",
                    Dir::Output => "members the schema does not list may now be sent",
                };
                self.report(at, what.to_owned());
            }
            (Some(n), Some(w)) if n.is_object() && w.is_object() => {
                self.pair(&format!("{at}.*"), n, w, dir);
            }
            _ => self.report(at, "`additionalProperties` changed".to_owned()),
        }
    }
}

/// [`Walk`] with an owned list, for trying whether two branches fit.
struct Probe<'a> {
    old: &'a BTreeMap<String, Value>,
    new: &'a BTreeMap<String, Value>,
    seen: BTreeSet<(String, String, Dir)>,
    operation: String,
    out: Vec<BreakingChange>,
}

impl Probe<'_> {
    fn fit(&mut self, at: &str, narrow: &Value, wide: &Value, dir: Dir) {
        let mut walk = Walk {
            old: self.old,
            new: self.new,
            seen: std::mem::take(&mut self.seen),
            operation: std::mem::take(&mut self.operation),
            out: &mut self.out,
        };
        match dir {
            Dir::Input => walk.schema(at, narrow, wide, dir),
            Dir::Output => walk.schema(at, wide, narrow, dir),
        }
    }
}

/// Keywords [`Walk::fit`] compares, or that never narrow what a schema allows.
const KNOWN: &[&str] = &[
    "type",
    "enum",
    "const",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "uniqueItems",
    "pattern",
    "format",
    "items",
    "prefixItems",
    "properties",
    "required",
    "additionalProperties",
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
    "$schema",
];

#[derive(Clone, Copy)]
enum Side {
    Lower,
    Upper,
}

/// A range bound: the value and whether it is exclusive.
fn bound(schema: &Value, side: Side) -> Option<(f64, bool)> {
    let (inclusive, exclusive) = match side {
        Side::Lower => ("minimum", "exclusiveMinimum"),
        Side::Upper => ("maximum", "exclusiveMaximum"),
    };
    let i = schema
        .get(inclusive)
        .and_then(Value::as_f64)
        .map(|v| (v, false));
    let e = schema
        .get(exclusive)
        .and_then(Value::as_f64)
        .map(|v| (v, true));
    match (i, e) {
        (Some(i), Some(e)) => Some(match side {
            Side::Lower => {
                if e.0 >= i.0 {
                    e
                } else {
                    i
                }
            }
            Side::Upper => {
                if e.0 <= i.0 {
                    e
                } else {
                    i
                }
            }
        }),
        (one, None) | (None, one) => one,
    }
}

/// The schema behind a `$ref`, with the name it was found under.
fn resolve<'a>(
    schema: &'a Value,
    schemas: &'a BTreeMap<String, Value>,
) -> (Option<String>, Option<&'a Value>) {
    match schema.get("$ref").and_then(Value::as_str) {
        Some(r) => {
            let name = r.strip_prefix("#/components/schemas/").unwrap_or(r);
            (Some(name.to_owned()), schemas.get(name))
        }
        None => (None, Some(schema)),
    }
}

/// What a schema with choices says besides them (`properties`, `required`, ...), without its
/// `type`, or `None` when it says nothing else.
fn beside_choices(schema: &Value) -> Option<Value> {
    let mut rest = schema.as_object()?.clone();
    for key in ["oneOf", "anyOf", "type"] {
        rest.remove(key);
    }
    (!rest.is_empty()).then_some(Value::Object(rest))
}

/// The choices of an `anyOf` / `oneOf`, or the schema itself.
fn branches(schema: &Value) -> Vec<&Value> {
    match schema
        .get("anyOf")
        .or_else(|| schema.get("oneOf"))
        .and_then(Value::as_array)
    {
        Some(list) => list.iter().collect(),
        None => vec![schema],
    }
}

fn types(schema: &Value) -> BTreeSet<String> {
    match schema.get("type") {
        Some(Value::String(t)) => BTreeSet::from([t.clone()]),
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => BTreeSet::new(),
    }
}

/// The values an `enum` or `const` allows.
fn listed(schema: &Value) -> Option<Vec<Value>> {
    if let Some(one) = schema.get("const") {
        return Some(vec![one.clone()]);
    }
    schema.get("enum").and_then(Value::as_array).cloned()
}

/// `(old, new)` from a narrow and a wide side.
fn order<T>(dir: Dir, narrow: T, wide: T) -> (T, T) {
    match dir {
        Dir::Input => (narrow, wide),
        Dir::Output => (wide, narrow),
    }
}

fn type_list(types: &BTreeSet<String>) -> String {
    if types.is_empty() {
        "any".to_owned()
    } else {
        types.iter().cloned().collect::<Vec<_>>().join(" | ")
    }
}

fn show(value: Option<&Value>) -> String {
    value.map_or_else(|| "none".to_owned(), ToString::to_string)
}

fn short(value: &Value) -> String {
    value.to_string()
}

fn join(at: &str, key: &str) -> String {
    format!("{at}.{key}")
}
