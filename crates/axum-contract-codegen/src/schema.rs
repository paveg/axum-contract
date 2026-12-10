//! JSON Schema to zod 4 or valibot 1 schemas: the same subset as the TypeScript types, plus the
//! constraints (`minLength`, `maximum`, `pattern`, `format`, ...) that types cannot hold.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Map, Value};

use crate::CodegenError;
use crate::names::{property_key, string_literal};
use crate::ts::literal;

/// Which validation library to write for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lib {
    /// zod 4 (`import { z } from "zod"`).
    Zod,
    /// valibot 1 (`import * as v from "valibot"`).
    Valibot,
}

/// Keywords that neither shape nor constrain a value.
const ANNOTATIONS: &[&str] = &[
    "$schema",
    "$comment",
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
];

/// Keywords this emitter reads.
const KNOWN: &[&str] = &[
    "$ref",
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "patternProperties",
    "items",
    "prefixItems",
    "anyOf",
    "oneOf",
    "allOf",
    "format",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "uniqueItems",
];

/// The string schema: JSON text cannot carry a lone UTF-16 surrogate (half of an emoji, say),
/// so the server refuses one. Emitted, per library, when `text()` is used.
pub(crate) fn text_helper(lib: Lib) -> &'static str {
    // `wellFormed` is its own name because zod's format schemas (`z.url()`) refine with it.
    match lib {
        Lib::Zod => {
            r#"
/** Whether a string has no lone UTF-16 surrogate (half of an emoji), which JSON text cannot carry. */
const wellFormed = (s: string): boolean => !/\p{Cs}/u.test(s);
const text = () => z.string().refine(wellFormed, "Invalid string: lone surrogate");
"#
        }
        Lib::Valibot => {
            r#"
/** Whether a string has no lone UTF-16 surrogate (half of an emoji), which JSON text cannot carry. */
const wellFormed = (s: string): boolean => !/\p{Cs}/u.test(s);
const text = () => v.pipe(v.string(), v.check(wellFormed, "Invalid string: lone surrogate"));
"#
        }
    }
}

/// Functions the generated schemas call, each emitted only when its name is used.
pub(crate) const HELPERS: &[(&str, &str)] = &[
    (
        "chars(",
        "
/** A string's length in characters (code points), as JSON Schema counts it. */
const chars = (s: string): number => [...s].length;
",
    ),
    (
        "noArray(",
        r#"
/** valibot's object and record schemas take arrays too; the server never does. The check
 * runs first, because those schemas hand later pipe steps a fresh object. */
const noArray = <S extends v.GenericSchema<object>>(schema: S) =>
  v.pipe(
    v.custom<v.InferInput<S>>((value) => !Array.isArray(value), "Invalid type: Expected Object but received Array"),
    schema,
  );
"#,
    ),
    (
        "distinct(",
        "
/** How many different items an array holds: what the server keeps of a set. */
const distinct = (items: readonly unknown[]): number =>
  new Set(items.map((item) => JSON.stringify(item))).size;
",
    ),
    (
        "isEmail",
        r#"
const EMAIL_USER = /^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]{1,64}$/;
const EMAIL_DOMAIN =
  /^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$/;
const IPV4 = /^(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)$/;

/** An IPv6 address as Rust's `Ipv6Addr` reads it. */
const isIpv6 = (ip: string): boolean => {
  const halves = ip.split("::");
  if (halves.length > 2) return false;
  const groups = halves.map((half) => (half === "" ? [] : half.split(":")));
  const last = groups[groups.length - 1] ?? [];
  let count = 0;
  for (const group of groups) {
    for (const [i, piece] of group.entries()) {
      if (group === last && i === group.length - 1 && IPV4.test(piece)) count += 2;
      else if (/^[0-9a-fA-F]{1,4}$/.test(piece)) count += 1;
      else return false;
    }
  }
  return halves.length === 2 ? count < 8 : count === 8;
};

/** garde's and validator's e-mail rule: the HTML living standard's syntax, a local part of
 * at most 64 characters, and a domain name or a bracketed IP address. */
const isEmail = (s: string): boolean => {
  const at = s.indexOf("@");
  const user = s.slice(0, at);
  const domain = s.slice(at + 1);
  if (at < 0 || !EMAIL_USER.test(user) || domain.length > 255) return false;
  if (EMAIL_DOMAIN.test(domain)) return true;
  const ip = /^\[([0-9a-fA-F:.]+)\]$/.exec(domain)?.[1];
  return ip !== undefined && (IPV4.test(ip) || isIpv6(ip));
};
"#,
    ),
];

/// `format` values that only name a Rust number type. The narrow ones also bound the value
/// (`integer_range`); the rest leave the range to `minimum`/`maximum`.
const NUMBER_FORMATS: &[&str] = &[
    "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "uint", "int",
    "float", "double",
];

/// Writes schemas for one library, resolving `$ref`s to the consts in `names`.
pub struct Writer<'a> {
    /// The library written for.
    pub lib: Lib,
    /// Schema name in the contract → exported const name.
    pub names: &'a BTreeMap<String, String>,
    /// Schemas already written above the current one; a `$ref` to any other is lazy.
    pub defined: &'a BTreeSet<String>,
}

impl Writer<'_> {
    /// The schema expression for `schema`. `at` is its JSON Pointer in `contract.json`.
    ///
    /// # Errors
    ///
    /// [`CodegenError::Unsupported`] for a keyword, `format` or `$ref` with no form here.
    pub fn expr(&self, schema: &Value, at: &str) -> Result<String, CodegenError> {
        let object = match schema {
            Value::Bool(true) => return Ok(self.call("unknown", "")),
            Value::Bool(false) => return Ok(self.call("never", "")),
            Value::Object(object) => object,
            _ => {
                return Err(CodegenError::unsupported(
                    at,
                    "a schema that is not an object",
                ));
            }
        };
        if let Some(keyword) = object
            .keys()
            .find(|k| !ANNOTATIONS.contains(&k.as_str()) && !KNOWN.contains(&k.as_str()))
        {
            return Err(CodegenError::unsupported(
                &format!("{at}/{keyword}"),
                keyword,
            ));
        }
        let mut parts = Vec::new();
        // A `$ref` with siblings (an internally tagged variant's tag) is both together.
        if let Some(reference) = object.get("$ref") {
            parts.push(self.reference(reference, &format!("{at}/$ref"))?);
        }
        if let Some(value) = object.get("const") {
            parts.push(self.literal(value));
        } else if let Some(values) = object.get("enum") {
            let Some(values) = values.as_array() else {
                return Err(CodegenError::unsupported(
                    &format!("{at}/enum"),
                    "a non-array enum",
                ));
            };
            parts.push(self.enumeration(values));
        }
        let mut nullable = false;
        // A `const` or `enum` already names every value, so a `type` next to it adds nothing.
        let listed = object.contains_key("const") || object.contains_key("enum");
        if !listed && (object.contains_key("type") || object.contains_key("properties")) {
            let (expr, null) = self.typed(object, at)?;
            nullable = null;
            parts.extend(expr);
        }
        for keyword in ["anyOf", "oneOf", "allOf"] {
            let Some(branches) = object.get(keyword) else {
                continue;
            };
            let Some(list) = branches.as_array() else {
                return Err(CodegenError::unsupported(
                    &format!("{at}/{keyword}"),
                    keyword,
                ));
            };
            let exprs = list
                .iter()
                .enumerate()
                .map(|(i, branch)| self.expr(branch, &format!("{at}/{keyword}/{i}")))
                .collect::<Result<Vec<_>, _>>()?;
            parts.push(if keyword == "allOf" {
                self.intersect(exprs)
            } else {
                self.union(exprs, discriminator(list))
            });
        }
        let expr = match parts.len() {
            0 if nullable => return Ok(self.call("null", "")),
            0 => self.call("unknown", ""),
            1 => parts.remove(0),
            _ => self.intersect(parts),
        };
        // `null` in a `type` list stays a choice of its own, outside any intersection.
        Ok(if nullable {
            self.call("nullable", &expr)
        } else {
            expr
        })
    }

    fn call(&self, name: &str, args: &str) -> String {
        match self.lib {
            Lib::Zod => format!("z.{name}({args})"),
            Lib::Valibot => format!("v.{name}({args})"),
        }
    }

    fn reference(&self, reference: &Value, at: &str) -> Result<String, CodegenError> {
        let name = reference
            .as_str()
            .and_then(|r| r.strip_prefix("#/components/schemas/"))
            .filter(|name| self.names.contains_key(*name))
            .ok_or_else(|| CodegenError::unsupported(at, "a $ref outside #/components/schemas"))?;
        let ident = &self.names[name];
        Ok(if self.defined.contains(name) {
            ident.clone()
        } else {
            self.call("lazy", &format!("() => {ident}"))
        })
    }

    fn literal(&self, value: &Value) -> String {
        if value.is_null() {
            self.call("null", "")
        } else {
            self.call("literal", &literal(value))
        }
    }

    fn enumeration(&self, values: &[Value]) -> String {
        if !values.is_empty() && values.iter().all(Value::is_string) {
            let list: Vec<String> = values.iter().map(literal).collect();
            let name = if self.lib == Lib::Zod {
                "enum"
            } else {
                "picklist"
            };
            return self.call(name, &format!("[{}]", list.join(", ")));
        }
        self.union(values.iter().map(|v| self.literal(v)).collect(), None)
    }

    /// `members` as a union (a discriminated one when `key` is given); one member as is.
    #[must_use]
    pub fn union(&self, mut members: Vec<String>, key: Option<String>) -> String {
        members.dedup();
        match (members.len(), key) {
            (0, _) => self.call("never", ""),
            (1, _) => members.remove(0),
            (_, Some(key)) => {
                let name = if self.lib == Lib::Zod {
                    "discriminatedUnion"
                } else {
                    "variant"
                };
                self.call(
                    name,
                    &format!("{}, [{}]", string_literal(&key), members.join(", ")),
                )
            }
            (_, None) => self.call("union", &format!("[{}]", members.join(", "))),
        }
    }

    fn intersect(&self, mut members: Vec<String>) -> String {
        match self.lib {
            Lib::Zod => {
                let first = members.remove(0);
                members
                    .into_iter()
                    .fold(first, |acc, m| format!("z.intersection({acc}, {m})"))
            }
            Lib::Valibot => self.call("intersect", &format!("[{}]", members.join(", "))),
        }
    }

    /// The schema from `type` (one or a list) with its constraints, without `null`, and
    /// whether `null` is in the list. `None` when `null` is the only type.
    fn typed(
        &self,
        object: &Map<String, Value>,
        at: &str,
    ) -> Result<(Option<String>, bool), CodegenError> {
        let types: Vec<&str> = match object.get("type") {
            None => vec!["object"],
            Some(Value::String(t)) => vec![t.as_str()],
            Some(Value::Array(types)) => types.iter().filter_map(Value::as_str).collect(),
            Some(_) => return Err(CodegenError::unsupported(&format!("{at}/type"), "type")),
        };
        let members = types
            .iter()
            .filter(|t| **t != "null")
            .map(|t| match *t {
                "string" => self.string(object, at),
                "integer" => self.number(object, true, at),
                "number" => self.number(object, false, at),
                "boolean" => Ok(self.call("boolean", "")),
                "array" => self.array(object, at),
                "object" => self.object(object, at),
                other => Err(CodegenError::unsupported(&format!("{at}/type"), other)),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let expr = (!members.is_empty()).then(|| self.union(members, None));
        Ok((expr, types.contains(&"null")))
    }

    fn string(&self, object: &Map<String, Value>, at: &str) -> Result<String, CodegenError> {
        let format = object.get("format").and_then(Value::as_str);
        let base = match (self.lib, format) {
            (Lib::Zod, Some("uri" | "url")) => Some("z.url()".to_owned()),
            (Lib::Zod, Some("uuid")) => Some("z.uuid()".to_owned()),
            (Lib::Zod, Some("date-time")) => Some("z.iso.datetime({ offset: true })".to_owned()),
            (Lib::Zod, Some("date")) => Some("z.iso.date()".to_owned()),
            (Lib::Zod, Some("ipv4")) => Some("z.ipv4()".to_owned()),
            (Lib::Zod, Some("ipv6")) => Some("z.ipv6()".to_owned()),
            (Lib::Valibot, Some("uri" | "url")) => Some("v.url()".to_owned()),
            (Lib::Valibot, Some("uuid")) => Some("v.uuid()".to_owned()),
            (Lib::Valibot, Some("date-time")) => Some("v.isoTimestamp()".to_owned()),
            (Lib::Valibot, Some("date")) => Some("v.isoDate()".to_owned()),
            (Lib::Valibot, Some("ipv4")) => Some("v.ipv4()".to_owned()),
            (Lib::Valibot, Some("ipv6")) => Some("v.ipv6()".to_owned()),
            // garde's and validator's rule, which no library's own e-mail check matches.
            (_, None | Some("email")) => None,
            (_, Some(other)) => {
                return Err(CodegenError::unsupported(
                    &format!("{at}/format"),
                    &format!("format {other}"),
                ));
            }
        };
        let mut checks = Vec::new();
        // JSON Schema counts characters (code points). zod's own checks do too; valibot's
        // count UTF-16 units, so it gets a check of its own.
        for (keyword, zod, op, words) in [
            ("minLength", "min", ">=", "few"),
            ("maxLength", "max", "<=", "many"),
        ] {
            if let Some(n) = object.get(keyword).and_then(Value::as_u64) {
                checks.push(match self.lib {
                    Lib::Zod => format!(".{zod}({n})"),
                    Lib::Valibot => {
                        format!("v.check((s) => chars(s) {op} {n}, \"too {words} characters\")")
                    }
                });
            }
        }
        if let Some(p) = object.get("pattern").and_then(Value::as_str) {
            checks.push(self.check("regex", "regex", &regex(p, at)?));
        }
        if format == Some("email") {
            checks.push(self.refine("isEmail", "Invalid email address"));
        }
        Ok(match self.lib {
            Lib::Zod => match base {
                Some(base) => {
                    base + &self.refine("wellFormed", "Invalid string: lone surrogate")
                        + &checks.concat()
                }
                None => "text()".to_owned() + &checks.concat(),
            },
            Lib::Valibot => pipe(
                "text()",
                &base.into_iter().chain(checks).collect::<Vec<_>>(),
            ),
        })
    }

    /// A custom check: `.refine(f, message)` or `v.check(f, message)`.
    fn refine(&self, f: &str, message: &str) -> String {
        match self.lib {
            Lib::Zod => format!(".refine({f}, {})", string_literal(message)),
            Lib::Valibot => format!("v.check({f}, {})", string_literal(message)),
        }
    }

    fn number(
        &self,
        object: &Map<String, Value>,
        integer: bool,
        at: &str,
    ) -> Result<String, CodegenError> {
        if let Some(format) = object.get("format").and_then(Value::as_str)
            && !NUMBER_FORMATS.contains(&format)
        {
            return Err(CodegenError::unsupported(
                &format!("{at}/format"),
                &format!("format {format}"),
            ));
        }
        let mut checks = Vec::new();
        if integer && self.lib == Lib::Valibot {
            checks.push("v.integer()".to_owned());
        }
        // zod's `z.int()` stops at `Number.MAX_SAFE_INTEGER`, which a 64-bit integer (any range
        // past `u32`'s) goes beyond.
        let wide = integer
            && object
                .get("format")
                .and_then(Value::as_str)
                .is_none_or(|f| type_range(f).is_none_or(|(_, max)| max > f64::from(u32::MAX)));
        if wide && self.lib == Lib::Zod {
            checks.push(self.refine("Number.isInteger", "Invalid input: expected int"));
        }
        // A fixed-width number's own range, which serde enforces even without a rule.
        let (type_min, type_max) = object
            .get("format")
            .and_then(Value::as_str)
            .and_then(type_range)
            .map_or((None, None), |(min, max)| (Some(min), Some(max)));
        let bound =
            |keyword: &str, exclusive: &str, own: Option<f64>, tighter: fn(f64, f64) -> bool| {
                let explicit = object.get(keyword).and_then(Value::as_f64);
                // An exclusive bound at least as tight makes the type's own range redundant.
                let own = own.filter(|&o| {
                    object
                        .get(exclusive)
                        .and_then(Value::as_f64)
                        .is_none_or(|x| tighter(o, x))
                });
                match (explicit, own) {
                    (Some(e), Some(o)) if tighter(o, e) => Some(o.to_string()),
                    (Some(_), _) => object.get(keyword).map(Value::to_string),
                    (None, own) => own.map(|o| o.to_string()),
                }
            };
        let min = bound("minimum", "exclusiveMinimum", type_min, |own, other| {
            own > other
        });
        let max = bound("maximum", "exclusiveMaximum", type_max, |own, other| {
            own < other
        });
        for (value, zod, valibot) in [(min, "gte", "minValue"), (max, "lte", "maxValue")] {
            if let Some(value) = value {
                checks.push(self.check(zod, valibot, &value));
            }
        }
        for (keyword, zod, valibot) in [
            ("exclusiveMinimum", "gt", "gtValue"),
            ("exclusiveMaximum", "lt", "ltValue"),
            ("multipleOf", "multipleOf", "multipleOf"),
        ] {
            if let Some(n) = object.get(keyword).filter(|n| n.is_number()) {
                checks.push(self.check(zod, valibot, &n.to_string()));
            }
        }
        Ok(match self.lib {
            Lib::Zod => {
                (if integer && !wide {
                    "z.int()"
                } else {
                    "z.number()"
                })
                .to_owned()
                    + &checks.concat()
            }
            Lib::Valibot => pipe("v.number()", &checks),
        })
    }

    /// One constraint: `.name(arg)` for zod, `v.name(arg)` for a valibot pipe.
    fn check(&self, zod: &str, valibot: &str, arg: &str) -> String {
        match self.lib {
            Lib::Zod => format!(".{zod}({arg})"),
            Lib::Valibot => format!("v.{valibot}({arg})"),
        }
    }

    fn array(&self, object: &Map<String, Value>, at: &str) -> Result<String, CodegenError> {
        let rest = match object.get("items") {
            None => Some(self.call("unknown", "")),
            Some(Value::Bool(false)) => None,
            Some(items) => Some(self.expr(items, &format!("{at}/items"))?),
        };
        let mut checks = Vec::new();
        // serde drops a set's repeated items without complaint, so a set's bounds count the
        // distinct items, and repeats are no error.
        let set = object.get("uniqueItems") == Some(&Value::Bool(true));
        for (keyword, zod, valibot, op, words) in [
            ("minItems", "min", "minLength", ">=", "few"),
            ("maxItems", "max", "maxLength", "<=", "many"),
        ] {
            if let Some(n) = object.get(keyword).and_then(Value::as_u64) {
                checks.push(if set {
                    self.refine(
                        &format!("(a) => distinct(a) {op} {n}"),
                        &format!("too {words} distinct items"),
                    )
                } else {
                    self.check(zod, valibot, &n.to_string())
                });
            }
        }
        let base = match object.get("prefixItems") {
            None => self.call(
                "array",
                &rest.clone().unwrap_or_else(|| self.call("never", "")),
            ),
            Some(Value::Array(prefix)) => {
                let items = prefix
                    .iter()
                    .enumerate()
                    .map(|(i, item)| self.expr(item, &format!("{at}/prefixItems/{i}")))
                    .collect::<Result<Vec<_>, _>>()?;
                let closed =
                    object.get("maxItems").and_then(Value::as_u64) == Some(prefix.len() as u64);
                let items = format!("[{}]", items.join(", "));
                match (self.lib, rest.filter(|_| !closed)) {
                    (Lib::Zod, None) => format!("z.tuple({items})"),
                    (Lib::Zod, Some(rest)) => format!("z.tuple({items}, {rest})"),
                    (Lib::Valibot, None) => format!("v.strictTuple({items})"),
                    (Lib::Valibot, Some(rest)) => format!("v.tupleWithRest({items}, {rest})"),
                }
            }
            Some(_) => {
                return Err(CodegenError::unsupported(
                    &format!("{at}/prefixItems"),
                    "prefixItems",
                ));
            }
        };
        // A tuple's length is its shape; the item-count checks are already implied.
        if object.contains_key("prefixItems") {
            checks.clear();
        }
        Ok(match self.lib {
            Lib::Zod => base + &checks.concat(),
            Lib::Valibot => pipe(&base, &checks),
        })
    }

    fn object(&self, object: &Map<String, Value>, at: &str) -> Result<String, CodegenError> {
        let extra = match object.get("additionalProperties") {
            None | Some(Value::Bool(true)) => Some(None),
            Some(Value::Bool(false)) => None,
            Some(schema) => Some(Some(
                self.expr(schema, &format!("{at}/additionalProperties"))?,
            )),
        };
        // `patternProperties` (a map with non-string keys, such as `HashMap<u32, _>`): their
        // values join the additional members'.
        let mut patterns = Vec::new();
        if let Some(map) = object.get("patternProperties") {
            let Some(map) = map.as_object() else {
                return Err(CodegenError::unsupported(
                    &format!("{at}/patternProperties"),
                    "patternProperties",
                ));
            };
            for (pattern, schema) in map {
                let key = pattern.replace('~', "~0").replace('/', "~1");
                patterns.push((
                    pattern,
                    self.expr(schema, &format!("{at}/patternProperties/{key}"))?,
                ));
            }
        }
        let only_pattern = match (&extra, patterns.as_slice()) {
            (None | Some(None), [(pattern, _)]) => Some((*pattern).clone()),
            _ => None,
        };
        let extra = if patterns.is_empty() {
            extra
        } else {
            let mut values: Vec<String> = patterns.into_iter().map(|(_, expr)| expr).collect();
            if let Some(Some(schema)) = extra {
                values.push(schema);
            }
            Some(Some(self.union(values, None)))
        };
        let Some(properties) = object.get("properties").and_then(Value::as_object) else {
            let value = match &extra {
                None => self.call("never", ""),
                Some(None) => self.call("unknown", ""),
                Some(Some(schema)) => schema.clone(),
            };
            // A single pattern also checks the keys, as the server's parse of them does.
            let key = match (only_pattern.as_deref().map(key_pattern), self.lib) {
                (None, _) => "text()".to_owned(),
                (Some(p), Lib::Zod) => format!("text().regex({})", p?),
                (Some(p), Lib::Valibot) => format!("v.pipe(text(), v.regex({}))", p?),
            };
            return Ok(self.objects_only(self.call("record", &format!("{key}, {value}"))));
        };
        let required: Vec<&str> = object
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut entries = String::new();
        for (key, schema) in properties {
            let pointer_key = key.replace('~', "~0").replace('/', "~1");
            let expr = self.expr(schema, &format!("{at}/properties/{pointer_key}"))?;
            let expr = if required.contains(&key.as_str()) {
                expr
            } else {
                match self.lib {
                    Lib::Zod => format!("{expr}.exactOptional()"),
                    Lib::Valibot => format!("v.exactOptional({expr})"),
                }
            };
            let _ = write!(entries, "{}: {expr}, ", property_key(key));
        }
        let entries = format!("{{ {} }}", entries.trim_end_matches(", "));
        let schema = match (self.lib, extra) {
            (Lib::Zod, None) => format!("z.strictObject({entries})"),
            (Lib::Zod, Some(None)) => format!("z.object({entries})"),
            (Lib::Zod, Some(Some(rest))) => format!("z.object({entries}).catchall({rest})"),
            (Lib::Valibot, None) => format!("v.strictObject({entries})"),
            (Lib::Valibot, Some(None)) => format!("v.object({entries})"),
            (Lib::Valibot, Some(Some(rest))) => format!("v.objectWithRest({entries}, {rest})"),
        };
        // An array has none of an object's required members, so only then can one pass.
        Ok(if required.is_empty() {
            self.objects_only(schema)
        } else {
            schema
        })
    }

    /// Refuses arrays, which valibot's object schemas take as objects.
    fn objects_only(&self, schema: String) -> String {
        match self.lib {
            Lib::Zod => schema,
            Lib::Valibot => format!("noArray({schema})"),
        }
    }
}

/// The range of a fixed-width number `format`, as the largest and smallest `f64` that serde
/// still reads as that type. 64-bit integers stop one `f64` short of 2^63 / 2^64, the last values
/// whose JSON text fits; an `f32` stops where `serde_json` (with `float_roundtrip`) says "number
/// out of range".
fn type_range(format: &str) -> Option<(f64, f64)> {
    Some(match format {
        "int8" => (i8::MIN.into(), i8::MAX.into()),
        "int16" => (i16::MIN.into(), i16::MAX.into()),
        "int32" => (i32::MIN.into(), i32::MAX.into()),
        "uint8" => (0.0, u8::MAX.into()),
        "uint16" => (0.0, u16::MAX.into()),
        "uint32" => (0.0, u32::MAX.into()),
        "int64" | "int" => (-9_223_372_036_854_775_808.0, 9_223_372_036_854_774_784.0),
        "uint64" | "uint" => (0.0, 18_446_744_073_709_549_568.0),
        "float" => (-3.402_823_567_797_336_6e38, 3.402_823_567_797_336_6e38),
        _ => return None,
    })
}

/// `new RegExp(source, "u")` for a garde / validator `pattern`, or an error naming it.
fn regex(pattern: &str, at: &str) -> Result<String, CodegenError> {
    crate::regex::to_js(pattern)
        .map(|js| format!("new RegExp({}, \"u\")", string_literal(&js)))
        .map_err(|why| {
            CodegenError::unsupported(
                &format!("{at}/pattern"),
                &format!("pattern {pattern}: {why}"),
            )
        })
}

/// The check on a map's keys. schemars marks integer keys `^\d+$` / `^-?\d+$`; `serde_json`
/// reads them as JSON numbers, which refuse leading zeros (and `-0` for a signed key).
fn key_pattern(pattern: &str) -> Result<String, CodegenError> {
    Ok(match pattern {
        r"^\d+$" => r"/^(?:0|[1-9][0-9]*)$/".to_owned(),
        r"^-?\d+$" => r"/^(?:0|-?[1-9][0-9]*)$/".to_owned(),
        other => regex(other, "/patternProperties")?,
    })
}

/// `v.pipe(base, ...checks)`, or `base` alone.
fn pipe(base: &str, checks: &[String]) -> String {
    if checks.is_empty() {
        base.to_owned()
    } else {
        format!("v.pipe({base}, {})", checks.join(", "))
    }
}

/// The member name every branch of a `oneOf`/`anyOf` holds as a required `const`, when the
/// branches are all inline objects: those can be a discriminated union.
fn discriminator(branches: &[Value]) -> Option<String> {
    // A branch that is a `$ref` plus its tag is an intersection, which neither library's
    // discriminated union takes.
    if branches.iter().any(|b| b.get("$ref").is_some()) {
        return None;
    }
    let first = branches.first()?;
    let candidates = first.get("properties")?.as_object()?;
    candidates
        .iter()
        .filter(|(_, schema)| schema.get("const").is_some())
        .map(|(key, _)| key)
        .find(|key| {
            let mut seen = Vec::new();
            branches.iter().all(|branch| {
                let required = branch
                    .get("required")
                    .and_then(Value::as_array)
                    .is_some_and(|r| r.iter().any(|k| k.as_str() == Some(key.as_str())));
                let value = branch
                    .get("properties")
                    .and_then(|p| p.get(key.as_str()))
                    .and_then(|s| s.get("const"));
                match value {
                    Some(value) if required && !seen.contains(&value) => {
                        seen.push(value);
                        true
                    }
                    _ => false,
                }
            })
        })
        .cloned()
}
